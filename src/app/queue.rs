// SPDX-License-Identifier: GPL-3.0-only

use crate::model::*;
use std::collections::VecDeque;
use tokio::{sync::oneshot, time::Instant};

pub(super) struct Job {
    pub result: OperationResult,
    pub deadline: Instant,
    pub commands: Vec<Command>,
    pub batch: bool,
    pub scene: Option<Look>,
    pub reply: oneshot::Sender<OperationResult>,
}

impl Job {
    pub fn finish(mut self, outcome: Outcome) {
        self.result.outcome = outcome;
        let _ = self.reply.send(self.result);
    }

    fn slider(&self) -> Option<Parameter> {
        if self.batch {
            return None;
        }
        match self.commands[0] {
            Command::Brightness(_) => Some(Parameter::Brightness),
            Command::Speed(_) => Some(Parameter::Speed),
            Command::Sensitivity(_) => Some(Parameter::Sensitivity),
            Command::Mode(Mode::Rgb(_)) => Some(Parameter::Rgb),
            Command::Mode(Mode::White(_)) => Some(Parameter::White),
            Command::Mode(Mode::Ct(_)) => Some(Parameter::Ct),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(super) struct Queue(VecDeque<Job>);

impl Queue {
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn pop(&mut self) -> Option<Job> {
        self.0.pop_front()
    }

    // Only the pending suffix is replaceable. Even a single-command batch
    // separates segments, as do power, EQ, microphone and mode transitions.
    fn replaceable(&self, new: &Job) -> Option<usize> {
        let parameter = new.slider()?;
        for (i, old) in self.0.iter().enumerate().rev() {
            let previous = old.slider()?;
            if previous == parameter && old.result.target == new.result.target {
                return Some(i);
            }
            if matches!(old.commands[0], Command::Mode(_)) {
                break;
            }
        }
        None
    }

    pub fn adjust_scene(&mut self, command: Command) -> Option<(OperationId, Look)> {
        let job = self.0.back_mut()?;
        let look = job.scene.as_mut()?;
        if !look.adjust(command) {
            return None;
        }
        job.commands = look.commands();
        Some((job.result.operation, *look))
    }

    pub fn push(&mut self, mut job: Job, limit: usize) -> Result<(), OperationError> {
        if job.scene.is_some()
            && let Some(i) = self.0.iter().position(|old| old.scene.is_some())
        {
            let old = self.0.remove(i).unwrap();
            job.deadline = job.deadline.min(old.deadline);
            old.finish(Outcome::Superseded);
        }
        if let Some(i) = self.replaceable(&job) {
            self.0.remove(i).unwrap().finish(Outcome::Superseded);
        } else if self.len() >= limit {
            return Err(OperationError::Busy);
        }
        self.0.push_back(job);
        Ok(())
    }

    pub fn cancel(&mut self, id: OperationId) {
        while let Some(i) = self.0.iter().position(|j| j.result.operation == id) {
            self.0.remove(i).unwrap().finish(Outcome::Cancelled);
        }
    }

    pub fn clear(&mut self, outcome: Outcome) {
        for job in self.0.drain(..) {
            job.finish(outcome)
        }
    }

    pub fn expire(&mut self, now: Instant, phase: Phase) -> Option<Instant> {
        while let Some(i) = self.0.iter().position(|j| j.deadline <= now) {
            self.0
                .remove(i)
                .unwrap()
                .finish(Outcome::Skipped(OperationError::Timeout(phase)));
        }
        self.0.iter().map(|j| j.deadline).min()
    }
}
