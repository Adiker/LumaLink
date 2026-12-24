// SPDX-License-Identifier: GPL-3.0-only

use crate::{config::Config, control::explain, groups::Target};
use lumalink::model::{Binding, DeviceId, Look, OperationError as Error, Outcome, Scene};
use std::sync::{Arc, Mutex};
use tokio::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
pub struct Progress {
    pub look: Look,
    pub outcome: Option<Outcome>,
    pub last: Option<lumalink::model::Command>,
}

#[derive(Clone)]
pub struct Play {
    pub id: DeviceId,
    pub target: Option<Target>,
    pub binding: Option<Binding>,
    pub deadline: Instant,
    progress: Arc<Mutex<Progress>>,
}

impl Play {
    pub fn new(id: DeviceId, target: Option<Target>, binding: Option<Binding>, look: Look) -> Self {
        Self {
            id,
            target,
            binding,
            deadline: Instant::now() + Duration::from_secs(15),
            progress: Arc::new(Mutex::new(Progress {
                look,
                outcome: None,
                last: None,
            })),
        }
    }
    pub fn same_attempt(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.progress, &other.progress)
    }
    pub fn progress(&self) -> Progress {
        *self.progress.lock().unwrap()
    }
    pub fn adjust(&self, look: Look) {
        self.progress.lock().unwrap().look = look;
    }
    pub fn finish(&self, outcome: Outcome, last: Option<lumalink::model::Command>) {
        let mut p = self.progress.lock().unwrap();
        if p.outcome.is_none() {
            p.outcome = Some(outcome);
            p.last = last;
        }
    }
    pub fn retry(&self) -> Option<Self> {
        let p = self.progress();
        match p.outcome? {
            Outcome::Sent | Outcome::Superseded => None,
            _ => Some(Self::new(
                self.id,
                self.target.clone(),
                self.binding.clone(),
                p.look,
            )),
        }
    }
}

pub fn prepare(data: &Config, rows: &[Target], scene: &Scene) -> Vec<Play> {
    scene
        .entries()
        .iter()
        .map(|(e, look)| {
            let record = data.devices.iter().find(|r| r.id() == e.device);
            let target = rows.iter().find(|r| r.id == e.device).cloned();
            Play::new(
                e.device,
                target,
                record.and_then(|r| r.binding.clone()),
                *look,
            )
        })
        .collect()
}

pub fn status(outcome: Option<Outcome>) -> String {
    use Outcome::*;
    match outcome {
        None => crate::i18n::text("Oczekuje", "Pending").into(),
        Some(Sent) => crate::i18n::text("Wysłano", "Sent").into(),
        Some(Skipped(Error::Interrupted)) => crate::i18n::text(
            "Pominięto · rozłączono ręcznie. Połącz jawnie.",
            "Skipped · disconnected manually. Reconnect first.",
        )
        .into(),
        Some(Skipped(e)) => tr_format!("Pominięto · {}", "Skipped · {}", explain(e)),
        Some(Failed(e)) => tr_format!("Błąd · {}", "Error · {}", explain(e)),
        Some(PartiallySent(e)) => {
            tr_format!("Częściowo wysłano · {}", "Partially sent · {}", explain(e))
        }
        Some(Unknown(e)) => tr_format!(
            "Wynik nieznany · {} Sprawdź światło przed ponowieniem.",
            "Unknown result · {} Check the light before retrying.",
            explain(e)
        ),
        Some(Cancelled) => crate::i18n::text("Anulowano", "Cancelled").into(),
        Some(Superseded) => crate::i18n::text("Zastąpiono", "Superseded").into(),
    }
}
