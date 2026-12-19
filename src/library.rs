// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    MainWindow,
    config::{self, Config, Store, Theme},
    control,
};
use lumalink::{
    model::{Candidate, DeviceId},
    protocol::fff0,
};
use slint::{ComponentHandle, ModelRc, PlatformError, SharedString};
use std::{
    io,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
};

pub type Shared = Arc<Mutex<Library>>;
type Job = Option<(i32, Config)>;
pub struct Library {
    data: Config,
    scan: Arc<Vec<Candidate>>,
    tx: mpsc::Sender<Job>,
}

fn model(strings: impl Iterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::from(
        strings
            .map(SharedString::from)
            .collect::<Vec<_>>()
            .as_slice(),
    )
}

impl Library {
    pub fn identity(&self, index: usize) -> Option<DeviceId> {
        let c = self.scan.get(index)?;
        match self.data.known(c) {
            Some(d)
                if d.profile_hint
                    .as_ref()
                    .is_some_and(|k| fff0::identify(c).unwrap().profile.key != *k) =>
            {
                None
            }
            Some(d) => Some(d.id()),
            None => Some(config::fresh_id()),
        }
    }

    pub fn scan(&mut self, ui: &MainWindow, scan: Arc<Vec<Candidate>>) {
        if Arc::ptr_eq(&scan, &self.scan) {
            return;
        }
        self.scan = scan;
        self.refresh(ui);
    }

    fn refresh(&self, ui: &MainWindow) {
        ui.set_devices(model(self.scan.iter().map(|c| {
            let label = control::label(c);
            match self.data.known(c) {
                Some(d) => format!("{} · {label}", d.alias),
                None => label,
            }
        })));
        ui.set_saved(model(self.data.devices.iter().map(|d| {
            let locator = d
                .binding
                .as_ref()
                .map_or("bez powiązania", |b| b.peripheral.as_str());
            format!("{} · {locator}", d.alias)
        })));
        let index = self
            .data
            .devices
            .iter()
            .position(|d| Some(d.id()) == self.data.settings.selected)
            .unwrap_or(0);
        ui.set_saved_index(index as i32);
        self.select(ui, index);
        ui.set_confirming(false);
    }

    pub fn set_profile(&self, ui: &MainWindow, index: usize) {
        let found = self.scan.get(index).and_then(|c| fff0::identify(c).ok());
        crate::panel::profile(ui, found.as_ref().map(|m| &m.profile));
    }

    fn select(&self, ui: &MainWindow, index: usize) {
        let record = self.data.devices.get(index);
        ui.set_alias(record.map_or_else(Default::default, |d| d.alias.clone().into()));
        let matched = record.and_then(|d| {
            self.scan
                .iter()
                .position(|c| d.binding.as_ref() == Some(&c.binding))
        });
        ui.set_matched(matched.is_some());
        ui.set_chosen(record.is_none() || matched.is_some());
        ui.set_selection(matched.unwrap_or(0) as i32);
        if ui.get_chosen() {
            self.set_profile(ui, matched.unwrap_or(0));
        } else {
            crate::panel::profile(ui, None);
        }
    }

    fn save(&self, ui: &MainWindow) {
        let rev = ui.get_revision().wrapping_add(1);
        ui.set_revision(rev);
        ui.set_save_error(false);
        ui.set_notice("Zapisywanie…".into());
        if self.tx.send(Some((rev, self.data.clone()))).is_err() {
            ui.set_notice("Zapis jest niedostępny.".into());
        }
    }
}

pub struct Writer {
    tx: mpsc::Sender<Job>,
    worker: thread::JoinHandle<io::Result<()>>,
}

impl Writer {
    pub fn finish(self) -> Result<(), PlatformError> {
        let _ = self.tx.send(None);
        self.worker
            .join()
            .map_err(|_| PlatformError::Other("Błąd wątku zapisu".into()))?
            .map_err(|e| PlatformError::Other(e.to_string()))
    }
}

fn write_loop(
    mut store: Store,
    rx: mpsc::Receiver<Job>,
    mut notify: impl FnMut(i32, &io::Result<()>),
) -> io::Result<()> {
    let mut result = Ok(());
    while let Ok(Some((mut rev, mut data))) = rx.recv() {
        let mut closing = false;
        while let Ok(next) = rx.try_recv() {
            match next {
                Some(job) => (rev, data) = job,
                None => {
                    closing = true;
                    break;
                }
            }
        }
        result = store.save(&data);
        notify(rev, &result);
        if closing {
            break;
        }
    }
    result
}

pub fn start(
    ui: &MainWindow,
    path: io::Result<PathBuf>,
) -> Result<(Shared, Writer), PlatformError> {
    let (tx, rx) = mpsc::channel();
    let opened = path.and_then(Store::open);
    let (store, data) = match opened {
        Ok((store, data)) => (Some(store), data),
        Err(e) => {
            ui.set_read_only(true);
            ui.set_notice(format!("Tylko odczyt. {e}").into());
            (None, Config::default())
        }
    };
    let migrate = store.as_ref().is_some_and(|s| s.migrate);
    let weak = ui.as_weak();
    let worker = thread::Builder::new()
        .name("lumalink-config".into())
        .spawn(move || {
            let Some(store) = store else { return Ok(()) };
            write_loop(store, rx, |rev, result| {
                let error = result.as_ref().err().map(|e| format!("Nie zapisano. {e}"));
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    if ui.get_revision() == rev {
                        ui.set_save_error(error.is_some());
                        ui.set_notice(error.unwrap_or_else(|| "Zapisano.".into()).into());
                    }
                });
            })
        })
        .map_err(|e| PlatformError::Other(e.to_string()))?;
    ui.set_theme_index(data.settings.theme as i32);
    let library = Library {
        data,
        scan: Arc::default(),
        tx: tx.clone(),
    };
    library.refresh(ui);
    if migrate {
        library.save(ui);
    }
    let library = Arc::new(Mutex::new(library));
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_choose_saved(move |i| {
        let ui = weak.unwrap();
        let mut lib = shared.lock().unwrap();
        let Some(record) = lib.data.devices.get(i as usize) else {
            return;
        };
        lib.data.settings.selected = Some(record.id());
        lib.select(&ui, i as usize);
        lib.save(&ui);
    });
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_remember(move |replace| {
        let ui = weak.unwrap();
        if ui.get_read_only() || !ui.get_idle() || !ui.get_chosen() {
            return;
        }
        let mut lib = shared.lock().unwrap();
        let Some(c) = lib.scan.get(ui.get_selection() as usize).cloned() else {
            return;
        };
        let id = if replace {
            let Some(d) = lib.data.devices.get(ui.get_saved_index() as usize) else {
                return;
            };
            if d.binding.as_ref() != Some(&c.binding) && !ui.get_confirming() {
                ui.set_confirming(true);
                return;
            }
            Some(d.id())
        } else {
            None
        };
        ui.set_confirming(false);
        match lib.data.remember(&c, &ui.get_alias(), id) {
            Ok(()) => {
                lib.refresh(&ui);
                lib.save(&ui);
            }
            Err(e) => ui.set_notice(e.to_string().into()),
        }
    });
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_change_theme(move |index| {
        let ui = weak.unwrap();
        if ui.get_read_only() {
            return;
        }
        let mut lib = shared.lock().unwrap();
        lib.data.settings.theme = match index {
            1 => Theme::Light,
            2 => Theme::Dark,
            _ => Theme::System,
        };
        lib.save(&ui);
    });
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_retry_save(move || shared.lock().unwrap().save(&weak.unwrap()));
    Ok((library, Writer { tx, worker }))
}

#[test]
fn queued_edits_are_coalesced_and_flushed_on_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let (store, mut data) = Store::open(path.clone()).unwrap();
    let (tx, rx) = mpsc::channel();
    tx.send(Some((1, data.clone()))).unwrap();
    data.settings.theme = Theme::Dark;
    tx.send(Some((2, data.clone()))).unwrap();
    tx.send(None).unwrap();
    let mut seen = vec![];
    write_loop(store, rx, |rev, result| {
        assert!(result.is_ok());
        seen.push(rev)
    })
    .unwrap();
    assert_eq!(seen, [2]);
    assert_eq!(Store::open(path).unwrap().1, data);
}
