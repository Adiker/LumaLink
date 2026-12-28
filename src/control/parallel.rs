// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{
    groups,
    scenes::{self, Play},
};
use lumalink::model::Binding;
use std::collections::{HashMap, HashSet};
use tokio::{
    sync::{OnceCell, mpsc, watch},
    time::sleep_until,
};

type Discovery = Arc<OnceCell<Result<Vec<Candidate>>>>;
struct Lane {
    target: Target,
    binding: Option<Binding>,
    report: Report,
    session: Option<Arc<Session>>,
    pending: Option<Play>,
    stop: Option<watch::Sender<bool>>,
    blocked: Option<Error>,
    explicit: bool,
    deferred: Vec<(Command, Instant)>,
}
impl Lane {
    fn new(target: Target, binding: Option<Binding>) -> Self {
        let report = Report {
            id: target.id,
            state: State::Idle,
            message: String::new(),
            values: Values::default(),
            reported: None,
        };
        Self {
            target,
            binding,
            report,
            session: None,
            pending: None,
            stop: None,
            blocked: None,
            explicit: false,
            deferred: vec![],
        }
    }
    fn finish_waiting(&mut self, outcome: Outcome) {
        if let Some(play) = self.pending.take() {
            play.finish(outcome, None);
        }
    }
    fn stop(&mut self) {
        if let Some(session) = self.session.take() {
            session.disconnect();
        }
        if let Some(stop) = &self.stop {
            stop.send_replace(true);
        }
        self.finish_waiting(Outcome::Cancelled);
    }
}
enum LaneEvent {
    Ready(DeviceId, Arc<Session>, Candidate),
    Reported(DeviceId, lumalink::model::Look),
}

struct DriveSpec {
    target: Target,
    binding: Option<Binding>,
    wanted: Arc<Vec<Binding>>,
    force: bool,
}

async fn drive(
    backend: &impl Backend,
    spec: DriveSpec,
    discovery: Discovery,
    mut stop: watch::Receiver<bool>,
    events: mpsc::UnboundedSender<LaneEvent>,
) -> Result<()> {
    let DriveSpec {
        target,
        binding,
        wanted,
        force,
    } = spec;
    let open = async {
        let c = match target.candidate {
            Some(c) => c,
            None => {
                let binding = binding.ok_or(Error::NeedsRebinding)?;
                let results = discovery
                    .get_or_init(|| backend.locate_targets(&wanted))
                    .await
                    .as_ref()
                    .map_err(|e| *e)?;
                results
                    .iter()
                    .find(|c| c.binding == binding)
                    .cloned()
                    .ok_or(Error::NeedsRebinding)?
            }
        };
        let found = protocol::identify(&c).map_err(|_| Error::ProfileMismatch)?;
        if !target.profile.is_some_and(|p| p.key == found.profile.key) {
            return Err(Error::ProfileMismatch);
        }
        Ok(c)
    };
    let c = tokio::select! {biased; _=stop.changed()=>return Err(Error::Interrupted), result=open=>result?,};
    let (link, lost) = tokio::select! {
        biased;
        _=stop.changed()=>return Err(Error::Interrupted),
        result=timeout(Duration::from_secs(10),backend.prepare_with_reset(&c, force))=>result.map_err(|_|Error::Timeout(Phase::Connect))??,
    };
    tokio::pin!(lost);
    let (session, worker) = Session::spawn(target.id, c.clone(), link)?;
    let session = Arc::new(session);
    let mut changes = session.observe();
    let generation = session.connect()?;
    let mut sent_ready = false;
    let mut last_reported = None;
    let error = loop {
        tokio::select! {
            biased;
            _=stop.changed()=>break Error::Interrupted,
            _=&mut lost=>{session.lost(generation);break Error::Disconnected;}
            status=changes.changed()=>{
                let Some(status)=status else{break Error::Disconnected};
                match status.state{
                    SessionState::Offline=>break status.error.unwrap_or(Error::Disconnected),
                    SessionState::Ready=>{
                        if !sent_ready {
                            sent_ready = true;
                            let _ = events.send(LaneEvent::Ready(target.id, session.clone(), c.clone()));
                        }
                        if status.reported != last_reported {
                            last_reported = status.reported;
                            if let Some(stamped) = status.reported {
                                let _ = events.send(LaneEvent::Reported(target.id, stamped.look));
                            }
                        }
                    }
                    _=>{}
                }
            }
        }
    };
    session.disconnect();
    let _ = timeout(Duration::from_secs(5), async {
        while changes.latest().draining {
            if changes.changed().await.is_none() {
                break;
            }
        }
    })
    .await;
    session.close();
    worker
        .await
        .map_err(|_| Error::Transport(Phase::Disconnect))?;
    Err(error)
}

fn allowed(target: &Target, play: &Play) -> bool {
    let commands = play.progress().look.commands();
    !commands.is_empty()
        && commands
            .into_iter()
            .all(|cmd| groups::permits(&[target], cmd))
}

async fn receipt(
    id: DeviceId,
    rx: lumalink::app::session::Receipt,
    cmd: Option<Command>,
) -> (DeviceId, Option<OperationResult>, Option<Command>) {
    (id, rx.await.ok(), cmd)
}

fn complete(
    lane: &mut Lane,
    result: OperationResult,
    play: Option<Play>,
    command: Option<Command>,
) -> String {
    let message = if let Some(play) = play {
        play.finish(result.outcome, result.last_completed);
        if result.outcome == Outcome::Sent {
            for cmd in play.progress().look.commands() {
                lane.report.values.record(cmd);
            }
        }
        scenes::status(Some(result.outcome))
    } else {
        if result.outcome == Outcome::Sent
            && let Some(cmd) = command
        {
            lane.report.values.record(cmd);
        }
        describe(result).unwrap_or_else(|| crate::i18n::text("Zastąpiono", "Superseded").into())
    };
    lane.report.message = message.clone();
    message
}

fn cancel(lanes: &mut [Lane], tickets: &HashMap<OperationId, Play>, plays: &[Play]) {
    for l in lanes {
        if l.pending
            .as_ref()
            .is_some_and(|p| plays.iter().any(|other| p.same_attempt(other)))
        {
            l.finish_waiting(Outcome::Cancelled);
            if !l.explicit {
                l.stop();
            }
        }
        if let Some(session) = &l.session {
            for (op, p) in tickets {
                if p.id == l.target.id && plays.iter().any(|other| p.same_attempt(other)) {
                    session.cancel(*op);
                }
            }
        }
    }
}

fn stage(
    lanes: &mut Vec<Lane>,
    devices: &[Candidate],
    stopped: &HashSet<Binding>,
    play: &Play,
) -> Result<usize> {
    let target = play.target.as_ref().ok_or(Error::NeedsRebinding)?;
    let binding = play.binding.as_ref().ok_or(Error::NeedsRebinding)?;
    if stopped.contains(binding) {
        return Err(Error::Interrupted);
    }
    if play.deadline <= Instant::now() {
        return Err(Error::Timeout(Phase::Connect));
    }
    if target.id != play.id
        || target
            .candidate
            .as_ref()
            .is_some_and(|c| &c.binding != binding || !devices.contains(c))
        || lanes
            .iter()
            .any(|l| l.target.id != play.id && l.binding.as_ref() == Some(binding))
    {
        return Err(Error::NeedsRebinding);
    }
    if !allowed(target, play) {
        return Err(Error::ProfileMismatch);
    }
    let i = lanes
        .iter()
        .position(|l| l.target.id == play.id)
        .unwrap_or_else(|| {
            lanes.push(Lane::new(target.clone(), Some(binding.clone())));
            lanes.len() - 1
        });
    let lane = &mut lanes[i];
    if let Some(e) = lane.blocked {
        return Err(e);
    }
    if lane.binding.is_none() && lane.stop.is_none() {
        lane.binding = Some(binding.clone());
    }
    if lane.binding.as_ref() != Some(binding) {
        return Err(Error::NeedsRebinding);
    }
    if !allowed(&lane.target, play) {
        return Err(Error::ProfileMismatch);
    }
    Ok(i)
}

fn fanout(
    lanes: &mut [Lane],
    tickets: &HashMap<OperationId, Play>,
    ids: &[DeviceId],
    cmd: Command,
    start: &mut Vec<usize>,
    send: &mut Vec<(usize, Command)>,
    message: &mut String,
) {
    let selected: Vec<_> = lanes
        .iter()
        .filter(|l| ids.contains(&l.target.id))
        .map(|l| &l.target)
        .collect();
    if ids.iter().any(|id| !selected.iter().any(|t| t.id == *id))
        || !groups::permits(&selected, cmd)
    {
        *message = crate::i18n::text(
            "Polecenie nie jest wspólne dla wybranych urządzeń.",
            "Some selected devices do not support this command.",
        )
        .into();
    } else {
        for (i, lane) in lanes
            .iter_mut()
            .enumerate()
            .filter(|(_, l)| ids.contains(&l.target.id))
        {
            if let Some(play) = &lane.pending {
                let mut look = play.progress().look;
                if look.adjust(cmd) {
                    play.adjust(look);
                    continue;
                }
            }
            if let Some(session) = &lane.session
                && let Some((id, look)) = session.adjust_pending_scene(cmd)
            {
                if let Some(play) = tickets.get(&id) {
                    play.adjust(look);
                }
                continue;
            }
            if lane.blocked.is_some() {
                continue;
            }
            if lane.stop.is_none() {
                start.push(i);
            }
            send.push((i, cmd));
        }
    }
}

pub(super) async fn run(
    backend: &impl Backend,
    first: Request,
    rx: &mut Receiver<Request>,
    show: &mut impl FnMut(View),
    devices: Arc<Vec<Candidate>>,
    stopped: &mut HashSet<Binding>,
) -> (String, bool) {
    let mut lanes: Vec<Lane> = vec![];
    let mut single = None;
    let mut action = Some(first);
    let (tx, mut ready) = mpsc::unbounded_channel();
    let mut workers = FuturesUnordered::new();
    let mut receipts = FuturesUnordered::new();
    let mut tickets = HashMap::<OperationId, Play>::new();
    let mut seq = 0;
    let mut message = crate::i18n::text("Łączenie…", "Connecting…").to_string();
    let mut stopping = false;
    let mut busy_reset = false;
    let mut sleep_deadline: Option<Instant> = None;
    loop {
        let mut discovery = None;
        let mut start = Vec::new();
        let mut send = Vec::new();
        let mut explicit = false;
        let mut force = false;
        if let Some(request) = action.take() {
            let request = match request {
                Request::Connect(i, id) | Request::ForceConnect(i, id) => {
                    force = matches!(request, Request::ForceConnect(..));
                    let Some(c) = devices.get(i) else {
                        return (explain(Error::NeedsRebinding), false);
                    };
                    single = Some(id);
                    Request::ConnectMany(vec![Target {
                        id,
                        candidate: Some(c.clone()),
                        profile: protocol::identify(c).ok().map(|m| m.profile),
                        label: label(c),
                    }])
                }
                Request::Send(cmd) => Request::Fanout(single.into_iter().collect(), cmd),
                other => other,
            };
            match request {
                Request::ConnectSaved(boxed) => {
                    let (target, binding) = *boxed;
                    explicit = true;
                    single = Some(target.id);
                    stopped.remove(&binding);
                    if !lanes
                        .iter()
                        .any(|l| l.target.id == target.id || l.binding.as_ref() == Some(&binding))
                    {
                        start.push(lanes.len());
                        lanes.push(Lane::new(target, Some(binding)));
                    }
                }
                Request::ConnectMany(targets) => {
                    explicit = true;
                    for target in targets {
                        let binding = target.candidate.as_ref().map(|c| c.binding.clone());
                        if lanes.iter().any(|l| {
                            l.target.id == target.id || binding.is_some() && l.binding == binding
                        }) {
                            continue;
                        }
                        if let Some(c) = &target.candidate {
                            if !devices.contains(c) {
                                return (explain(Error::NeedsRebinding), false);
                            }
                            stopped.remove(&c.binding);
                        }
                        start.push(lanes.len());
                        lanes.push(Lane::new(target, binding));
                    }
                }
                Request::Cancel(plays) => cancel(&mut lanes, &tickets, &plays),
                Request::Apply(batch) => {
                    single = None;
                    for mut play in batch {
                        let i = match stage(&mut lanes, &devices, stopped, &play) {
                            Ok(i) => i,
                            Err(e) => {
                                play.finish(Outcome::Skipped(e), None);
                                continue;
                            }
                        };
                        let lane = &mut lanes[i];
                        if let Some(old) = lane.pending.take() {
                            play.deadline = play.deadline.min(old.deadline);
                            old.finish(Outcome::Superseded, None);
                            message = crate::i18n::text(
                                "Zastąpiono oczekującą scenę.",
                                "Pending scene replaced.",
                            )
                            .into();
                        }
                        lane.pending = Some(play);
                        lane.report.message = crate::i18n::text("Oczekuje", "Pending").into();
                        if lane.stop.is_none() {
                            start.push(i);
                        }
                    }
                }
                Request::Fanout(ids, cmd) => fanout(
                    &mut lanes,
                    &tickets,
                    &ids,
                    cmd,
                    &mut start,
                    &mut send,
                    &mut message,
                ),
                Request::SetSleepTimer(Some(secs)) => {
                    sleep_deadline = Some(Instant::now() + Duration::from_secs(secs));
                    let mins = (secs / 60).max(1);
                    message = tr_format!(
                        "Wyłącznik czasowy: wyłączenie za {mins} min.",
                        "Sleep timer: power off in {mins} min."
                    );
                }
                Request::SetSleepTimer(None) => {
                    sleep_deadline = None;
                    message =
                        crate::i18n::text("Anulowano wyłącznik czasowy.", "Sleep timer cancelled.")
                            .into();
                }
                Request::QueryState => {
                    let mut queried = false;
                    for lane in &lanes {
                        if let Some(session) = &lane.session
                            && session.request_state().is_ok()
                        {
                            queried = true;
                        }
                    }
                    message = if queried {
                        crate::i18n::text(
                            "Wysłano zapytanie o stan kontrolera…",
                            "Requested controller state…",
                        )
                        .into()
                    } else {
                        crate::i18n::text(
                            "Ten kontroler nie obsługuje odczytu stanu.",
                            "This controller does not support state readback.",
                        )
                        .into()
                    };
                }
                Request::Ipc(cmd, reply) => match cmd {
                    IpcCommand::Status => {
                        let ready_count = lanes
                            .iter()
                            .filter(|l| l.report.state == State::Ready)
                            .count();
                        let state_str = if ready_count > 0 {
                            "ready"
                        } else {
                            "connecting"
                        };
                        let gatt_target = lanes
                            .iter()
                            .filter_map(|l| l.session.as_ref().and_then(|s| s.status().gatt_target))
                            .next()
                            .map(protocol::GattTarget::label);
                        let reported: Vec<_> = lanes
                            .iter()
                            .filter_map(|l| {
                                l.report
                                    .reported
                                    .map(|look| reported_json(l.target.id, look))
                            })
                            .collect();
                        let _ = reply.send(crate::ipc::IpcResponse::ok(
                            state_str,
                            Some(serde_json::json!({
                                "state": state_str,
                                "ready_devices": ready_count,
                                "total_devices": lanes.len(),
                                "sleep_active": sleep_deadline.is_some(),
                                "gatt_target": gatt_target,
                                "reported": reported,
                            })),
                        ));
                    }
                    IpcCommand::Sleep(Some(secs)) => {
                        sleep_deadline = Some(Instant::now() + Duration::from_secs(secs));
                        let mins = (secs / 60).max(1);
                        message = tr_format!(
                            "Wyłącznik czasowy: wyłączenie za {mins} min.",
                            "Sleep timer: power off in {mins} min."
                        );
                        let _ = reply.send(crate::ipc::IpcResponse::ok(
                            format!("Sleep timer set for {mins} min."),
                            Some(serde_json::json!({ "sleep_active": true, "minutes": mins })),
                        ));
                    }
                    IpcCommand::Sleep(None) => {
                        sleep_deadline = None;
                        message = crate::i18n::text(
                            "Anulowano wyłącznik czasowy.",
                            "Sleep timer cancelled.",
                        )
                        .into();
                        let _ = reply.send(crate::ipc::IpcResponse::ok(
                            "Sleep timer cancelled.",
                            Some(serde_json::json!({ "sleep_active": false })),
                        ));
                    }
                    IpcCommand::QueryState => {
                        let mut queried = 0usize;
                        for lane in &lanes {
                            if let Some(session) = &lane.session
                                && session.request_state().is_ok()
                            {
                                queried += 1;
                            }
                        }
                        if queried > 0 {
                            message = crate::i18n::text(
                                "Wysłano zapytanie o stan kontrolera…",
                                "Requested controller state…",
                            )
                            .into();
                            let _ = reply.send(crate::ipc::IpcResponse::ok(
                                format!("Requested state from {queried} device(s)."),
                                Some(serde_json::json!({ "queried": queried })),
                            ));
                        } else {
                            let _ = reply.send(crate::ipc::IpcResponse::err(
                                "No ready device supports GATT state readback.",
                            ));
                        }
                    }
                    IpcCommand::Apply(batch) => {
                        let count = batch.len();
                        let _ = reply.send(crate::ipc::IpcResponse::ok(
                            format!("Dispatched {count} target(s)."),
                            Some(serde_json::json!({ "targets": count })),
                        ));
                        action = Some(Request::Apply(batch));
                        continue;
                    }
                    IpcCommand::Toggle {
                        targets,
                        default_on,
                    } => {
                        let known_power = |id: DeviceId| {
                            lanes.iter().find(|l| l.target.id == id).and_then(|l| {
                                l.report
                                    .reported
                                    .and_then(|r| r.power)
                                    .or_else(|| l.report.values.power())
                            })
                        };
                        let any_on = targets
                            .iter()
                            .any(|(id, _, _)| known_power(*id) == Some(true));
                        let any_off = targets
                            .iter()
                            .any(|(id, _, _)| known_power(*id) == Some(false));
                        let next = if any_on {
                            false
                        } else if any_off {
                            true
                        } else {
                            default_on
                        };
                        let look = lumalink::model::Look {
                            power: Some(next),
                            ..Default::default()
                        };
                        let plays: Vec<_> = targets
                            .into_iter()
                            .map(|(id, target, binding)| Play::new(id, target, binding, look))
                            .collect();
                        let count = plays.len();
                        let _ = reply.send(crate::ipc::IpcResponse::ok(
                            format!(
                                "Toggled power {} ({count} target(s)).",
                                if next { "on" } else { "off" }
                            ),
                            Some(serde_json::json!({ "power": next, "targets": count })),
                        ));
                        action = Some(Request::Apply(plays));
                        continue;
                    }
                },
                Request::Stop => {
                    stopping = true;
                    break;
                }
                _ => {}
            }
        }
        let wanted: Arc<Vec<Binding>> = Arc::new(
            start
                .iter()
                .filter_map(|&i| {
                    let lane = &lanes[i];
                    if lane.target.candidate.is_none() {
                        lane.binding.clone()
                    } else {
                        None
                    }
                })
                .collect(),
        );
        for i in start {
            let lane = &mut lanes[i];
            if lane.stop.is_some() {
                continue;
            }
            let (stop, signal) = watch::channel(false);
            lane.stop = Some(stop);
            lane.explicit = explicit;
            lane.report.state = State::Connecting;
            lane.report.message = crate::i18n::text("Łączenie…", "Connecting…").into();
            let future = drive(
                backend,
                DriveSpec {
                    target: lane.target.clone(),
                    binding: lane.binding.clone(),
                    wanted: wanted.clone(),
                    force,
                },
                discovery.get_or_insert_with(Discovery::default).clone(),
                signal,
                tx.clone(),
            );
            workers.push(async move { (i, future.await.err().unwrap_or(Error::Disconnected)) });
        }
        for lane in &mut lanes {
            let Some(session) = &lane.session else {
                continue;
            };
            let Some(play) = lane.pending.take() else {
                continue;
            };
            seq += 1;
            let op = OperationId(seq);
            if !allowed(&lane.target, &play) {
                play.finish(Outcome::Skipped(Error::ProfileMismatch), None);
                continue;
            }
            match session.try_scene(op, play.progress().look, play.deadline) {
                Ok(r) => {
                    tickets.insert(op, play);
                    receipts.push(receipt(lane.target.id, r, None));
                }
                Err(e) => play.finish(Outcome::Failed(e), None),
            }
        }
        let mut queued_single = false;
        for (i, cmd) in send {
            let lane = &mut lanes[i];
            let Some(session) = &lane.session else {
                if lane.deferred.len() < lumalink::app::session::MAX_PENDING {
                    lane.deferred
                        .push((cmd, Instant::now() + Duration::from_secs(15)));
                } else {
                    lane.report.message = explain(Error::Busy);
                }
                continue;
            };
            seq += 1;
            match session.try_send(
                OperationId(seq),
                cmd,
                Instant::now() + Duration::from_secs(6),
            ) {
                Ok(r) => {
                    queued_single = single.is_some();
                    receipts.push(receipt(lane.target.id, r, Some(cmd)));
                }
                Err(e) => message = explain(e),
            }
        }
        #[cfg(feature = "budget")]
        crate::budget::observe(
            workers.len(),
            lanes
                .iter()
                .map(|l| {
                    l.session.as_ref().map_or(0, |s| s.pending())
                        + l.deferred.len()
                        + usize::from(l.pending.is_some())
                })
                .sum(),
        );
        if workers.is_empty() && receipts.is_empty() {
            if lanes.is_empty() {
                return (
                    crate::i18n::text("Sprawdź wyniki sceny.", "Check the scene results.").into(),
                    false,
                );
            }
            return (message, busy_reset);
        }
        let count = lanes
            .iter()
            .filter(|l| l.report.state == State::Ready)
            .count();
        let state = if count > 0 {
            State::Ready
        } else {
            State::Connecting
        };
        if !queued_single {
            let gatt_target = lanes
                .iter()
                .filter_map(|l| l.session.as_ref().and_then(|s| s.status().gatt_target))
                .next();
            let can_query_state = lanes.iter().any(|l| {
                l.session
                    .as_ref()
                    .is_some_and(|s| s.status().can_query_state)
            });
            let reported = single
                .and_then(|id| lanes.iter().find(|l| l.target.id == id))
                .and_then(|l| l.report.reported);
            show(View {
                state,
                devices: devices.clone(),
                reports: lanes.iter().map(|l| l.report.clone()).collect(),
                message: if single.is_some() {
                    message.clone()
                } else {
                    tr_format!(
                        "Gotowe {count}/{} · {message}",
                        "Ready {count}/{} · {message}",
                        lanes.len()
                    )
                },
                busy_reset: false,
                adapters: None,
                gatt_target,
                sleep_active: sleep_deadline.is_some(),
                reported,
                can_query_state,
            });
        }
        let until = lanes
            .iter()
            .filter_map(|l| l.pending.as_ref().map(|p| p.deadline))
            .min();
        tokio::select! {
            biased;
            _=sleep_until(sleep_deadline.unwrap_or_else(Instant::now)),if sleep_deadline.is_some()=>{
                sleep_deadline = None;
                let ids: Vec<DeviceId> = lanes.iter().map(|l| l.target.id).collect();
                if !ids.is_empty() {
                    action = Some(Request::Fanout(ids, Command::Power(false)));
                    message = crate::i18n::text(
                        "Wyłącznik czasowy: wysłano polecenie wyłączenia.",
                        "Sleep timer: sent power off.",
                    )
                    .into();
                }
            }
            _=sleep_until(until.unwrap_or_else(Instant::now)),if until.is_some()=>{
                for l in &mut lanes{
                    if l.pending.as_ref().is_some_and(|p|p.deadline<=Instant::now()){
                        l.finish_waiting(Outcome::Skipped(Error::Timeout(Phase::Connect)));
                        if !l.explicit{l.stop();}
                    }
                }
            }
            Some((id,Some(result),cmd))=receipts.next(),if !receipts.is_empty()=>{
                let lane=lanes.iter_mut().find(|l|l.target.id==id).unwrap();
                message=complete(lane,result,tickets.remove(&result.operation),cmd);
            }
            Some(event)=ready.recv()=>{
                match event {
                    LaneEvent::Ready(id,session,c) => {
                        let lane=lanes.iter_mut().find(|l|l.target.id==id).unwrap();
                        if session.status().state!=SessionState::Ready{continue;}
                        lane.target.profile = protocol::identify(&c).ok().map(|m| m.profile);
                        lane.target.candidate=Some(c);
                        lane.report.state=State::Ready;
                        lane.report.message=crate::i18n::text("Gotowe", "Ready").into();
                        message=crate::i18n::text("Połączono.", "Connected.").into();
                        for (cmd,end) in lane.deferred.drain(..){
                            seq+=1;
                            if let Ok(r)=session.try_send(OperationId(seq),cmd,end){receipts.push(receipt(id,r,Some(cmd)));}
                        }
                        lane.session=Some(session);
                    }
                    LaneEvent::Reported(id, look) => {
                        if let Some(lane) = lanes.iter_mut().find(|l| l.target.id == id) {
                            lane.report.reported = Some(look);
                            message = crate::i18n::text(
                                "Odczytano stan z kontrolera.",
                                "Read state from controller.",
                            )
                            .into();
                        }
                    }
                }
            }
            Some((i,e))=workers.next(),if !workers.is_empty()=>{
                let lane=&mut lanes[i];
                let was_ready = lane.report.state == State::Ready;
                lane.session=None;lane.stop=None;
                lane.deferred.clear();
                lane.finish_waiting(Outcome::Failed(e));
                if e == Error::Disconnected && was_ready && let Some(binding) = &lane.binding {
                    backend.note_lost(binding);
                }
                if single.is_some() && e == Error::Busy {
                    busy_reset = true;
                }
                if matches!(e,Error::PermissionDenied|Error::ProfileMismatch|Error::AdapterUnavailable){lane.blocked=Some(e);}
                lane.report.state=State::Idle;
                lane.report.values=Values::default();
                lane.report.reported=None;
                message=explain(e);
                lane.report.message=message.clone();
            }
            next=rx.recv()=>{if next.is_none()||rx.is_closed(){break;}action=next;}
        }
    }
    for l in &mut lanes {
        if stopping && let Some(binding) = l.binding.clone() {
            backend.note_manual_stop(&binding);
            stopped.insert(binding);
        }
        l.stop();
    }
    show(View {
        state: State::Closing,
        devices,
        reports: vec![],
        message: crate::i18n::text("Rozłączanie…", "Disconnecting…").into(),
        busy_reset: false,
        adapters: None,
        gatt_target: None,
        sleep_active: false,
        reported: None,
        can_query_state: false,
    });
    while let Some((id, Some(result), cmd)) = receipts.next().await {
        let lane = lanes.iter_mut().find(|l| l.target.id == id).unwrap();
        complete(lane, result, tickets.remove(&result.operation), cmd);
    }
    while workers.next().await.is_some() {}
    #[cfg(feature = "budget")]
    crate::budget::observe(0, 0);
    (
        crate::i18n::text("Rozłączono.", "Disconnected.").into(),
        false,
    )
}

fn reported_json(id: DeviceId, look: lumalink::model::Look) -> serde_json::Value {
    let mode = match look.mode {
        Some(Mode::Rgb(c)) => serde_json::json!({
            "kind": "rgb",
            "hex": format!("#{:02X}{:02X}{:02X}", c.red, c.green, c.blue),
            "r": c.red,
            "g": c.green,
            "b": c.blue,
        }),
        Some(Mode::White(w)) => serde_json::json!({ "kind": "white", "level": w.value() }),
        Some(Mode::Ct(m)) => serde_json::json!({ "kind": "ct", "warm": m.warm.value() }),
        Some(Mode::Effect {
            key,
            speed,
            brightness,
        }) => serde_json::json!({
            "kind": "effect",
            "id": key.id,
            "speed": speed.map(lumalink::model::Percent::value),
            "brightness": brightness.map(lumalink::model::Percent::value),
        }),
        None => serde_json::Value::Null,
    };
    serde_json::json!({
        "device_id": uuid::Uuid::from_u128(id.0.get()).to_string(),
        "power": look.power,
        "brightness": look.brightness.map(lumalink::model::Percent::value),
        "mode": mode,
    })
}
