// SPDX-License-Identifier: GPL-3.0-only

//! One bounded scan over a supplied transport. No platform-specific discovery.
use crate::model::{Candidate, OperationError, Phase};
use crate::transport::api::{Result, Scanner};
use tokio::time::{Duration, timeout};

pub async fn collect(
    scanner: &mut impl Scanner,
    cancel: impl Future<Output = ()>,
) -> Result<Vec<Candidate>> {
    let mut seen: Vec<Candidate> = Vec::new();
    let scan = async {
        scanner.start().await?;
        while let Some(mut c) = scanner.next().await? {
            if let Some(old) = seen.iter_mut().find(|old| old.binding == c.binding) {
                if c.local_name.as_deref().is_none_or(str::is_empty) {
                    c.local_name = old.local_name.take();
                }
                if c.system_name.as_deref().is_none_or(str::is_empty) {
                    c.system_name = old.system_name.take();
                }
                c.services.append(&mut old.services);
                old.service_data.append(&mut c.service_data);
                old.manufacturer_data.append(&mut c.manufacturer_data);
                c.service_data = std::mem::take(&mut old.service_data);
                c.manufacturer_data = std::mem::take(&mut old.manufacturer_data);
                *old = c;
            } else {
                seen.push(c);
            }
        }
        Ok(())
    };
    let outcome = tokio::select! {
        biased;
        _=cancel => Err(OperationError::Interrupted),
        result=timeout(Duration::from_secs(10),scan)=>result.unwrap_or(Ok(())),
    };
    timeout(Duration::from_secs(5), scanner.stop())
        .await
        .map_err(|_| OperationError::Timeout(Phase::Scan))??;
    outcome.map(|()| seen)
}
