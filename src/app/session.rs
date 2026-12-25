// SPDX-License-Identifier: GPL-3.0-only

//! One worker owns one Link. The short synchronous critical sections contain
//! only queue and state changes, never an await or a transport operation.

use super::queue::{Job, Queue};
use crate::model::{
    gatt::{Attribute, WriteMode},
    *,
};
use crate::protocol::fff0::{self, Encoder, Frame, GattError};
use crate::transport::api::{Link, Result};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::{
    sync::{Notify, oneshot, watch},
    task::JoinHandle,
    time::{Duration, Instant, sleep_until, timeout},
};

const TARGET: Attribute = Attribute {
    service: fff0::SERVICE,
    characteristic: fff0::WRITE_CHAR,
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
        let matched = fff0::identify(&candidate).map_err(|_| OperationError::ProfileMismatch)?;
        let encoder = Encoder::new(matched.name).ok_or(OperationError::ProfileMismatch)?;
        let status = Status {
            generation: Generation(0),
            state: SessionState::Offline,
            draining: false,
            error: None,
            gatt_error: None,
            write_mode: None,
        };
        let shared = Arc::new(Shared {
            core: Mutex::new(Core {
                status,
                updates: watch::channel(status).0,
                pending: Queue::default(),
                active: None,
                writing: false,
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

struct Worker<L> {
    shared: Arc<Shared>,
    candidate: Candidate,
    encoder: Encoder,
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
            fff0::identify(&self.candidate).map_err(|_| OperationError::ProfileMismatch)?;
        let mode = matched.verify_gatt(&services).map_err(|e| {
            self.shared.lock().status.gatt_error = Some(e);
            OperationError::ProfileMismatch
        })?;
        self.shared.lock().status.write_mode = Some(mode);
        self.transition(g, SessionState::Initializing)?;
        // fff0 has no initialization writes or notification subscription.
        tokio::task::yield_now().await;
        self.transition(g, SessionState::Ready)?;
        loop {
            let commands = self.take(g).await?;
            match self.plan(commands) {
                Ok(plan) => self.write_plan(g, mode, plan).await?,
                Err(e) => self.shared.lock().interrupt(e),
            }
        }
    }

    async fn take(&mut self, g: Generation) -> Result<Vec<Command>> {
        loop {
            let until = {
                let mut c = self.shared.lock();
                if !c.current(g) {
                    return Err(OperationError::Interrupted);
                }
                let now = Instant::now();
                let deadline = c.pending.expire(now, Phase::Write);
                if now >= self.next_write
                    && let Some(job) = c.pending.pop()
                {
                    let commands = job.commands.clone();
                    c.active = Some(job);
                    return Ok(commands);
                }
                deadline.map(|at| at.min(self.next_write))
            };
            match until {
                Some(at) => {
                    tokio::select! { _=self.shared.wake.notified()=>{}, _=sleep_until(at)=>{} }
                }
                None => self.shared.wake.notified().await,
            }
        }
    }

    fn plan(&self, commands: Vec<Command>) -> Result<Vec<(Command, Frame)>> {
        let mut frames = Vec::new();
        for cmd in commands {
            let encoded = self
                .encoder
                .encode(Output::Main, cmd)
                .map_err(OperationError::Invalid)?;
            if let Command::Mode(Mode::Effect {
                key,
                speed: Some(speed),
            }) = cmd
            {
                frames.push((Command::Speed(speed), encoded[0]));
                frames.push((Command::Mode(Mode::Effect { key, speed: None }), encoded[1]));
            } else {
                frames.push((cmd, encoded[0]));
            }
        }
        Ok(frames)
    }

    async fn write_plan(
        &mut self,
        g: Generation,
        mode: WriteMode,
        plan: Vec<(Command, Frame)>,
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
                    self.link.write(TARGET, &frame, mode),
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
