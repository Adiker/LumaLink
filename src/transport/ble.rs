// SPDX-License-Identifier: GPL-3.0-only

//! BlueZ / WinRT boundary. Protocol selection stays with the caller.
use super::api::{Link, Result, Scanner};
use crate::model::{
    Binding, Candidate, Observation, OperationError as Error, Phase,
    gatt::{Attribute, Characteristic, Service, WriteMode},
};
use btleplug::{
    Error as BleError,
    api::{
        self, Central, CentralEvent, CentralState, CharPropFlags as Flags, Manager as _,
        Peripheral as _, PeripheralProperties, ScanFilter, ValueNotification, WriteType,
    },
    platform::{Adapter, Manager, Peripheral, PeripheralId},
};
use futures_util::{Stream, StreamExt};
use std::{
    collections::{BTreeSet, HashSet},
    pin::Pin,
    sync::Arc,
};
use tokio::{
    sync::{Mutex, OwnedMutexGuard},
    time::{Duration, timeout},
};

type Events<T> = Pin<Box<dyn Stream<Item = T> + Send>>;

fn failure(phase: Phase) -> impl FnOnce(BleError) -> Error {
    move |e| match e {
        BleError::PermissionDenied => Error::PermissionDenied,
        BleError::NoAdapterAvailable => Error::AdapterUnavailable,
        BleError::NotConnected => Error::Disconnected,
        BleError::DeviceNotFound => Error::NeedsRebinding,
        BleError::TimedOut(_) => Error::Timeout(phase),
        BleError::NoSuchCharacteristic | BleError::UnexpectedCharacteristic => {
            Error::ProfileMismatch
        }
        _ => Error::Transport(phase),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterInfo {
    pub id: String,
    pub label: String,
}

pub struct BleAdapter {
    central: Adapter,
    id: String,
    scanning: Arc<Mutex<()>>,
}

impl BleAdapter {
    /// List powered-on Bluetooth adapters with their stable address ID and description.
    pub async fn list() -> Result<Vec<AdapterInfo>> {
        let manager = Manager::new().await.map_err(unavailable)?;
        let mut out = Vec::new();
        for central in manager.adapters().await.map_err(unavailable)? {
            if matches!(
                central.adapter_state().await.map_err(unavailable)?,
                CentralState::PoweredOn
            ) {
                let Some(addr) = central.adapter_address().await.map_err(unavailable)? else {
                    continue;
                };
                let id = addr.to_string();
                let info = central.adapter_info().await.unwrap_or_default();
                let label = if info.is_empty() || info == id {
                    id.clone()
                } else {
                    format!("{info} · {id}")
                };
                out.push(AdapterInfo { id, label });
            }
        }
        Ok(out)
    }

    /// Pick the preferred powered radio when available, or fall back to the first powered radio.
    pub async fn open_preferred(preferred: Option<&str>) -> Result<Self> {
        let manager = Manager::new().await.map_err(unavailable)?;
        let mut fallback = None;
        for central in manager.adapters().await.map_err(unavailable)? {
            if matches!(
                central.adapter_state().await.map_err(unavailable)?,
                CentralState::PoweredOn
            ) {
                let id = central
                    .adapter_address()
                    .await
                    .map_err(unavailable)?
                    .ok_or(Error::AdapterUnavailable)?
                    .to_string();
                if preferred.is_some_and(|want| want == id) {
                    return Ok(Self {
                        central,
                        id,
                        scanning: Arc::default(),
                    });
                }
                if fallback.is_none() {
                    fallback = Some(Self {
                        central,
                        id,
                        scanning: Arc::default(),
                    });
                }
            }
        }
        fallback.ok_or(Error::AdapterUnavailable)
    }

    /// Pick the first powered radio. A WinRT adapter description alone is not unique.
    pub async fn open() -> Result<Self> {
        Self::open_preferred(None).await
    }

    /// Reserve the radio for one scan. Pass the temporary directly to scan::collect.
    pub fn scanner(&self) -> Result<impl Scanner + '_> {
        let lease = self
            .scanning
            .clone()
            .try_lock_owned()
            .map_err(|_| Error::Busy)?;
        Ok(Scan {
            runtime: tokio::runtime::Handle::try_current()
                .map_err(|_| Error::Transport(Phase::Scan))?,
            radio: self,
            known: HashSet::new(),
            events: None,
            lease: Some(lease),
        })
    }

    /// Subscribe before connecting so a short-lived connection cannot be missed.
    /// The caller drops this stream when the corresponding session ends.
    pub async fn disconnect_signal(
        &self,
        link: &BleLink,
    ) -> Result<impl Future<Output = ()> + Send + use<>> {
        let id = link.device.id();
        let mut events = self
            .central
            .events()
            .await
            .map_err(failure(Phase::Connect))?;
        Ok(async move {
            while let Some(event) = events.next().await {
                match event {
                    CentralEvent::DeviceDisconnected(other) if other == id => break,
                    CentralEvent::StateUpdate(CentralState::PoweredOff) => break,
                    _ => {}
                }
            }
        })
    }

    pub async fn link(&self, binding: &Binding) -> Result<BleLink> {
        if binding.adapter != self.id {
            return Err(Error::NeedsRebinding);
        }
        let device = self
            .central
            .peripherals()
            .await
            .map_err(failure(Phase::Connect))?
            .into_iter()
            .find(|p| p.id().to_string() == binding.peripheral)
            .ok_or(Error::NeedsRebinding)?;
        Ok(BleLink {
            binding: binding.clone(),
            device,
            services: BTreeSet::new(),
            notifications: None,
        })
    }
}

fn unavailable(e: BleError) -> Error {
    match e {
        BleError::PermissionDenied => Error::PermissionDenied,
        _ => Error::AdapterUnavailable,
    }
}

struct Scan<'a> {
    runtime: tokio::runtime::Handle,
    radio: &'a BleAdapter,
    known: HashSet<PeripheralId>,
    events: Option<Events<CentralEvent>>,
    lease: Option<OwnedMutexGuard<()>>,
}

// Keep the radio reserved through cleanup even when the caller drops the future.
impl Drop for Scan<'_> {
    fn drop(&mut self) {
        if self.events.is_some() {
            let central = self.radio.central.clone();
            let lease = self.lease.take();
            self.runtime.spawn(async move {
                let _ = timeout(Duration::from_secs(5), central.stop_scan()).await;
                drop(lease);
            });
        }
    }
}

fn candidate(binding: Binding, p: PeripheralProperties, source: Observation) -> Candidate {
    Candidate {
        binding,
        source,
        local_name: p.advertisement_name,
        system_name: p.local_name,
        services: p.services.into_iter().map(|u| u.as_u128()).collect(),
        service_data: p
            .service_data
            .into_iter()
            .map(|(u, v)| (u.as_u128(), v))
            .collect(),
        manufacturer_data: p.manufacturer_data.into_iter().collect(),
        rssi: p.rssi,
    }
}

impl Scan<'_> {
    async fn observe(&mut self, p: Peripheral, source: Observation) -> Result<Option<Candidate>> {
        let binding = Binding {
            adapter: self.radio.id.clone(),
            peripheral: p.id().to_string(),
        };
        match p.properties().await {
            Ok(props) => Ok(props.map(|v| candidate(binding, v, source))),
            Err(BleError::DeviceNotFound) => Ok(None),
            Err(e) => Err(failure(Phase::Scan)(e)),
        }
    }
}

impl Scanner for Scan<'_> {
    async fn start(&mut self) -> Result<()> {
        if self.events.is_some() {
            return Err(Error::Busy);
        }
        let central = &self.radio.central;
        // BlueZ synthesizes discovery and services events for previously known devices.
        self.known = central
            .peripherals()
            .await
            .map_err(failure(Phase::Scan))?
            .into_iter()
            .map(|p| p.id())
            .collect();
        self.events = Some(central.events().await.map_err(failure(Phase::Scan))?);
        central
            .start_scan(ScanFilter::default())
            .await
            .map_err(failure(Phase::Scan))
    }

    async fn next(&mut self) -> Result<Option<Candidate>> {
        use CentralEvent::*;
        loop {
            let event = self
                .events
                .as_mut()
                .ok_or(Error::Transport(Phase::Scan))?
                .next()
                .await
                .ok_or(Error::Transport(Phase::Scan))?;
            let (id, source) = match event {
                DeviceDiscovered(id) | ServicesAdvertisement { id, .. } => {
                    let source = if self.known.contains(&id) {
                        Observation::SystemCache
                    } else {
                        Observation::Advertisement
                    };
                    (id, source)
                }
                DeviceUpdated(id)
                | ManufacturerDataAdvertisement { id, .. }
                | ServiceDataAdvertisement { id, .. }
                | RssiUpdate { id, .. } => (id, Observation::Advertisement),
                StateUpdate(CentralState::PoweredOff) => return Err(Error::AdapterUnavailable),
                _ => continue,
            };
            let p = match self.radio.central.peripheral(&id).await {
                Err(BleError::DeviceNotFound) => continue,
                result => result.map_err(failure(Phase::Scan))?,
            };
            if let Some(c) = self.observe(p, source).await? {
                return Ok(Some(c));
            }
        }
    }

    async fn stop(&mut self) -> Result<()> {
        if self.events.is_some() {
            self.radio
                .central
                .stop_scan()
                .await
                .map_err(failure(Phase::Scan))?;
            self.events = None;
        }
        Ok(())
    }

    async fn snapshot(&mut self) -> Result<Vec<Candidate>> {
        let mut out = Vec::new();
        for p in self
            .radio
            .central
            .peripherals()
            .await
            .map_err(failure(Phase::Scan))?
        {
            if let Some(c) = self.observe(p, Observation::SystemCache).await? {
                out.push(c);
            }
        }
        Ok(out)
    }
}

pub struct BleLink {
    binding: Binding,
    device: Peripheral,
    services: BTreeSet<api::Service>,
    notifications: Option<Events<ValueNotification>>,
}

fn describe(s: &api::Service) -> Service {
    Service {
        uuid: s.uuid.as_u128(),
        characteristics: s
            .characteristics
            .iter()
            .filter(|c| c.service_uuid == s.uuid)
            .map(|c| Characteristic {
                uuid: c.uuid.as_u128(),
                write: c.properties.contains(Flags::WRITE),
                write_without_response: c.properties.contains(Flags::WRITE_WITHOUT_RESPONSE),
                notify: c.properties.contains(Flags::NOTIFY),
            })
            .collect(),
    }
}

fn resolve(
    services: &BTreeSet<api::Service>,
    target: Attribute,
    flag: Flags,
) -> Result<&api::Characteristic> {
    services
        .iter()
        .filter(|s| s.uuid.as_u128() == target.service)
        .flat_map(|s| &s.characteristics)
        .find(|c| {
            c.service_uuid.as_u128() == target.service
                && c.uuid.as_u128() == target.characteristic
                && c.properties.contains(flag)
        })
        .ok_or(Error::ProfileMismatch)
}

impl BleLink {
    pub async fn is_connected(&self) -> Result<bool> {
        self.device
            .is_connected()
            .await
            .map_err(failure(Phase::Connect))
    }
}

impl Link for BleLink {
    fn binding(&self) -> &Binding {
        &self.binding
    }
    async fn connect(&mut self) -> Result<()> {
        self.services.clear();
        self.notifications = None;
        self.device.connect().await.map_err(failure(Phase::Connect))
    }
    async fn discover(&mut self) -> Result<Vec<Service>> {
        self.services.clear();
        self.device
            .discover_services()
            .await
            .map_err(failure(Phase::Discover))?;
        self.services = self.device.services();
        Ok(self.services.iter().map(describe).collect())
    }
    async fn write(&mut self, target: Attribute, bytes: &[u8], mode: WriteMode) -> Result<()> {
        let (flag, kind) = match mode {
            WriteMode::WithResponse => (Flags::WRITE, WriteType::WithResponse),
            WriteMode::WithoutResponse => {
                (Flags::WRITE_WITHOUT_RESPONSE, WriteType::WithoutResponse)
            }
        };
        let c = resolve(&self.services, target, flag)?;
        self.device
            .write(c, bytes, kind)
            .await
            .map_err(failure(Phase::Write))
    }
    async fn subscribe(&mut self, target: Attribute) -> Result<()> {
        let c = resolve(&self.services, target, Flags::NOTIFY)?;
        if self.notifications.is_none() {
            self.notifications = Some(
                self.device
                    .notifications()
                    .await
                    .map_err(failure(Phase::Subscribe))?,
            );
        }
        self.device
            .subscribe(c)
            .await
            .map_err(failure(Phase::Subscribe))
    }
    async fn next_notification(&mut self) -> Result<Option<(Attribute, Vec<u8>)>> {
        let stream = self
            .notifications
            .as_mut()
            .ok_or(Error::Transport(Phase::Subscribe))?;
        Ok(stream.next().await.map(|n| {
            (
                Attribute {
                    service: n.service_uuid.as_u128(),
                    characteristic: n.uuid.as_u128(),
                },
                n.value,
            )
        }))
    }
    async fn disconnect(&mut self) -> Result<()> {
        self.services.clear();
        self.notifications = None;
        self.device
            .disconnect()
            .await
            .map_err(failure(Phase::Disconnect))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::fff0::{self, SERVICE, WRITE_CHAR};
    use uuid::Uuid;

    #[test]
    fn both_names_and_advertisement_payloads_survive_conversion() {
        let c = candidate(
            Binding {
                adapter: "a".into(),
                peripheral: "p".into(),
            },
            PeripheralProperties {
                advertisement_name: Some("melk-oa21 a1".into()),
                local_name: Some("system".into()),
                service_data: [(Uuid::from_u128(SERVICE), vec![1, 2])].into(),
                manufacturer_data: [(3, vec![4])].into(),
                ..Default::default()
            },
            Observation::Advertisement,
        );
        assert!(c.services.is_empty());
        assert_eq!(fff0::identify(&c).unwrap().name, "melk-oa21 a1");
        assert_eq!(c.system_name.as_deref(), Some("system"));
        assert_eq!(c.service_data[&SERVICE], [1, 2]);
        assert_eq!(c.manufacturer_data[&3], [4]);
    }

    #[test]
    fn resolution_checks_parent_uuid_and_exact_operation() {
        let service = Uuid::from_u128(SERVICE);
        let target = Attribute {
            service: SERVICE,
            characteristic: WRITE_CHAR,
        };
        let mut c = api::Characteristic {
            uuid: Uuid::from_u128(WRITE_CHAR),
            service_uuid: service,
            properties: Flags::WRITE_WITHOUT_RESPONSE | Flags::NOTIFY,
            descriptors: Default::default(),
        };
        let layout = |c| api::Service {
            uuid: service,
            primary: true,
            characteristics: [c].into(),
        };
        let s = layout(c.clone());
        assert_eq!(
            describe(&s).characteristics,
            [Characteristic {
                uuid: WRITE_CHAR,
                notify: true,
                write: false,
                write_without_response: true
            }]
        );
        let services = [s].into();
        assert!(resolve(&services, target, Flags::WRITE_WITHOUT_RESPONSE).is_ok());
        assert!(resolve(&services, target, Flags::NOTIFY).is_ok());
        assert_eq!(
            resolve(&services, target, Flags::WRITE),
            Err(Error::ProfileMismatch)
        );
        assert_eq!(
            resolve(
                &services,
                Attribute {
                    characteristic: 1,
                    ..target
                },
                Flags::NOTIFY
            ),
            Err(Error::ProfileMismatch)
        );
        c.service_uuid = Uuid::nil();
        let wrong = layout(c);
        assert!(describe(&wrong).characteristics.is_empty());
        assert_eq!(
            resolve(&[wrong].into(), target, Flags::WRITE_WITHOUT_RESPONSE),
            Err(Error::ProfileMismatch)
        );
    }

    #[test]
    fn distinguish_adapter_permissions_profile_and_phase() {
        assert_eq!(
            unavailable(BleError::NoAdapterAvailable),
            Error::AdapterUnavailable
        );
        assert_eq!(
            failure(Phase::Scan)(BleError::PermissionDenied),
            Error::PermissionDenied
        );
        assert_eq!(
            failure(Phase::Write)(BleError::NoSuchCharacteristic),
            Error::ProfileMismatch
        );
        assert_eq!(
            failure(Phase::Discover)(BleError::TimedOut(Duration::ZERO)),
            Error::Timeout(Phase::Discover)
        );
    }

    #[tokio::test]
    #[ignore = "requires an idle powered Bluetooth adapter"]
    async fn drop_during_real_scan_releases_radio() {
        let radio = BleAdapter::open().await.unwrap();
        {
            let mut scan = radio.scanner().unwrap();
            scan.start().await.unwrap();
            assert!(matches!(radio.scanner(), Err(Error::Busy)));
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        let _released = timeout(Duration::from_secs(6), radio.scanning.lock())
            .await
            .unwrap();
    }
}
