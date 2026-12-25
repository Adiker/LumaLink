// SPDX-License-Identifier: GPL-3.0-only

//! Optional release measurement driver. Commands cross the Slint event loop.
//! The normal application never starts this driver.
use super::*;
use control::{Backend, Bluetooth};
use lumalink::{
    app::session::WRITE_COUNT,
    model::{
        Binding, Candidate, Observation, OperationError as Error,
        gatt::{Attribute, Characteristic, Service, WriteMode},
    },
    protocol::fff0::{SERVICE, WRITE_CHAR},
    transport::{
        api::{Link, Result},
        ble::BleLink,
    },
};
use slint::Model;
use std::{
    future::pending,
    io::BufRead,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

pub static WAKES: AtomicUsize = AtomicUsize::new(0);
static WORKERS: AtomicUsize = AtomicUsize::new(0);
static QUEUED: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static ATTEMPTS: AtomicUsize = AtomicUsize::new(0);
static SCANS: AtomicUsize = AtomicUsize::new(0);

pub fn observe(workers: usize, queued: usize) {
    WORKERS.store(workers, Relaxed);
    QUEUED.store(queued, Relaxed);
    PEAK.fetch_max(queued, Relaxed);
}

struct Sim {
    count: usize,
    fault: String,
}
struct Lamp(Binding, bool, bool);

impl Backend for Sim {
    type Device = Lamp;
    async fn search(&mut self, _: impl Future<Output = ()>) -> Result<Vec<Candidate>> {
        SCANS.fetch_add(1, Relaxed);
        self.locate().await
    }
    async fn locate(&self) -> Result<Vec<Candidate>> {
        if self.fault == "adapter" {
            return Err(Error::AdapterUnavailable);
        }
        Ok((0..self.count)
            .map(|i| Candidate {
                binding: Binding {
                    adapter: "sim".into(),
                    peripheral: i.to_string(),
                },
                local_name: Some(format!("MELK-X{i}")),
                system_name: None,
                services: Default::default(),
                service_data: Default::default(),
                manufacturer_data: Default::default(),
                rssi: Some(-60),
                source: Observation::Advertisement,
            })
            .collect())
    }
    async fn prepare(&self, c: &Candidate) -> Result<(Lamp, impl Future<Output = ()>)> {
        ATTEMPTS.fetch_add(1, Relaxed);
        Ok((
            Lamp(
                c.binding.clone(),
                self.fault == "timeout",
                self.fault == "loss",
            ),
            pending(),
        ))
    }
}

impl Link for Lamp {
    fn binding(&self) -> &Binding {
        &self.0
    }
    async fn connect(&mut self) -> Result<()> {
        if self.1 { pending().await } else { Ok(()) }
    }
    async fn discover(&mut self) -> Result<Vec<Service>> {
        Ok(vec![Service {
            uuid: SERVICE,
            characteristics: vec![Characteristic {
                uuid: WRITE_CHAR,
                notify: false,
                write: false,
                write_without_response: true,
            }],
        }])
    }
    async fn write(&mut self, _: Attribute, bytes: &[u8], _: WriteMode) -> Result<()> {
        if self.2 && bytes[2] == 1 {
            return Err(Error::Disconnected);
        }
        Ok(())
    }
    async fn subscribe(&mut self, _: Attribute) -> Result<()> {
        unreachable!()
    }
    async fn next_notification(&mut self) -> Result<Option<(Attribute, Vec<u8>)>> {
        pending().await
    }
    async fn disconnect(&mut self) -> Result<()> {
        Ok(())
    }
}

// Real hardware requires an explicit binding. Never fall back to another lamp.
struct Physical(Bluetooth, Binding);
impl Physical {
    fn matches(&self, c: &Candidate) -> bool {
        c.binding == self.1
            && c.local_name
                .as_deref()
                .is_some_and(|s| s.split_whitespace().eq(["MELK-OA21", "A1"]))
    }
}
impl Backend for Physical {
    type Device = BleLink;
    async fn search(&mut self, cancel: impl Future<Output = ()>) -> Result<Vec<Candidate>> {
        SCANS.fetch_add(1, Relaxed);
        let mut found = self.0.search(cancel).await?;
        found.retain(|c| self.matches(c));
        Ok(found)
    }
    async fn prepare(&self, c: &Candidate) -> Result<(BleLink, impl Future<Output = ()>)> {
        if !self.matches(c) {
            return Err(Error::NeedsRebinding);
        }
        ATTEMPTS.fetch_add(1, Relaxed);
        self.0.prepare(c).await
    }
}

pub fn start(ui: &MainWindow) -> std::result::Result<(), slint::PlatformError> {
    let path = Ok(std::path::PathBuf::from(
        std::env::var_os("BUDGET_CONFIG").expect("isolated config"),
    ));
    if let Ok(value) = std::env::var("BUDGET_OA21") {
        return run_window(
            ui,
            Physical(
                Bluetooth::default(),
                serde_json::from_str(&value).expect("binding"),
            ),
            path,
        );
    }
    let count = std::env::var("BUDGET_COUNT").unwrap().parse().unwrap();
    run_window(
        ui,
        Sim {
            count,
            fault: std::env::var("BUDGET_FAULT").unwrap_or_default(),
        },
        path,
    )
}

pub fn listen(ui: &MainWindow, runtime: tokio::runtime::Handle, tx: mpsc::WeakSender<Request>) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        for line in std::io::stdin()
            .lock()
            .lines()
            .map_while(std::result::Result::ok)
        {
            let h = runtime.clone();
            let sender = tx.clone();
            let command = move |ui: MainWindow| {
                let (action, value) = line.split_once(' ').unwrap_or((&line, "0"));
                let i = value.parse::<i32>().unwrap();
                match action {
                    "scan" => ui.invoke_search(),
                    "connect" => {
                        if i > 1 {
                            ui.set_multi(true);
                            ui.invoke_toggle_multi();
                            for n in 0..i {
                                ui.invoke_pick_target(n, n > 0, false)
                            }
                        }
                        ui.invoke_connect_device(0)
                    }
                    "stop" => ui.invoke_stop(),
                    "power" => ui.invoke_power(i != 0),
                    "rgb" => {
                        ui.set_page(0);
                        ui.set_tab(0);
                        let v = i % 256;
                        ui.invoke_pick(slint::Color::from_rgb_u8(v as u8, 96, (255 - v) as u8));
                        ui.invoke_send_rgb(v, 96, 255 - v);
                    }
                    "light" => {
                        ui.set_light(i as f32);
                        ui.invoke_brightness(i)
                    }
                    "effect" => {
                        ui.set_tab(2);
                        ui.set_effect_index(i);
                        ui.invoke_adjust(Adjustment::Effect, 0)
                    }
                    "scene" => {
                        ui.set_page(4);
                        ui.invoke_scene_action(SceneAction::Load, i);
                        ui.invoke_scene_action(SceneAction::Play, i)
                    }
                    "home" => {
                        ui.set_page(0);
                        ui.set_tab(0)
                    }
                    "min" => ui.window().set_minimized(true),
                    "stat" => {
                        let size = ui.window().size();
                        println!(
                            "{}",
                            serde_json::json!({
                                "width":size.width,"height":size.height,"min":ui.window().is_minimized(),
                                "idle":ui.get_idle(),"ready":ui.get_ready(),"devices":ui.get_devices().row_count(),
                                "scans":SCANS.load(Relaxed),"attempts":ATTEMPTS.load(Relaxed),
                                "writes":WRITE_COUNT.load(Relaxed),"workers":WORKERS.load(Relaxed),
                                "wakes":WAKES.load(Relaxed),"tasks":h.metrics().num_alive_tasks(),"queue":QUEUED.load(Relaxed),
                                "max_queue":PEAK.load(Relaxed),"requests":sender.upgrade().map(|s|s.max_capacity()-s.capacity()),
                                "status":ui.get_status().to_string()
                            })
                        )
                    }
                    _ => panic!("invalid benchmark action"),
                }
            };
            if weak.upgrade_in_event_loop(command).is_err() {
                return;
            }
        }
        let _ = slint::quit_event_loop();
    });
}
