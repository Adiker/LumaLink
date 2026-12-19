// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::groups;
use std::collections::{HashMap, HashSet};
use tokio::sync::{mpsc, watch};

struct Work {
    operation: OperationId,
    command: Command,
    deadline: Instant,
}

type Update = (DeviceId, State, String, Option<Command>);

// Each future owns a separate session. The coordinator polls all the futures,
// including while another controller is still opening its platform link.
async fn drive(
    backend: &impl Backend,
    target: &Target,
    mut jobs: Receiver<Work>,
    mut stop: watch::Receiver<bool>,
    updates: mpsc::UnboundedSender<Update>,
) -> (DeviceId, Error) {
    let id = target.id;
    let emit = |state, message, sent| {
        let _ = updates.send((id, state, message, sent));
    };
    let Some(c) = &target.candidate else {
        return (id, Error::NeedsRebinding);
    };
    let prepared = tokio::select! {
        biased;
        _=stop.changed()=>return (id,Error::Interrupted),
        result=timeout(Duration::from_secs(5),backend.prepare(c))=>result,
    };
    let (link, lost) = match prepared {
        Ok(Ok(pair)) => pair,
        Ok(Err(e)) => return (id, e),
        Err(_) => return (id, Error::Timeout(Phase::Connect)),
    };
    tokio::pin!(lost);
    let (session, worker) = match Session::spawn(id, c.clone(), link) {
        Ok(pair) => pair,
        Err(e) => return (id, e),
    };
    let mut changes = session.observe();
    let Ok(generation) = session.connect() else {
        return (id, Error::Busy);
    };
    let mut receipts = FuturesUnordered::<lumalink::app::session::Receipt>::new();
    let mut state = State::Connecting;
    let error = loop {
        tokio::select! {
            biased;
            _=stop.changed()=>break Error::Interrupted,
            _=&mut lost=>{ session.lost(generation);break Error::Disconnected; }
            status=changes.changed()=>{
                let Some(status)=status else{break Error::Disconnected};
                match status.state {
                    SessionState::Offline=>break status.error.unwrap_or(Error::Disconnected),
                    SessionState::Ready=>{
                        state=State::Ready;
                        emit(state,"Gotowe".into(),None);
                    }
                    _=>{}
                }
            }
            Some(receipt)=receipts.next(), if !receipts.is_empty()=>{
                let Ok(result)=receipt else{break Error::Disconnected};
                if let Some(message)=describe(result){
                    let sent=if result.outcome==Outcome::Sent {result.last_completed}else{None};
                    emit(state,message,sent);
                }
            }
            job=jobs.recv()=>{
                let Some(job)=job else{break Error::Interrupted};
                if session.status().state==SessionState::Offline {break Error::Disconnected;}
                match session.try_send(job.operation,job.command,job.deadline){
                    Ok(receipt)=>receipts.push(receipt),
                    Err(e)=>emit(state,explain(e),None),
                }
            }
        }
    };
    session.disconnect();
    // Keep ownership during a late platform connection, as for a single target.
    let _ = timeout(Duration::from_secs(5), async {
        while changes.latest().draining {
            if changes.changed().await.is_none() {
                break;
            }
        }
    })
    .await;
    drop(session);
    let _ = worker.await;
    (id, error)
}

pub(super) async fn run(
    backend: &impl Backend,
    mut targets: Vec<Target>,
    rx: &mut Receiver<Request>,
    show: &mut impl FnMut(View),
    devices: Arc<Vec<Candidate>>,
) -> String {
    // Only the exact candidates from this scan may open a link.
    if targets
        .iter()
        .any(|t| t.candidate.as_ref().is_some_and(|c| !devices.contains(c)))
    {
        return explain(Error::NeedsRebinding);
    }
    let mut seen = HashSet::new();
    let mut bindings = HashSet::new();
    targets.retain(|t| {
        !seen.contains(&t.id)
            && t.candidate
                .as_ref()
                .is_none_or(|c| bindings.insert(c.binding.clone()))
            && seen.insert(t.id)
    });
    if targets.is_empty() {
        return "Wybierz urządzenia.".into();
    }
    let mut reports: Vec<_> = targets
        .iter()
        .map(|t| Report {
            id: t.id,
            state: State::Connecting,
            message: "Łączenie…".into(),
            values: Values::default(),
        })
        .collect();
    let (stop, signal) = watch::channel(false);
    let (tx, mut events) = mpsc::unbounded_channel::<Update>();
    let mut workers = FuturesUnordered::new();
    let mut channels = HashMap::new();
    let mut blocked = HashSet::new();
    let start = |t| {
        let (sender, jobs) = mpsc::channel(16);
        (sender, drive(backend, t, jobs, signal.clone(), tx.clone()))
    };
    for t in &targets {
        let (sender, future) = start(t);
        channels.insert(t.id, sender);
        workers.push(future);
    }
    let mut seq = 0;
    let mut message = "Łączenie urządzeń…".to_string();
    loop {
        let ready = reports.iter().filter(|r| r.state == State::Ready).count();
        let state = if ready > 0 {
            State::Ready
        } else {
            State::Connecting
        };
        show(View {
            state,
            devices: devices.clone(),
            reports: reports.clone(),
            message: format!("Gotowe {ready}/{} · {message}", targets.len()),
        });
        if workers.is_empty() {
            return format!("Brak połączeń. {message}");
        }
        tokio::select! {
            biased;
            Some((id,state,detail,sent))=events.recv()=>{
                let Some((i,r))=reports.iter_mut().enumerate().find(|(_,r)|r.id==id) else{continue};
                if !channels.contains_key(&id){continue;}
                r.state=state;
                r.message=detail;
                if let Some(cmd)=sent{r.values.record(cmd);}
                message=format!("Cel {} · {}",i+1,r.message);
            }
            Some((id,error))=workers.next()=>{
                channels.remove(&id);
                if matches!(error,Error::PermissionDenied|Error::ProfileMismatch|Error::AdapterUnavailable|Error::NeedsRebinding){blocked.insert(id);}
                let (i,r)=reports.iter_mut().enumerate().find(|(_,r)|r.id==id).unwrap();
                r.values=Values::default();
                r.state=State::Idle;
                r.message=explain(error);
                message=format!("Cel {} · {}",i+1,r.message);
            }
            action=rx.recv()=>{
                let Some(Request::Fanout(ids,command))=action else{break};
                if rx.is_closed(){break;}
                let chosen:Vec<_>=targets.iter().filter(|t|ids.contains(&t.id)).collect();
                if ids.iter().any(|id|!seen.contains(id)) || !groups::permits(&chosen,command){
                    message="Polecenie nie jest wspólne dla wybranych urządzeń.".into();
                    continue;
                }
                seq+=1;
                let now=Instant::now();
                let mut queued=0;
                for &t in &chosen {
                    if blocked.contains(&t.id){continue;}
                    let r=reports.iter_mut().find(|r|r.id==t.id).unwrap();
                    let sender=channels.entry(t.id).or_insert_with(||{
                        let (sender,future)=start(t);
                        workers.push(future);
                        r.state=State::Connecting;
                        sender
                    });
                    let seconds=if r.state==State::Ready {6}else{15};
                    r.message=match sender.try_send(Work{operation:OperationId(seq),command,deadline:now+Duration::from_secs(seconds)}){
                        Ok(())=>{queued+=1;"Oczekuje".into()},Err(_)=>explain(Error::Busy)
                    };
                }
                message=format!("W kolejce {queued}/{} urządzeń.",chosen.len());
            }
        }
    }
    show(View {
        state: State::Closing,
        devices,
        reports,
        message: "Rozłączanie urządzeń…".into(),
    });
    stop.send_replace(true);
    channels.clear();
    while workers.next().await.is_some() {}
    "Rozłączono urządzenia.".into()
}
