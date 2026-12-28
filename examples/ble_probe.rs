// SPDX-License-Identifier: GPL-3.0-only

//! Explicit multi-protocol BLE diagnostic tool. Never writes or subscribes.
//!
//! Usage:
//! - `ble_probe` — 10-second scan with per-protocol counts (no names or MACs)
//! - `ble_probe --cancel` — cancel an active scan after 2 seconds
//! - `ble_probe --gatt <NAME>` — read-only GATT verification for any recognized device
//! - `ble_probe --dump <NAME> [--json]` — anonymized GATT layout dump for F6 / issue reports

use lumalink::{
    model::{Candidate, Driver, Observation, OperationError as Error, Phase, gatt::Service},
    protocol::{self, GattError},
    transport::{
        api::{Link, Result},
        ble::BleAdapter,
    },
};
use std::process::ExitCode;
use tokio::time::{Duration, sleep, timeout};

enum ProbeMode {
    Scan,
    Cancel,
    VerifyGatt(String),
    DumpGatt { name: String, json: bool },
}

fn parse_args(args: &[String]) -> Option<ProbeMode> {
    match args {
        [] => Some(ProbeMode::Scan),
        [a] if a == "--cancel" => Some(ProbeMode::Cancel),
        [a, name] if a == "--gatt" && protocol::profile(name).is_some() => {
            Some(ProbeMode::VerifyGatt(name.clone()))
        }
        [a, name] if a == "--dump" && !name.trim().is_empty() => Some(ProbeMode::DumpGatt {
            name: name.clone(),
            json: false,
        }),
        [a, name, flag] if a == "--dump" && !name.trim().is_empty() && flag == "--json" => {
            Some(ProbeMode::DumpGatt {
                name: name.clone(),
                json: true,
            })
        }
        _ => None,
    }
}

fn diagnostic(e: Error) -> String {
    match e {
        Error::AdapterUnavailable => {
            "Brak aktywnego adaptera Bluetooth. Sprawdź radio i usługę systemową.".into()
        }
        Error::PermissionDenied => "System odmówił dostępu do Bluetooth.".into(),
        Error::ProfileMismatch => "Niezgodny profil lub układ charakterystyk GATT.".into(),
        Error::NeedsRebinding => {
            "Brak jednoznacznego urządzenia o tej nazwie w bieżącym skanie.".into()
        }
        Error::Busy => "Urządzenie jest już połączone.".into(),
        _ => format!("Błąd Bluetooth ({e:?})."),
    }
}

/// Redact trailing MAC/serial suffix from a BLE name while keeping the protocol prefix/model.
fn redact_name(name: &str) -> String {
    let trimmed = name.trim();
    if let Some(pid) = protocol::lednetwf::parse_product_id(trimmed) {
        return format!("LEDnetWF (product 0x{pid:04X})");
    }
    if let Some(model) = protocol::govee::parse_model(trimmed) {
        return format!("Govee ({model})");
    }
    if let Some((prefix, _)) = trimmed.split_once(['-', '_', '+', '~', ' '])
        && !prefix.is_empty()
    {
        return format!("{prefix}-<redacted>");
    }
    let keep: String = trimmed.chars().take(6).collect();
    format!("{keep}<redacted>")
}

fn format_dump(c: &Candidate, services: &[Service], json: bool) -> String {
    let matched = protocol::identify(c).ok();
    let driver = matched
        .as_ref()
        .map(|m| protocol::driver_name(m.driver))
        .unwrap_or("unrecognized");
    let variant = matched
        .as_ref()
        .map(|m| m.profile.key.variant.as_str())
        .unwrap_or("none");
    let gatt_verdict = match &matched {
        Some(m) => match m.verify_gatt(services) {
            Ok(target) => format!(
                "ok: {} ({:?}, notify={})",
                target.label(),
                target.mode,
                target
                    .notify
                    .map(|n| format!(
                        "{}/{}",
                        protocol::short_uuid(n.service),
                        protocol::short_uuid(n.characteristic)
                    ))
                    .unwrap_or_else(|| "none".into())
            ),
            Err(e) => format!("error: {e:?}"),
        },
        None => "unrecognized".into(),
    };
    let name_hint = c
        .local_name
        .as_deref()
        .or(c.system_name.as_deref())
        .map(redact_name)
        .unwrap_or_else(|| "<unnamed>".into());
    let adv_services: Vec<String> = c.services.iter().map(|&u| protocol::full_uuid(u)).collect();
    let manuf_ids: Vec<String> = c
        .manufacturer_data
        .keys()
        .map(|k| format!("0x{k:04X}"))
        .collect();

    if json {
        let svc_json: Vec<_> = services
            .iter()
            .map(|s| {
                let chars: Vec<_> = s
                    .characteristics
                    .iter()
                    .map(|ch| {
                        serde_json::json!({
                            "uuid": protocol::full_uuid(ch.uuid),
                            "write": ch.write,
                            "write_without_response": ch.write_without_response,
                            "notify": ch.notify,
                        })
                    })
                    .collect();
                serde_json::json!({
                    "uuid": protocol::full_uuid(s.uuid),
                    "characteristics": chars,
                })
            })
            .collect();
        return serde_json::to_string_pretty(&serde_json::json!({
            "version": env!("CARGO_PKG_VERSION"),
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "name_hint": name_hint,
            "rssi": c.rssi,
            "driver": driver,
            "variant": variant,
            "gatt_verdict": gatt_verdict,
            "advertised_services": adv_services,
            "manufacturer_ids": manuf_ids,
            "services": svc_json,
        }))
        .unwrap_or_default();
    }

    let mut out = format!(
        "# LumaLink BLE Probe Dump (anonymized, read-only)\n\
         - Version: {}\n\
         - OS / Arch: {} / {}\n\
         - Name hint: {name_hint}\n\
         - RSSI: {}\n\
         - Driver / Variant: {driver} / {variant}\n\
         - GATT check: {gatt_verdict}\n\
         - Advertised services: {}\n\
         - Manufacturer IDs: {}\n\
         - Discovered GATT services ({}):\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        c.rssi
            .map(|r| format!("{r} dBm"))
            .unwrap_or_else(|| "n/a".into()),
        if adv_services.is_empty() {
            "(none)".into()
        } else {
            adv_services.join(", ")
        },
        if manuf_ids.is_empty() {
            "(none)".into()
        } else {
            manuf_ids.join(", ")
        },
        services.len(),
    );
    for s in services {
        out.push_str(&format!("  - Service {}\n", protocol::full_uuid(s.uuid)));
        for ch in &s.characteristics {
            let mut flags = Vec::new();
            if ch.write {
                flags.push("write");
            }
            if ch.write_without_response {
                flags.push("write_without_response");
            }
            if ch.notify {
                flags.push("notify");
            }
            let props = if flags.is_empty() {
                "read/other".into()
            } else {
                flags.join("|")
            };
            out.push_str(&format!(
                "      - Char {} [{}]\n",
                protocol::full_uuid(ch.uuid),
                props
            ));
        }
    }
    out
}

async fn bounded<T>(phase: Phase, seconds: u64, f: impl Future<Output = Result<T>>) -> Result<T> {
    timeout(Duration::from_secs(seconds), f)
        .await
        .map_err(|_| Error::Timeout(phase))?
}

fn find_unique<'a>(devices: &'a [Candidate], name: &str) -> Result<&'a Candidate> {
    let mut found = devices.iter().filter(|c| {
        [&c.local_name, &c.system_name]
            .into_iter()
            .flatten()
            .any(|n| n.eq_ignore_ascii_case(name))
    });
    let c = found
        .next()
        .filter(|_| found.next().is_none())
        .ok_or(Error::NeedsRebinding)?;
    if c.source != Observation::Advertisement {
        return Err(Error::NeedsRebinding);
    }
    Ok(c)
}

async fn probe(mode: ProbeMode) -> Result<()> {
    let radio = bounded(Phase::Scan, 5, BleAdapter::open()).await?;
    let cancel = matches!(mode, ProbeMode::Cancel);
    let result = lumalink::app::scan::collect(&mut radio.scanner()?, async {
        if cancel {
            sleep(Duration::from_secs(2)).await
        } else {
            std::future::pending::<()>().await
        }
    })
    .await;
    if cancel && result == Err(Error::Interrupted) {
        println!("Skan anulowany i zatrzymany.");
        return Ok(());
    }
    let devices = result?;
    let active = devices
        .iter()
        .filter(|c| c.source == Observation::Advertisement)
        .count();
    let count_driver = |d: Driver| {
        devices
            .iter()
            .filter(|c| protocol::identify(c).is_ok_and(|m| m.driver == d))
            .count()
    };
    let total_matched = devices
        .iter()
        .filter(|c| protocol::identify(c).is_ok())
        .count();
    if !matches!(mode, ProbeMode::DumpGatt { json: true, .. }) {
        println!(
            "Wpisy {} (reklamy {active}, tylko pamięć {}), rozpoznane {total_matched} [fff0={}, triones={}, magichome={}, lednetwf={}, govee={}].",
            devices.len(),
            devices.len() - active,
            count_driver(Driver::Fff0),
            count_driver(Driver::Triones),
            count_driver(Driver::MagicHome),
            count_driver(Driver::LednetWf),
            count_driver(Driver::Govee),
        );
    }
    match mode {
        ProbeMode::Scan | ProbeMode::Cancel => Ok(()),
        ProbeMode::VerifyGatt(name) => {
            let c = find_unique(&devices, &name)?;
            let matched = protocol::identify(c).map_err(|_| Error::ProfileMismatch)?;
            let mut link = bounded(Phase::Connect, 5, radio.link(&c.binding)).await?;
            if bounded(Phase::Connect, 5, link.is_connected()).await? {
                return Err(Error::Busy);
            }
            let result = async {
                bounded(Phase::Connect, 15, link.connect()).await?;
                let services = bounded(Phase::Discover, 20, link.discover()).await?;
                matched.verify_gatt(&services).map_err(|e| {
                    eprintln!(
                        "{}",
                        match e {
                            GattError::MissingService => "Brak wymaganej usługi GATT.",
                            GattError::WrongParent => {
                                "Charakterystyka zapisu należy do innej usługi."
                            }
                            GattError::MissingCharacteristic => {
                                "Brak wymaganej charakterystyki zapisu."
                            }
                            GattError::NotWritable => "Charakterystyka nie obsługuje zapisu.",
                        }
                    );
                    Error::ProfileMismatch
                })
            }
            .await;
            let cleanup = bounded(Phase::Disconnect, 5, link.disconnect()).await;
            let target = result?;
            cleanup?;
            let notify_str = target
                .notify
                .map(|n| {
                    format!(
                        ", notify {}/{}",
                        protocol::short_uuid(n.service),
                        protocol::short_uuid(n.characteristic)
                    )
                })
                .unwrap_or_default();
            println!(
                "Profil {}/{} · GATT {} {:?}{notify_str}. Rozłączono bez zapisu.",
                protocol::driver_name(matched.driver),
                matched.profile.key.variant,
                target.label(),
                target.mode
            );
            Ok(())
        }
        ProbeMode::DumpGatt { name, json } => {
            let c = find_unique(&devices, &name)?;
            let mut link = bounded(Phase::Connect, 5, radio.link(&c.binding)).await?;
            if bounded(Phase::Connect, 5, link.is_connected()).await? {
                return Err(Error::Busy);
            }
            let result = async {
                bounded(Phase::Connect, 15, link.connect()).await?;
                bounded(Phase::Discover, 20, link.discover()).await
            }
            .await;
            let cleanup = bounded(Phase::Disconnect, 5, link.disconnect()).await;
            let services = result?;
            cleanup?;
            println!("{}", format_dump(c, &services, json));
            Ok(())
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let Some(mode) = parse_args(&args) else {
        eprintln!("ble_probe [--cancel | --gatt NAZWA | --dump NAZWA [--json]]");
        return ExitCode::FAILURE;
    };
    match probe(mode).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", diagnostic(e));
            ExitCode::FAILURE
        }
    }
}
