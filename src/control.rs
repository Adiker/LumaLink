// SPDX-License-Identifier: GPL-3.0-only

//! Single and parallel controller sessions owned by the Tokio runtime.
mod parallel;
use crate::groups::{Target, Values};
use futures_util::{StreamExt, stream::FuturesUnordered};
use lumalink::{
    app::{scan, session::Session},
    model::{
        Candidate, Command, DeviceId, Mode, Observation, OperationError as Error, OperationId,
        OperationResult, Outcome, Phase, SessionState,
    },
    protocol::fff0,
    transport::{
        api::{Link, Result},
        ble::{BleAdapter, BleLink},
    },
};
use std::sync::Arc;
use tokio::{
    sync::mpsc::Receiver,
    time::{Duration, Instant, timeout},
};

pub enum Request {
    Scan,
    ConnectMany(Vec<Target>),
    Fanout(Vec<DeviceId>, Command),
    Connect(usize, DeviceId),
    Stop,
    Send(Command),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Idle,
    Scanning,
    Connecting,
    Ready,
    Closing,
}

#[derive(Clone)]
pub struct Report {
    pub id: DeviceId,
    pub state: State,
    pub message: String,
    pub values: Values,
}

#[derive(Clone)]
pub struct View {
    pub state: State,
    pub reports: Vec<Report>,
    pub message: String,
    pub devices: Arc<Vec<Candidate>>,
}

pub trait Backend {
    type Device: Link + Send + 'static;
    async fn search(&mut self, cancel: impl Future<Output = ()>) -> Result<Vec<Candidate>>;
    async fn prepare(&self, c: &Candidate) -> Result<(Self::Device, impl Future<Output = ()>)>;
}

#[derive(Default)]
pub struct Bluetooth(Option<BleAdapter>);

impl Backend for Bluetooth {
    type Device = BleLink;
    async fn search(&mut self, cancel: impl Future<Output = ()>) -> Result<Vec<Candidate>> {
        tokio::pin!(cancel);
        self.0 = None;
        let radio = tokio::select! {
            biased;
            _ = &mut cancel => return Err(Error::Interrupted),
            r = timeout(Duration::from_secs(5), BleAdapter::open()) => r.map_err(|_|Error::Timeout(Phase::Scan))??,
        };
        let found = scan::collect(&mut radio.scanner()?, cancel).await?;
        self.0 = Some(radio);
        Ok(found)
    }
    async fn prepare(&self, c: &Candidate) -> Result<(BleLink, impl Future<Output = ()>)> {
        let radio = self.0.as_ref().ok_or(Error::AdapterUnavailable)?;
        let link = radio.link(&c.binding).await?;
        if link.is_connected().await? {
            return Err(Error::Busy);
        }
        let lost = radio.disconnect_signal(&link).await?;
        Ok((link, lost))
    }
}

pub(super) fn explain(e: Error) -> String {
    match e {
        Error::AdapterUnavailable => {
            "Brak dostępnego adaptera. Włącz Bluetooth i sprawdź połączenie USB."
        }
        Error::PermissionDenied => {
            "System odmówił dostępu do Bluetooth. Sprawdź uprawnienia aplikacji."
        }
        Error::NeedsRebinding => "Urządzenie niedostępne. Wyszukaj je ponownie.",
        Error::ProfileMismatch => {
            "Brak zapisywalnego FFF3 w usłudze FFF0. Wybierz zgodny kontroler."
        }
        Error::Disconnected => "Utracono połączenie. Możesz połączyć ponownie.",
        Error::Busy => "Urządzenie zajęte. Sprawdź inne połączenia.",
        Error::Interrupted => "Anulowano.",
        Error::Timeout(Phase::Write) => {
            "Przekroczono czas zapisu. Sprawdź światło przed ponowieniem."
        }
        Error::Timeout(_) => "Przekroczono czas operacji Bluetooth. Sprawdź zasięg kontrolera.",
        Error::Invalid(_) => "Polecenie nie pasuje do profilu. Sprawdź wybraną funkcję.",
        _ => "Błąd komunikacji Bluetooth. Sprawdź urządzenie.",
    }
    .into()
}

pub fn label(c: &Candidate) -> String {
    let name = fff0::identify(c).unwrap().name;
    let source = if c.source == Observation::SystemCache {
        " · pamięć systemu"
    } else {
        ""
    };
    let id = &c.binding.peripheral;
    format!("{name} · {id}{source}")
}

pub async fn run(mut backend: impl Backend, mut rx: Receiver<Request>, mut show: impl FnMut(View)) {
    let mut candidates = Arc::new(Vec::new());
    while let Some(request) = rx.recv().await {
        if rx.is_closed() {
            break;
        }
        let message = match request {
            Request::Scan => {
                candidates = Arc::new(Vec::new());
                show(View {
                    reports: vec![],
                    state: State::Scanning,
                    message: "Szukam urządzeń Bluetooth…".into(),
                    devices: candidates.clone(),
                });
                match backend
                    .search(async {
                        rx.recv().await;
                    })
                    .await
                {
                    Err(e) => explain(e),
                    Ok(found) => {
                        let mut devices: Vec<_> = found
                            .into_iter()
                            .filter(|c| fff0::identify(c).is_ok())
                            .collect();
                        devices.sort_by_cached_key(|c| {
                            (c.source == Observation::SystemCache, label(c))
                        });
                        candidates = Arc::new(devices);
                        if candidates.is_empty() {
                            "Nie znaleziono urządzeń fff0. Sprawdź zasilanie i zasięg.".into()
                        } else {
                            format!(
                                "Znaleziono urządzeń fff0: {}. Wybierz urządzenie.",
                                candidates.len()
                            )
                        }
                    }
                }
            }
            Request::ConnectMany(targets) => {
                parallel::run(&backend, targets, &mut rx, &mut show, candidates.clone()).await
            }
            Request::Connect(i, id) => {
                let Some(c) = candidates.get(i) else { continue };
                let mut update = |state, message| {
                    show(View {
                        reports: vec![],
                        state,
                        message,
                        devices: candidates.clone(),
                    })
                };
                update(State::Connecting, "Łączenie…".into());
                match connected(&backend, c, id, &mut rx, &mut update).await {
                    Ok(()) => "Rozłączono.".into(),
                    Err(e) => explain(e),
                }
            }
            _ => continue,
        };
        show(View {
            reports: vec![],
            state: State::Idle,
            message,
            devices: candidates.clone(),
        });
    }
}

async fn connected(
    backend: &impl Backend,
    c: &Candidate,
    device: DeviceId,
    rx: &mut Receiver<Request>,
    show: &mut impl FnMut(State, String),
) -> Result<()> {
    let (link, lost) = tokio::select! {
        biased;
        _ = rx.recv() => return Err(Error::Interrupted),
        r = timeout(Duration::from_secs(5), backend.prepare(c)) => r.map_err(|_|Error::Timeout(Phase::Connect))??,
    };
    tokio::pin!(lost);
    let (session, worker) = Session::spawn(device, c.clone(), link)?;
    let mut changes = session.observe();
    let generation = session.connect()?;
    let mut receipts = FuturesUnordered::<lumalink::app::session::Receipt>::new();
    let mut next = 0;
    let result = loop {
        tokio::select! {
            biased;
            _ = &mut lost => {
                session.lost(generation);
                break Err(Error::Disconnected);
            }
            status = changes.changed() => {
                let Some(status) = status else { break Err(Error::Disconnected) };
                match status.state {
                    SessionState::Offline => break status.error.map_or(Ok(()), Err),
                    SessionState::Discovering => show(State::Connecting, "Sprawdzanie usług GATT…".into()),
                    SessionState::Ready => show(State::Ready, "Połączono. Nie wysłano poleceń.".into()),
                    _ => {}
                }
            }
            Some(receipt) = receipts.next(), if !receipts.is_empty() => {
                let Ok(result) = receipt else { break Err(Error::Disconnected) };
                if let Some(message) = describe(result) {
                    show(State::Ready, message);
                }
            }
            action = rx.recv() => {
                let Some(Request::Send(cmd)) = action else { break Ok(()) };
                if rx.is_closed() { break Ok(()); }
                if session.status().state != SessionState::Ready { continue; }
                next += 1;
                match session.try_send(OperationId(next), cmd, Instant::now() + Duration::from_secs(6)) {
                    Ok(receipt) => receipts.push(receipt),
                    Err(e) => show(State::Ready, explain(e)),
                }
            }
        }
    };
    show(State::Closing, "Rozłączanie…".into());
    session.disconnect();
    // A canceled platform connect may still succeed. Keep its owner alive
    // for cleanup but never wait indefinitely on a broken Bluetooth stack.
    let _ = timeout(Duration::from_secs(5), async {
        while changes.latest().draining {
            if changes.changed().await.is_none() {
                break;
            }
        }
    })
    .await;
    drop(session);
    worker
        .await
        .map_err(|_| Error::Transport(Phase::Disconnect))?;
    result.and(changes.latest().error.map_or(Ok(()), Err))
}

fn describe(result: OperationResult) -> Option<String> {
    Some(match result.outcome {
        Outcome::Sent => match result.last_completed {
            Some(Command::Power(true)) => "Wysłano polecenie włączenia.".into(),
            Some(Command::Power(false)) => "Wysłano polecenie wyłączenia.".into(),
            Some(Command::Brightness(p)) => format!("Wysłano jasność {}%.", p.value()),
            Some(Command::Mode(Mode::Rgb(v))) => {
                format!("Wysłano RGB · {} / {} / {}.", v.red, v.green, v.blue)
            }
            Some(Command::Speed(p)) => format!("Wysłano szybkość {}%.", p.value()),
            Some(Command::Sensitivity(p)) => format!("Wysłano czułość {}%.", p.value()),
            Some(Command::Microphone(on)) => format!(
                "Wysłano polecenie {} mikrofonu.",
                if on { "włączenia" } else { "wyłączenia" }
            ),
            Some(Command::Mode(Mode::White(p))) => format!("Wysłano biel {}%.", p.value()),
            Some(Command::Mode(Mode::Ct(m))) => format!(
                "Wysłano CT · ciepła {}%, zimna {}%.",
                m.warm.value(),
                m.cool().value()
            ),
            Some(Command::Mode(Mode::Effect { key, .. })) => {
                use lumalink::model::EffectKind::*;
                let kind = match key.kind {
                    Effect => "efekt",
                    HardwareScene => "scenę sprzętową",
                    Sound => "tryb EQ",
                };
                format!("Wysłano {kind} #{}.", key.id)
            }
            None => "Wysłano.".into(),
        },
        Outcome::Failed(e) | Outcome::Skipped(e) => explain(e),
        Outcome::Superseded => return None,
        Outcome::Unknown(e) | Outcome::PartiallySent(e) => {
            format!("Wynik niepewny. {}", explain(e))
        }
        Outcome::Cancelled => "Anulowano polecenie.".into(),
    })
}
