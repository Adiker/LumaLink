// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use control::{Backend, run};
use lumalink::{
    app::scan,
    model::{
        Binding, Candidate, Observation, Phase,
        gatt::{Characteristic, Service},
    },
    protocol::fff0::{SERVICE, WRITE_CHAR},
    transport::api::Result,
};
use mock::{Action, MockLink, MockScanner, Step, Trace};
use slint::Model;
use std::{future::pending, time::Duration};

struct Lamp {
    trace: Trace,
    valid: bool,
    lose: bool,
}

impl Backend for Lamp {
    type Device = MockLink;
    async fn search(&mut self, cancel: impl Future<Output = ()>) -> Result<Vec<Candidate>> {
        let mut c = Candidate {
            binding: Binding {
                adapter: "radio".into(),
                peripheral: "device-1".into(),
            },
            local_name: None,
            system_name: None,
            source: Observation::Advertisement,
            services: Default::default(),
            service_data: Default::default(),
            manufacturer_data: Default::default(),
            rssi: None,
        };
        let early = c.clone();
        c.local_name = Some("MELK-OA21 A1".into());
        let mut unrelated = c.clone();
        unrelated.binding.peripheral = "device-2".into();
        unrelated.local_name = Some("BLEDIM".into());
        let mut scanner = MockScanner::new(
            self.trace.clone(),
            [
                (Duration::ZERO, Ok(early)),
                (Duration::ZERO, Ok(unrelated)),
                (Duration::from_millis(10), Ok(c)),
            ],
        );
        scan::collect(&mut scanner, cancel).await
    }
    async fn prepare(&self, c: &Candidate) -> Result<(MockLink, impl Future<Output = ()>)> {
        assert_eq!(c.binding.peripheral, "device-1");
        let gatt = Service {
            uuid: SERVICE,
            characteristics: vec![Characteristic {
                uuid: WRITE_CHAR,
                notify: false,
                write: false,
                write_without_response: self.valid,
            }],
        };
        let first = !self
            .trace
            .snapshot()
            .iter()
            .any(|r| r.action == Action::Connect);
        let mut phases = vec![Phase::Connect, Phase::Discover];
        if self.valid && !self.lose && first {
            phases.extend([Phase::Write; 4]);
        }
        phases.push(Phase::Disconnect);
        let steps = phases.into_iter().map(|p| Step(p, Duration::ZERO, Ok(())));
        let lost = self.lose;
        Ok((
            MockLink::new(self.trace.clone(), c.binding.clone(), vec![gatt], steps),
            async move {
                if lost {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                } else {
                    pending().await
                }
            },
        ))
    }
}

fn verify(trace: &Trace) {
    let actions: Vec<_> = trace
        .snapshot()
        .into_iter()
        .map(|r| r.action)
        .filter(|a| {
            matches!(
                a,
                Action::Connect | Action::Discover | Action::Write(..) | Action::Disconnect
            )
        })
        .collect();
    use Action::*;
    use lumalink::model::gatt::{Attribute, WriteMode};
    let frame = |bytes: Vec<u8>| {
        Write(
            Attribute {
                service: SERVICE,
                characteristic: WRITE_CHAR,
            },
            bytes,
            WriteMode::WithoutResponse,
        )
    };
    assert_eq!(
        actions,
        [
            Connect,
            Discover,
            frame(vec![126, 4, 4, 1, 0, 1, 255, 0, 239]),
            frame(vec![126, 7, 5, 3, 255, 112, 32, 16, 239]),
            frame(vec![126, 4, 1, 25, 255, 255, 255, 0, 239]),
            frame(vec![126, 4, 4, 0, 0, 0, 255, 0, 239]),
            Disconnect,
            Connect,
            Discover,
            Disconnect,
        ]
    );
}

async fn wait(rx: &mut mpsc::UnboundedReceiver<View>, state: State) -> View {
    loop {
        let v = rx.recv().await.unwrap();
        if v.state == state {
            return v;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn scan_silent_connect_power_rgb_brightness_disconnect_reconnect() {
    let trace = Trace::new();
    let (tx, rx) = mpsc::channel(16);
    let (out, mut views) = mpsc::unbounded_channel();
    let task = tokio::spawn(run(
        Lamp {
            trace: trace.clone(),
            valid: true,
            lose: false,
        },
        rx,
        move |v| out.send(v).unwrap(),
    ));
    tx.try_send(Request::Scan).unwrap();
    let list = wait(&mut views, State::Idle).await;
    assert_eq!(list.devices.len(), 1);
    assert!(control::label(&list.devices[0]).starts_with("MELK-OA21 A1"));
    tx.try_send(Request::Connect(0, config::fresh_id()))
        .unwrap();
    wait(&mut views, State::Ready).await;
    for command in [
        Command::Power(true),
        Command::Mode(Mode::Rgb(Rgb {
            red: 255,
            green: 112,
            blue: 32,
        })),
        Command::Brightness(Percent::try_from(25).unwrap()),
        Command::Power(false),
    ] {
        tx.try_send(Request::Send(command)).unwrap();
        assert!(
            wait(&mut views, State::Ready)
                .await
                .message
                .starts_with("Wysłano")
        );
    }
    tx.try_send(Request::Stop).unwrap();
    wait(&mut views, State::Idle).await;
    tx.try_send(Request::Connect(0, config::fresh_id()))
        .unwrap();
    wait(&mut views, State::Ready).await;
    drop(tx);
    task.await.unwrap();
    verify(&trace);
}

#[tokio::test(start_paused = true)]
async fn bad_gatt_and_radio_loss_return_to_idle_without_writing() {
    for valid in [false, true] {
        let trace = Trace::new();
        let (tx, rx) = mpsc::channel(16);
        let (out, mut views) = mpsc::unbounded_channel();
        let task = tokio::spawn(run(
            Lamp {
                trace: trace.clone(),
                valid,
                lose: valid,
            },
            rx,
            move |v| out.send(v).unwrap(),
        ));
        tx.try_send(Request::Scan).unwrap();
        wait(&mut views, State::Idle).await;
        tx.try_send(Request::Connect(0, config::fresh_id()))
            .unwrap();
        let end = wait(&mut views, State::Idle).await;
        assert!(
            end.message
                .contains(if valid { "Utracono" } else { "GATT" })
        );
        assert!(
            !trace
                .snapshot()
                .iter()
                .any(|r| matches!(r.action, Action::Write(..)))
        );
        drop(tx);
        task.await.unwrap();
    }
}

fn check_wheel_and_live_effects() {
    use lumalink::{
        model::{Command, EffectKind, Mode},
        protocol::fff0,
    };
    use slint::LogicalPosition;
    use slint::platform::WindowEvent;
    use std::{cell::Cell, rc::Rc};

    let ui = MainWindow::new().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let _manual = panel::bind(&ui, move |r| tx.send(r).unwrap());
    let theme_changes = Rc::new(std::cell::RefCell::new(Vec::new()));
    let tc = theme_changes.clone();
    ui.on_change_theme(move |idx| tc.borrow_mut().push(idx));

    panel::profile(&ui, fff0::profile("MELK-OA21 A1").as_ref());
    ui.set_ready(true);
    ui.set_tab(2);
    ui.show().unwrap();

    let step = Rc::new(Cell::new(0u8));
    let state = step.clone();
    let weak = ui.as_weak();
    let tc = theme_changes.clone();
    let timer = slint::Timer::default();
    // A cold GL context or Wayland configure can outlast the first timer
    // period. Give the event loop a layout pass and wait for actual replies.
    let mut first_tick = true;
    let started = std::time::Instant::now();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(120),
        move || {
            let ui = weak.unwrap();
            assert!(started.elapsed() < Duration::from_secs(12), "stuck at step {}", state.get());
            if first_tick {
                first_tick = false;
                return;
            }
            let reply = if matches!(state.get(), 1 | 2 | 4) {
                let Ok(request) = rx.try_recv() else { return };
                Some(request)
            } else {
                None
            };
            match state.get() {
                0 => {
                    let size = ui.window().size();
                    let scale = ui.window().scale_factor();
                    let logical_w = size.width as f32 / scale;
                    // Theme WheelComboBox sits at the right edge of the top bar.
                    let theme_pos = LogicalPosition::new(logical_w - 100.0, 48.0);
                    assert_eq!(ui.get_theme_index(), 0);
                    ui.window().dispatch_event(WindowEvent::PointerScrolled {
                        position: theme_pos,
                        delta_x: 0.0,
                        delta_y: -60.0,
                    });
                    assert_eq!(ui.get_theme_index(), 1);
                    ui.window().dispatch_event(WindowEvent::PointerScrolled {
                        position: theme_pos,
                        delta_x: 0.0,
                        delta_y: -60.0,
                    });
                    assert_eq!(ui.get_theme_index(), 2);
                    ui.window().dispatch_event(WindowEvent::PointerScrolled {
                        position: theme_pos,
                        delta_x: 0.0,
                        delta_y: 60.0,
                    });
                    assert_eq!(ui.get_theme_index(), 1);
                    ui.window().dispatch_event(WindowEvent::PointerScrolled {
                        position: theme_pos,
                        delta_x: 0.0,
                        delta_y: 60.0,
                    });
                    // Extra scroll-up at index 0 must clamp without firing selected again.
                    ui.window().dispatch_event(WindowEvent::PointerScrolled {
                        position: theme_pos,
                        delta_x: 0.0,
                        delta_y: 60.0,
                    });
                    assert_eq!(ui.get_theme_index(), 0);
                    assert_eq!(*tc.borrow(), vec![1, 2, 1, 0]);

                    // Scroll the Brightness Channel slider: wheel up increases (+5), wheel down decreases (-5).
                    assert_eq!(ui.get_light(), 50.0);
                    let brightness_pos = LogicalPosition::new(300.0, 372.0);
                    ui.window().dispatch_event(WindowEvent::PointerScrolled {
                        position: brightness_pos,
                        delta_x: 0.0,
                        delta_y: 60.0,
                    });
                    assert_eq!(ui.get_light(), 55.0);
                    ui.window().dispatch_event(WindowEvent::PointerScrolled {
                        position: brightness_pos,
                        delta_x: 0.0,
                        delta_y: -60.0,
                    });
                    assert_eq!(ui.get_light(), 50.0);

                    for (start, delta_y, expected) in [(98., 60., 100.), (2., -60., 0.), (0., -60., 0.), (50., 0., 50.)] {
                        ui.set_light(start);
                        ui.window().dispatch_event(WindowEvent::PointerScrolled {
                            position: brightness_pos,
                            delta_x: 0.0,
                            delta_y,
                        });
                        assert_eq!(ui.get_light(), expected);
                    }

                    // Scroll the Catalogue WheelComboBox inside ScrollView with live_control on:
                    // it should advance effect_index and send the effect without clicking Run.
                    ui.set_live_control(true);
                    assert_eq!(ui.get_effect_index(), 0);
                    let catalogue_pos = LogicalPosition::new(200.0, 273.0);
                    ui.window().dispatch_event(WindowEvent::PointerScrolled {
                        position: catalogue_pos,
                        delta_x: 0.0,
                        delta_y: -60.0,
                    });
                    assert_eq!(ui.get_effect_index(), 1);
                }
                1 => {
                    let Request::Send(Command::Mode(Mode::Effect { key, speed: None, brightness: None })) =
                        reply.unwrap()
                    else {
                        panic!("expected live Effect command");
                    };
                    assert_eq!(key.kind, EffectKind::Effect);
                    assert!(rx.try_recv().is_err());

                    // Built-in scenes also work live.
                    ui.set_scenes(true);
                    ui.invoke_filter();
                    ui.set_effect_index(1);
                    ui.invoke_live_adjust(crate::Adjustment::Effect, 0);
                }
                2 => {
                    let Request::Send(Command::Mode(Mode::Effect { key, speed: None, brightness: None })) = reply.unwrap()
                    else {
                        panic!("expected live HardwareScene command");
                    };
                    assert_eq!(key.kind, EffectKind::HardwareScene);
                    assert!(rx.try_recv().is_err());

                    // Turning live_control off suppresses live effect sends.
                    ui.set_live_control(false);
                    ui.set_effect_index(3);
                    ui.invoke_live_adjust(crate::Adjustment::Effect, 0);
                }
                3 => {
                    assert!(rx.try_recv().is_err());
                    ui.set_live_control(true);
                    use crate::Adjustment::*;
                    for i in 0..=255 {
                        ui.invoke_live_adjust(Eq, i);
                        ui.invoke_live_adjust(Sensitivity, i);
                    }
                    ui.invoke_live_adjust(Eq, 256);
                    ui.invoke_live_adjust(Eq, -1);
                    ui.invoke_live_adjust(Sensitivity, -1);
                    ui.invoke_live_adjust(Mic, 1);
                }
                4 => {
                    // Sensitivity stops at 100 while EQ continues to 255.
                    assert!(matches!(
                        reply,
                        Some(Request::Send(Command::Sensitivity(p))) if p.value() == 100
                    ));
                    let Request::Send(Command::Mode(Mode::Effect { key, .. })) =
                        rx.try_recv().unwrap()
                    else {
                        panic!("missing EQ");
                    };
                    assert_eq!((key.kind, key.id), (EffectKind::Sound, 255));
                    assert!(rx.try_recv().is_err());
                    ui.invoke_live_adjust(crate::Adjustment::Speed, 50);
                    ui.invoke_adjust(crate::Adjustment::Speed, 60);
                    assert!(matches!(rx.try_recv(), Ok(Request::Send(Command::Speed(p))) if p.value() == 60));
                    ui.invoke_live_adjust(crate::Adjustment::Eq, 1);
                    panel::profile(&ui, fff0::profile("ELK-X").as_ref());
                    ui.set_effect_index(-1);
                    ui.invoke_live_adjust(crate::Adjustment::Effect, 0);
                }
                5 => {
                    assert!(rx.try_recv().is_err());
                    let _ = ui.hide();
                    slint::quit_event_loop().unwrap();
                }
                _ => return,
            }
            state.set(state.get() + 1);
        },
    );
    slint::run_event_loop().unwrap();
    assert_eq!(step.get(), 6);
}

#[test]
#[ignore = "requires a desktop or Xvfb"]
fn slint_callbacks_drive_the_simulated_controller() {
    use std::{cell::Cell, rc::Rc};
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(RENDERER.into())
        .select()
        .unwrap();
    panel::tests::check_callbacks();
    check_wheel_and_live_effects();
    check_group_window();
    let ui = MainWindow::new().unwrap();
    let trace = Trace::new();
    let step = Rc::new(Cell::new(0));
    let state = step.clone();
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(40),
        move || {
            let ui = weak.unwrap();
            let sent = ui.get_status().starts_with("Wysłano");
            match state.get() {
                0 => {
                    assert_eq!(ui.get_theme_index(), 1);
                    assert_eq!(ui.get_language_index(), 0);
                    assert!(ui.get_status().contains("Szukaj"));
                    assert_eq!(ui.get_alias(), "Półka");
                    ui.invoke_search();
                }
                1 | 7
                    if ui.get_idle()
                        && ui.get_devices().row_count() == 1
                        && ui
                            .get_devices()
                            .row_data(0)
                            .unwrap()
                            .contains("MELK-OA21 A1") =>
                {
                    if state.get() == 1 {
                        assert!(!ui.get_matched());
                        assert!(!ui.get_chosen());
                        ui.set_selection(0);
                        ui.set_chosen(true);
                        ui.invoke_remember(true);
                        assert!(ui.get_confirming());
                        assert_eq!(ui.get_revision(), 0);
                        ui.invoke_remember(true);
                        assert!(ui.get_matched());
                        assert!(ui.get_devices().row_data(0).unwrap().starts_with("Półka"));
                    }
                    ui.invoke_connect_device(ui.get_selection())
                }
                2 if ui.get_ready() => ui.invoke_power(true),
                3 if sent => {
                    ui.set_hex("#invalid".into());
                    ui.invoke_apply_hex();
                    assert!(ui.get_invalid_hex());
                    ui.set_hex("ff7020".into());
                    ui.invoke_apply_hex();
                    assert_eq!(ui.get_hex(), "#FF7020");
                    assert_eq!(ui.get_recent().row_count(), 1);
                }
                4 if ui.get_status().contains("RGB") => {
                    ui.invoke_change_language(1);
                    assert_eq!(ui.get_language_index(), 1);
                    assert!(ui.get_ready());
                    assert_eq!(ui.get_hex(), "#FF7020");
                    assert_eq!(ui.get_alias(), "Półka");
                    assert_eq!(
                        ui.get_documents().row_data(2).unwrap(),
                        "Authors and changes"
                    );
                    // A burst goes through the real UI timer, worker and MockLink.
                    // verify() must still see exactly one brightness frame.
                    ui.set_live_control(true);
                    for i in 0..=100 {
                        ui.invoke_live_brightness((i + 26) % 101);
                    }
                }
                5 if ui.get_status() == "Sent brightness 25%." => ui.invoke_power(false),
                6 if ui.get_status().contains("power off") => ui.invoke_stop(),
                8 if ui.get_ready() => {
                    assert!(ui.get_history().is_empty());
                    ui.set_page(1);
                }
                9 if !ui.get_history().is_empty() => {
                    assert!(ui.get_history().contains("Wysłano RGB"));
                    assert!(!ui.get_history().contains("Półka"));
                    assert!(!ui.get_history().contains("device-1"));
                    assert_eq!(ui.get_gatt_target(), "FFF0 / FFF3");
                    assert_eq!(ui.get_gatt_mode(), "WithoutResponse");
                    let report =
                        panel::diagnostic_report(&ui, &["Wysłano RGB · 255 / 112 / 32.".into()]);
                    assert!(report.contains("# LumaLink Diagnostic Report"));
                    assert!(report.contains("FFF0 / FFF3 · ready (WithoutResponse)"));
                    assert!(report.contains("fff0 / MELK"));
                    assert!(!report.contains("Półka"));
                    assert!(!report.contains("device-1"));
                    // Verify Automation page: NOAA location, schedule rule CRUD, unlock hook.
                    ui.set_page(5);
                    ui.invoke_save_location("52.2297".into(), "21.0122".into());
                    assert!(ui.get_solar_today().contains("NOAA"));
                    ui.set_sched_name("Evening off".into());
                    ui.set_sched_trigger_kind(0);
                    ui.set_sched_time("22:30".into());
                    ui.set_sched_action_index(0);
                    ui.invoke_schedule_save();
                    assert_eq!(ui.get_schedule_rows().row_count(), 1);
                    assert!(ui.get_next_schedule().contains("Evening off"));
                    ui.invoke_change_unlock_hook(2);
                    assert_eq!(ui.get_unlock_hook_index(), 2);
                    ui.set_page(0);
                    ui.set_theme_index(3);
                    ui.invoke_change_theme(3);
                    slint::quit_event_loop().unwrap();
                }
                _ => return,
            }
            state.set(state.get() + 1);
        },
    );
    slint::Timer::single_shot(Duration::from_secs(12), || {
        let _ = slint::quit_event_loop();
    });
    ui.show().unwrap();
    let original = ui.window().scale_factor();
    for scale_factor in [1., 1.25, 1.5, 2., original] {
        ui.window()
            .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor });
        assert!((ui.get_display_scale() - scale_factor).abs() < 0.001);
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let (mut store, mut data) = config::Store::open(path.clone()).unwrap();
    let id = config::fresh_id();
    let mut record = lumalink::model::DeviceRecord::new(id, "Półka".into());
    record.binding = Some(Binding {
        adapter: "radio".into(),
        peripheral: "old".into(),
    });
    data.devices.push(record);
    data.settings.theme = config::Theme::Light;
    store.save(&data).unwrap();
    run_window(
        &ui,
        Lamp {
            trace: trace.clone(),
            valid: true,
            lose: false,
        },
        Ok(path.clone()),
    )
    .unwrap();
    let (_, loaded) = config::Store::open(path.clone()).unwrap();
    assert_eq!(loaded.settings.language, i18n::Language::En);
    assert!(loaded.settings.location.is_some());
    assert_eq!(loaded.settings.schedules.len(), 1);
    assert_eq!(loaded.settings.schedules[0].name, "Evening off");
    assert_eq!(
        loaded.settings.desktop_hooks.on_unlock,
        Some(config::AutomationAction::PowerAll { on: true })
    );
    let restored = MainWindow::new().unwrap();
    let (_, writer) = library::start(&restored, Ok(path)).unwrap();
    assert_eq!(restored.get_language_index(), 1);
    assert_eq!(restored.get_theme_index(), 3);
    assert_eq!(restored.get_schedule_rows().row_count(), 1);
    assert_eq!(restored.get_unlock_hook_index(), 2);
    assert!(restored.get_solar_today().contains("NOAA"));
    assert!(restored.get_status().contains("click Scan"));
    restored.invoke_change_language(0);
    assert!(restored.get_status().contains("Szukaj"));
    writer.finish().unwrap();
    assert_eq!(loaded.settings.theme, config::Theme::Oled);
    assert_eq!(loaded.devices[0].id(), id);
    assert_eq!(
        loaded.devices[0].binding.as_ref().unwrap().peripheral,
        "device-1"
    );
    assert_eq!(step.get(), 10, "{}", ui.get_status());
    verify(&trace);
}

struct Fleet(Trace);
impl Backend for Fleet {
    type Device = MockLink;
    async fn search(&mut self, _: impl Future<Output = ()>) -> Result<Vec<Candidate>> {
        use groups::tests::lamp;
        Ok(vec![
            lamp("A", "MELK-X"),
            lamp("B", "MELK-X"),
            lamp("C", "ELK-X"),
            lamp("D", "MELK-X"),
        ])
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
        if id == "D" {
            steps[0] = Step(
                Phase::Connect,
                Duration::from_secs(2),
                Err(lumalink::model::OperationError::Disconnected),
            );
        } else {
            steps.push(Step(Phase::Discover, Duration::ZERO, Ok(())));
            steps.push(Step(
                Phase::Write,
                if id == "A" {
                    Duration::from_millis(300)
                } else {
                    Duration::ZERO
                },
                Ok(()),
            ));
            if id != "C" {
                steps.push(Step(Phase::Write, Duration::ZERO, Ok(())));
            }
            steps.push(Step(Phase::Disconnect, Duration::ZERO, Ok(())));
        }
        Ok((
            MockLink::new(self.0.clone(), c.binding.clone(), vec![gatt], steps),
            pending(),
        ))
    }
}

#[tokio::test(start_paused = true)]
async fn overlapping_targets_run_in_parallel_without_cross_catalog_writes() {
    use lumalink::model::{Catalog, EffectKind};
    let trace = Trace::new();
    let (tx, rx) = mpsc::channel(16);
    let (out, mut views) = mpsc::unbounded_channel();
    let task = tokio::spawn(run(Fleet(trace.clone()), rx, move |v| out.send(v).unwrap()));
    tx.try_send(Request::Scan).unwrap();
    let scan = wait(&mut views, State::Idle).await;
    let mut scan = scan.devices.as_ref().clone();
    scan.sort_by_key(|c| c.binding.peripheral.clone());
    let mut targets = groups::roster(&config::Config::default(), &scan);
    let ids: Vec<_> = targets.iter().map(|t| t.id).collect();
    targets.push(targets[0].clone());
    tx.try_send(Request::ConnectMany(targets)).unwrap();
    loop {
        let v = wait(&mut views, State::Ready).await;
        assert_eq!(v.reports.len(), 4);
        if v.reports.iter().filter(|r| r.state == State::Ready).count() == 3 {
            break;
        }
    }
    for family in [Catalog::Melk, Catalog::Lotus] {
        tx.try_send(Request::Fanout(
            ids.clone(),
            groups::tests::effect(family, EffectKind::Effect),
        ))
        .unwrap();
        assert!(
            wait(&mut views, State::Ready)
                .await
                .message
                .contains("nie jest wspólne")
        );
    }
    let mut repeated = ids.clone();
    repeated.push(ids[0]);
    tx.try_send(Request::Fanout(repeated, Command::Power(true)))
        .unwrap();
    tx.try_send(Request::Fanout(
        ids[..2].to_vec(),
        Command::Brightness(Percent::FULL),
    ))
    .unwrap();
    loop {
        let v = wait(&mut views, State::Ready).await;
        if v.reports[3].state == State::Idle {
            assert!(
                v.reports[..3]
                    .iter()
                    .all(|r| r.values.0[0] == Some(Command::Power(true)))
            );
            assert!(
                v.reports[..2]
                    .iter()
                    .all(|r| r.values.0[1] == Some(Command::Brightness(Percent::FULL)))
            );
            assert!(v.reports[2].values.0[1].is_none());
            break;
        }
    }
    tx.try_send(Request::Stop).unwrap();
    wait(&mut views, State::Idle).await;
    drop(tx);
    task.await.unwrap();
    let records = trace.snapshot();
    let mut times = vec![];
    for (id, ops) in [
        ("A", vec![4, 1]),
        ("B", vec![4, 1]),
        ("C", vec![4]),
        ("D", vec![]),
    ] {
        let local: Vec<_> = records
            .iter()
            .filter(|r| r.binding.as_ref().is_some_and(|b| b.peripheral == id))
            .collect();
        assert_eq!(
            local.iter().filter(|r| r.action == Action::Connect).count(),
            1
        );
        let writes: Vec<_> = local
            .iter()
            .filter_map(|r| {
                if let Action::Write(_, bytes, _) = &r.action {
                    times.push(r.at);
                    Some(bytes[2])
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(writes, ops);
    }
    assert!(times[1] >= Duration::from_millis(300));
    assert!(times[3] < times[1] && times[4] < times[1]);
}

fn check_group_window() {
    use groups::tests::lamp;
    let ui = MainWindow::new().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let (library, writer) = library::start(&ui, Ok(path.clone())).unwrap();
    let (tx, mut rx) = mpsc::channel(16);
    bind(&ui, &tx, library.clone());
    let scan = Arc::new(vec![
        lamp("A", "MELK-X"),
        lamp("B", "MELK-X"),
        lamp("C", "ELK-X"),
    ]);
    library.lock().unwrap().scan(&ui, scan);
    ui.set_multi(true);
    ui.invoke_toggle_multi();
    ui.invoke_pick_target(0, false, false);
    ui.invoke_pick_target(1, true, false);
    assert_eq!(ui.get_target_count(), 2);
    assert_eq!(ui.get_family(), "MELK");
    ui.set_group_name("Salon".into());
    ui.invoke_group_action(GroupAction::Create);
    ui.invoke_group_action(GroupAction::Clear);
    ui.invoke_pick_target(1, true, false);
    ui.invoke_group_action(GroupAction::Add);
    assert_eq!(ui.get_target_count(), 2);
    ui.invoke_pick_target(2, true, false);
    assert_eq!(ui.get_target_count(), 3);
    assert!(ui.get_family().is_empty() && !ui.get_can_scene());
    ui.invoke_connect_device(0);
    let Request::ConnectMany(targets) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(targets.len(), 3);
    ui.set_ready(true);
    ui.invoke_adjust(Adjustment::Effect, 0);
    ui.invoke_adjust(Adjustment::Eq, 135);
    assert!(rx.try_recv().is_err());
    ui.invoke_power(true);
    let Request::Fanout(ids, Command::Power(true)) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(ids, targets.iter().map(|t| t.id).collect::<Vec<_>>());
    ui.invoke_group_action(GroupAction::Load);
    assert_eq!(ui.get_family(), "MELK");
    ui.invoke_brightness(18);
    let Request::Fanout(ids, Command::Brightness(p)) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(ids.len(), 2);
    assert_eq!(p.value(), 18);

    // Rebinding A to D while A is still visible must release A's old ID.
    ui.set_ready(false);
    ui.set_idle(true);
    ui.set_multi(false);
    ui.invoke_toggle_multi();
    library.lock().unwrap().scan(
        &ui,
        Arc::new(vec![
            lamp("A", "MELK-X"),
            lamp("B", "MELK-X"),
            lamp("D", "MELK-X"),
        ]),
    );
    ui.invoke_choose_saved(0);
    ui.set_selection(2);
    ui.set_chosen(true);
    ui.set_confirming(true);
    ui.invoke_remember(true);
    ui.set_multi(true);
    ui.invoke_toggle_multi();
    ui.invoke_group_action(GroupAction::Load);
    ui.invoke_pick_target(2, true, false);
    let current = library.lock().unwrap().targets();
    assert_eq!(current.len(), 3);
    assert_eq!(current[0].id, targets[1].id); // B was selected before adding A+B.
    assert_eq!(current[0].candidate, Some(lamp("D", "MELK-X")));
    assert_eq!(current[2].candidate, Some(lamp("A", "MELK-X")));
    // Build an offline scene from the saved group, then edit a duplicate.
    use SceneAction as S;
    use lumalink::model::{OperationError, Outcome};
    ui.invoke_group_action(GroupAction::Load);
    ui.invoke_scene_action(S::Clear, 0);
    ui.set_scene_name("Wieczór".into());
    ui.invoke_scene_action(S::Selection, 0);
    assert_eq!(ui.get_preview().row_count(), 2);
    ui.invoke_scene_action(S::Edit, 0);
    ui.set_local_power(1);
    ui.set_local_brightness("24".into());
    ui.set_local_mode(1);
    ui.set_local_value("#FF7020".into());
    ui.invoke_scene_action(S::Set, 0);
    ui.invoke_scene_action(S::Edit, 1);
    ui.set_local_power(2);
    ui.invoke_scene_action(S::Save, 0);
    assert_eq!(
        ui.get_local_scenes().row_count(),
        1,
        "{}",
        ui.get_scene_note()
    );
    ui.invoke_scene_action(S::Copy, 0);
    assert_eq!(ui.get_local_scenes().row_count(), 2);
    ui.invoke_scene_action(S::Remove, 1);
    ui.set_scene_name("Kopia".into());
    ui.invoke_scene_action(S::Save, 0);
    assert_eq!(ui.get_preview().row_count(), 1);
    ui.invoke_scene_action(S::Delete, 1);
    assert_eq!(ui.get_preview().row_count(), 2);
    assert!(rx.try_recv().is_err());
    ui.set_closing(false);
    ui.invoke_scene_action(S::Play, 0);
    let Request::Apply(batch) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(batch[0].progress().look.brightness.unwrap().value(), 24);
    assert_eq!(batch[1].progress().look.commands(), [Command::Power(false)]);
    batch[0].finish(Outcome::Sent, None);
    batch[1].finish(
        Outcome::Unknown(OperationError::Timeout(Phase::Write)),
        None,
    );
    library.lock().unwrap().render_playback(&ui);
    assert!(!ui.get_results().row_data(0).unwrap().available);
    assert!(
        ui.get_results()
            .row_data(1)
            .unwrap()
            .detail
            .contains("Wynik nieznany")
    );
    ui.invoke_scene_action(S::Toggle, 0);
    ui.invoke_scene_action(S::Toggle, 1);
    ui.invoke_scene_action(S::Retry, 0);
    assert!(ui.get_confirm_retry() && rx.try_recv().is_err());
    ui.invoke_scene_action(S::Retry, 0);
    let Request::Apply(retry) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(retry.len(), 1);
    assert_eq!(retry[0].id, batch[1].id);
    ui.invoke_scene_action(S::Cancel, 0);
    assert!(matches!(rx.try_recv(), Ok(Request::Cancel(_))));
    writer.finish().unwrap();
    let (_, loaded) = config::Store::open(path.clone()).unwrap();
    assert_eq!(loaded.scenes.len(), 1);
    let restarted = MainWindow::new().unwrap();
    let (_lib, writer) = library::start(&restarted, Ok(path)).unwrap();
    assert_eq!(restarted.get_scene_name(), "Wieczór");
    assert_eq!(restarted.get_local_value(), "#FF7020");
    assert_eq!(restarted.get_preview().row_count(), 2);
    writer.finish().unwrap();
    assert_eq!(loaded.groups.len(), 1);
    assert_eq!(loaded.groups[0].members().len(), 2);
}

struct BusyBackend {
    trace: Trace,
    busy_on_normal: std::sync::atomic::AtomicBool,
    lost_noted: std::sync::atomic::AtomicBool,
    selected_adapter: Arc<Mutex<Option<String>>>,
}

impl Backend for BusyBackend {
    type Device = MockLink;
    async fn search(&mut self, cancel: impl Future<Output = ()>) -> Result<Vec<Candidate>> {
        let c = Candidate {
            binding: Binding {
                adapter: "hci0".into(),
                peripheral: "device-1".into(),
            },
            local_name: Some("MELK-OA21 A1".into()),
            system_name: None,
            source: Observation::Advertisement,
            services: Default::default(),
            service_data: Default::default(),
            manufacturer_data: Default::default(),
            rssi: Some(-68),
        };
        let mut scanner = MockScanner::new(self.trace.clone(), [(Duration::ZERO, Ok(c))]);
        scan::collect(&mut scanner, cancel).await
    }
    async fn prepare(&self, c: &Candidate) -> Result<(MockLink, impl Future<Output = ()>)> {
        self.prepare_with_reset(c, false).await
    }
    async fn prepare_with_reset(
        &self,
        c: &Candidate,
        force: bool,
    ) -> Result<(MockLink, impl Future<Output = ()>)> {
        if !force
            && self
                .busy_on_normal
                .load(std::sync::atomic::Ordering::Relaxed)
        {
            return Err(lumalink::model::OperationError::Busy);
        }
        let gatt = Service {
            uuid: SERVICE,
            characteristics: vec![Characteristic {
                uuid: WRITE_CHAR,
                notify: false,
                write: false,
                write_without_response: true,
            }],
        };
        let steps = [Phase::Connect, Phase::Discover, Phase::Disconnect]
            .into_iter()
            .map(|p| Step(p, Duration::ZERO, Ok(())));
        Ok((
            MockLink::new(self.trace.clone(), c.binding.clone(), vec![gatt], steps),
            pending(),
        ))
    }
    fn note_lost(&self, _: &Binding) {
        self.lost_noted
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
    async fn adapters(&self) -> Result<Vec<lumalink::transport::ble::AdapterInfo>> {
        Ok(vec![
            lumalink::transport::ble::AdapterInfo {
                id: "hci0".into(),
                label: "hci0 · Built-in".into(),
            },
            lumalink::transport::ble::AdapterInfo {
                id: "hci1".into(),
                label: "hci1 · CSR8510".into(),
            },
        ])
    }
    fn set_adapter(&mut self, id: Option<String>) {
        *self.selected_adapter.lock().unwrap() = id;
    }
}

#[tokio::test]
async fn busy_link_offers_explicit_force_reconnect_and_rssi_and_adapters_work() {
    let trace = Trace::new();
    let selected_adapter = Arc::new(Mutex::new(None));
    let backend = BusyBackend {
        trace: trace.clone(),
        busy_on_normal: std::sync::atomic::AtomicBool::new(true),
        lost_noted: std::sync::atomic::AtomicBool::new(false),
        selected_adapter: selected_adapter.clone(),
    };
    let (tx, rx) = mpsc::channel(16);
    let (vtx, mut vrx) = mpsc::unbounded_channel();
    let task = tokio::spawn(run(backend, rx, move |v| {
        let _ = vtx.send(v);
    }));
    let mut log = Vec::new();
    let mut wait = async |cond: fn(&View) -> bool| {
        while let Some(v) = vrx.recv().await {
            let done = cond(&v);
            log.push(v);
            if done {
                return;
            }
        }
        panic!("view channel closed before condition matched");
    };

    tx.send(Request::SetAdapter(Some("hci1".into())))
        .await
        .unwrap();
    tx.send(Request::Scan).await.unwrap();
    wait(|v| v.state == State::Idle && !v.devices.is_empty()).await;

    let id = config::fresh_id();
    tx.send(Request::Connect(0, id)).await.unwrap();
    wait(|v| v.state == State::Idle && v.busy_reset).await;

    tx.send(Request::ForceConnect(0, id)).await.unwrap();
    wait(|v| v.state == State::Ready).await;

    tx.send(Request::Stop).await.unwrap();
    wait(|v| v.state == State::Idle).await;

    tx.send(Request::RefreshAdapters).await.unwrap();
    wait(|v| v.adapters.as_ref().is_some_and(|a| a.len() == 2)).await;

    drop(tx);
    task.await.unwrap();

    assert_eq!(*selected_adapter.lock().unwrap(), Some("hci1".into()));
    let scan_view = log.iter().find(|v| !v.devices.is_empty()).unwrap();
    assert!(control::label(&scan_view.devices[0]).contains("-68 dBm"));
    assert!(log.iter().any(|v| v.busy_reset));
    assert!(log.iter().any(|v| v.state == State::Ready));
    assert!(
        log.iter()
            .any(|v| v.adapters.as_ref().is_some_and(|a| a.len() == 2))
    );
    // ForceConnect must never send speculative light writes on connect.
    assert!(
        !trace
            .snapshot()
            .iter()
            .any(|r| matches!(r.action, Action::Write(..)))
    );
}

#[test]
fn adapter_preference_persists_in_v5_config_and_validates() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let (mut store, mut cfg) = config::Store::open(path.clone()).unwrap();
    cfg.settings.adapter = Some("AA:BB:CC:DD:EE:FF".into());
    store.save(&cfg).unwrap();
    let (_, loaded) = config::Store::open(path).unwrap();
    assert_eq!(
        loaded.settings.adapter.as_deref(),
        Some("AA:BB:CC:DD:EE:FF")
    );

    cfg.settings.adapter = Some("   ".into());
    assert!(cfg.validate().is_err());
}

#[test]
fn forget_saved_device_cleans_groups_scenes_and_persists() {
    use lumalink::model::{EndpointId, Group, GroupId, Look, Output, Scene, SceneId};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let (mut store, mut cfg) = config::Store::open(path.clone()).unwrap();
    let c1 = groups::tests::lamp("dev-1", "MELK-OA21 A1");
    let c2 = groups::tests::lamp("dev-2", "MELK-OA21 A1");
    cfg.remember(&c1, "Biurko", None).unwrap();
    let id1 = cfg.devices[0].id();
    cfg.remember(&c2, "Półka", None).unwrap();
    let id2 = cfg.devices[1].id();
    cfg.groups.push(Group::new(
        GroupId(std::num::NonZeroU128::new(1).unwrap()),
        "Pokój".into(),
        vec![
            EndpointId {
                device: id1,
                output: Output::Main,
            },
            EndpointId {
                device: id2,
                output: Output::Main,
            },
        ],
    ));
    cfg.scenes.push(
        Scene::new(
            SceneId(std::num::NonZeroU128::new(2).unwrap()),
            "Wieczór".into(),
            vec![(
                EndpointId {
                    device: id1,
                    output: Output::Main,
                },
                Look {
                    power: Some(true),
                    ..Default::default()
                },
            )],
        )
        .unwrap(),
    );
    assert_eq!(cfg.device_usage(id1), (1, 1));
    assert_eq!(cfg.device_usage(id2), (1, 0));

    cfg.forget(id1).unwrap();
    assert_eq!(cfg.devices.len(), 1);
    assert_eq!(cfg.groups.len(), 1);
    assert_eq!(cfg.groups[0].members().len(), 1);
    assert!(cfg.scenes.is_empty());
    store.save(&cfg).unwrap();

    cfg.forget(id2).unwrap();
    assert!(cfg.devices.is_empty());
    assert!(cfg.groups.is_empty());
    assert_eq!(cfg.settings.selected, None);
    store.save(&cfg).unwrap();
    let (_, loaded) = config::Store::open(path).unwrap();
    assert!(loaded.devices.is_empty());
}

#[test]
fn recent_colors_and_live_control_persist_in_v5_config() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let (mut store, mut cfg) = config::Store::open(path.clone()).unwrap();
    cfg.settings.live_control = true;
    for i in 0u8..8 {
        assert!(cfg.push_recent_color(Rgb {
            red: i * 20,
            green: 10,
            blue: 200,
        }));
    }
    assert_eq!(cfg.settings.recent_colors.len(), 6);
    assert_eq!(cfg.settings.recent_colors[0].red, 140);
    // Pushing the same top color again is a no-op.
    assert!(!cfg.push_recent_color(cfg.settings.recent_colors[0]));
    store.save(&cfg).unwrap();
    let (_, loaded) = config::Store::open(path).unwrap();
    assert!(loaded.settings.live_control);
    assert_eq!(loaded.settings.recent_colors, cfg.settings.recent_colors);
}

struct StreamBackend {
    trace: Trace,
    located_targets: Arc<Mutex<Vec<Binding>>>,
    expect_writes: usize,
}

impl Backend for StreamBackend {
    type Device = MockLink;
    async fn search(&mut self, cancel: impl Future<Output = ()>) -> Result<Vec<Candidate>> {
        self.search_stream(cancel, &mut |_| {}).await
    }
    async fn search_stream(
        &mut self,
        cancel: impl Future<Output = ()>,
        on_found: &mut (dyn FnMut(Vec<Candidate>) + Send),
    ) -> Result<Vec<Candidate>> {
        let c = groups::tests::lamp("dev-stream", "MELK-OA21 A1");
        on_found(vec![c.clone()]);
        let mut scanner = MockScanner::new(self.trace.clone(), [(Duration::ZERO, Ok(c))]);
        scan::collect(&mut scanner, cancel).await
    }
    async fn locate_targets(&self, targets: &[Binding]) -> Result<Vec<Candidate>> {
        *self.located_targets.lock().unwrap() = targets.to_vec();
        Ok(vec![groups::tests::lamp("dev-stream", "MELK-OA21 A1")])
    }
    async fn prepare(&self, c: &Candidate) -> Result<(MockLink, impl Future<Output = ()>)> {
        let gatt = Service {
            uuid: SERVICE,
            characteristics: vec![Characteristic {
                uuid: WRITE_CHAR,
                notify: false,
                write: false,
                write_without_response: true,
            }],
        };
        let mut phases = vec![Phase::Connect, Phase::Discover];
        for _ in 0..self.expect_writes {
            phases.push(Phase::Write);
        }
        phases.push(Phase::Disconnect);
        let steps = phases.into_iter().map(|p| Step(p, Duration::ZERO, Ok(())));
        Ok((
            MockLink::new(self.trace.clone(), c.binding.clone(), vec![gatt], steps),
            pending(),
        ))
    }
}

#[tokio::test]
async fn streaming_scan_and_connect_saved_early_exit_work() {
    let trace = Trace::new();
    let located = Arc::new(Mutex::new(Vec::new()));
    let backend = StreamBackend {
        trace: trace.clone(),
        located_targets: located.clone(),
        expect_writes: 0,
    };
    let (tx, rx) = mpsc::channel(16);
    let (vtx, mut vrx) = mpsc::unbounded_channel();
    let task = tokio::spawn(run(backend, rx, move |v| {
        let _ = vtx.send(v);
    }));
    let mut log = Vec::new();
    let mut wait = async |cond: fn(&View) -> bool| {
        while let Some(v) = vrx.recv().await {
            let done = cond(&v);
            log.push(v);
            if done {
                return;
            }
        }
        panic!("view channel closed");
    };

    tx.send(Request::Scan).await.unwrap();
    wait(|v| v.state == State::Idle && !v.devices.is_empty()).await;

    let id = config::fresh_id();
    let binding = Binding {
        adapter: "radio".into(),
        peripheral: "dev-stream".into(),
    };
    let target = groups::Target {
        id,
        candidate: None,
        profile: lumalink::protocol::fff0::profile("MELK-OA21 A1"),
        label: "Biurko · dev-stream".into(),
    };
    tx.send(Request::ConnectSaved(Box::new((target, binding.clone()))))
        .await
        .unwrap();
    wait(|v| v.state == State::Ready).await;
    tx.send(Request::Stop).await.unwrap();
    wait(|v| v.state == State::Idle).await;
    drop(tx);
    task.await.unwrap();

    assert!(
        log.iter()
            .any(|v| v.state == State::Scanning && !v.devices.is_empty())
    );
    assert!(log.iter().any(|v| {
        v.state == State::Ready
            && v.gatt_target.is_some_and(|t| {
                t.mode == lumalink::model::gatt::WriteMode::WithoutResponse
                    && t.label() == "FFF0 / FFF3"
            })
    }));
    assert_eq!(*located.lock().unwrap(), vec![binding]);
    assert!(
        !trace
            .snapshot()
            .iter()
            .any(|r| matches!(r.action, Action::Write(..)))
    );
}

#[tokio::test(start_paused = true)]
async fn sleep_timer_powers_off_and_supports_cancellation() {
    let trace = Trace::new();
    let backend = StreamBackend {
        trace: trace.clone(),
        located_targets: Arc::new(Mutex::new(Vec::new())),
        expect_writes: 1,
    };
    let (tx, rx) = mpsc::channel(16);
    let (vtx, mut vrx) = mpsc::unbounded_channel();
    let task = tokio::spawn(run(backend, rx, move |v| {
        let _ = vtx.send(v);
    }));
    let mut wait = async |cond: fn(&View) -> bool| {
        while let Some(v) = vrx.recv().await {
            if cond(&v) {
                return v;
            }
        }
        panic!("view channel closed before condition matched");
    };

    tx.send(Request::Scan).await.unwrap();
    wait(|v| v.state == State::Idle && !v.devices.is_empty()).await;

    let id = config::fresh_id();
    tx.send(Request::Connect(0, id)).await.unwrap();
    wait(|v| v.state == State::Ready).await;

    // Set a 30-minute timer, then cancel it before expiry.
    tx.send(Request::SetSleepTimer(Some(1800))).await.unwrap();
    wait(|v| v.sleep_active).await;
    tx.send(Request::SetSleepTimer(None)).await.unwrap();
    wait(|v| !v.sleep_active).await;
    tokio::time::advance(Duration::from_secs(1900)).await;
    tokio::task::yield_now().await;
    assert!(
        !trace
            .snapshot()
            .iter()
            .any(|r| matches!(r.action, Action::Write(..))),
        "cancelled sleep timer must not send Power(false)"
    );

    // Now set a 60-second timer and let it expire.
    tx.send(Request::SetSleepTimer(Some(60))).await.unwrap();
    wait(|v| v.sleep_active).await;
    tokio::time::advance(Duration::from_secs(61)).await;
    wait(|v| !v.sleep_active).await;

    tx.send(Request::Stop).await.unwrap();
    wait(|v| v.state == State::Idle).await;
    drop(tx);
    task.await.unwrap();

    // Verify Power(false) frame (opcode 0x04 with off payload) was written.
    let writes: Vec<Vec<u8>> = trace
        .snapshot()
        .into_iter()
        .filter_map(|r| match r.action {
            Action::Write(_, bytes, _) => Some(bytes),
            _ => None,
        })
        .collect();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0][2], 0x04);
    assert_eq!(writes[0][3], 0x00);
}

#[tokio::test]
async fn ipc_toggle_and_status_use_reported_hardware_state() {
    use lumalink::protocol::lednetwf::{
        NOTIFY_CHAR, SERVICE as WF_SERVICE, WRITE_CHAR as WF_WRITE,
    };

    struct LednetBackend {
        trace: Trace,
        notif: Vec<u8>,
    }

    impl Backend for LednetBackend {
        type Device = MockLink;
        async fn search(&mut self, cancel: impl Future<Output = ()>) -> Result<Vec<Candidate>> {
            let c = groups::tests::lamp("wf-1", "LEDnetWF010033C5C1F6");
            let mut scanner = MockScanner::new(self.trace.clone(), [(Duration::ZERO, Ok(c))]);
            scan::collect(&mut scanner, cancel).await
        }
        async fn prepare(&self, c: &Candidate) -> Result<(MockLink, impl Future<Output = ()>)> {
            let gatt = vec![Service {
                uuid: WF_SERVICE,
                characteristics: vec![
                    Characteristic {
                        uuid: WF_WRITE,
                        notify: false,
                        write: true,
                        write_without_response: true,
                    },
                    Characteristic {
                        uuid: NOTIFY_CHAR,
                        notify: true,
                        write: false,
                        write_without_response: false,
                    },
                ],
            }];
            let steps = [
                Phase::Connect,
                Phase::Discover,
                Phase::Subscribe,
                Phase::Write,
                Phase::Disconnect,
            ]
            .into_iter()
            .map(|p| Step(p, Duration::ZERO, Ok(())));
            let mut link = MockLink::new(self.trace.clone(), c.binding.clone(), gatt, steps);
            link.notifications
                .push_back((Duration::from_millis(5), self.notif.clone()));
            Ok((link, pending()))
        }
    }

    // Hardware reports power ON (#FF8040).
    let mut raw = [
        0x81, 0x33, 0x23, 0x61, 0x00, 0x10, 0xFF, 0x80, 0x40, 0x00, 0x01, 0x00, 0x00, 0x00,
    ];
    raw[13] = raw[..13].iter().fold(0u8, |a, &b| a.wrapping_add(b));
    let mut wrapped = vec![0x00, 0x01, 0x80, 0x00, 0x00, 14, 15, 0x0B];
    wrapped.extend_from_slice(&raw);

    let trace = Trace::new();
    let (tx, rx) = mpsc::channel(16);
    let (vtx, mut vrx) = mpsc::unbounded_channel();
    let task = tokio::spawn(run(
        LednetBackend {
            trace: trace.clone(),
            notif: wrapped,
        },
        rx,
        move |v| {
            let _ = vtx.send(v);
        },
    ));
    let mut wait = async |cond: fn(&View) -> bool| {
        while let Some(v) = vrx.recv().await {
            if cond(&v) {
                return v;
            }
        }
        panic!("view closed");
    };

    tx.send(Request::Scan).await.unwrap();
    wait(|v| v.state == State::Idle && !v.devices.is_empty()).await;
    let id = config::fresh_id();
    tx.send(Request::Connect(0, id)).await.unwrap();
    let view = wait(|v| v.reported.is_some()).await;
    assert!(view.can_query_state);
    assert_eq!(view.reported.unwrap().power, Some(true));

    // IPC Status exposes the reported hardware state.
    let (st_tx, st_rx) = tokio::sync::oneshot::channel();
    tx.send(Request::Ipc(crate::control::IpcCommand::Status, st_tx))
        .await
        .unwrap();
    let st_resp = st_rx.await.unwrap();
    match st_resp {
        crate::ipc::IpcResponse::Ok {
            data: Some(val), ..
        } => {
            assert_eq!(val["reported"][0]["power"], true);
            assert_eq!(val["reported"][0]["mode"]["hex"], "#FF8040");
        }
        other => panic!("unexpected status response: {other:?}"),
    }

    // IPC Toggle with default_on=true sees hardware power=true and therefore sends power OFF!
    let cand = groups::tests::lamp("wf-1", "LEDnetWF010033C5C1F6");
    let target = groups::Target {
        id,
        candidate: Some(cand.clone()),
        profile: lumalink::protocol::lednetwf::profile("LEDnetWF010033C5C1F6"),
        label: "WF".into(),
    };
    let (tg_tx, tg_rx) = tokio::sync::oneshot::channel();
    tx.send(Request::Ipc(
        crate::control::IpcCommand::Toggle {
            targets: vec![(id, Some(target), Some(cand.binding))],
            default_on: true,
        },
        tg_tx,
    ))
    .await
    .unwrap();
    let tg_resp = tg_rx.await.unwrap();
    match tg_resp {
        crate::ipc::IpcResponse::Ok {
            data: Some(val), ..
        } => {
            assert_eq!(val["power"], false);
        }
        other => panic!("unexpected toggle response: {other:?}"),
    }

    tokio::time::sleep(Duration::from_millis(30)).await;
    tx.send(Request::Stop).await.unwrap();
    wait(|v| v.state == State::Idle).await;
    drop(tx);
    task.await.unwrap();

    // Verify compact Power(false) frame [71, 24, 0F, A4] was sent.
    let writes: Vec<Vec<u8>> = trace
        .snapshot()
        .into_iter()
        .filter_map(|r| match r.action {
            Action::Write(_, bytes, _) => Some(bytes),
            _ => None,
        })
        .collect();
    assert_eq!(writes.len(), 1);
    assert_eq!(&writes[0][8..], &[0x71, 0x24, 0x0F, 0xA4]);
}
mod local_scenes;
