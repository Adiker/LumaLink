// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{groups::tests::lamp, scenes::Play};
use lumalink::model::{
    Catalog, EffectKind, Look, OperationError as Error, Outcome, Scene, SceneId,
};
use tokio::time::{Instant, sleep};

struct Lights {
    trace: Trace,
    delay: u64,
    fail_first: bool,
    lotus_b: bool,
}

fn devices() -> Vec<Candidate> {
    vec![lamp("A", "MELK-X"), lamp("B", "MELK-X"), lamp("C", "ELK-X")]
}
fn actions(trace: &Trace, id: &str) -> Vec<Action> {
    trace
        .snapshot()
        .into_iter()
        .filter(|r| r.binding.as_ref().is_some_and(|b| b.peripheral == id))
        .map(|r| r.action)
        .collect()
}
fn frames(trace: &Trace, id: &str) -> Vec<Vec<u8>> {
    actions(trace, id)
        .into_iter()
        .filter_map(|a| match a {
            Action::Write(_, bytes, _) => Some(bytes),
            _ => None,
        })
        .collect()
}
fn attempts(trace: &Trace, id: &str) -> usize {
    actions(trace, id)
        .iter()
        .filter(|a| **a == Action::Connect)
        .count()
}

impl Backend for Lights {
    type Device = MockLink;
    async fn search(&mut self, _: impl Future<Output = ()>) -> Result<Vec<Candidate>> {
        Ok(devices())
    }
    async fn locate(&self) -> Result<Vec<Candidate>> {
        let mut found = devices();
        if self.lotus_b {
            found[1] = lamp("B", "ELK-X");
        }
        Ok(found)
    }
    async fn prepare(&self, c: &Candidate) -> Result<(MockLink, impl Future<Output = ()>)> {
        let id = c.binding.peripheral.as_str();
        let gatt = Service {
            uuid: SERVICE,
            characteristics: vec![Characteristic {
                uuid: WRITE_CHAR,
                notify: false,
                write: false,
                write_without_response: true,
            }],
        };
        let mut steps = vec![Step(Phase::Connect, Duration::ZERO, Ok(()))];
        let first = id == "B" && attempts(&self.trace, "B") == 0;
        if first && self.fail_first {
            steps[0] = Step(
                Phase::Connect,
                Duration::from_secs(2),
                Err(Error::Disconnected),
            );
        } else {
            steps.push(Step(
                Phase::Discover,
                Duration::from_secs(if first { self.delay } else { 0 }),
                Ok(()),
            ));
            let count = match id {
                "B" if c.local_name.as_deref() == Some("ELK-X") => 1,
                "A" => 1,
                "C" => 0,
                _ if self.delay >= 15 => 0,
                _ if self.fail_first => 1,
                _ => 4,
            };
            for _ in 0..count {
                steps.push(Step(Phase::Write, Duration::ZERO, Ok(())));
            }
            steps.push(Step(Phase::Disconnect, Duration::ZERO, Ok(())));
        }
        Ok((
            MockLink::new(self.trace.clone(), c.binding.clone(), vec![gatt], steps),
            pending(),
        ))
    }
}

fn on() -> Look {
    Look {
        power: Some(true),
        ..Default::default()
    }
}
fn play(t: &groups::Target, look: Look) -> Play {
    Play::new(
        t.id,
        Some(t.clone()),
        t.candidate.as_ref().map(|c| c.binding.clone()),
        look,
    )
}

#[tokio::test(start_paused = true)]
async fn ready_a_does_not_wait_for_b_manual_c_is_skipped_retry_only_b() {
    let trace = Trace::new();
    let (tx, rx) = mpsc::channel(16);
    let (out, mut views) = mpsc::unbounded_channel();
    let task = tokio::spawn(run(
        Lights {
            trace: trace.clone(),
            delay: 0,
            fail_first: true,
            lotus_b: false,
        },
        rx,
        move |v| out.send(v).unwrap(),
    ));
    tx.send(Request::Scan).await.unwrap();
    let scan = wait(&mut views, State::Idle).await;
    let rows = groups::roster(&config::Config::default(), &devices());
    for idx in [2, 0] {
        let t = &rows[idx];
        let pos = scan
            .devices
            .iter()
            .position(|c| Some(c) == t.candidate.as_ref())
            .unwrap();
        tx.send(Request::Connect(pos, t.id)).await.unwrap();
        wait(&mut views, State::Ready).await;
        if idx == 2 {
            tx.send(Request::Stop).await.unwrap();
            wait(&mut views, State::Idle).await;
        }
    }
    let before = trace.snapshot().len();
    let plays: Vec<_> = rows.iter().map(|t| play(t, on())).collect();
    tx.send(Request::Apply(plays.clone())).await.unwrap();
    sleep(Duration::from_millis(50)).await;
    assert_eq!(plays[0].progress().outcome, Some(Outcome::Sent));
    assert!(plays[0].retry().is_none());
    assert_eq!(plays[1].progress().outcome, None);
    assert_eq!(
        plays[2].progress().outcome,
        Some(Outcome::Skipped(Error::Interrupted))
    );
    assert_eq!(frames(&trace, "A").len(), 1);
    assert_eq!(attempts(&trace, "A"), 1);
    assert_eq!(attempts(&trace, "B"), 1);
    assert!(
        trace.snapshot()[before..]
            .iter()
            .all(|r| r.binding.as_ref().unwrap().peripheral != "C")
    );
    sleep(Duration::from_secs(3)).await;
    assert_eq!(
        plays[1].progress().outcome,
        Some(Outcome::Failed(Error::Disconnected))
    );
    let retry = plays[1].retry().unwrap();
    tx.send(Request::Apply(vec![retry.clone()])).await.unwrap();
    sleep(Duration::from_secs(1)).await;
    assert_eq!(retry.progress().outcome, Some(Outcome::Sent));
    assert_eq!(attempts(&trace, "B"), 2);
    assert_eq!(frames(&trace, "B").len(), 1);
    assert_eq!(frames(&trace, "A").len(), 1);
    assert_eq!(attempts(&trace, "C"), 1);
    assert!(frames(&trace, "C").is_empty());
    drop(tx);
    task.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn latest_scene_merges_100_slider_updates_and_never_extends_deadline() {
    for delay in [3, 16] {
        let trace = Trace::new();
        let (tx, rx) = mpsc::channel(16);
        let task = tokio::spawn(run(
            Lights {
                trace: trace.clone(),
                delay,
                fail_first: false,
                lotus_b: false,
            },
            rx,
            |_| {},
        ));
        let mut data = config::Config::default();
        data.remember(&devices()[1], "B", None).unwrap();
        let rows = groups::roster(&data, &[]);
        let mut look = on();
        look.adjust(groups::tests::effect(Catalog::Melk, EffectKind::Effect));
        look.adjust(Command::Speed(Percent::try_from(37).unwrap()));
        let make = |look| {
            let scene = Scene::new(
                SceneId(config::fresh_id().0),
                "Salon".into(),
                vec![(rows[0].endpoint(), look)],
            )
            .unwrap();
            scenes::prepare(&data, &rows, &scene).remove(0)
        };
        let old = make(Look {
            power: Some(false),
            ..Default::default()
        });
        let start = Instant::now();
        tx.send(Request::Apply(vec![old.clone()])).await.unwrap();
        sleep(Duration::from_secs(2)).await;
        let new = make(look);
        tx.send(Request::Apply(vec![new.clone()])).await.unwrap();
        for n in 1..=100 {
            tx.send(Request::Fanout(
                vec![new.id],
                Command::Brightness(Percent::try_from(n).unwrap()),
            ))
            .await
            .unwrap();
        }
        sleep(Duration::from_secs(19)).await;
        assert_eq!(old.progress().outcome, Some(Outcome::Superseded));
        assert_eq!(attempts(&trace, "B"), 1);
        let bytes = frames(&trace, "B");
        if delay == 3 {
            assert_eq!(new.progress().outcome, Some(Outcome::Sent));
            assert_eq!(bytes.iter().map(|b| b[2]).collect::<Vec<_>>(), [4, 1, 2, 3]);
            assert_eq!(bytes[1][3], 100);
            assert_eq!(bytes[2][3], 37);
            assert_eq!(bytes[3], [0x7e, 5, 3, 135, 6, 255, 255, 0, 0xef]);
        } else {
            assert_eq!(
                new.progress().outcome,
                Some(Outcome::Skipped(Error::Timeout(Phase::Connect)))
            );
            assert!(bytes.is_empty());
            assert!(start.elapsed() > Duration::from_secs(15));
        }
        drop(tx);
        task.await.unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn missing_or_incompatible_saved_targets_never_open_a_link() {
    let trace = Trace::new();
    let (tx, rx) = mpsc::channel(16);
    let mut data = config::Config::default();
    data.remember(&devices()[1], "B", None).unwrap();
    let rows = groups::roster(&data, &[]);
    let scene = Scene::new(
        SceneId(config::fresh_id().0),
        "S".into(),
        vec![(rows[0].endpoint(), on())],
    )
    .unwrap();
    let bad = scenes::prepare(&data, &rows, &scene).remove(0);
    data.devices.clear();
    let missing = scenes::prepare(&data, &[], &scene).remove(0);
    let task = tokio::spawn(run(
        Lights {
            trace: trace.clone(),
            delay: 0,
            fail_first: false,
            lotus_b: true,
        },
        rx,
        |_| {},
    ));
    tx.send(Request::Apply(vec![bad.clone(), missing.clone()]))
        .await
        .unwrap();
    sleep(Duration::from_secs(1)).await;
    assert_eq!(
        bad.progress().outcome,
        Some(Outcome::Failed(Error::ProfileMismatch))
    );
    assert_eq!(
        missing.progress().outcome,
        Some(Outcome::Skipped(Error::NeedsRebinding))
    );
    assert!(trace.snapshot().is_empty());
    drop(tx);
    task.await.unwrap();
}

#[test]
fn v3_backup_snapshot_survives_group_changes_alias_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut old = config::Config::default();
    let rows = groups::roster(&old, &devices());
    groups::save(&mut old, &rows, "Salon", None).unwrap();
    let mut json = serde_json::json!({"version":3,"config":old});
    json["config"].as_object_mut().unwrap().remove("scenes");
    let bytes = serde_json::to_vec(&json).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let (mut store, mut data) = config::Store::open(path.clone()).unwrap();
    assert!(store.migrate);
    assert_eq!(old, data);
    let mut look = Look::default();
    look.adjust(groups::tests::effect(Catalog::Lotus, EffectKind::Effect));
    let scene = Scene::new(
        SceneId(config::fresh_id().0),
        "Salon".into(),
        vec![(rows[0].endpoint(), on()), (rows[2].endpoint(), look)],
    )
    .unwrap();
    data.scenes.push(scene.clone());
    data.groups.clear();
    data.devices[0].alias = "Inna nazwa".into();
    store.save(&data).unwrap();
    assert_eq!(std::fs::read(path.with_extension("v3.bak")).unwrap(), bytes);
    let (_, loaded) = config::Store::open(path.clone()).unwrap();
    assert_eq!(loaded.scenes, [scene]);
    let mut doc: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(doc["version"], 5);
    let entries = &mut doc["config"]["scenes"][0]["entries"];
    entries[1] = entries[0].clone();
    std::fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    assert!(config::Store::open(path).is_err());
    assert!(serde_json::from_str::<Percent>("101").is_err());
}

#[tokio::test(start_paused = true)]
async fn cancel_waiting_scene_does_not_send_or_retry() {
    let trace = Trace::new();
    let (tx, rx) = mpsc::channel(16);
    let task = tokio::spawn(run(
        Lights {
            trace: trace.clone(),
            delay: 16,
            fail_first: false,
            lotus_b: false,
        },
        rx,
        |_| {},
    ));
    let mut data = config::Config::default();
    data.remember(&devices()[1], "B", None).unwrap();
    let rows = groups::roster(&data, &[]);
    let scene = Scene::new(
        SceneId(config::fresh_id().0),
        "Salon".into(),
        vec![(rows[0].endpoint(), on())],
    )
    .unwrap();
    let batch = scenes::prepare(&data, &rows, &scene);
    tx.send(Request::Apply(batch.clone())).await.unwrap();
    sleep(Duration::from_secs(1)).await;
    tx.send(Request::Cancel(batch.clone())).await.unwrap();
    sleep(Duration::from_secs(20)).await;
    assert_eq!(batch[0].progress().outcome, Some(Outcome::Cancelled));
    assert_eq!(attempts(&trace, "B"), 1);
    assert!(frames(&trace, "B").is_empty());
    drop(tx);
    task.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn separate_catalogs_in_one_scene_keep_distinct_frame_bytes() {
    let trace = Trace::new();
    let mut data = config::Config::default();
    let mut candidates = devices();
    candidates[1].local_name = Some("ELK-X".into());
    for c in &candidates[..2] {
        data.remember(c, "Lamp", None).unwrap();
    }
    let rows = groups::roster(&data, &[]);
    let mut entries = vec![];
    for (row, family) in rows.iter().zip([Catalog::Melk, Catalog::Lotus]) {
        let mut look = Look::default();
        look.adjust(groups::tests::effect(family, EffectKind::Effect));
        entries.push((row.endpoint(), look));
    }
    let scene = Scene::new(
        SceneId(config::fresh_id().0),
        "Dwie rodziny".into(),
        entries,
    )
    .unwrap();
    let batch = scenes::prepare(&data, &rows, &scene);
    let (tx, rx) = mpsc::channel(16);
    let task = tokio::spawn(run(
        Lights {
            trace: trace.clone(),
            delay: 0,
            fail_first: false,
            lotus_b: true,
        },
        rx,
        |_| {},
    ));
    tx.send(Request::Apply(batch.clone())).await.unwrap();
    sleep(Duration::from_secs(1)).await;
    assert!(
        batch
            .iter()
            .all(|p| p.progress().outcome == Some(Outcome::Sent))
    );
    assert_eq!(
        frames(&trace, "A"),
        [vec![0x7e, 5, 3, 135, 6, 255, 255, 0, 0xef]]
    );
    assert_eq!(
        frames(&trace, "B"),
        [vec![0x7e, 5, 3, 135, 3, 255, 255, 0, 0xef]]
    );
    drop(tx);
    task.await.unwrap();
}
