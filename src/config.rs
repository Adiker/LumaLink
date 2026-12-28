// SPDX-License-Identifier: GPL-3.0-only

use lumalink::{
    model::{Candidate, DeviceId, DeviceRecord, Group, Output, Rgb, Scene, SceneId},
    protocol,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const VERSION: u64 = 5;

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
    Oled,
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn default_true() -> bool {
    true
}

fn all_days() -> u8 {
    0x7F
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AutomationAction {
    PowerAll { on: bool },
    Scene { id: SceneId },
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesktopHooks {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_lock: Option<AutomationAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_unlock: Option<AutomationAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_suspend: Option<AutomationAction>,
}

impl DesktopHooks {
    pub fn is_default(&self) -> bool {
        self.on_lock.is_none() && self.on_unlock.is_none() && self.on_suspend.is_none()
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Location {
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SolarEvent {
    Sunrise,
    Sunset,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ScheduleTrigger {
    FixedTime {
        hour: u8,
        minute: u8,
    },
    Solar {
        event: SolarEvent,
        #[serde(default)]
        offset_min: i16,
    },
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleRule {
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Bitmask: bit 0 = Mon .. bit 6 = Sun (`0x7F` = every day).
    #[serde(default = "all_days")]
    pub days: u8,
    pub trigger: ScheduleTrigger,
    pub action: AutomationAction,
}

#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub theme: Theme,
    #[serde(default)]
    pub language: crate::i18n::Language,
    pub selected: Option<DeviceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub live_control: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub minimize_to_tray: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub autostart: bool,
    #[serde(default, skip_serializing_if = "DesktopHooks::is_default")]
    pub desktop_hooks: DesktopHooks,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schedules: Vec<ScheduleRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_colors: Vec<Rgb>,
}

#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub settings: Settings,
    pub devices: Vec<DeviceRecord>,
    pub groups: Vec<Group>,
    pub scenes: Vec<Scene>,
}

#[derive(Deserialize)]
struct Header {
    version: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    version: u64,
    devices: Vec<DeviceRecord>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Previous<T> {
    #[serde(rename = "version")]
    _version: u64,
    config: T,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct V2Data {
    settings: Settings,
    devices: Vec<DeviceRecord>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct V3Data {
    settings: Settings,
    devices: Vec<DeviceRecord>,
    groups: Vec<Group>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u64,
    config: Config,
}

pub fn fresh_id() -> DeviceId {
    DeviceId(uuid::Uuid::new_v4().as_u128().try_into().unwrap())
}

fn valid_text(value: &str) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control)
}

impl Config {
    pub fn validate(&self) -> io::Result<()> {
        let mut ids = HashSet::new();
        let mut bindings = HashSet::new();
        for d in &self.devices {
            if !ids.insert(d.id())
                || !valid_text(&d.alias)
                || d.alias.chars().count() > 64
                || d.binding.as_ref().is_some_and(|b| {
                    !valid_text(&b.adapter) || !valid_text(&b.peripheral) || !bindings.insert(b)
                })
                || d.last_ble_name.as_deref().is_some_and(|n| !valid_text(n))
                || d.profile_hint.as_ref().is_some_and(|key| {
                    d.last_ble_name
                        .as_deref()
                        .and_then(|name| protocol::profile_for(key.driver, name))
                        .is_none_or(|p| p.key != *key)
                })
            {
                return Err(io::Error::other(crate::i18n::text(
                    "Nieprawidłowy lub powtórzony wpis urządzenia.",
                    "Invalid or duplicate device entry.",
                )));
            }
        }
        let mut group_ids = HashSet::new();
        let mut names = HashSet::new();
        for group in &self.groups {
            let mut seen = HashSet::new();
            if !valid_text(&group.name)
                || group.name.chars().count() > 64
                || !group_ids.insert(group.id)
                || !names.insert(group.name.trim().to_lowercase())
                || group.members().is_empty()
                || group.members().iter().any(|e| {
                    e.output != Output::Main || !ids.contains(&e.device) || !seen.insert(*e)
                })
            {
                return Err(io::Error::other(crate::i18n::text(
                    "Sprawdź nazwę grupy (1–64 znaki, bez powtórzeń) i jej urządzenia.",
                    "Check the group name (1–64 characters, unique) and its devices.",
                )));
            }
        }
        let mut scene_ids = HashSet::new();
        names.clear();
        for scene in &self.scenes {
            let mut endpoints = HashSet::new();
            if !valid_text(&scene.name)
                || scene.name.chars().count() > 64
                || !scene_ids.insert(scene.id)
                || !names.insert(scene.name.trim().to_lowercase())
                || scene.entries().is_empty()
                || scene.entries().iter().any(|(e, look)| {
                    e.output != Output::Main || !endpoints.insert(e) || look.commands().is_empty()
                })
            {
                return Err(io::Error::other(crate::i18n::text(
                    "Sprawdź nazwę sceny (1–64 znaki, bez powtórzeń), cele i ustawienia.",
                    "Check the scene name (1–64 characters, unique), targets and settings.",
                )));
            }
        }
        if self.settings.selected.is_some_and(|id| !ids.contains(&id)) {
            return Err(io::Error::other(crate::i18n::text(
                "Brak wybranego urządzenia.",
                "Selected device missing.",
            )));
        }
        if self
            .settings
            .adapter
            .as_deref()
            .is_some_and(|a| !valid_text(a) || a.chars().count() > 128)
        {
            return Err(io::Error::other(crate::i18n::text(
                "Nieprawidłowy identyfikator adaptera Bluetooth.",
                "Invalid Bluetooth adapter identifier.",
            )));
        }
        if self.settings.recent_colors.len() > 6 {
            return Err(io::Error::other(crate::i18n::text(
                "Zbyt wiele zapisanych ostatnich kolorów.",
                "Too many saved recent colours.",
            )));
        }
        if let Some(loc) = self.settings.location
            && (!loc.lat.is_finite()
                || !loc.lon.is_finite()
                || !(-90.0..=90.0).contains(&loc.lat)
                || !(-180.0..=180.0).contains(&loc.lon))
        {
            return Err(io::Error::other(crate::i18n::text(
                "Nieprawidłowe współrzędne geograficzne.",
                "Invalid geographic coordinates.",
            )));
        }
        let check_action = |action: AutomationAction| -> io::Result<()> {
            if let AutomationAction::Scene { id } = action
                && !scene_ids.contains(&id)
            {
                return Err(io::Error::other(crate::i18n::text(
                    "Reguła automatyzacji wskazuje nieistniejącą scenę.",
                    "Automation rule references a missing scene.",
                )));
            }
            Ok(())
        };
        for hook in [
            self.settings.desktop_hooks.on_lock,
            self.settings.desktop_hooks.on_unlock,
            self.settings.desktop_hooks.on_suspend,
        ]
        .into_iter()
        .flatten()
        {
            check_action(hook)?;
        }
        for rule in &self.settings.schedules {
            if !valid_text(&rule.name)
                || rule.name.chars().count() > 64
                || rule.days == 0
                || rule.days > 0x7F
            {
                return Err(io::Error::other(crate::i18n::text(
                    "Nieprawidłowa reguła harmonogramu.",
                    "Invalid schedule rule.",
                )));
            }
            match rule.trigger {
                ScheduleTrigger::FixedTime { hour, minute } if hour >= 24 || minute >= 60 => {
                    return Err(io::Error::other(crate::i18n::text(
                        "Nieprawidłowa godzina w harmonogramie.",
                        "Invalid schedule time.",
                    )));
                }
                ScheduleTrigger::Solar { offset_min, .. }
                    if !(-360..=360).contains(&offset_min) =>
                {
                    return Err(io::Error::other(crate::i18n::text(
                        "Przesunięcie słoneczne musi mieścić się w ±360 min.",
                        "Solar offset must be within ±360 minutes.",
                    )));
                }
                _ => {}
            }
            check_action(rule.action)?;
        }
        Ok(())
    }

    pub fn known(&self, c: &Candidate) -> Option<&DeviceRecord> {
        self.devices
            .iter()
            .find(|d| d.binding.as_ref() == Some(&c.binding))
    }

    pub fn remember(
        &mut self,
        c: &Candidate,
        alias: &str,
        replace: Option<DeviceId>,
    ) -> io::Result<()> {
        let found = protocol::identify(c).map_err(|_| {
            io::Error::other(crate::i18n::text("Nieznany profil.", "Unknown profile."))
        })?;
        let mut next = self.clone();
        let id = replace.unwrap_or_else(fresh_id);
        let mut record = DeviceRecord::new(id, alias.trim().into());
        record.binding = Some(c.binding.clone());
        record.last_ble_name = Some(found.name.into());
        record.profile_hint = Some(found.profile.key);
        if replace.is_some() {
            let old = next
                .devices
                .iter_mut()
                .find(|d| d.id() == id)
                .ok_or_else(|| {
                    io::Error::other(crate::i18n::text("Brak urządzenia.", "Device missing."))
                })?;
            if old.profile_hint.is_some() && old.profile_hint != record.profile_hint {
                return Err(io::Error::other(crate::i18n::text(
                    "Profil nie pasuje do zapisanego urządzenia.",
                    "The profile does not match the saved device.",
                )));
            }
            *old = record;
        } else {
            next.devices.push(record);
        }
        next.settings.selected = Some(id);
        next.validate()?;
        *self = next;
        Ok(())
    }

    pub fn device_usage(&self, id: DeviceId) -> (usize, usize) {
        let groups = self
            .groups
            .iter()
            .filter(|g| g.members().iter().any(|e| e.device == id))
            .count();
        let scenes = self
            .scenes
            .iter()
            .filter(|s| s.entries().iter().any(|(e, _)| e.device == id))
            .count();
        (groups, scenes)
    }

    pub fn forget(&mut self, id: DeviceId) -> io::Result<()> {
        if !self.devices.iter().any(|d| d.id() == id) {
            return Err(io::Error::other(crate::i18n::text(
                "Brak urządzenia.",
                "Device missing.",
            )));
        }
        let mut next = self.clone();
        next.devices.retain(|d| d.id() != id);
        let mut groups = Vec::with_capacity(next.groups.len());
        for g in next.groups {
            let members: Vec<_> = g
                .members()
                .iter()
                .copied()
                .filter(|e| e.device != id)
                .collect();
            if !members.is_empty() {
                groups.push(Group::new(g.id, g.name, members));
            }
        }
        next.groups = groups;
        let mut scenes = Vec::with_capacity(next.scenes.len());
        for s in next.scenes {
            let entries: Vec<_> = s
                .entries()
                .iter()
                .copied()
                .filter(|(e, _)| e.device != id)
                .collect();
            if !entries.is_empty() {
                scenes.push(
                    Scene::new(s.id, s.name, entries)
                        .map_err(|_| io::Error::other("invalid scene"))?,
                );
            }
        }
        next.scenes = scenes;
        next.prune_automation_scenes();
        if next.settings.selected == Some(id) {
            next.settings.selected = next.devices.first().map(DeviceRecord::id);
        }
        next.validate()?;
        *self = next;
        Ok(())
    }

    pub fn prune_automation_scenes(&mut self) {
        let valid_scenes: HashSet<SceneId> = self.scenes.iter().map(|s| s.id).collect();
        let prune = |slot: &mut Option<AutomationAction>| {
            if let Some(AutomationAction::Scene { id }) = *slot
                && !valid_scenes.contains(&id)
            {
                *slot = None;
            }
        };
        prune(&mut self.settings.desktop_hooks.on_lock);
        prune(&mut self.settings.desktop_hooks.on_unlock);
        prune(&mut self.settings.desktop_hooks.on_suspend);
        self.settings.schedules.retain(|r| match r.action {
            AutomationAction::Scene { id } => valid_scenes.contains(&id),
            AutomationAction::PowerAll { .. } => true,
        });
    }

    pub fn push_recent_color(&mut self, rgb: Rgb) -> bool {
        let mut next = Vec::with_capacity(6);
        next.push(rgb);
        for old in &self.settings.recent_colors {
            if *old != rgb && next.len() < 6 {
                next.push(*old);
            }
        }
        if next == self.settings.recent_colors {
            return false;
        }
        self.settings.recent_colors = next;
        true
    }
}

pub fn path() -> io::Result<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    #[cfg(windows)]
    let dir = absolute("LOCALAPPDATA").map(|p| p.join("LumaLink"));
    #[cfg(not(windows))]
    let dir = absolute("XDG_CONFIG_HOME")
        .or_else(|| absolute("HOME").map(|p| p.join(".config")))
        .map(|p| p.join("lumalink"));
    dir.map(|p| p.join("config.json")).ok_or_else(|| {
        io::Error::other(crate::i18n::text(
            "Brak katalogu konfiguracji.",
            "No configuration directory.",
        ))
    })
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn decode(bytes: &[u8]) -> io::Result<(Config, bool)> {
    let (mut config, migrate) = match serde_json::from_slice::<Header>(bytes)?.version {
        4 | VERSION => {
            let doc = serde_json::from_slice::<Document>(bytes)?;
            (doc.config, doc.version != VERSION)
        }
        2 => {
            let old = serde_json::from_slice::<Previous<V2Data>>(bytes)?.config;
            (
                Config {
                    settings: old.settings,
                    devices: old.devices,
                    ..Default::default()
                },
                true,
            )
        }
        3 => {
            let old = serde_json::from_slice::<Previous<V3Data>>(bytes)?.config;
            (
                Config {
                    settings: old.settings,
                    devices: old.devices,
                    groups: old.groups,
                    scenes: vec![],
                },
                true,
            )
        }
        1 => {
            let old = serde_json::from_slice::<Legacy>(bytes)?;
            debug_assert_eq!(old.version, 1);
            (
                Config {
                    devices: old.devices,
                    ..Config::default()
                },
                true,
            )
        }
        _ => {
            return Err(io::Error::other(crate::i18n::text(
                "Nieobsługiwana wersja konfiguracji.",
                "Unsupported configuration version.",
            )));
        }
    };
    // MirrorLight used the generic RGB fallback before its RGBCW profile was added.
    for device in &mut config.devices {
        if let (Some(key), Some(name)) = (&mut device.profile_hint, device.last_ble_name.as_deref())
            && key.driver == lumalink::model::Driver::LednetWf
            && key.variant == "lednetwf_rgb"
            && protocol::lednetwf::parse_product_id(name) == Some(0x29)
            && let Some(profile) = protocol::lednetwf::profile(name)
        {
            *key = profile.key;
        }
    }
    config.validate()?;
    Ok((config, migrate))
}

pub fn default_backup_path() -> PathBuf {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
        .join("lumalink-backup.json")
}

impl Config {
    pub fn export_json(&self, strip_bindings: bool) -> io::Result<String> {
        let mut copy = self.clone();
        if strip_bindings {
            copy.settings.adapter = None;
            for device in &mut copy.devices {
                device.binding = None;
            }
        }
        copy.validate()?;
        serde_json::to_string_pretty(&Document {
            version: VERSION,
            config: copy,
        })
        .map_err(io::Error::other)
    }

    pub fn import_json(bytes: &[u8]) -> io::Result<Self> {
        decode(bytes).map(|(config, _)| config)
    }
}

// One writer owns the last bytes read or successfully committed.
pub struct Store {
    path: PathBuf,
    original: Option<Vec<u8>>,
    pub migrate: bool,
}

impl Store {
    pub fn open(path: PathBuf) -> io::Result<(Self, Config)> {
        let original = read(&path)?;
        let (config, migrate) = match &original {
            None => (Config::default(), false),
            Some(bytes) => decode(bytes)?,
        };
        Ok((
            Self {
                path,
                original,
                migrate,
            },
            config,
        ))
    }

    pub fn save(&mut self, config: &Config) -> io::Result<()> {
        self.commit(
            config,
            |f, bytes| f.write_all(bytes),
            |tmp, path| tmp.persist(path).map(|_| ()).map_err(|e| e.error),
        )
    }

    fn commit(
        &mut self,
        config: &Config,
        write: impl FnOnce(&mut fs::File, &[u8]) -> io::Result<()>,
        replace: impl FnOnce(NamedTempFile, &Path) -> io::Result<()>,
    ) -> io::Result<()> {
        config.validate()?;
        let bytes = serde_json::to_vec_pretty(&Document {
            version: VERSION,
            config: config.clone(),
        })?;
        let dir = self.path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut tmp = NamedTempFile::new_in(dir)?;
        write(tmp.as_file_mut(), &bytes)?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;
        if read(&self.path)? != self.original {
            return Err(io::Error::other(crate::i18n::text(
                "Plik zmienił się poza aplikacją.",
                "The file was changed outside the app.",
            )));
        }
        if self.migrate {
            let old = self.original.as_deref().unwrap();
            let version = serde_json::from_slice::<Header>(old)?.version;
            let backup = self.path.with_extension(format!("v{version}.bak"));
            match read(&backup)? {
                Some(b) if b != old => {
                    return Err(io::Error::other(crate::i18n::text(
                        "Istnieje inna kopia konfiguracji.",
                        "A different configuration backup already exists.",
                    )));
                }
                Some(_) => (),
                None => {
                    let mut copy = NamedTempFile::new_in(dir)?;
                    copy.write_all(old)?;
                    copy.as_file().sync_all()?;
                    copy.persist_noclobber(backup).map_err(|e| e.error)?;
                }
            }
        }
        replace(tmp, &self.path)?;
        self.original = Some(bytes);
        self.migrate = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumalink::model::{Binding, Observation};

    fn lamp(id: &str) -> Candidate {
        Candidate {
            binding: Binding {
                adapter: "radio".into(),
                peripheral: id.into(),
            },
            local_name: Some("MELK-OA21 A1".into()),
            system_name: None,
            source: Observation::Advertisement,
            services: Default::default(),
            service_data: Default::default(),
            manufacturer_data: Default::default(),
            rssi: None,
        }
    }

    fn sample() -> Config {
        let mut data = Config::default();
        data.remember(&lamp("first"), "Półka", None).unwrap();
        data.remember(&lamp("second"), "Biurko", None).unwrap();
        data.settings.theme = Theme::Dark;
        data
    }

    #[test]
    fn mirror_light_upgrades_only_its_old_rgb_hint() {
        let mut cfg = Config::default();
        let mut light = lamp("mirror");
        light.local_name = Some("LEDnetWF010029AABBCC".into());
        light.system_name = None;
        cfg.remember(&light, "Mirror", None).unwrap();
        let json = cfg
            .export_json(false)
            .unwrap()
            .replace("lednetwf_rgbcw", "lednetwf_rgb");
        assert_eq!(Config::import_json(json.as_bytes()).unwrap(), cfg);
    }

    #[test]
    fn restart_and_explicit_rebinding_preserve_identity_despite_identical_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/config.json");
        let (mut store, empty) = Store::open(path.clone()).unwrap();
        assert_eq!(empty, Config::default());
        let data = sample();
        store.save(&data).unwrap();
        let (mut store, mut loaded) = Store::open(path.clone()).unwrap();
        assert_eq!(loaded, data);
        let id = data.devices[0].id();
        assert_ne!(id, data.devices[1].id());
        let new = lamp("third");
        assert!(loaded.known(&new).is_none());
        assert!(loaded.remember(&lamp("second"), "Other", Some(id)).is_err());
        let mut wrong = new.clone();
        wrong.local_name = Some("ELK-X".into());
        assert!(loaded.remember(&wrong, "Other", Some(id)).is_err());
        assert_eq!(loaded, data);
        loaded.remember(&new, "Światło", Some(id)).unwrap();
        store.save(&loaded).unwrap();
        let (_, again) = Store::open(path).unwrap();
        assert!(again.known(&lamp("first")).is_none());
        assert_eq!(again.known(&new).unwrap().id(), id);
        assert_eq!(again.settings.selected, Some(id));
        assert_eq!(again.devices[1], data.devices[1]);
        assert_eq!(again, loaded);
    }

    #[test]
    fn v4_defaults_to_polish_and_preserves_the_original_on_upgrade() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut original = serde_json::json!({"version":4,"config":sample()});
        original["config"]["settings"]
            .as_object_mut()
            .unwrap()
            .remove("language");
        let bytes = serde_json::to_vec(&original).unwrap();
        fs::write(&path, &bytes).unwrap();
        let (mut store, mut data) = Store::open(path.clone()).unwrap();
        assert!(store.migrate);
        assert_eq!(data.settings.language, crate::i18n::Language::Pl);
        data.settings.language = crate::i18n::Language::En;
        store.save(&data).unwrap();
        assert_eq!(fs::read(path.with_extension("v4.bak")).unwrap(), bytes);
        let (store, restored) = Store::open(path).unwrap();
        assert!(!store.migrate);
        assert_eq!(restored, data);
    }

    #[test]
    fn migration_keeps_byte_exact_backup_even_on_replace_failure() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let devices = sample().devices;
        let old = serde_json::to_vec(&serde_json::json!({"version":1,"devices":devices})).unwrap();
        fs::write(&path, &old).unwrap();
        let (mut store, data) = Store::open(path.clone()).unwrap();
        assert!(store.migrate);
        assert_eq!(data.devices, devices);
        assert_eq!(data.settings, Settings::default());
        let backup = path.with_extension("v1.bak");
        fs::write(&backup, b"other").unwrap();
        assert!(store.save(&data).is_err());
        assert_eq!(fs::read(&backup).unwrap(), b"other");
        fs::remove_file(&backup).unwrap();
        assert!(
            store
                .commit(
                    &data,
                    |f, b| f.write_all(b),
                    |_, _| Err(io::ErrorKind::PermissionDenied.into())
                )
                .is_err()
        );
        assert_eq!(fs::read(&backup).unwrap(), old);
        assert_eq!(fs::read(&path).unwrap(), old);
        store.save(&data).unwrap();
        let (store, again) = Store::open(path).unwrap();
        assert!(!store.migrate);
        assert_eq!(again, data);
        assert_eq!(fs::read(backup).unwrap(), old);
    }

    #[test]
    fn corrupt_future_and_invalid_documents_are_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        for bad in [
            r#"{"version":2,"config":"#,
            r#"{"version":6,"future":true}"#,
            r#"{"version":2,"config":{"settings":{"theme":"other"},"devices":[]}}"#,
        ] {
            fs::write(&path, bad).unwrap();
            assert!(Store::open(path.clone()).is_err());
            assert_eq!(fs::read(&path).unwrap(), bad.as_bytes());
        }
        let mut bad = sample();
        bad.devices.push(bad.devices[0].clone());
        assert!(bad.validate().is_err());
        bad.devices.pop();
        bad.devices[0].alias = "x".repeat(65);
        assert!(bad.validate().is_err());
        bad.devices[0].alias = "ok".into();
        bad.settings.selected = Some(fresh_id());
        assert!(bad.validate().is_err());
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }

    #[test]
    fn partial_disk_full_and_replace_failure_allow_retry_without_losing_original() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let (mut store, empty) = Store::open(path.clone()).unwrap();
        store.save(&empty).unwrap();
        let old = fs::read(&path).unwrap();
        let data = sample();
        let error = store
            .commit(
                &data,
                |f, b| {
                    f.write_all(&b[..10])?;
                    Err(io::ErrorKind::StorageFull.into())
                },
                |_, _| panic!(),
            )
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::StorageFull);
        assert_eq!(fs::read(&path).unwrap(), old);
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
        // Exercise an actual OS replacement failure against a directory.
        assert!(
            store
                .commit(
                    &data,
                    |f, b| f.write_all(b),
                    |tmp, _| tmp.persist(dir.path()).map(|_| ()).map_err(|e| e.error)
                )
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), old);
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
        store.save(&data).unwrap();
        assert_eq!(Store::open(path).unwrap().1, data);
    }

    #[test]
    fn stale_writer_cannot_overwrite_a_newer_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let (mut store, data) = Store::open(path.clone()).unwrap();
        fs::write(&path, b"{\"version\":99}").unwrap();
        assert!(store.save(&data).is_err());
        assert_eq!(fs::read(path).unwrap(), b"{\"version\":99}");
    }

    #[test]
    fn export_and_import_round_trip_with_and_without_stripping_bindings() {
        let mut data = sample();
        data.settings.adapter = Some("hci0".into());
        data.settings.minimize_to_tray = true;

        let full_json = data.export_json(false).unwrap();
        let full_back = Config::import_json(full_json.as_bytes()).unwrap();
        assert_eq!(full_back, data);

        let stripped_json = data.export_json(true).unwrap();
        let stripped = Config::import_json(stripped_json.as_bytes()).unwrap();
        assert_eq!(stripped.settings.adapter, None);
        assert!(stripped.devices.iter().all(|d| d.binding.is_none()));
        assert_eq!(stripped.devices.len(), data.devices.len());
        assert_eq!(stripped.groups, data.groups);
        assert_eq!(stripped.scenes, data.scenes);
        assert!(stripped.settings.minimize_to_tray);

        assert!(Config::import_json(b"{\"version\":99}").is_err());
        assert!(Config::import_json(b"not json").is_err());
    }

    #[test]
    fn automation_settings_validate_and_prune_deleted_scenes() {
        let mut data = sample();
        data.settings.autostart = true;
        data.settings.location = Some(Location {
            lat: 52.23,
            lon: 21.01,
        });
        data.settings.desktop_hooks.on_lock = Some(AutomationAction::PowerAll { on: false });
        data.settings.schedules.push(ScheduleRule {
            name: "Evening".into(),
            enabled: true,
            days: 0x7F,
            trigger: ScheduleTrigger::Solar {
                event: SolarEvent::Sunset,
                offset_min: -15,
            },
            action: AutomationAction::PowerAll { on: true },
        });
        assert!(data.validate().is_ok());

        // Round-trip via JSON export/import preserves all P4.2 automation fields.
        let json = data.export_json(false).unwrap();
        let restored = Config::import_json(json.as_bytes()).unwrap();
        assert_eq!(restored, data);

        // Invalid latitude rejected.
        let mut bad_loc = data.clone();
        bad_loc.settings.location = Some(Location {
            lat: 95.0,
            lon: 0.0,
        });
        assert!(bad_loc.validate().is_err());

        // Invalid fixed time rejected.
        let mut bad_time = data.clone();
        bad_time.settings.schedules[0].trigger = ScheduleTrigger::FixedTime {
            hour: 25,
            minute: 0,
        };
        assert!(bad_time.validate().is_err());

        // Missing scene reference rejected.
        let mut bad_scene = data.clone();
        bad_scene.settings.desktop_hooks.on_suspend = Some(AutomationAction::Scene {
            id: SceneId(std::num::NonZeroU128::new(999).unwrap()),
        });
        assert!(bad_scene.validate().is_err());
    }
}
