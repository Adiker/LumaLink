// SPDX-License-Identifier: GPL-3.0-only

//! One worker owns one Link. The short synchronous critical sections contain
//! only queue and state changes, never an await or a transport operation.

use super::queue::{Job, Queue};
use crate::model::{gatt::WriteMode, *};
use crate::protocol::{self, DriverEncoder, EncodedFrame, GattError, GattTarget};
use crate::transport::api::{Link, Result};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::{
    sync::{Notify, oneshot, watch},
    task::JoinHandle,
    time::{Duration, Instant, sleep_until, timeout},
};

const GAP: Duration = Duration::from_millis(5);
pub const MAX_PENDING: usize = 32;
pub const MAX_BATCH: usize = 8;
pub type Receipt = oneshot::Receiver<OperationResult>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub generation: Generation,
    pub state: SessionState,
    /// An obsolete connection or cleanup still owns the transport.
    pub draining: bool,
    pub error: Option<OperationError>,
    pub gatt_error: Option<GattError>,
    pub write_mode: Option<WriteMode>,
    pub gatt_target: Option<GattTarget>,
    pub reported: Option<StampedLook>,
    pub can_query_state: bool,
}

/// Latest state only. Never expose a watch borrow across application callbacks.
pub struct Updates(watch::Receiver<Status>);

impl Updates {
    pub fn latest(&mut self) -> Status {
        *self.0.borrow_and_update()
    }

    pub async fn changed(&mut self) -> Option<Status> {
        self.0.changed().await.ok()?;
        Some(self.latest())
    }
}

struct Core {
    status: Status,
    updates: watch::Sender<Status>,
    pending: Queue,
    active: Option<Job>,
    writing: bool,
    query_state: bool,
    explicit: bool,
    manual_stop: bool,
    closed: bool,
}

impl Core {
    fn publish(&self) {
        self.updates.send_replace(self.status);
    }
    fn current(&self, g: Generation) -> bool {
        self.status.generation == g && self.status.state != SessionState::Offline
    }
    fn begin(&mut self) -> Result<()> {
        if self.closed {
            return Err(OperationError::Disconnected);
        }
        if self.status.draining {
            return Err(OperationError::Busy);
        }
        if self.status.state == SessionState::Offline {
            self.status.generation.0 += 1;
            self.status.state = SessionState::Connecting;
            self.status.error = None;
            self.status.gatt_error = None;
            self.status.write_mode = None;
            self.status.gatt_target = None;
            self.status.reported = None;
            self.status.can_query_state = false;
            self.query_state = false;
            self.publish();
        }
        Ok(())
    }
    fn interrupt(&mut self, error: OperationError) {
        if let Some(job) = self.active.take() {
            let outcome = if self.writing {
                Outcome::Unknown(error)
            } else if job.result.last_completed.is_some() {
                Outcome::PartiallySent(error)
            } else if error == OperationError::Interrupted {
                Outcome::Cancelled
            } else {
                Outcome::Failed(error)
            };
            job.finish(outcome);
        }
    }
    fn offline(&mut self, error: OperationError) {
        if self.status.state == SessionState::Offline {
            return;
        }
        self.interrupt(error);
        self.pending.clear(if error == OperationError::Interrupted {
            Outcome::Cancelled
        } else {
            Outcome::Failed(error)
        });
        self.status.state = SessionState::Offline;
        self.status.draining = true;
        self.status.write_mode = None;
        self.status.gatt_target = None;
        self.status.reported = None;
        self.status.can_query_state = false;
        self.query_state = false;
        self.status.error = (error != OperationError::Interrupted).then_some(error);
        self.explicit = false;
        self.publish();
    }
    fn abandon_unused(&mut self) {
        if self.pending.len() == 0 && !self.explicit && self.status.state != SessionState::Ready {
            self.offline(OperationError::Interrupted);
        }
    }
}

struct Shared {
    core: Mutex<Core>,
    wake: Notify,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Core> {
        self.core.lock().unwrap()
    }

    // Also wake for a pending command's own deadline while I/O is blocked.
    async fn invalidated(&self, g: Generation, phase: Phase) {
        loop {
            let next = {
                let mut c = self.lock();
                let now = Instant::now();
                let next = c.pending.expire(now, phase);
                c.abandon_unused();
                if !c.current(g) {
                    return;
                }
                next
            };
            match next {
                Some(at) => tokio::select! { _=self.wake.notified()=>{}, _=sleep_until(at)=>{} },
                None => self.wake.notified().await,
            }
        }
    }

    async fn guarded<T>(
        &self,
        g: Generation,
        phase: Phase,
        end: Instant,
        op: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        tokio::select! {
            biased;
            _=self.invalidated(g,phase)=>Err(OperationError::Interrupted),
            _=sleep_until(end)=>Err(OperationError::Timeout(phase)),
            result=op=>result,
        }
    }
}

/// Keep one handle per physical device. Dropping it requests bounded cleanup.
pub struct Session {
    device: DeviceId,
    shared: Arc<Shared>,
}

impl Session {
    pub fn spawn<L: Link + Send + 'static>(
        device: DeviceId,
        candidate: Candidate,
        link: L,
    ) -> Result<(Self, JoinHandle<L>)> {
        if link.binding() != &candidate.binding {
            return Err(OperationError::NeedsRebinding);
        }
        let matched =
            protocol::identify(&candidate).map_err(|_| OperationError::ProfileMismatch)?;
        let encoder = matched.encoder().ok_or(OperationError::ProfileMismatch)?;
        let status = Status {
            generation: Generation(0),
            state: SessionState::Offline,
            draining: false,
            error: None,
            gatt_error: None,
            write_mode: None,
            gatt_target: None,
            reported: None,
            can_query_state: false,
        };
        let shared = Arc::new(Shared {
            core: Mutex::new(Core {
                status,
                updates: watch::channel(status).0,
                pending: Queue::default(),
                active: None,
                writing: false,
                query_state: false,
                explicit: false,
                manual_stop: false,
                closed: false,
            }),
            wake: Notify::new(),
        });
        let worker = Worker {
            shared: shared.clone(),
            candidate,
            encoder,
            link,
            next_write: Instant::now(),
        };
        Ok((Self { device, shared }, tokio::spawn(worker.run())))
    }
    pub fn observe(&self) -> Updates {
        Updates(self.shared.lock().updates.subscribe())
    }
    pub fn status(&self) -> Status {
        self.shared.lock().status
    }
    pub fn pending(&self) -> usize {
        self.shared.lock().pending.len()
    }

    pub fn connect(&self) -> Result<Generation> {
        let mut c = self.shared.lock();
        c.begin()?;
        c.explicit = true;
        c.manual_stop = false;
        self.shared.wake.notify_one();
        Ok(c.status.generation)
    }

    /// Request an on-demand read-only GATT status query when the session is ready
    /// and the protocol supports notification readback.
    pub fn request_state(&self) -> Result<()> {
        let mut c = self.shared.lock();
        if c.status.state != SessionState::Ready {
            return Err(OperationError::Disconnected);
        }
        if !c.status.can_query_state {
            return Err(OperationError::ProfileMismatch);
        }
        c.query_state = true;
        self.shared.wake.notify_one();
        Ok(())
    }

    /// Enqueue without waiting for transport. The absolute deadline includes
    /// queue time. Dropping the receipt does not cancel the operation.
    pub fn try_send(
        &self,
        id: OperationId,
        command: Command,
        deadline: Instant,
    ) -> Result<Receipt> {
        self.enqueue(id, &[command], deadline, false, None)
    }

    /// The entire batch is validated before its first write. Even a single
    /// command submitted here separates adjacent slider segments.
    pub fn try_batch(
        &self,
        id: OperationId,
        commands: &[Command],
        deadline: Instant,
    ) -> Result<Receipt> {
        self.enqueue(id, commands, deadline, true, None)
    }

    /// One replaceable batch until its first write. An active batch stays intact.
    pub fn try_scene(&self, id: OperationId, look: Look, deadline: Instant) -> Result<Receipt> {
        self.enqueue(id, &look.commands(), deadline, true, Some(look))
    }

    pub fn adjust_pending_scene(&self, command: Command) -> Option<(OperationId, Look)> {
        self.shared.lock().pending.adjust_scene(command)
    }

    fn enqueue(
        &self,
        id: OperationId,
        commands: &[Command],
        deadline: Instant,
        batch: bool,
        scene: Option<Look>,
    ) -> Result<Receipt> {
        if commands.is_empty() || commands.len() > MAX_BATCH {
            return Err(OperationError::InvalidBatch);
        }
        let mut c = self.shared.lock();
        if c.manual_stop {
            return Err(OperationError::Disconnected);
        }
        if deadline <= Instant::now() {
            return Err(OperationError::Timeout(Phase::Write));
        }
        c.begin()?;
        let (reply, rx) = oneshot::channel();
        let result = OperationResult {
            operation: id,
            target: EndpointId {
                device: self.device,
                output: Output::Main,
            },
            generation: c.status.generation,
            last_completed: None,
            outcome: Outcome::Cancelled,
        };
        c.pending.push(
            Job {
                result,
                deadline,
                commands: commands.to_vec(),
                batch,
                scene,
                reply,
            },
            MAX_PENDING,
        )?;
        self.shared.wake.notify_one();
        Ok(rx)
    }

    pub fn cancel(&self, id: OperationId) {
        let mut c = self.shared.lock();
        c.pending.cancel(id);
        if c.active
            .as_ref()
            .is_some_and(|job| job.result.operation == id)
        {
            c.interrupt(OperationError::Interrupted);
        }
        c.abandon_unused();
        self.shared.wake.notify_one();
    }

    /// Permanently shut down the worker even if other handles are still held.
    pub fn close(&self) {
        self.shared.lock().closed = true;
        self.disconnect();
    }

    pub fn disconnect(&self) {
        let mut c = self.shared.lock();
        c.manual_stop = true;
        c.offline(OperationError::Interrupted);
        self.shared.wake.notify_one();
    }

    /// Ignore disconnect callbacks from earlier connections to this device.
    pub fn lost(&self, generation: Generation) {
        let mut c = self.shared.lock();
        if c.current(generation) {
            c.offline(OperationError::Disconnected);
            self.shared.wake.notify_one();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

enum TakeAction {
    Commands(Vec<Command>),
    QueryState,
}

struct Worker<L> {
    shared: Arc<Shared>,
    candidate: Candidate,
    encoder: DriverEncoder,
    link: L,
    next_write: Instant,
}

impl<L: Link> Worker<L> {
    async fn run(mut self) -> L {
        loop {
            self.shared.wake.notified().await;
            let g = {
                let mut c = self.shared.lock();
                if c.closed {
                    break;
                }
                if c.status.state == SessionState::Offline {
                    if c.status.draining {
                        c.status.draining = false;
                        c.publish();
                    }
                    continue;
                }
                c.status.generation
            };
            let cleanup = if self.open(g).await {
                if let Err(e) = self.serve(g).await {
                    self.shared.lock().offline(e)
                }
                timeout(Duration::from_secs(5), self.link.disconnect())
                    .await
                    .unwrap_or(Err(OperationError::Timeout(Phase::Disconnect)))
            } else {
                Ok(())
            };
            let mut c = self.shared.lock();
            c.writing = false;
            c.status.draining = false;
            if let Err(e) = cleanup {
                c.status.error.get_or_insert(e);
            }
            c.publish();
            if c.closed {
                break;
            }
        }
        self.link
    }

    async fn open(&mut self, g: Generation) -> bool {
        let connect = self.link.connect();
        tokio::pin!(connect);
        let mut started = false;
        match self
            .shared
            .guarded(
                g,
                Phase::Connect,
                Instant::now() + Duration::from_secs(15),
                async {
                    started = true;
                    Ok((&mut connect).await)
                },
            )
            .await
        {
            Ok(Ok(())) => true,
            Ok(Err(e)) => {
                self.shared.lock().offline(e);
                false
            }
            Err(e) => {
                self.shared.lock().offline(e);
                if started {
                    // The platform may not cancel a pending connect. Keep exclusive
                    // ownership until it resolves. A late success goes to cleanup only.
                    loop {
                        if self.shared.lock().closed {
                            return false;
                        }
                        tokio::select! {
                            result=&mut connect=>return result.is_ok(),
                            _=self.shared.wake.notified()=>{},
                        }
                    }
                }
                false
            }
        }
    }

    fn transition(&self, g: Generation, state: SessionState) -> Result<()> {
        let mut c = self.shared.lock();
        if !c.current(g) {
            return Err(OperationError::Interrupted);
        }
        c.status.state = state;
        c.publish();
        Ok(())
    }

    async fn serve(&mut self, g: Generation) -> Result<()> {
        self.transition(g, SessionState::Discovering)?;
        let services = self
            .shared
            .guarded(
                g,
                Phase::Discover,
                Instant::now() + Duration::from_secs(20),
                self.link.discover(),
            )
            .await?;
        let matched =
            protocol::identify(&self.candidate).map_err(|_| OperationError::ProfileMismatch)?;
        let target = matched.verify_gatt(&services).map_err(|e| {
            self.shared.lock().status.gatt_error = Some(e);
            OperationError::ProfileMismatch
        })?;
        {
            let mut c = self.shared.lock();
            c.status.write_mode = Some(target.mode);
            c.status.gatt_target = Some(target);
        }
        self.transition(g, SessionState::Initializing)?;
        for frame in self.encoder.init_frames() {
            self.shared
                .guarded(
                    g,
                    Phase::Initialize,
                    Instant::now() + Duration::from_secs(5),
                    self.link.write(target.write, frame.as_slice(), target.mode),
                )
                .await?;
        }
        let mut listen_notify = false;
        if let Some(notify) = target.notify {
            self.shared
                .guarded(
                    g,
                    Phase::Subscribe,
                    Instant::now() + Duration::from_secs(5),
                    self.link.subscribe(notify),
                )
                .await?;
            listen_notify = true;
        }
        {
            let mut c = self.shared.lock();
            c.status.can_query_state = listen_notify
                && matches!(
                    self.encoder.driver(),
                    Driver::LednetWf | Driver::Triones | Driver::MagicHome | Driver::Govee
                );
        }
        tokio::task::yield_now().await;
        self.transition(g, SessionState::Ready)?;
        loop {
            match self.take(g, &mut listen_notify).await? {
                TakeAction::Commands(commands) => match self.plan(commands) {
                    Ok(plan) => self.write_plan(g, target, plan).await?,
                    Err(e) => self.shared.lock().interrupt(e),
                },
                TakeAction::QueryState => {
                    if let Some(frame) = self.encoder.state_query_frame() {
                        let now = Instant::now();
                        self.next_write = now + GAP;
                        // Best-effort read-only query; transport errors do not tear down the session.
                        let _ = self
                            .shared
                            .guarded(
                                g,
                                Phase::Write,
                                now + Duration::from_secs(5),
                                self.link.write(target.write, frame.as_slice(), target.mode),
                            )
                            .await;
                    }
                }
            }
        }
    }

    async fn take(&mut self, g: Generation, listen_notify: &mut bool) -> Result<TakeAction> {
        loop {
            let until = {
                let mut c = self.shared.lock();
                if !c.current(g) {
                    return Err(OperationError::Interrupted);
                }
                let now = Instant::now();
                let deadline = c.pending.expire(now, Phase::Write);
                if now >= self.next_write {
                    if let Some(job) = c.pending.pop() {
                        let commands = job.commands.clone();
                        c.active = Some(job);
                        return Ok(TakeAction::Commands(commands));
                    }
                    if c.query_state {
                        c.query_state = false;
                        return Ok(TakeAction::QueryState);
                    }
                }
                let need_gap = c.pending.len() > 0 || c.query_state;
                match (deadline, need_gap) {
                    (Some(at), true) => Some(at.min(self.next_write)),
                    (Some(at), false) => Some(at),
                    (None, true) => Some(self.next_write),
                    (None, false) => None,
                }
            };
            if *listen_notify {
                match until {
                    Some(at) => {
                        tokio::select! {
                            biased;
                            _ = self.shared.wake.notified() => {}
                            _ = sleep_until(at) => {}
                            notif = self.link.next_notification() => {
                                self.handle_notification(g, notif, listen_notify);
                            }
                        }
                    }
                    None => {
                        tokio::select! {
                            biased;
                            _ = self.shared.wake.notified() => {}
                            notif = self.link.next_notification() => {
                                self.handle_notification(g, notif, listen_notify);
                            }
                        }
                    }
                }
            } else {
                match until {
                    Some(at) => {
                        tokio::select! { _=self.shared.wake.notified()=>{}, _=sleep_until(at)=>{} }
                    }
                    None => self.shared.wake.notified().await,
                }
            }
        }
    }

    fn handle_notification(
        &self,
        g: Generation,
        notif: Result<Option<(gatt::Attribute, Vec<u8>)>>,
        listen_notify: &mut bool,
    ) {
        match notif {
            Ok(Some((attr, bytes))) => {
                if let Some(look) = self.encoder.parse_notification(attr, &bytes) {
                    let mut c = self.shared.lock();
                    if c.current(g) {
                        c.status.reported = Some(StampedLook {
                            generation: g,
                            look,
                        });
                        c.publish();
                    }
                }
            }
            Ok(None) | Err(_) => {
                *listen_notify = false;
            }
        }
    }

    fn plan(&self, commands: Vec<Command>) -> Result<Vec<(Command, EncodedFrame)>> {
        let mut frames = Vec::new();
        for cmd in commands {
            let encoded = self
                .encoder
                .encode(Output::Main, cmd)
                .map_err(OperationError::Invalid)?;
            if let Command::Mode(Mode::Effect {
                brightness: None,
                key,
                speed: Some(speed),
            }) = cmd
                && encoded.len() == 2
            {
                frames.push((Command::Speed(speed), encoded[0]));
                frames.push((
                    Command::Mode(Mode::Effect {
                        key,
                        speed: None,
                        brightness: None,
                    }),
                    encoded[1],
                ));
            } else {
                for frame in encoded {
                    frames.push((cmd, frame));
                }
            }
        }
        Ok(frames)
    }

    async fn write_plan(
        &mut self,
        g: Generation,
        target: GattTarget,
        plan: Vec<(Command, EncodedFrame)>,
    ) -> Result<()> {
        for (command, frame) in plan {
            let deadline = loop {
                let end = {
                    let mut c = self.shared.lock();
                    if !c.current(g) {
                        return Err(OperationError::Interrupted);
                    }
                    let Some(job) = &c.active else { return Ok(()) };
                    let now = Instant::now();
                    let end = job.deadline;
                    if now >= end {
                        c.interrupt(OperationError::Timeout(Phase::Write));
                        return Ok(());
                    }
                    if now >= self.next_write {
                        c.writing = true;
                        self.next_write = now + GAP;
                        break end.min(now + Duration::from_secs(5));
                    }
                    end
                };
                tokio::select! {
                    _=sleep_until(self.next_write.min(end))=>{},
                    _=self.shared.wake.notified()=>{},
                }
            };
            self.shared
                .guarded(
                    g,
                    Phase::Write,
                    deadline,
                    self.link.write(target.write, frame.as_slice(), target.mode),
                )
                .await?;
            let mut c = self.shared.lock();
            #[cfg(feature = "budget")]
            WRITE_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            c.writing = false;
            if let Some(job) = &mut c.active {
                job.result.last_completed = Some(command)
            }
        }
        if let Some(job) = self.shared.lock().active.take() {
            job.finish(Outcome::Sent)
        }
        Ok(())
    }
}

#[cfg(feature = "budget")]
pub static WRITE_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
