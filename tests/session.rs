// SPDX-License-Identifier: GPL-3.0-only

#[path = "support/mock.rs"]
mod mock;

use lumalink::app::{scan, session::*};
use lumalink::model::{gatt::*, *};
use lumalink::protocol::fff0::{self, GattError, SERVICE, WRITE_CHAR};
use mock::{Action, MockLink, MockScanner, Step, Trace};
use std::future::pending;
use tokio::{
    task::JoinHandle,
    time::{Duration, Instant, sleep, timeout},
};

fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}
fn end() -> Instant {
    Instant::now() + ms(90_000)
}
fn op(n: u64) -> OperationId {
    OperationId(n)
}
fn brightness(v: i32) -> Command {
    Command::Brightness(Percent::try_from(v).unwrap())
}
fn rgb(v: u8) -> Command {
    Command::Mode(Mode::Rgb(Rgb {
        red: v,
        green: 0,
        blue: 0,
    }))
}
fn effect() -> Command {
    Command::Mode(Mode::Effect {
        brightness: None,
        key: EffectKey {
            driver: Driver::Fff0,
            catalog: Catalog::Melk,
            kind: EffectKind::Effect,
            id: 193,
        },
        speed: None,
    })
}
fn ad(id: &str, name: Option<&str>) -> Candidate {
    Candidate {
        binding: Binding {
            adapter: "test".into(),
            peripheral: id.into(),
        },
        local_name: name.map(str::to_owned),
        system_name: None,
        services: Default::default(),
        service_data: Default::default(),
        manufacturer_data: Default::default(),
        rssi: None,
        source: Observation::Advertisement,
    }
}
fn device(id: &str) -> Candidate {
    ad(id, Some("MELK-OA21 A1"))
}
fn layout() -> Vec<Service> {
    vec![Service {
        uuid: SERVICE,
        characteristics: vec![Characteristic {
            uuid: WRITE_CHAR,
            notify: false,
            write: true,
            write_without_response: true,
        }],
    }]
}
fn step(p: Phase, n: u64) -> Step {
    Step(p, ms(n), Ok(()))
}
fn connect(n: u64) -> Step {
    step(Phase::Connect, n)
}
fn discover(n: u64) -> Step {
    step(Phase::Discover, n)
}
fn write(n: u64) -> Step {
    step(Phase::Write, n)
}
fn close() -> Step {
    step(Phase::Disconnect, 0)
}
fn start(
    t: &Trace,
    c: Candidate,
    services: Vec<Service>,
    steps: impl IntoIterator<Item = Step>,
) -> (Session, JoinHandle<MockLink>) {
    let id = DeviceId(
        (c.binding.peripheral.as_bytes()[0] as u128)
            .try_into()
            .unwrap(),
    );
    let link = MockLink::new(t.clone(), c.binding.clone(), services, steps);
    Session::spawn(id, c, link).unwrap()
}
fn writes(t: &Trace) -> Vec<(u128, Vec<u8>)> {
    t.snapshot()
        .into_iter()
        .filter_map(|r| match r.action {
            Action::Write(target, bytes, mode) => {
                assert_eq!(
                    target,
                    Attribute {
                        service: SERVICE,
                        characteristic: WRITE_CHAR
                    }
                );
                assert_eq!(mode, WriteMode::WithoutResponse);
                assert_eq!(bytes.len(), 9);
                Some((r.at.as_millis(), bytes))
            }
            _ => None,
        })
        .collect()
}
async fn wait(s: &Session, state: SessionState) {
    let mut rx = s.observe();
    timeout(ms(90_000), async {
        let mut current = rx.latest();
        while current.state != state || current.draining {
            current = rx.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
}
async fn finish(s: Session, task: JoinHandle<MockLink>) {
    drop(s);
    timeout(ms(6000), task)
        .await
        .unwrap()
        .unwrap()
        .assert_finished();
}

#[tokio::test(start_paused = true)]
async fn late_name_scan_to_ready_no_handshake_and_serial_frames() {
    let t = Trace::new();
    let mut second = device("B");
    second.services.insert(SERVICE);
    let mut scanner = MockScanner::new(
        t.clone(),
        [
            (ms(1), Ok(ad("A", None))),
            (ms(2), Ok(second)),
            (ms(3), Ok(ad("A", Some("melk-oa21 a1")))),
            (ms(4), Ok(ad("A", Some("")))),
        ],
    );
    let mut seen = scan::collect(&mut scanner, pending()).await.unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].local_name.as_deref(), Some("melk-oa21 a1"));
    assert!(seen[0].services.is_empty());
    assert_eq!(
        fff0::identify(&seen[0]).unwrap().profile,
        fff0::identify(&seen[1]).unwrap().profile
    );
    let (s, task) = start(
        &t,
        seen.remove(0),
        layout(),
        [
            connect(2),
            discover(3),
            write(1),
            write(9),
            write(1),
            close(),
        ],
    );
    assert_eq!(s.status().state, SessionState::Offline);
    let g = s.connect().unwrap();
    assert_eq!(s.connect().unwrap(), g);
    assert_eq!(s.status().state, SessionState::Connecting);
    wait(&s, SessionState::Discovering).await;
    wait(&s, SessionState::Ready).await;
    assert!(writes(&t).is_empty());
    let batch = s.try_batch(op(1), &[rgb(1), effect()], end()).unwrap();
    let next = s.try_send(op(2), rgb(2), end()).unwrap();
    assert_eq!(batch.await.unwrap().outcome, Outcome::Sent);
    assert_eq!(next.await.unwrap().outcome, Outcome::Sent);
    let w = writes(&t);
    assert_eq!(w.iter().map(|x| x.0).collect::<Vec<_>>(), [9, 14, 23]);
    assert_eq!((w[0].1[4], w[1].1[3], w[2].1[4]), (1, 193, 2));
    finish(s, task).await;
}

#[tokio::test(start_paused = true)]
async fn full_queue_rejects_immediately_but_accepts_last_slider() {
    let t = Trace::new();
    let (s, task) = start(&t, device("A"), layout(), []);
    let mut queued = Vec::new();
    for i in 1..MAX_PENDING {
        queued.push(
            s.try_send(op(i as u64), Command::Power(true), end())
                .unwrap(),
        );
    }
    let old = s.try_send(op(40), brightness(1), end()).unwrap();
    assert_eq!(
        s.try_send(op(41), effect(), end()).unwrap_err(),
        OperationError::Busy
    );
    let last = s.try_send(op(42), brightness(99), end()).unwrap();
    assert_eq!(old.await.unwrap().outcome, Outcome::Superseded);
    assert_eq!(s.pending(), MAX_PENDING);
    s.disconnect();
    for rx in queued.into_iter().chain([last]) {
        assert_eq!(rx.await.unwrap().outcome, Outcome::Cancelled);
    }
    finish(s, task).await;
    assert!(t.snapshot().is_empty());
}

#[tokio::test(start_paused = true)]
async fn blocked_slider_keeps_last_value_per_segment_and_mode_order() {
    let t = Trace::new();
    let (s, task) = start(
        &t,
        device("A"),
        layout(),
        [
            connect(0),
            discover(0),
            write(40),
            write(0),
            write(0),
            write(0),
            write(0),
            write(0),
            close(),
        ],
    );
    let first = s.try_send(op(0), brightness(0), end()).unwrap();
    sleep(ms(1)).await;
    assert_eq!(writes(&t).len(), 1);
    let mut results = Vec::new();
    for i in 1..=100 {
        results.push(s.try_send(op(i), brightness(i as i32), end()).unwrap());
        if i == 50 {
            for (id, cmd) in [(101, rgb(1)), (102, effect()), (103, rgb(2))] {
                results.push(s.try_send(op(id), cmd, end()).unwrap());
            }
        }
        assert!(s.pending() <= 5);
    }
    assert_eq!(first.await.unwrap().outcome, Outcome::Sent);
    for rx in results {
        let r = rx.await.unwrap();
        assert_eq!(
            r.outcome,
            if matches!(r.operation.0, 50 | 100..=103) {
                Outcome::Sent
            } else {
                Outcome::Superseded
            }
        );
    }
    let w = writes(&t);
    assert_eq!(
        w.iter().map(|v| v.0).collect::<Vec<_>>(),
        [0, 40, 45, 50, 55, 60]
    );
    assert_eq!(
        (w[1].1[3], w[2].1[4], w[3].1[3], w[4].1[4], w[5].1[3]),
        (50, 1, 193, 2, 100)
    );
    finish(s, task).await;
}

#[tokio::test(start_paused = true)]
async fn cancelled_connect_drains_late_success_and_rejects_stale_events() {
    let t = Trace::new();
    let (s, task) = start(
        &t,
        device("A"),
        layout(),
        [
            connect(200),
            close(),
            connect(1),
            discover(1),
            write(0),
            close(),
        ],
    );
    let r = s.try_send(op(1), rgb(1), end()).unwrap();
    let old = s.status().generation;
    sleep(ms(1)).await;
    s.cancel(op(1));
    assert_eq!(r.await.unwrap().outcome, Outcome::Cancelled);
    assert_eq!(s.connect(), Err(OperationError::Busy));
    wait(&s, SessionState::Offline).await;
    assert!(writes(&t).is_empty());
    assert_ne!(s.connect().unwrap(), old);
    wait(&s, SessionState::Ready).await;
    s.lost(old);
    assert_eq!(s.status().state, SessionState::Ready);
    assert_eq!(
        s.try_send(op(2), rgb(2), end())
            .unwrap()
            .await
            .unwrap()
            .outcome,
        Outcome::Sent
    );
    assert_eq!(writes(&t).len(), 1);
    s.disconnect();
    assert_eq!(
        s.try_send(op(3), rgb(3), end()).unwrap_err(),
        OperationError::Disconnected
    );
    finish(s, task).await;
}

#[tokio::test(start_paused = true)]
async fn same_name_two_links_write_timeout_is_local_and_never_retried() {
    let t = Trace::new();
    let (a, ta) = start(
        &t,
        device("A"),
        layout(),
        [connect(0), discover(0), write(60_000), close()],
    );
    let (b, tb) = start(
        &t,
        device("B"),
        layout(),
        [connect(1), discover(1), write(1), close()],
    );
    let now = Instant::now();
    let blocked = a.try_send(op(1), rgb(1), end()).unwrap();
    let queued = a.try_send(op(2), effect(), end()).unwrap();
    let good = b.try_send(op(1), rgb(2), end()).unwrap().await.unwrap();
    assert_eq!(good.outcome, Outcome::Sent);
    assert_eq!(now.elapsed(), ms(3));
    let failure = blocked.await.unwrap();
    assert_ne!(failure.target, good.target);
    assert_eq!(
        failure.outcome,
        Outcome::Unknown(OperationError::Timeout(Phase::Write))
    );
    assert_eq!(now.elapsed(), ms(5000));
    assert_eq!(
        queued.await.unwrap().outcome,
        Outcome::Failed(OperationError::Timeout(Phase::Write))
    );
    assert_eq!(b.status().state, SessionState::Ready);
    sleep(ms(60_000)).await;
    assert_eq!(writes(&t).len(), 2);
    finish(a, ta).await;
    finish(b, tb).await;
}

#[tokio::test(start_paused = true)]
async fn bad_gatt_never_reaches_ready_or_writes() {
    let mut wrong = layout();
    wrong[0].uuid = 1;
    let mut readonly = layout();
    readonly[0].characteristics[0].write = false;
    readonly[0].characteristics[0].write_without_response = false;
    let mut fff1 = layout();
    fff1[0].characteristics[0].uuid = WRITE_CHAR - 2;
    for (services, reason) in [
        (vec![], GattError::MissingService),
        (
            vec![Service {
                uuid: SERVICE,
                characteristics: vec![],
            }],
            GattError::MissingCharacteristic,
        ),
        (fff1, GattError::MissingCharacteristic),
        (readonly, GattError::NotWritable),
        (wrong, GattError::WrongParent),
    ] {
        let t = Trace::new();
        let (s, task) = start(
            &t,
            device("A"),
            services,
            [connect(0), discover(0), close()],
        );
        let r = s.try_send(op(1), rgb(1), end()).unwrap().await.unwrap();
        assert_eq!(r.outcome, Outcome::Failed(OperationError::ProfileMismatch));
        wait(&s, SessionState::Offline).await;
        assert_eq!(s.status().gatt_error, Some(reason));
        assert!(writes(&t).is_empty());
        finish(s, task).await;
    }
}

#[tokio::test(start_paused = true)]
async fn invalid_prefix_alias_and_mismatched_binding_never_start_a_link() {
    let t = Trace::new();
    let id = DeviceId(1.try_into().unwrap());
    let record = DeviceRecord::new(id, "MELK-OA21 A1".into());
    for name in [None, Some("XMELK-OA21"), Some("MELK"), Some("BLEDIM")] {
        let mut c = ad("A", name);
        c.services.insert(SERVICE);
        let link = MockLink::new(t.clone(), binding_for("A"), layout(), []);
        assert!(matches!(
            Session::spawn(record.id(), c, link),
            Err(OperationError::ProfileMismatch)
        ));
    }
    let link = MockLink::new(t.clone(), binding_for("B"), layout(), []);
    assert!(matches!(
        Session::spawn(id, device("A"), link),
        Err(OperationError::NeedsRebinding)
    ));
    assert!(t.snapshot().is_empty());
}

fn binding_for(id: &str) -> Binding {
    device(id).binding
}

#[tokio::test(start_paused = true)]
async fn cached_unreachable_device_has_one_attempt_and_no_replay() {
    let t = Trace::new();
    let mut c = device("B");
    c.source = Observation::SystemCache;
    let (s, task) = start(
        &t,
        c,
        layout(),
        [Step(
            Phase::Connect,
            ms(20),
            Err(OperationError::Disconnected),
        )],
    );
    let first = s.try_send(op(1), rgb(1), end()).unwrap();
    let second = s.try_send(op(2), effect(), end()).unwrap();
    for r in [first, second] {
        assert_eq!(
            r.await.unwrap().outcome,
            Outcome::Failed(OperationError::Disconnected)
        );
    }
    sleep(ms(100_000)).await;
    assert_eq!(s.status().state, SessionState::Offline);
    assert_eq!(t.snapshot().len(), 2);
    finish(s, task).await;
}

#[tokio::test(start_paused = true)]
async fn deadline_expires_while_connecting_without_extending_or_replaying() {
    let t = Trace::new();
    let (s, task) = start(&t, device("B"), layout(), [connect(200), close()]);
    let start = Instant::now();
    let r = s.try_send(op(1), brightness(1), start + ms(20)).unwrap();
    assert_eq!(
        r.await.unwrap().outcome,
        Outcome::Skipped(OperationError::Timeout(Phase::Connect))
    );
    assert_eq!(start.elapsed(), ms(20));
    wait(&s, SessionState::Offline).await;
    assert_eq!(start.elapsed(), ms(200));
    assert!(writes(&t).is_empty());
    finish(s, task).await;
}

#[tokio::test(start_paused = true)]
async fn connect_timeout_quarantines_late_success_until_cleanup() {
    let t = Trace::new();
    let (s, task) = start(&t, device("A"), layout(), [connect(16_000), close()]);
    let now = Instant::now();
    let r = s.try_send(op(1), effect(), end()).unwrap().await.unwrap();
    assert_eq!(
        r.outcome,
        Outcome::Failed(OperationError::Timeout(Phase::Connect))
    );
    assert_eq!(now.elapsed(), ms(15_000));
    assert_eq!(s.connect(), Err(OperationError::Busy));
    wait(&s, SessionState::Offline).await;
    assert_eq!(now.elapsed(), ms(16_000));
    assert!(writes(&t).is_empty());
    finish(s, task).await;
}

#[tokio::test(start_paused = true)]
async fn discovery_and_disconnect_have_separate_limits() {
    let t = Trace::new();
    let (s, task) = start(
        &t,
        device("A"),
        layout(),
        [connect(0), discover(30_000), close()],
    );
    let now = Instant::now();
    let r = s.try_send(op(1), effect(), end()).unwrap().await.unwrap();
    assert_eq!(
        r.outcome,
        Outcome::Failed(OperationError::Timeout(Phase::Discover))
    );
    assert_eq!(now.elapsed(), ms(20_000));
    finish(s, task).await;
    let (s, task) = start(
        &t,
        device("A"),
        layout(),
        [connect(0), discover(0), step(Phase::Disconnect, 10_000)],
    );
    s.connect().unwrap();
    wait(&s, SessionState::Ready).await;
    s.disconnect();
    wait(&s, SessionState::Offline).await;
    assert_eq!(now.elapsed(), ms(25_000));
    assert_eq!(
        s.status().error,
        Some(OperationError::Timeout(Phase::Disconnect))
    );
    assert!(writes(&t).is_empty());
    finish(s, task).await;
}

#[tokio::test(start_paused = true)]
async fn cancel_during_discovery_and_initialization_prevents_first_write() {
    for phase in [SessionState::Discovering, SessionState::Initializing] {
        let t = Trace::new();
        let (s, task) = start(
            &t,
            device("A"),
            layout(),
            [connect(1), discover(2), close()],
        );
        let r = s.try_send(op(1), effect(), end()).unwrap();
        wait(&s, phase).await;
        s.cancel(op(1));
        assert_eq!(r.await.unwrap().outcome, Outcome::Cancelled);
        wait(&s, SessionState::Offline).await;
        assert!(writes(&t).is_empty());
        finish(s, task).await;
    }
}

#[tokio::test(start_paused = true)]
async fn cancellation_during_write_is_unknown_and_late_completion_cannot_finish_next_job() {
    let t = Trace::new();
    let (s, task) = start(
        &t,
        device("A"),
        layout(),
        [connect(0), discover(0), write(50), write(2), close()],
    );
    let active = s.try_batch(op(1), &[rgb(1), effect()], end()).unwrap();
    sleep(ms(1)).await;
    s.cancel(op(1));
    assert_eq!(
        active.await.unwrap().outcome,
        Outcome::Unknown(OperationError::Interrupted)
    );
    let r = s.try_send(op(2), rgb(2), end()).unwrap().await.unwrap();
    assert_eq!(r.last_completed, Some(rgb(2)));
    assert_eq!(r.outcome, Outcome::Sent);
    let w = writes(&t);
    assert_eq!(w.len(), 2);
    assert_eq!(w[1].0, 50);
    finish(s, task).await;
}

#[tokio::test(start_paused = true)]
async fn interruption_between_frames_keeps_completed_speed_only() {
    for manual in [true, false] {
        let t = Trace::new();
        let (s, task) = start(
            &t,
            device("A"),
            layout(),
            [connect(0), discover(0), write(0), close()],
        );
        let Command::Mode(Mode::Effect { key, .. }) = effect() else {
            unreachable!()
        };
        let cmd = Command::Mode(Mode::Effect {
            brightness: None,
            key,
            speed: Some(Percent::FULL),
        });
        let r = s.try_send(op(1), cmd, end()).unwrap();
        sleep(ms(2)).await;
        if manual {
            s.disconnect()
        } else {
            s.cancel(op(1))
        }
        let report = r.await.unwrap();
        assert_eq!(report.last_completed, Some(Command::Speed(Percent::FULL)));
        assert_eq!(
            report.outcome,
            Outcome::PartiallySent(OperationError::Interrupted)
        );
        sleep(ms(10)).await;
        assert_eq!(writes(&t).len(), 1);
        finish(s, task).await;
    }
}

#[tokio::test(start_paused = true)]
async fn scan_cancellation_and_deadline_always_stop_collection() {
    for cancel in [1, 11_000] {
        let t = Trace::new();
        let mut scanner = MockScanner::new(t.clone(), [(ms(12_000), Ok(device("A")))]);
        let now = Instant::now();
        let r = scan::collect(&mut scanner, sleep(ms(cancel))).await;
        if cancel == 1 {
            assert_eq!(r, Err(OperationError::Interrupted))
        } else {
            assert!(r.unwrap().is_empty())
        }
        assert_eq!(now.elapsed(), ms(cancel.min(10_000)));
        assert_eq!(t.snapshot().last().unwrap().action, Action::ScanStopped);
    }
}

#[tokio::test(start_paused = true)]
async fn lost_link_invalidates_active_and_pending_without_replaying_on_reconnect() {
    let t = Trace::new();
    let (s, task) = start(
        &t,
        device("A"),
        layout(),
        [
            connect(0),
            discover(0),
            write(50),
            close(),
            connect(0),
            discover(0),
            close(),
        ],
    );
    let first = s.try_send(op(1), rgb(1), end()).unwrap();
    let second = s.try_send(op(2), effect(), end()).unwrap();
    sleep(ms(1)).await;
    let g = s.status().generation;
    s.lost(g);
    assert_eq!(
        first.await.unwrap().outcome,
        Outcome::Unknown(OperationError::Disconnected)
    );
    assert_eq!(
        second.await.unwrap().outcome,
        Outcome::Failed(OperationError::Disconnected)
    );
    wait(&s, SessionState::Offline).await;
    assert_ne!(s.connect().unwrap(), g);
    wait(&s, SessionState::Ready).await;
    sleep(ms(100)).await;
    assert_eq!(writes(&t).len(), 1);
    finish(s, task).await;
}

#[tokio::test(start_paused = true)]
async fn invalid_batch_is_rejected_before_writing_and_manual_stop_requires_connect() {
    let t = Trace::new();
    let (s, task) = start(
        &t,
        device("A"),
        layout(),
        [connect(0), discover(0), close()],
    );
    s.disconnect();
    assert_eq!(
        s.try_send(op(1), rgb(1), end()).unwrap_err(),
        OperationError::Disconnected
    );
    assert!(t.snapshot().is_empty());
    s.connect().unwrap();
    for cmds in [&[][..], &[rgb(1); MAX_BATCH + 1]] {
        assert_eq!(
            s.try_batch(op(2), cmds, end()).unwrap_err(),
            OperationError::InvalidBatch
        );
    }
    let bad = s
        .try_batch(
            op(3),
            &[rgb(1), Command::Mode(Mode::White(Percent::FULL))],
            end(),
        )
        .unwrap();
    assert_eq!(
        bad.await.unwrap().outcome,
        Outcome::Failed(OperationError::Invalid(ModelError::Unsupported(
            Parameter::White
        )))
    );
    assert!(writes(&t).is_empty());
    assert_eq!(s.status().state, SessionState::Ready);
    finish(s, task).await;
}

#[tokio::test(start_paused = true)]
async fn queued_deadlines_and_cancellation_remain_live_during_a_slow_write() {
    let t = Trace::new();
    let (s, task) = start(
        &t,
        device("A"),
        layout(),
        [connect(0), discover(0), write(40), close()],
    );
    let now = Instant::now();
    let r = s.try_send(op(1), rgb(1), end()).unwrap();
    sleep(ms(1)).await;
    let late = s.try_send(op(2), effect(), now + ms(10)).unwrap();
    let cancelled = s.try_send(op(3), rgb(3), end()).unwrap();
    s.cancel(op(3));
    assert_eq!(cancelled.await.unwrap().outcome, Outcome::Cancelled);
    assert_eq!(
        late.await.unwrap().outcome,
        Outcome::Skipped(OperationError::Timeout(Phase::Write))
    );
    assert_eq!(now.elapsed(), ms(10));
    assert_eq!(r.await.unwrap().outcome, Outcome::Sent);
    assert_eq!(writes(&t).len(), 1);
    finish(s, task).await;
}

#[tokio::test(start_paused = true)]
async fn power_and_batch_boundaries_preserve_sliders_and_protect_active_sequence() {
    let t = Trace::new();
    let (s, task) = start(
        &t,
        device("A"),
        layout(),
        [
            connect(0),
            discover(0),
            write(0),
            write(0),
            write(0),
            write(10),
            write(0),
            write(0),
            close(),
        ],
    );
    let mut replies = vec![
        s.try_send(op(1), brightness(1), end()).unwrap(),
        s.try_send(op(2), Command::Power(true), end()).unwrap(),
        s.try_send(op(3), brightness(2), end()).unwrap(),
        s.try_batch(op(4), &[brightness(3), brightness(4)], end())
            .unwrap(),
    ];
    sleep(ms(16)).await;
    replies.push(s.try_send(op(5), brightness(5), end()).unwrap());
    for r in replies {
        assert_eq!(r.await.unwrap().outcome, Outcome::Sent)
    }
    let w = writes(&t);
    assert_eq!(
        w.iter().map(|(_, b)| (b[2], b[3])).collect::<Vec<_>>(),
        [(1, 1), (4, 1), (1, 2), (1, 3), (1, 4), (1, 5)]
    );
    finish(s, task).await;
}

#[tokio::test(start_paused = true)]
async fn scene_replacement_off_and_active_batch_boundaries() {
    let trace = Trace::new();
    let (s, worker) = start(
        &trace,
        device("A"),
        layout(),
        [
            connect(100),
            discover(0),
            write(0),
            write(50),
            write(0),
            write(0),
            write(0),
            close(),
        ],
    );
    let mut look = Look {
        power: Some(true),
        ..Default::default()
    };
    look.adjust(brightness(40));
    look.adjust(rgb(1));
    let old = s.try_scene(op(1), look, end()).unwrap();
    let off = s.try_scene(op(2), look, end()).unwrap();
    assert_eq!(old.await.unwrap().outcome, Outcome::Superseded);
    assert_eq!(
        s.adjust_pending_scene(Command::Power(false))
            .unwrap()
            .1
            .commands(),
        [Command::Power(false)]
    );
    assert_eq!(off.await.unwrap().outcome, Outcome::Sent);
    let active = s.try_scene(op(3), look, end()).unwrap();
    sleep(ms(10)).await;
    assert!(s.adjust_pending_scene(brightness(80)).is_none());
    let last = s.try_send(op(4), brightness(80), end()).unwrap();
    assert_eq!(active.await.unwrap().outcome, Outcome::Sent);
    assert_eq!(last.await.unwrap().outcome, Outcome::Sent);
    let frames = writes(&trace);
    assert_eq!(
        frames.iter().map(|(_, b)| b[2]).collect::<Vec<_>>(),
        [4, 4, 1, 5, 1]
    );
    assert_eq!(frames[0].1[3], 0);
    assert_eq!(frames[4].1[3], 80);
    finish(s, worker).await;
}

#[tokio::test(start_paused = true)]
async fn scene_cancel_between_writes_and_uncertain_failure_stop_dependents() {
    for uncertain in [false, true] {
        let trace = Trace::new();
        let mut steps = vec![connect(0), discover(0), write(0)];
        if uncertain {
            steps.push(Step(
                Phase::Write,
                ms(1),
                Err(OperationError::Transport(Phase::Write)),
            ));
        }
        steps.push(close());
        let (s, worker) = start(&trace, device("A"), layout(), steps);
        let mut look = Look {
            power: Some(true),
            ..Default::default()
        };
        look.adjust(brightness(40));
        look.adjust(rgb(1));
        let result = s.try_scene(op(1), look, end()).unwrap();
        if !uncertain {
            wait(&s, SessionState::Ready).await;
            sleep(ms(1)).await;
            s.cancel(op(1));
        }
        let result = result.await.unwrap();
        assert_eq!(result.last_completed, Some(Command::Power(true)));
        if uncertain {
            assert_eq!(
                result.outcome,
                Outcome::Unknown(OperationError::Transport(Phase::Write))
            );
        } else {
            assert_eq!(
                result.outcome,
                Outcome::PartiallySent(OperationError::Interrupted)
            );
        }
        assert_eq!(writes(&trace).len(), if uncertain { 2 } else { 1 });
        finish(s, worker).await;
    }
}
