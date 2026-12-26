// SPDX-License-Identifier: GPL-3.0-only

mod local;
use crate::{
    MainWindow,
    config::{self, Config, Store, Theme},
    control, groups,
};
pub use local::bind_scenes;
use lumalink::{
    model::{Candidate, DeviceId, Rgb},
    protocol,
    transport::ble::AdapterInfo,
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
    editor: local::Editor,
    data: Config,
    rows: Vec<groups::Target>,
    selection: groups::Selection,
    reports: Vec<control::Report>,
    scan: Arc<Vec<Candidate>>,
    adapters: Vec<AdapterInfo>,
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

pub struct IpcResolvedTarget {
    pub id: DeviceId,
    pub alias: String,
    pub target: Option<groups::Target>,
    pub binding: Option<lumalink::model::Binding>,
    pub profile: Option<lumalink::model::Profile>,
}

impl Library {
    pub fn preferred_adapter(&self) -> Option<String> {
        self.data.settings.adapter.clone()
    }

    pub fn minimize_to_tray(&self) -> bool {
        self.data.settings.minimize_to_tray
    }

    pub fn scene_names(&self) -> Vec<String> {
        self.data.scenes.iter().map(|s| s.name.clone()).collect()
    }

    pub fn prepare_scene_by_name(&self, name: &str) -> Result<Vec<crate::scenes::Play>, String> {
        let want = name.trim().to_lowercase();
        let scene = self
            .data
            .scenes
            .iter()
            .find(|s| s.name.trim().to_lowercase() == want)
            .ok_or_else(|| format!("Saved scene '{name}' not found."))?;
        Ok(crate::scenes::prepare(&self.data, &self.rows, scene))
    }

    pub fn resolve_ipc_targets(
        &self,
        selector: &crate::ipc::IpcTarget,
    ) -> Result<Vec<IpcResolvedTarget>, String> {
        let ids: Vec<DeviceId> = match selector {
            crate::ipc::IpcTarget::Device(name) => {
                let want = name.trim().to_lowercase();
                let dev = self
                    .data
                    .devices
                    .iter()
                    .find(|d| d.alias.trim().to_lowercase() == want)
                    .ok_or_else(|| format!("Saved device '{name}' not found."))?;
                vec![dev.id()]
            }
            crate::ipc::IpcTarget::Group(name) => {
                let want = name.trim().to_lowercase();
                let group = self
                    .data
                    .groups
                    .iter()
                    .find(|g| g.name.trim().to_lowercase() == want)
                    .ok_or_else(|| format!("Saved group '{name}' not found."))?;
                group.members().iter().map(|e| e.device).collect()
            }
            crate::ipc::IpcTarget::All => {
                if self.data.devices.is_empty() {
                    return Err("No saved devices in configuration.".into());
                }
                self.data.devices.iter().map(|d| d.id()).collect()
            }
        };
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let dev = self
                .data
                .devices
                .iter()
                .find(|d| d.id() == id)
                .ok_or_else(|| "Referenced device missing from configuration.".to_string())?;
            let target = self.rows.iter().find(|r| r.id == id).cloned();
            let profile = target.as_ref().and_then(|t| t.profile.clone()).or_else(|| {
                let ble_name = dev.last_ble_name.as_deref()?;
                match dev.profile_hint.as_ref() {
                    Some(hint) => lumalink::protocol::profile_for(hint.driver, ble_name),
                    None => lumalink::protocol::profile(ble_name),
                }
            });
            out.push(IpcResolvedTarget {
                id,
                alias: dev.alias.clone(),
                target,
                binding: dev.binding.clone(),
                profile,
            });
        }
        Ok(out)
    }

    pub fn set_minimize_to_tray(&mut self, ui: &MainWindow, enabled: bool) {
        self.data.settings.minimize_to_tray = enabled;
        if !ui.get_read_only() {
            self.save(ui);
        }
    }

    pub fn set_autostart(&mut self, ui: &MainWindow, enabled: bool) {
        self.data.settings.autostart = enabled;
        ui.set_autostart(enabled);
        if !ui.get_read_only() {
            self.save(ui);
        }
    }

    pub fn set_lock_hook(&mut self, ui: &MainWindow, index: i32) {
        self.data.settings.desktop_hooks.on_lock = hook_from_index(index);
        ui.set_lock_hook_index(index);
        if !ui.get_read_only() {
            self.save(ui);
        }
    }

    pub fn set_suspend_hook(&mut self, ui: &MainWindow, index: i32) {
        self.data.settings.desktop_hooks.on_suspend = hook_from_index(index);
        ui.set_suspend_hook_index(index);
        if !ui.get_read_only() {
            self.save(ui);
        }
    }

    pub fn automation_snapshot(
        &self,
    ) -> (
        config::DesktopHooks,
        Vec<config::ScheduleRule>,
        Option<config::Location>,
    ) {
        (
            self.data.settings.desktop_hooks.clone(),
            self.data.settings.schedules.clone(),
            self.data.settings.location,
        )
    }

    pub fn prepare_automation_action(
        &self,
        action: config::AutomationAction,
    ) -> Option<Vec<crate::scenes::Play>> {
        match action {
            config::AutomationAction::PowerAll { on } => {
                if self.data.devices.is_empty() {
                    return None;
                }
                let look = lumalink::model::Look {
                    power: Some(on),
                    ..Default::default()
                };
                let plays: Vec<_> = self
                    .data
                    .devices
                    .iter()
                    .map(|dev| {
                        let target = self.rows.iter().find(|r| r.id == dev.id()).cloned();
                        crate::scenes::Play::new(dev.id(), target, dev.binding.clone(), look)
                    })
                    .collect();
                Some(plays)
            }
            config::AutomationAction::Scene { id } => {
                let scene = self.data.scenes.iter().find(|s| s.id == id)?;
                Some(crate::scenes::prepare(&self.data, &self.rows, scene))
            }
        }
    }

    pub fn apply_language(&mut self, ui: &MainWindow, index: i32) {
        let language = crate::i18n::Language::from_index(index);
        language.apply(ui);
        crate::panel::document_labels(ui);
        self.render_adapters(ui);
        self.device_labels(ui);
        // Keep the current selection, draft, effect filter and active sessions intact.
        let translated_rows = groups::roster(&self.data, &self.scan);
        for (row, translated) in self.rows.iter_mut().zip(translated_rows) {
            row.label = translated.label;
        }
        Library::target_summary(ui, &self.targets());
        self.render_reports(ui);
        self.editor.preview(ui, &self.data);
        self.render_playback(ui);
        if !ui.get_read_only() && self.data.settings.language != language {
            self.data.settings.language = language;
            self.save(ui);
        }
    }

    pub fn import_from_path(&mut self, ui: &MainWindow, path: &str) -> bool {
        if ui.get_read_only() || !ui.get_idle() {
            return false;
        }
        let target = PathBuf::from(path.trim());
        if target.as_os_str().is_empty() {
            return false;
        }
        let imported = std::fs::read(&target).and_then(|bytes| Config::import_json(&bytes));
        match imported {
            Ok(config) => {
                self.data = config;
                self.data.settings.language.apply(ui);
                ui.set_theme_index(self.data.settings.theme as i32);
                ui.set_live_control(self.data.settings.live_control);
                ui.set_minimize_to_tray(self.data.settings.minimize_to_tray);
                ui.set_autostart(self.data.settings.autostart);
                ui.set_lock_hook_index(hook_to_index(self.data.settings.desktop_hooks.on_lock));
                ui.set_suspend_hook_index(hook_to_index(
                    self.data.settings.desktop_hooks.on_suspend,
                ));
                crate::panel::document_labels(ui);
                self.render_recent(ui);
                self.render_adapters(ui);
                let data = self.data.clone();
                self.editor.load(ui, &data, 0);
                self.refresh(ui);
                self.rebuild(ui);
                self.save(ui);
                ui.set_notice(
                    tr_format!("Zaimportowano konfigurację.", "Configuration imported.").into(),
                );
                true
            }
            Err(e) => {
                ui.set_notice(tr_format!("Błąd importu. {e}", "Import failed. {e}").into());
                false
            }
        }
    }

    pub fn remember_recent_color(&mut self, ui: &MainWindow, rgb: Rgb) {
        let changed = self.data.push_recent_color(rgb);
        self.render_recent(ui);
        if changed && !ui.get_read_only() {
            self.save(ui);
        }
    }

    fn render_recent(&self, ui: &MainWindow) {
        let colors: Vec<_> = self
            .data
            .settings
            .recent_colors
            .iter()
            .map(|c| slint::Color::from_rgb_u8(c.red, c.green, c.blue))
            .collect();
        ui.set_recent(ModelRc::from(colors.as_slice()));
    }

    pub fn saved_target(
        &self,
        ui: &MainWindow,
    ) -> Option<(groups::Target, lumalink::model::Binding)> {
        let idx = usize::try_from(ui.get_saved_index()).ok()?;
        let record = self.data.devices.get(idx)?;
        let binding = record.binding.clone()?;
        let profile = record
            .last_ble_name
            .as_deref()
            .and_then(|name| match record.profile_hint.as_ref() {
                Some(hint) => protocol::profile_for(hint.driver, name),
                None => protocol::profile(name),
            })
            .filter(|p| {
                record
                    .profile_hint
                    .as_ref()
                    .is_none_or(|hint| *hint == p.key)
            })?;
        Some((
            groups::Target {
                id: record.id(),
                candidate: None,
                profile: Some(profile),
                label: format!("{} · {}", record.alias, binding.peripheral),
            },
            binding,
        ))
    }

    pub fn set_adapters(&mut self, ui: &MainWindow, adapters: Vec<AdapterInfo>) {
        self.adapters = adapters;
        self.render_adapters(ui);
    }

    pub fn choose_adapter(&mut self, ui: &MainWindow, index: i32) -> Option<String> {
        let next = if index <= 0 {
            None
        } else {
            self.adapters
                .get((index - 1) as usize)
                .map(|a| a.id.clone())
                .or_else(|| self.data.settings.adapter.clone())
        };
        if !ui.get_read_only() && self.data.settings.adapter != next {
            self.data.settings.adapter = next.clone();
            self.save(ui);
        } else {
            self.data.settings.adapter = next.clone();
        }
        self.render_adapters(ui);
        next
    }

    fn render_adapters(&self, ui: &MainWindow) {
        let mut labels = vec![
            crate::i18n::text(
                "Automatyczny (pierwszy aktywny)",
                "Automatic (first powered)",
            )
            .to_string(),
        ];
        let mut selected_idx = 0i32;
        for (i, adapter) in self.adapters.iter().enumerate() {
            labels.push(adapter.label.clone());
            if self.data.settings.adapter.as_deref() == Some(adapter.id.as_str()) {
                selected_idx = (i + 1) as i32;
            }
        }
        if selected_idx == 0
            && let Some(saved) = &self.data.settings.adapter
        {
            selected_idx = labels.len() as i32;
            labels.push(tr_format!("{saved} · niedostępny", "{saved} · unavailable"));
        }
        ui.set_adapters(model(labels.into_iter()));
        ui.set_adapter_index(selected_idx);
    }

    pub fn render_playback(&mut self, ui: &MainWindow) {
        self.editor.results(ui, &self.data);
    }
    fn rebuild(&mut self, ui: &MainWindow) {
        let mut rows = groups::roster(&self.data, &self.scan);
        // Keep transient IDs when another group is edited during this scan.
        for row in &mut rows {
            if !self.data.devices.iter().any(|d| d.id() == row.id)
                && let Some(previous) = self.rows.iter().find(|r| r.candidate == row.candidate)
                && !self.data.devices.iter().any(|d| d.id() == previous.id)
            {
                row.id = previous.id;
            }
        }
        self.rows = rows;
        self.editor.preview(ui, &self.data);
        self.selection
            .ids
            .retain(|id| self.rows.iter().any(|r| r.id == *id));
        ui.set_groups(model(
            self.data
                .groups
                .iter()
                .map(|g| format!("{} · {}", g.name, g.members().len())),
        ));
        self.render_selection(ui);
    }

    pub fn targets(&self) -> Vec<groups::Target> {
        self.selection
            .ids
            .iter()
            .filter_map(|id| self.rows.iter().find(|r| r.id == *id).cloned())
            .collect()
    }

    pub fn selected_ids(&self) -> Vec<DeviceId> {
        self.selection
            .ids
            .iter()
            .copied()
            .filter(|id| self.reports.is_empty() || self.reports.iter().any(|r| r.id == *id))
            .collect()
    }

    fn target_summary(ui: &MainWindow, selected: &[groups::Target]) {
        ui.set_target_summary(
            selected
                .iter()
                .map(|t| t.label.as_str())
                .collect::<Vec<_>>()
                .join("  •  ")
                .into(),
        );
    }

    fn render_selection(&self, ui: &MainWindow) {
        let selected = self.targets();
        ui.set_target_count(selected.len() as i32);
        Self::target_summary(ui, &selected);
        ui.set_can_join(
            selected.iter().any(|t| t.candidate.is_some())
                && selected.iter().all(|t| t.profile.is_some()),
        );
        if ui.get_multi() {
            crate::panel::capabilities(ui, groups::common(&selected));
        }
        self.render_reports(ui);
    }

    pub fn reports(&mut self, ui: &MainWindow, reports: Vec<control::Report>) {
        if self.reports.is_empty() && reports.is_empty() {
            return;
        }
        self.reports = reports;
        self.render_reports(ui);
    }

    fn render_reports(&self, ui: &MainWindow) {
        let active = |id| self.reports.iter().position(|r| r.id == id);
        let mut rows = Vec::new();
        for row in &self.rows {
            let i = active(row.id);
            let detail = i
                .map(|i| format!("{} · {}", i + 1, self.reports[i].message))
                .unwrap_or_default();
            rows.push(crate::DeviceRow {
                label: row.label.clone().into(),
                selected: self.selection.ids.contains(&row.id),
                available: self.reports.is_empty() || i.is_some(),
                detail: detail.into(),
            });
        }
        ui.set_rows(ModelRc::from(rows.as_slice()));
        let values: Vec<_> = self
            .reports
            .iter()
            .filter(|r| self.selection.ids.contains(&r.id))
            .map(|r| &r.values)
            .collect();
        ui.set_differences(groups::Values::differences(&values).into());
        ui.set_group_status(
            self.reports
                .iter()
                .enumerate()
                .map(|(i, r)| format!("{} · {}", i + 1, r.message))
                .collect::<Vec<_>>()
                .join("\n")
                .into(),
        );
    }

    fn pick(&mut self, ui: &MainWindow, index: usize, toggle: bool, range: bool) {
        if !self.reports.is_empty()
            && !self
                .reports
                .iter()
                .any(|r| self.rows.get(index).is_some_and(|t| t.id == r.id))
        {
            return;
        }
        self.selection.pick(&self.rows, index, toggle, range);
        if !self.reports.is_empty() {
            self.selection
                .ids
                .retain(|id| self.reports.iter().any(|r| r.id == *id));
        }
        self.render_selection(ui);
    }

    fn group_action(&mut self, ui: &MainWindow, action: crate::GroupAction) -> io::Result<()> {
        use crate::GroupAction::*;
        let i = ui.get_group_index() as usize;
        let current = self.data.groups.get(i);
        match action {
            Clear => self.selection = Default::default(),
            Load | Add => {
                let Some(group) = current else { return Ok(()) };
                if action == Load {
                    self.selection = Default::default();
                }
                self.selection.add(group.members().iter().map(|e| e.device));
                if !self.reports.is_empty() {
                    self.selection
                        .ids
                        .retain(|id| self.reports.iter().any(|r| r.id == *id));
                }
                ui.set_group_name(group.name.clone().into());
            }
            Create | Update | Delete => {
                if !ui.get_idle() || ui.get_read_only() {
                    return Ok(());
                }
                if action == Delete {
                    if current.is_none() {
                        return Ok(());
                    }
                    self.data.groups.remove(i);
                    ui.set_group_name("".into());
                } else {
                    let replace = if action == Update {
                        Some(
                            current
                                .ok_or_else(|| {
                                    io::Error::other(crate::i18n::text(
                                        "Wybierz grupę.",
                                        "Select a group.",
                                    ))
                                })?
                                .id,
                        )
                    } else {
                        None
                    };
                    let targets = self.targets();
                    groups::save(&mut self.data, &targets, &ui.get_group_name(), replace)?;
                }
                self.refresh(ui);
                self.rebuild(ui);
                ui.set_group_index(if action == Create {
                    self.data.groups.len() as i32 - 1
                } else if action == Update {
                    i as i32
                } else {
                    0
                });
                self.save(ui);
            }
        }
        self.render_selection(ui);
        Ok(())
    }

    pub fn identity(&self, index: usize) -> Option<DeviceId> {
        let c = self.scan.get(index)?;
        match self.data.known(c) {
            Some(d)
                if d.profile_hint
                    .as_ref()
                    .is_some_and(|k| protocol::identify(c).unwrap().profile.key != *k) =>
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
        self.rows.clear();
        self.scan = scan;
        self.refresh(ui);
        self.rebuild(ui);
    }

    fn device_labels(&self, ui: &MainWindow) {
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
                .map_or(crate::i18n::text("bez powiązania", "unbound"), |b| {
                    b.peripheral.as_str()
                });
            format!("{} · {locator}", d.alias)
        })));
    }

    fn refresh(&self, ui: &MainWindow) {
        self.device_labels(ui);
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
        let found = self
            .scan
            .get(index)
            .and_then(|c| protocol::identify(c).ok());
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
        let saved_profile = record.and_then(|d| {
            let name = d.last_ble_name.as_deref()?;
            match d.profile_hint.as_ref() {
                Some(hint) => protocol::profile_for(hint.driver, name),
                None => protocol::profile(name),
            }
        });
        let bound = record.is_some_and(|d| d.binding.is_some()) && saved_profile.is_some();
        ui.set_saved_bound(bound);
        ui.set_deleting_device(false);
        ui.set_delete_warning(SharedString::default());
        ui.set_matched(matched.is_some());
        ui.set_chosen(record.is_none() || matched.is_some());
        ui.set_selection(matched.unwrap_or(0) as i32);
        if ui.get_chosen() {
            self.set_profile(ui, matched.unwrap_or(0));
        } else if bound {
            crate::panel::profile(ui, saved_profile.as_ref());
        } else {
            crate::panel::profile(ui, None);
        }
    }

    fn save(&self, ui: &MainWindow) {
        let rev = ui.get_revision().wrapping_add(1);
        ui.set_revision(rev);
        ui.set_save_error(false);
        ui.set_notice(crate::i18n::text("Zapisywanie…", "Saving…").into());
        if self.tx.send(Some((rev, self.data.clone()))).is_err() {
            ui.set_notice(
                crate::i18n::text("Zapis jest niedostępny.", "Saving unavailable.").into(),
            );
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
            .map_err(|_| {
                PlatformError::Other(
                    crate::i18n::text("Błąd wątku zapisu", "Save worker failed").into(),
                )
            })?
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
            ui.set_notice(tr_format!("Tylko odczyt. {e}", "Read only. {e}").into());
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
                let error = result
                    .as_ref()
                    .err()
                    .map(|e| tr_format!("Nie zapisano. {e}", "Save failed. {e}"));
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    if ui.get_revision() == rev {
                        ui.set_save_error(error.is_some());
                        ui.set_notice(
                            error
                                .unwrap_or_else(|| crate::i18n::text("Zapisano.", "Saved.").into())
                                .into(),
                        );
                    }
                });
            })
        })
        .map_err(|e| PlatformError::Other(e.to_string()))?;
    data.settings.language.apply(ui);
    ui.set_theme_index(data.settings.theme as i32);
    ui.set_live_control(data.settings.live_control);
    ui.set_minimize_to_tray(data.settings.minimize_to_tray);
    ui.set_autostart(data.settings.autostart);
    ui.set_lock_hook_index(hook_to_index(data.settings.desktop_hooks.on_lock));
    ui.set_suspend_hook_index(hook_to_index(data.settings.desktop_hooks.on_suspend));
    ui.set_backup_path(
        config::default_backup_path()
            .to_string_lossy()
            .into_owned()
            .into(),
    );
    let mut library = Library {
        editor: Default::default(),
        rows: vec![],
        reports: vec![],
        selection: Default::default(),
        data,
        scan: Arc::default(),
        adapters: vec![],
        tx: tx.clone(),
    };
    library.render_recent(ui);
    library.render_adapters(ui);
    library.editor.load(ui, &library.data, 0);
    library.refresh(ui);
    library.rebuild(ui);
    if migrate {
        library.save(ui);
    }
    let library = Arc::new(Mutex::new(library));
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_toggle_multi(move || {
        let ui = weak.unwrap();
        let lib = shared.lock().unwrap();
        if ui.get_multi() {
            lib.render_selection(&ui);
        } else {
            lib.select(&ui, ui.get_saved_index() as usize);
        }
    });
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_pick_target(move |i, toggle, range| {
        shared
            .lock()
            .unwrap()
            .pick(&weak.unwrap(), i as usize, toggle, range);
    });
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_group_action(move |action| {
        let ui = weak.unwrap();
        if let Err(e) = shared.lock().unwrap().group_action(&ui, action) {
            ui.set_notice(e.to_string().into());
        }
    });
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
                lib.rebuild(&ui);
                lib.save(&ui);
            }
            Err(e) => ui.set_notice(e.to_string().into()),
        }
    });
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_change_language(move |index| {
        let ui = weak.unwrap();
        shared.lock().unwrap().apply_language(&ui, index);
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
            3 => Theme::Oled,
            _ => Theme::System,
        };
        lib.save(&ui);
    });
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_toggle_live(move |enabled| {
        let ui = weak.unwrap();
        let mut lib = shared.lock().unwrap();
        lib.data.settings.live_control = enabled;
        if !ui.get_read_only() {
            lib.save(&ui);
        }
    });
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_forget_saved(move || {
        let ui = weak.unwrap();
        if ui.get_read_only() || !ui.get_idle() {
            return;
        }
        let mut lib = shared.lock().unwrap();
        let Ok(idx) = usize::try_from(ui.get_saved_index()) else {
            return;
        };
        let Some(record) = lib.data.devices.get(idx) else {
            return;
        };
        let id = record.id();
        if !ui.get_deleting_device() {
            let (g, s) = lib.data.device_usage(id);
            let warn = if g == 0 && s == 0 {
                crate::i18n::text(
                    "Usunąć wybrane zapisane urządzenie?",
                    "Delete the selected saved device?",
                )
                .to_string()
            } else {
                tr_format!(
                    "Usunąć urządzenie? Zostanie też usunięte z grup: {g} i scen: {s}.",
                    "Delete device? It will also be removed from {g} group(s) and {s} scene(s)."
                )
            };
            ui.set_delete_warning(warn.into());
            ui.set_deleting_device(true);
            return;
        }
        ui.set_deleting_device(false);
        ui.set_delete_warning(SharedString::default());
        match lib.data.forget(id) {
            Ok(()) => {
                lib.refresh(&ui);
                lib.rebuild(&ui);
                let data = lib.data.clone();
                lib.editor.load(&ui, &data, 0);
                lib.save(&ui);
            }
            Err(e) => ui.set_notice(e.to_string().into()),
        }
    });
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_export_config(move |path, strip_bindings| {
        let ui = weak.unwrap();
        let target = PathBuf::from(path.trim());
        if target.as_os_str().is_empty() {
            return;
        }
        let lib = shared.lock().unwrap();
        let result = lib.data.export_json(strip_bindings).and_then(|json| {
            if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&target, json)
        });
        match result {
            Ok(()) => ui.set_notice(
                tr_format!("Wyeksportowano konfigurację.", "Configuration exported.").into(),
            ),
            Err(e) => ui.set_notice(tr_format!("Błąd eksportu. {e}", "Export failed. {e}").into()),
        }
    });
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_import_config(move |path| {
        let ui = weak.unwrap();
        shared.lock().unwrap().import_from_path(&ui, &path);
    });
    let shared = library.clone();
    let weak = ui.as_weak();
    ui.on_retry_save(move || shared.lock().unwrap().save(&weak.unwrap()));
    Ok((library, Writer { tx, worker }))
}

fn hook_to_index(action: Option<config::AutomationAction>) -> i32 {
    match action {
        Some(config::AutomationAction::PowerAll { on: false }) => 1,
        Some(config::AutomationAction::PowerAll { on: true }) => 2,
        _ => 0,
    }
}

fn hook_from_index(index: i32) -> Option<config::AutomationAction> {
    match index {
        1 => Some(config::AutomationAction::PowerAll { on: false }),
        2 => Some(config::AutomationAction::PowerAll { on: true }),
        _ => None,
    }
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
