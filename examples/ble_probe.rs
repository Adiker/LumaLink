// SPDX-License-Identifier: GPL-3.0-only

//! Explicit diagnostic only. Never write or subscribe.
use lumalink::{
    model::{Observation, OperationError as Error, Phase},
    protocol::fff0::{self, GattError},
    transport::{
        api::{Link, Result},
        ble::BleAdapter,
    },
};
use std::process::ExitCode;
use tokio::time::{Duration, sleep, timeout};

fn diagnostic(e: Error) -> String {
    match e {
        Error::AdapterUnavailable => {
            "Brak aktywnego adaptera Bluetooth. Sprawdź radio i usługę systemową.".into()
        }
        Error::PermissionDenied => "System odmówił dostępu do Bluetooth.".into(),
        Error::ProfileMismatch => "Niezgodny profil fff0. Wymagane zapisywalne FFF3 w FFF0.".into(),
        Error::NeedsRebinding => {
            "Brak jednoznacznego urządzenia o tej nazwie w bieżącym skanie.".into()
        }
        Error::Busy => "Urządzenie jest już połączone.".into(),
        _ => format!("Błąd Bluetooth ({e:?})."),
    }
}

async fn bounded<T>(phase: Phase, seconds: u64, f: impl Future<Output = Result<T>>) -> Result<T> {
    timeout(Duration::from_secs(seconds), f)
        .await
        .map_err(|_| Error::Timeout(phase))?
}

async fn probe(args: &[String]) -> Result<()> {
    let radio = bounded(Phase::Scan, 5, BleAdapter::open()).await?;
    let cancel = args.first().is_some_and(|s| s == "--cancel");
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
    let matches = devices.iter().filter(|c| fff0::identify(c).is_ok()).count();
    println!(
        "Wpisy {} (reklamy {active}, tylko pamięć {}), nazwy fff0 {matches}.",
        devices.len(),
        devices.len() - active
    );
    let Some(name) = args.get(1) else {
        return Ok(());
    };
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
    let profile = fff0::identify(c).map_err(|_| Error::ProfileMismatch)?;
    if c.source != Observation::Advertisement {
        return Err(Error::NeedsRebinding);
    }
    let mut link = bounded(Phase::Connect, 5, radio.link(&c.binding)).await?;
    if bounded(Phase::Connect, 5, link.is_connected()).await? {
        return Err(Error::Busy);
    }
    let result = async {
        bounded(Phase::Connect, 15, link.connect()).await?;
        let services = bounded(Phase::Discover, 20, link.discover()).await?;
        profile.verify_gatt(&services).map_err(|e| {
            eprintln!(
                "{}",
                match e {
                    GattError::MissingService => "Brak usługi FFF0.",
                    GattError::WrongParent => "FFF3 należy do innej usługi.",
                    GattError::MissingCharacteristic => "Brak charakterystyki FFF3.",
                    GattError::NotWritable => "FFF3 nie obsługuje zapisu.",
                }
            );
            Error::ProfileMismatch
        })
    }
    .await;
    let cleanup = bounded(Phase::Disconnect, 5, link.disconnect()).await;
    let mode = result?;
    cleanup?;
    println!("GATT FFF0/FFF3 {mode:?}. Rozłączono bez zapisu.");
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if !(args.is_empty()
        || args == ["--cancel"]
        || (args.len() == 2 && args[0] == "--gatt" && fff0::profile(&args[1]).is_some()))
    {
        eprintln!("ble_probe [--cancel | --gatt NAZWA_FFF0]");
        return ExitCode::FAILURE;
    }
    match probe(&args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", diagnostic(e));
            ExitCode::FAILURE
        }
    }
}
