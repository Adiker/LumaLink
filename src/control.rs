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
    protocol,
    transport::{
        api::{Link, Result},
        ble::{AdapterInfo, BleAdapter, BleLink},
    },
};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};
use tokio::{
    sync::mpsc::Receiver,
    time::{Duration, Instant, timeout},
};

pub enum IpcCommand {
    Status,
    Sleep(Option<u64>),
    QueryState,
    Apply(Vec<crate::scenes::Play>),
    Toggle {
        targets: Vec<(DeviceId, Option<Target>, Option<lumalink::model::Binding>)>,
        default_on: bool,
    },
}

pub enum Request {
    Scan,
    Apply(Vec<crate::scenes::Play>),
    Cancel(Vec<crate::scenes::Play>),
    ConnectMany(Vec<Target>),
    ConnectSaved(Box<(Target, lumalink::model::Binding)>),
    Fanout(Vec<DeviceId>, Command),
    Connect(usize, DeviceId),
    ForceConnect(usize, DeviceId),
    SetAdapter(Option<String>),
    RefreshAdapters,
    SetSleepTimer(Option<u64>),
    QueryState,
    Ipc(
        IpcCommand,
        tokio::sync::oneshot::Sender<crate::ipc::IpcResponse>,
    ),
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
    pub reported: Option<lumalink::model::Look>,
}

#[derive(Clone)]
pub struct View {
    pub state: State,
    pub reports: Vec<Report>,
    pub message: String,
    pub devices: Arc<Vec<Candidate>>,
    pub busy_reset: bool,
    pub adapters: Option<Vec<AdapterInfo>>,
    pub gatt_target: Option<protocol::GattTarget>,
    pub sleep_active: bool,
    pub reported: Option<lumalink::model::Look>,
    pub can_query_state: bool,
}

pub trait Backend {
    async fn locate(&self) -> Result<Vec<Candidate>> {
        Err(Error::NeedsRebinding)
    }
    async fn locate_targets(
        &self,
        _targets: &[lumalink::model::Binding],
    ) -> Result<Vec<Candidate>> {
        self.locate().await
    }
    type Device: Link + Send + 'static;
    async fn search(&mut self, cancel: impl Future<Output = ()>) -> Result<Vec<Candidate>>;
    async fn search_stream(
        &mut self,
        cancel: impl Future<Output = ()>,
        _on_found: &mut (dyn FnMut(Vec<Candidate>) + Send),
    ) -> Result<Vec<Candidate>> {
        self.search(cancel).await
    }
    async fn prepare(&self, c: &Candidate) -> Result<(Self::Device, impl Future<Output = ()>)>;
    async fn prepare_with_reset(
        &self,
        c: &Candidate,
        _force: bool,
    ) -> Result<(Self::Device, impl Future<Output = ()>)> {
        self.prepare(c).await
    }
    fn note_lost(&self, _binding: &lumalink::model::Binding) {}
    fn note_manual_stop(&self, _binding: &lumalink::model::Binding) {}
    async fn adapters(&self) -> Result<Vec<AdapterInfo>> {
        Ok(Vec::new())
    }
    fn set_adapter(&mut self, _id: Option<String>) {}
}

#[derive(Default)]
pub struct Bluetooth {
    adapter: tokio::sync::OnceCell<BleAdapter>,
    preferred: Option<String>,
    owned_before_loss: Mutex<HashSet<lumalink::model::Binding>>,
}

impl Bluetooth {
    async fn prepare_inner(
        &self,
        c: &Candidate,
        force: bool,
    ) -> Result<(BleLink, impl Future<Output = ()>)> {
        let radio = self.adapter.get().ok_or(Error::AdapterUnavailable)?;
        let mut link = radio.link(&c.binding).await?;
        if link.is_connected().await? {
            let owned = self.owned_before_loss.lock().unwrap().remove(&c.binding);
            if force || owned {
                let _ = timeout(Duration::from_secs(5), link.disconnect()).await;
            } else {
                return Err(Error::Busy);
            }
        } else {
            self.owned_before_loss.lock().unwrap().remove(&c.binding);
        }
        let lost = radio.disconnect_signal(&link).await?;
        Ok((link, lost))
    }
}

impl Backend for Bluetooth {
    type Device = BleLink;
    async fn search(&mut self, cancel: impl Future<Output = ()>) -> Result<Vec<Candidate>> {
        self.search_stream(cancel, &mut |_| {}).await
    }
    async fn search_stream(
        &mut self,
        cancel: impl Future<Output = ()>,
        on_found: &mut (dyn FnMut(Vec<Candidate>) + Send),
    ) -> Result<Vec<Candidate>> {
        tokio::pin!(cancel);
        self.adapter.take();
        let preferred = self.preferred.clone();
        let radio = tokio::select! {
            biased;
            _ = &mut cancel => return Err(Error::Interrupted),
            r = timeout(Duration::from_secs(5), BleAdapter::open_preferred(preferred.as_deref())) => {
                r.map_err(|_| Error::Timeout(Phase::Scan))??
            }
        };
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let mut last_count = 0usize;
        let found = scan::collect_with(
            &mut radio.scanner()?,
            cancel,
            |seen| {
                let matched_count = seen
                    .iter()
                    .filter(|c| protocol::identify(c).is_ok())
                    .count();
                if matched_count > last_count
                    || (matched_count > 0 && last_emit.elapsed() >= Duration::from_millis(400))
                {
                    last_count = matched_count;
                    last_emit = Instant::now();
                    on_found(seen.to_vec());
                }
            },
            |_| false,
        )
        .await?;
        let _ = self.adapter.set(radio);
        Ok(found)
    }
    async fn locate(&self) -> Result<Vec<Candidate>> {
        self.locate_targets(&[]).await
    }
    async fn locate_targets(&self, targets: &[lumalink::model::Binding]) -> Result<Vec<Candidate>> {
        let preferred = self.preferred.clone();
        let radio = self
            .adapter
            .get_or_try_init(|| BleAdapter::open_preferred(preferred.as_deref()))
            .await?;
        scan::collect_with(
            &mut radio.scanner()?,
            std::future::pending(),
            |_| {},
            |seen| {
                !targets.is_empty()
                    && targets.iter().all(|want| {
                        seen.iter().any(|c| {
                            &c.binding == want
                                && c.source == Observation::Advertisement
                                && protocol::identify(c).is_ok()
                        })
                    })
            },
        )
        .await
    }
    async fn prepare(&self, c: &Candidate) -> Result<(BleLink, impl Future<Output = ()>)> {
        self.prepare_inner(c, false).await
    }
    async fn prepare_with_reset(
        &self,
        c: &Candidate,
        force: bool,
    ) -> Result<(BleLink, impl Future<Output = ()>)> {
        self.prepare_inner(c, force).await
    }
    fn note_lost(&self, binding: &lumalink::model::Binding) {
        self.owned_before_loss
            .lock()
            .unwrap()
            .insert(binding.clone());
    }
    fn note_manual_stop(&self, binding: &lumalink::model::Binding) {
        self.owned_before_loss.lock().unwrap().remove(binding);
    }
    async fn adapters(&self) -> Result<Vec<AdapterInfo>> {
        timeout(Duration::from_secs(5), BleAdapter::list())
            .await
            .map_err(|_| Error::Timeout(Phase::Scan))?
    }
    fn set_adapter(&mut self, id: Option<String>) {
        if self.preferred != id {
            self.preferred = id;
            self.adapter.take();
        }
    }
}

pub(super) fn explain(e: Error) -> String {
    match e {
        Error::AdapterUnavailable => crate::i18n::text(
            "Brak dostępnego adaptera. Włącz Bluetooth i sprawdź połączenie USB.",
            "No adapter available. Enable Bluetooth and check the USB connection.",
        ),
        Error::PermissionDenied => crate::i18n::text(
            "System odmówił dostępu do Bluetooth. Sprawdź uprawnienia aplikacji.",
            "Bluetooth access denied. Check the app’s permissions.",
        ),
        Error::NeedsRebinding => crate::i18n::text(
            "Urządzenie niedostępne. Wyszukaj je ponownie.",
            "Device unavailable. Scan again.",
        ),
        Error::ProfileMismatch => crate::i18n::text(
            "Brak zgodnej zapisywalnej charakterystyki GATT. Wybierz obsługiwany kontroler.",
            "No compatible writable GATT characteristic found. Select a supported controller.",
        ),
        Error::Disconnected => crate::i18n::text(
            "Utracono połączenie. Możesz połączyć ponownie.",
            "Connection lost. You can reconnect.",
        ),
        Error::Busy => crate::i18n::text(
            "Urządzenie zajęte. Sprawdź inne połączenia.",
            "Device busy. Check other connections.",
        ),
        Error::Interrupted => crate::i18n::text("Anulowano.", "Cancelled."),
        Error::Timeout(Phase::Write) => crate::i18n::text(
            "Przekroczono czas zapisu. Sprawdź światło przed ponowieniem.",
            "Write timed out. Check the light before retrying.",
        ),
        Error::Timeout(_) => crate::i18n::text(
            "Przekroczono czas operacji Bluetooth. Sprawdź zasięg kontrolera.",
            "Bluetooth operation timed out. Check the controller’s range.",
        ),
        Error::Invalid(_) => crate::i18n::text(
            "Polecenie nie pasuje do profilu. Sprawdź wybraną funkcję.",
            "Command incompatible with the profile. Check the selected function.",
        ),
        _ => crate::i18n::text(
            "Błąd komunikacji Bluetooth. Sprawdź urządzenie.",
            "Bluetooth communication error. Check the device.",
        ),
    }
    .into()
}

pub fn label(c: &Candidate) -> String {
    let name = protocol::identify(c).unwrap().name;
    let source = if c.source == Observation::SystemCache {
        crate::i18n::text(" · pamięć systemu", " · system cache")
    } else {
        ""
    };
    let id = &c.binding.peripheral;
    match c.rssi {
        Some(rssi) => format!("{name} · {id} · {rssi} dBm{source}"),
        None => format!("{name} · {id}{source}"),
    }
}

fn sort_recognized(found: Vec<Candidate>) -> Vec<Candidate> {
    let mut devices: Vec<_> = found
        .into_iter()
        .filter(|c| protocol::identify(c).is_ok())
        .collect();
    devices.sort_by_cached_key(|c| (c.source == Observation::SystemCache, label(c)));
    devices
}

pub async fn run(
    mut backend: impl Backend,
    mut rx: Receiver<Request>,
    mut show: impl FnMut(View) + Send,
) {
    let mut stopped = std::collections::HashSet::new();
    let mut candidates = Arc::new(Vec::new());
    let mut pending_next: Option<Request> = None;
    loop {
        let request = match pending_next.take() {
            Some(req) => req,
            None => match rx.recv().await {
                Some(req) => req,
                None => break,
            },
        };
        if rx.is_closed() {
            break;
        }
        let mut busy_reset = false;
        let mut adapters = None;
        let message = match request {
            Request::SetAdapter(id) => {
                backend.set_adapter(id);
                continue;
            }
            Request::RefreshAdapters => match backend.adapters().await {
                Ok(list) => {
                    adapters = Some(list);
                    crate::i18n::text(
                        "Odświeżono listę adapterów Bluetooth.",
                        "Refreshed Bluetooth adapter list.",
                    )
                    .into()
                }
                Err(e) => explain(e),
            },
            Request::Scan => {
                candidates = Arc::new(Vec::new());
                show(View {
                    reports: vec![],
                    state: State::Scanning,
                    message: crate::i18n::text(
                        "Szukam urządzeń Bluetooth…",
                        "Scanning for Bluetooth devices…",
                    )
                    .into(),
                    devices: candidates.clone(),
                    busy_reset: false,
                    adapters: None,
                    gatt_target: None,
                    sleep_active: false,
                    reported: None,
                    can_query_state: false,
                });
                let mut interrupt_req: Option<Request> = None;
                let result = backend
                    .search_stream(
                        async {
                            if let Some(req) = rx.recv().await
                                && !matches!(req, Request::Stop)
                            {
                                interrupt_req = Some(req);
                            }
                        },
                        &mut |partial| {
                            let devices = sort_recognized(partial);
                            if !devices.is_empty() {
                                candidates = Arc::new(devices);
                                show(View {
                                    reports: vec![],
                                    state: State::Scanning,
                                    message: tr_format!(
                                        "Szukam… znaleziono zgodnych urządzeń: {}.",
                                        "Scanning… compatible devices found: {}.",
                                        candidates.len()
                                    ),
                                    devices: candidates.clone(),
                                    busy_reset: false,
                                    adapters: None,
                                    gatt_target: None,
                                    sleep_active: false,
                                    reported: None,
                                    can_query_state: false,
                                });
                            }
                        },
                    )
                    .await;
                if let Some(req) = interrupt_req {
                    pending_next = Some(req);
                    continue;
                }
                if result.is_ok() {
                    adapters = backend.adapters().await.ok();
                }
                match result {
                    Err(e) => explain(e),
                    Ok(found) => {
                        candidates = Arc::new(sort_recognized(found));
                        if candidates.is_empty() {
                            crate::i18n::text(
                                "Nie znaleziono zgodnych urządzeń. Sprawdź zasilanie i zasięg.",
                                "No compatible devices found. Check power and range.",
                            )
                            .into()
                        } else {
                            tr_format!(
                                "Znaleziono zgodnych urządzeń: {}. Wybierz urządzenie.",
                                "Compatible devices found: {}. Select a device.",
                                candidates.len()
                            )
                        }
                    }
                }
            }
            Request::Ipc(cmd, reply) => match cmd {
                IpcCommand::Status => {
                    let _ = reply.send(crate::ipc::IpcResponse::ok(
                        "idle",
                        Some(serde_json::json!({
                            "state": "idle",
                            "ready_devices": 0,
                            "total_devices": 0,
                            "sleep_active": false,
                            "gatt_target": serde_json::Value::Null,
                        })),
                    ));
                    continue;
                }
                IpcCommand::Sleep(_) => {
                    let _ = reply.send(crate::ipc::IpcResponse::err(
                        "No active session for sleep timer.",
                    ));
                    continue;
                }
                IpcCommand::QueryState => {
                    let _ = reply.send(crate::ipc::IpcResponse::err("No active session to query."));
                    continue;
                }
                IpcCommand::Apply(plays) => {
                    let count = plays.len();
                    let _ = reply.send(crate::ipc::IpcResponse::ok(
                        format!("Dispatched {count} target(s)."),
                        Some(serde_json::json!({ "targets": count })),
                    ));
                    let (msg, busy) = parallel::run(
                        &backend,
                        Request::Apply(plays),
                        &mut rx,
                        &mut show,
                        candidates.clone(),
                        &mut stopped,
                    )
                    .await;
                    busy_reset = busy;
                    msg
                }
                IpcCommand::Toggle {
                    targets,
                    default_on,
                } => {
                    let look = lumalink::model::Look {
                        power: Some(default_on),
                        ..Default::default()
                    };
                    let plays: Vec<_> = targets
                        .into_iter()
                        .map(|(id, target, binding)| {
                            crate::scenes::Play::new(id, target, binding, look)
                        })
                        .collect();
                    let count = plays.len();
                    let _ = reply.send(crate::ipc::IpcResponse::ok(
                        format!(
                            "Toggled power {} ({count} target(s)).",
                            if default_on { "on" } else { "off" }
                        ),
                        Some(serde_json::json!({ "power": default_on, "targets": count })),
                    ));
                    let (msg, busy) = parallel::run(
                        &backend,
                        Request::Apply(plays),
                        &mut rx,
                        &mut show,
                        candidates.clone(),
                        &mut stopped,
                    )
                    .await;
                    busy_reset = busy;
                    msg
                }
            },
            Request::ConnectMany(_)
            | Request::Connect(..)
            | Request::ConnectSaved(_)
            | Request::ForceConnect(..)
            | Request::Apply(_) => {
                let (msg, busy) = parallel::run(
                    &backend,
                    request,
                    &mut rx,
                    &mut show,
                    candidates.clone(),
                    &mut stopped,
                )
                .await;
                busy_reset = busy;
                msg
            }
            _ => continue,
        };
        show(View {
            reports: vec![],
            state: State::Idle,
            message,
            devices: candidates.clone(),
            busy_reset,
            adapters,
            gatt_target: None,
            sleep_active: false,
            reported: None,
            can_query_state: false,
        });
    }
}

fn describe(result: OperationResult) -> Option<String> {
    Some(match result.outcome {
        Outcome::Sent => match result.last_completed {
            Some(Command::Power(true)) => {
                crate::i18n::text("Wysłano polecenie włączenia.", "Sent power on command.").into()
            }
            Some(Command::Power(false)) => {
                crate::i18n::text("Wysłano polecenie wyłączenia.", "Sent power off command.").into()
            }
            Some(Command::Brightness(p)) => {
                tr_format!("Wysłano jasność {}%.", "Sent brightness {}%.", p.value())
            }
            Some(Command::Mode(Mode::Rgb(v))) => {
                tr_format!(
                    "Wysłano RGB · {} / {} / {}.",
                    "Sent RGB · {} / {} / {}.",
                    v.red,
                    v.green,
                    v.blue
                )
            }
            Some(Command::Speed(p)) => {
                tr_format!("Wysłano szybkość {}%.", "Sent speed {}%.", p.value())
            }
            Some(Command::Sensitivity(p)) => {
                tr_format!("Wysłano czułość {}%.", "Sent sensitivity {}%.", p.value())
            }
            Some(Command::Microphone(on)) => tr_format!(
                "Wysłano polecenie {} mikrofonu.",
                "Sent microphone {} command.",
                if on {
                    crate::i18n::text("włączenia", "on")
                } else {
                    crate::i18n::text("wyłączenia", "off")
                }
            ),
            Some(Command::Mode(Mode::White(p))) => {
                tr_format!("Wysłano biel {}%.", "Sent white {}%.", p.value())
            }
            Some(Command::Mode(Mode::Ct(m))) => tr_format!(
                "Wysłano CT · ciepła {}%, zimna {}%.",
                "Sent CT · warm {}%, cool {}%.",
                m.warm.value(),
                m.cool().value()
            ),
            Some(Command::Mode(Mode::Effect { key, .. })) => {
                use lumalink::model::EffectKind::*;
                let kind = match key.kind {
                    Effect => crate::i18n::text("efekt", "effect"),
                    HardwareScene => crate::i18n::text("scenę sprzętową", "built-in scene"),
                    Sound => crate::i18n::text("tryb EQ", "EQ mode"),
                };
                tr_format!("Wysłano {kind} #{}.", "Sent {kind} #{}.", key.id)
            }
            None => crate::i18n::text("Wysłano.", "Sent.").into(),
        },
        Outcome::Failed(e) | Outcome::Skipped(e) => explain(e),
        Outcome::Superseded => return None,
        Outcome::Unknown(e) | Outcome::PartiallySent(e) => {
            tr_format!("Wynik niepewny. {}", "Result uncertain. {}", explain(e))
        }
        Outcome::Cancelled => {
            crate::i18n::text("Anulowano polecenie.", "Command cancelled.").into()
        }
    })
}
