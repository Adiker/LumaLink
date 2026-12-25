// SPDX-License-Identifier: GPL-3.0-only

#[path = "support/mock.rs"]
mod mock;

use lumalink::model::{
    Binding, Candidate, Observation, OperationError as Error, Phase,
    gatt::{Attribute, Characteristic, Service, WriteMode},
};
use lumalink::protocol::fff0::{self, SERVICE, WRITE_CHAR};
use lumalink::transport::api::{Link, Result, Scanner};
use mock::{Action, MockLink, MockScanner, Record, Step, Trace};
use std::time::Duration;
use tokio::time::{Instant, advance};

const TARGET: Attribute = Attribute {
    service: SERVICE,
    characteristic: WRITE_CHAR,
};
const ON: [u8; 9] = [0x7e, 4, 4, 1, 0, 1, 255, 0, 0xef];
const OFF: [u8; 9] = [0x7e, 4, 4, 0, 0, 0, 255, 0, 0xef];
const ACK: WriteMode = WriteMode::WithResponse;
const FAST: WriteMode = WriteMode::WithoutResponse;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
fn binding(id: &str) -> Binding {
    Binding {
        adapter: "test".into(),
        peripheral: id.into(),
    }
}

fn ad(id: &str, name: Option<&str>) -> Candidate {
    Candidate {
        binding: binding(id),
        local_name: name.map(String::from),
        system_name: None,
        services: Default::default(),
        service_data: Default::default(),
        manufacturer_data: Default::default(),
        rssi: None,
        source: Observation::Advertisement,
    }
}

fn layout(mode: WriteMode) -> Vec<Service> {
    vec![Service {
        uuid: SERVICE,
        characteristics: vec![Characteristic {
            uuid: WRITE_CHAR,
            notify: false,
            write: mode == ACK,
            write_without_response: mode == FAST,
        }],
    }]
}

async fn scan(scanner: &mut impl Scanner) -> Result<Vec<Candidate>> {
    scanner.start().await?;
    let mut seen = Vec::new();
    let result = loop {
        match scanner.next().await {
            Ok(Some(c)) => seen.push(c),
            Ok(None) => break Ok(seen),
            Err(error) => break Err(error),
        }
    };
    scanner.stop().await?;
    result
}

// Direct calls on the transport contracts only. The test owns the scenario.
async fn exercise(link: &mut impl Link, candidate: &Candidate, bytes: &[u8]) -> Result<()> {
    assert_eq!(link.binding(), &candidate.binding);
    link.connect().await?;
    let services = link.discover().await?;
    let mode = fff0::identify(candidate)
        .unwrap()
        .verify_gatt(&services)
        .unwrap();
    let result = link.write(TARGET, bytes, mode).await;
    link.disconnect().await?;
    result
}

async fn replay() -> Vec<Record> {
    let trace = Trace::new();
    let mut scanner = MockScanner::new(
        trace.clone(),
        [
            (ms(4), Ok(ad("A", Some("MELK-OA21 A1")))),
            (ms(1), Ok(ad("A", None))),
            (ms(2), Ok(ad("B", Some("MELK-OA21 A1")))),
        ],
    );
    let seen = scan(&mut scanner).await.unwrap();
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[0].binding, seen[2].binding);
    assert_ne!(seen[1].binding, seen[2].binding);
    assert_eq!(seen[1].local_name, seen[2].local_name);
    let mut a = MockLink::new(
        trace.clone(),
        binding("A"),
        layout(FAST),
        [
            Step(Phase::Connect, ms(2), Ok(())),
            Step(Phase::Discover, ms(3), Ok(())),
            Step(Phase::Write, ms(4), Ok(())),
            Step(Phase::Disconnect, ms(1), Ok(())),
        ],
    );
    let mut b = MockLink::new(
        trace.clone(),
        binding("B"),
        layout(ACK),
        [
            Step(Phase::Connect, ms(1), Ok(())),
            Step(Phase::Discover, ms(2), Ok(())),
            Step(Phase::Write, ms(60_000), Err(Error::Timeout(Phase::Write))),
            Step(Phase::Disconnect, ms(1), Ok(())),
        ],
    );
    let (ra, rb) =
        tokio::join!(biased; exercise(&mut a, &seen[2], &ON), exercise(&mut b, &seen[1], &OFF));
    assert_eq!(ra, Ok(()));
    assert_eq!(rb, Err(Error::Timeout(Phase::Write)));
    a.assert_finished();
    b.assert_finished();
    trace.snapshot()
}

#[tokio::test(start_paused = true)]
async fn two_links_replay_the_exact_trace_without_wall_clock_waits() {
    use Action::*;
    let row = |at, id: Option<&str>, action| Record {
        at: ms(at),
        binding: id.map(binding),
        action,
    };
    let a = Some("A");
    let b = Some("B");
    let expected = vec![
        row(0, None, ScanStarted),
        row(1, a, Observation(None)),
        row(2, b, Observation(Some("MELK-OA21 A1".into()))),
        row(4, a, Observation(Some("MELK-OA21 A1".into()))),
        row(4, None, ScanStopped),
        row(4, a, Connect),
        row(4, b, Connect),
        row(5, b, Finished(Phase::Connect, Ok(()))),
        row(5, b, Discover),
        row(6, a, Finished(Phase::Connect, Ok(()))),
        row(6, a, Discover),
        row(7, b, Finished(Phase::Discover, Ok(()))),
        row(7, b, Write(TARGET, OFF.to_vec(), ACK)),
        row(9, a, Finished(Phase::Discover, Ok(()))),
        row(9, a, Write(TARGET, ON.to_vec(), FAST)),
        row(13, a, Finished(Phase::Write, Ok(()))),
        row(13, a, Disconnect),
        row(14, a, Finished(Phase::Disconnect, Ok(()))),
        row(
            60_007,
            b,
            Finished(Phase::Write, Err(Error::Timeout(Phase::Write))),
        ),
        row(60_007, b, Disconnect),
        row(60_008, b, Finished(Phase::Disconnect, Ok(()))),
    ];
    let start = Instant::now();
    for pass in 0..2 {
        let trace = replay().await;
        assert_eq!(trace.len(), expected.len());
        for (got, want) in trace.iter().zip(&expected) {
            assert_eq!(got, want);
            if pass == 0 {
                let id = got.binding.as_ref().map_or("-", |b| b.peripheral.as_str());
                println!("trace\t{}\t{id}\t{:?}", got.at.as_millis(), got.action);
            }
        }
    }
    assert_eq!(start.elapsed(), ms(120_016));
}

#[tokio::test(start_paused = true)]
async fn scan_uses_absolute_offsets_and_reports_adapter_errors() {
    let t = Trace::new();
    let mut s = MockScanner::new(
        t.clone(),
        [
            (ms(10), Ok(ad("A", None))),
            (ms(10), Ok(ad("B", None))),
            (ms(20), Err(Error::AdapterUnavailable)),
        ],
    );
    s.start().await.unwrap();
    assert_eq!(s.start().await, Err(Error::Busy));
    advance(ms(15)).await;
    assert_eq!(s.next().await, Ok(Some(ad("A", None))));
    assert_eq!(s.next().await, Ok(Some(ad("B", None))));
    assert_eq!(s.next().await, Err(Error::AdapterUnavailable));
    s.stop().await.unwrap();
    assert_eq!(s.next().await, Err(Error::Transport(Phase::Scan)));
    let trace = t.snapshot();
    assert_eq!(
        trace.iter().map(|r| r.at).collect::<Vec<_>>(),
        [0, 15, 15, 20, 20].map(ms)
    );
    assert_eq!(
        trace[3].action,
        Action::ScanFailed(Error::AdapterUnavailable)
    );
}

#[tokio::test(start_paused = true)]
async fn writes_require_a_connected_device_and_the_scripted_gatt_properties() {
    let t = Trace::new();
    let mut link = MockLink::new(
        t.clone(),
        binding("A"),
        layout(ACK),
        [
            Phase::Write,
            Phase::Connect,
            Phase::Write,
            Phase::Write,
            Phase::Write,
            Phase::Disconnect,
        ]
        .map(|p| Step(p, ms(0), Ok(()))),
    );
    assert_eq!(link.write(TARGET, &ON, ACK).await, Err(Error::Disconnected));
    link.connect().await.unwrap();
    for (attr, mode) in [
        (TARGET, FAST),
        (
            Attribute {
                service: 0,
                ..TARGET
            },
            ACK,
        ),
        (
            Attribute {
                characteristic: WRITE_CHAR - 2,
                ..TARGET
            },
            ACK,
        ),
    ] {
        assert_eq!(
            link.write(attr, &ON, mode).await,
            Err(Error::ProfileMismatch)
        );
    }
    link.disconnect().await.unwrap();
    link.assert_finished();
    assert_eq!(t.snapshot().len(), 12);
}

#[tokio::test(start_paused = true)]
async fn scripted_failures_are_reported_with_their_phase_and_time() {
    let t = Trace::new();
    let mut link = MockLink::new(
        t.clone(),
        binding("B"),
        vec![],
        [
            Step(Phase::Connect, ms(12), Err(Error::PermissionDenied)),
            Step(Phase::Connect, ms(3), Ok(())),
            Step(
                Phase::Discover,
                ms(10),
                Err(Error::Transport(Phase::Discover)),
            ),
            Step(Phase::Disconnect, ms(1), Err(Error::Disconnected)),
        ],
    );
    assert_eq!(link.connect().await, Err(Error::PermissionDenied));
    link.connect().await.unwrap();
    assert_eq!(
        link.discover().await,
        Err(Error::Transport(Phase::Discover))
    );
    assert_eq!(link.disconnect().await, Err(Error::Disconnected));
    link.assert_finished();
    assert_eq!(t.snapshot().last().unwrap().at, ms(26));
}

#[tokio::test(start_paused = true)]
async fn notifications_follow_the_subscription_clock() {
    let t = Trace::new();
    let target = Attribute {
        service: 1,
        characteristic: 2,
    };
    let mut services = layout(ACK);
    services.push(Service {
        uuid: target.service,
        characteristics: vec![Characteristic {
            uuid: target.characteristic,
            write: false,
            write_without_response: false,
            notify: true,
        }],
    });
    let mut link = MockLink::new(
        t.clone(),
        binding("A"),
        services,
        [
            Phase::Connect,
            Phase::Subscribe,
            Phase::Subscribe,
            Phase::Disconnect,
        ]
        .map(|p| Step(p, ms(1), Ok(()))),
    );
    link.notifications.push_back((ms(10), vec![1, 2]));
    link.connect().await.unwrap();
    assert_eq!(
        link.next_notification().await,
        Err(Error::Transport(Phase::Subscribe))
    );
    assert_eq!(link.subscribe(TARGET).await, Err(Error::ProfileMismatch));
    link.subscribe(target).await.unwrap();
    assert_eq!(
        link.next_notification().await,
        Ok(Some((target, vec![1, 2])))
    );
    assert_eq!(link.next_notification().await, Ok(None));
    let event = t.snapshot().pop().unwrap();
    assert_eq!(event.at, ms(12));
    assert_eq!(event.action, Action::Notification(target, vec![1, 2]));
    link.disconnect().await.unwrap();
    assert_eq!(link.next_notification().await, Err(Error::Disconnected));
    link.assert_finished();
}
