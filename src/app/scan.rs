// SPDX-License-Identifier: GPL-3.0-only

//! One bounded scan over a supplied transport. No platform-specific discovery.
use crate::model::{Candidate, Observation, OperationError, Phase};
use crate::transport::api::{Result, Scanner};
use tokio::time::{Duration, timeout};

fn merge(seen: &mut Vec<Candidate>, mut c: Candidate) {
    let Some(old) = seen.iter_mut().find(|old| old.binding == c.binding) else {
        seen.push(c);
        return;
    };
    if c.local_name.as_deref().is_none_or(str::is_empty) {
        c.local_name = old.local_name.take();
    }
    if c.system_name.as_deref().is_none_or(str::is_empty) {
        c.system_name = old.system_name.take();
    }
    if old.source == Observation::Advertisement {
        c.source = old.source;
    }
    if c.rssi.is_none() {
        c.rssi = old.rssi;
    }
    c.services.append(&mut old.services);
    old.service_data.append(&mut c.service_data);
    old.manufacturer_data.append(&mut c.manufacturer_data);
    c.service_data = std::mem::take(&mut old.service_data);
    c.manufacturer_data = std::mem::take(&mut old.manufacturer_data);
    *old = c;
}

pub async fn collect(
    scanner: &mut impl Scanner,
    cancel: impl Future<Output = ()>,
) -> Result<Vec<Candidate>> {
    collect_with(scanner, cancel, |_| {}, |_| false).await
}

pub async fn collect_with(
    scanner: &mut impl Scanner,
    cancel: impl Future<Output = ()>,
    mut on_progress: impl FnMut(&[Candidate]),
    stop_when: impl Fn(&[Candidate]) -> bool,
) -> Result<Vec<Candidate>> {
    let mut seen = Vec::new();
    let mut started = false;
    let mut early_matched = false;
    let scan = async {
        scanner.start().await?;
        started = true;
        while let Some(c) = scanner.next().await? {
            merge(&mut seen, c);
            on_progress(&seen);
            if stop_when(&seen) {
                early_matched = true;
                break;
            }
            // A ready stream must not starve cancellation or the scan deadline.
            tokio::task::yield_now().await;
        }
        Ok(())
    };
    tokio::pin!(cancel);
    let expired = OperationError::Timeout(Phase::Scan);
    let outcome = tokio::select! {
        biased;
        _ = &mut cancel => Ok(Err(OperationError::Interrupted)),
        result = timeout(Duration::from_secs(10), scan) => result,
    };
    let stopped = timeout(Duration::from_secs(5), scanner.stop())
        .await
        .unwrap_or(Err(expired));
    // A failed start may also make stop report "not scanning".
    // Retain the original diagnostic in that case.
    if let Ok(Err(error)) = outcome
        && !started
    {
        return Err(error);
    }
    stopped?;
    match outcome {
        Ok(result) => result?,
        Err(_) if !started => return Err(expired),
        Err(_) => (),
    }
    if early_matched {
        return Ok(seen);
    }
    let snapshot = tokio::select! {
        biased;
        _ = cancel => return Err(OperationError::Interrupted),
        result = timeout(Duration::from_secs(5), scanner.snapshot()) => result.map_err(|_| expired)??,
    };
    for c in snapshot {
        merge(&mut seen, c);
    }
    Ok(seen)
}
