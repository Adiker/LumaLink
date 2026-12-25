// SPDX-License-Identifier: GPL-3.0-only

use lumalink::{
    app::scan::collect,
    model::{Binding, Candidate, Observation, OperationError as Error, Phase},
    transport::api::{Result, Scanner},
};
use std::future::pending;

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    Start,
    Read,
    Stop,
    HangStart,
    HangRead,
    HangStop,
    HangSnapshot,
}

struct Script {
    fault: Fault,
    calls: Vec<&'static str>,
}

fn entry(adapter: &str, name: Option<&str>, source: Observation) -> Candidate {
    Candidate {
        binding: Binding {
            adapter: adapter.into(),
            peripheral: "same".into(),
        },
        local_name: name.map(str::to_owned),
        system_name: None,
        source,
        services: Default::default(),
        service_data: Default::default(),
        manufacturer_data: Default::default(),
        rssi: None,
    }
}

impl Scanner for Script {
    async fn start(&mut self) -> Result<()> {
        self.calls.push("start");
        match self.fault {
            Fault::Start => Err(Error::AdapterUnavailable),
            Fault::HangStart => pending().await,
            _ => Ok(()),
        }
    }
    async fn next(&mut self) -> Result<Option<Candidate>> {
        self.calls.push("read");
        match self.fault {
            Fault::Read => Err(Error::PermissionDenied),
            _ if self.calls.len() == 2 => Ok(Some(entry("a", None, Observation::Advertisement))),
            Fault::HangRead => pending().await,
            _ => Ok(None),
        }
    }
    async fn stop(&mut self) -> Result<()> {
        self.calls.push("stop");
        match self.fault {
            Fault::Stop | Fault::Start => Err(Error::Transport(Phase::Scan)),
            Fault::HangStop => pending().await,
            _ => Ok(()),
        }
    }
    async fn snapshot(&mut self) -> Result<Vec<Candidate>> {
        self.calls.push("snapshot");
        if self.fault == Fault::HangSnapshot {
            return pending().await;
        }
        Ok(["a", "b"]
            .map(|a| entry(a, Some("MELK-X"), Observation::SystemCache))
            .into())
    }
}

#[tokio::test(start_paused = true)]
async fn failures_and_stalls_stop_once_and_remain_bounded() {
    use Fault::*;
    let expired = Error::Timeout(Phase::Scan);
    for (fault, error) in [
        (Start, Error::AdapterUnavailable),
        (Read, Error::PermissionDenied),
        (Stop, Error::Transport(Phase::Scan)),
        (HangStart, expired),
        (HangStop, expired),
        (HangSnapshot, expired),
    ] {
        let mut scan = Script {
            fault,
            calls: vec![],
        };
        assert_eq!(collect(&mut scan, pending()).await, Err(error));
        assert_eq!(scan.calls.iter().filter(|&&c| c == "stop").count(), 1);
        assert_eq!(scan.calls.contains(&"snapshot"), fault == HangSnapshot);
    }
}

#[tokio::test(start_paused = true)]
async fn reconcile_once_after_stop_on_stream_end_or_deadline() {
    for fault in [Fault::None, Fault::HangRead] {
        let mut scan = Script {
            fault,
            calls: vec![],
        };
        let devices = collect(&mut scan, pending()).await.unwrap();
        assert_eq!(scan.calls, ["start", "read", "read", "stop", "snapshot"]);
        assert_eq!(
            devices,
            [
                entry("a", Some("MELK-X"), Observation::Advertisement),
                entry("b", Some("MELK-X"), Observation::SystemCache)
            ]
        );
    }
}
