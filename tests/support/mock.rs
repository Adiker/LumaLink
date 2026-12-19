// SPDX-License-Identifier: GPL-3.0-only

//! Scripted transport for tests running under a paused Tokio clock.

use lumalink::model::{
    Binding, Candidate, OperationError, Phase,
    gatt::{Attribute, Service, WriteMode},
};
use lumalink::transport::api::{Link, Result, Scanner};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::{Instant, sleep, sleep_until};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    ScanStarted,
    Observation(Option<String>),
    ScanFailed(OperationError),
    ScanStopped,
    Connect,
    Discover,
    Write(Attribute, Vec<u8>, WriteMode),
    Subscribe(Attribute),
    Notification(Attribute, Vec<u8>),
    Disconnect,
    Finished(Phase, Result<()>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub at: Duration,
    pub binding: Option<Binding>,
    pub action: Action,
}

#[derive(Clone)]
pub struct Trace {
    origin: Instant,
    records: Arc<Mutex<Vec<Record>>>,
}

impl Trace {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
            records: Default::default(),
        }
    }

    fn record(&self, binding: Option<&Binding>, action: Action) {
        let record = Record {
            at: self.origin.elapsed(),
            binding: binding.cloned(),
            action,
        };
        self.records.lock().unwrap().push(record);
    }

    pub fn snapshot(&self) -> Vec<Record> {
        self.records.lock().unwrap().clone()
    }
}

pub struct MockScanner {
    trace: Trace,
    observations: VecDeque<(Duration, Result<Candidate>)>,
    started: Option<Instant>,
}

impl MockScanner {
    /// Offsets are relative to start, not to the previous call to next.
    pub fn new(
        trace: Trace,
        events: impl IntoIterator<Item = (Duration, Result<Candidate>)>,
    ) -> Self {
        let mut observations: Vec<_> = events.into_iter().collect();
        observations.sort_by_key(|event| event.0);
        Self {
            trace,
            observations: observations.into(),
            started: None,
        }
    }
}

impl Scanner for MockScanner {
    async fn start(&mut self) -> Result<()> {
        if self.started.is_some() {
            return Err(OperationError::Busy);
        }
        self.started = Some(Instant::now());
        self.trace.record(None, Action::ScanStarted);
        Ok(())
    }

    async fn next(&mut self) -> Result<Option<Candidate>> {
        let start = self.started.ok_or(OperationError::Transport(Phase::Scan))?;
        let Some((offset, _)) = self.observations.front() else {
            return Ok(None);
        };
        sleep_until(start + *offset).await;
        // A dropped read must not consume the next observation.
        let (_, event) = self.observations.pop_front().unwrap();
        match &event {
            Ok(c) => self
                .trace
                .record(Some(&c.binding), Action::Observation(c.local_name.clone())),
            Err(e) => self.trace.record(None, Action::ScanFailed(*e)),
        }
        event.map(Some)
    }

    async fn stop(&mut self) -> Result<()> {
        if self.started.take().is_some() {
            self.trace.record(None, Action::ScanStopped);
        }
        Ok(())
    }
}

pub struct Step(pub Phase, pub Duration, pub Result<()>);

pub struct MockLink {
    trace: Trace,
    binding: Binding,
    services: Vec<Service>,
    steps: VecDeque<Step>,
    connected: bool,
    subscribed: Option<(Attribute, Instant)>,
    pub notifications: VecDeque<(Duration, Vec<u8>)>,
}

impl MockLink {
    pub fn new(
        trace: Trace,
        binding: Binding,
        services: Vec<Service>,
        steps: impl IntoIterator<Item = Step>,
    ) -> Self {
        Self {
            trace,
            binding,
            services,
            steps: steps.into_iter().collect(),
            connected: false,
            subscribed: None,
            notifications: VecDeque::new(),
        }
    }

    pub fn assert_finished(&self) {
        assert!(
            self.steps.is_empty(),
            "unconsumed operations for {:?}",
            self.binding
        );
        assert!(self.notifications.is_empty(), "unconsumed notifications");
    }

    async fn run(&mut self, phase: Phase, action: Action, valid: bool) -> Result<()> {
        self.trace.record(Some(&self.binding), action);
        let Step(expected, delay, outcome) =
            self.steps.pop_front().expect("unexpected transport call");
        assert_eq!(phase, expected, "wrong operation for {:?}", self.binding);
        let result = if !self.connected && phase != Phase::Connect {
            Err(OperationError::Disconnected)
        } else if !valid {
            Err(OperationError::ProfileMismatch)
        } else {
            if !delay.is_zero() {
                sleep(delay).await;
            }
            outcome
        };
        if result == Err(OperationError::Disconnected)
            || (phase == Phase::Disconnect && result.is_ok())
        {
            self.connected = false;
            self.subscribed = None;
        }
        self.trace
            .record(Some(&self.binding), Action::Finished(phase, result));
        result
    }

    fn supports(&self, target: Attribute, mode: Option<WriteMode>) -> bool {
        self.services
            .iter()
            .filter(|s| s.uuid == target.service)
            .flat_map(|s| &s.characteristics)
            .any(|c| {
                c.uuid == target.characteristic
                    && match mode {
                        Some(WriteMode::WithResponse) => c.write,
                        Some(WriteMode::WithoutResponse) => c.write_without_response,
                        None => c.notify,
                    }
            })
    }
}

impl Link for MockLink {
    fn binding(&self) -> &Binding {
        &self.binding
    }

    async fn connect(&mut self) -> Result<()> {
        self.run(Phase::Connect, Action::Connect, true).await?;
        self.connected = true;
        Ok(())
    }

    async fn discover(&mut self) -> Result<Vec<Service>> {
        self.run(Phase::Discover, Action::Discover, true).await?;
        Ok(self.services.clone())
    }

    async fn write(&mut self, target: Attribute, bytes: &[u8], mode: WriteMode) -> Result<()> {
        self.run(
            Phase::Write,
            Action::Write(target, bytes.to_vec(), mode),
            self.supports(target, Some(mode)),
        )
        .await
    }

    async fn subscribe(&mut self, target: Attribute) -> Result<()> {
        self.run(
            Phase::Subscribe,
            Action::Subscribe(target),
            self.supports(target, None),
        )
        .await?;
        self.subscribed = Some((target, Instant::now()));
        Ok(())
    }

    async fn next_notification(&mut self) -> Result<Option<(Attribute, Vec<u8>)>> {
        if !self.connected {
            return Err(OperationError::Disconnected);
        }
        let (target, start) = self
            .subscribed
            .ok_or(OperationError::Transport(Phase::Subscribe))?;
        let Some((offset, _)) = self.notifications.front() else {
            return Ok(None);
        };
        sleep_until(start + *offset).await;
        let (_, bytes) = self.notifications.pop_front().unwrap();
        self.trace.record(
            Some(&self.binding),
            Action::Notification(target, bytes.clone()),
        );
        Ok(Some((target, bytes)))
    }

    async fn disconnect(&mut self) -> Result<()> {
        self.run(Phase::Disconnect, Action::Disconnect, true).await
    }
}
