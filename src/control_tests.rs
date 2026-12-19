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
                .contains(if valid { "Utracono" } else { "FFF3" })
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
                4 if ui.get_status().contains("RGB") => ui.invoke_brightness(25),
                5 if ui.get_status().contains("25%") => ui.invoke_power(false),
                6 if ui.get_status().contains("wyłączenia") => ui.invoke_stop(),
                8 if ui.get_ready() => {
                    assert!(ui.get_history().contains("Wysłano RGB"));
                    assert!(!ui.get_history().contains("Półka"));
                    assert!(!ui.get_history().contains("device-1"));
                    ui.invoke_change_theme(2);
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
    let (_, loaded) = config::Store::open(path).unwrap();
    assert_eq!(loaded.settings.theme, config::Theme::Dark);
    assert_eq!(loaded.devices[0].id(), id);
    assert_eq!(
        loaded.devices[0].binding.as_ref().unwrap().peripheral,
        "device-1"
    );
    assert_eq!(step.get(), 9, "{}", ui.get_status());
    verify(&trace);
}
