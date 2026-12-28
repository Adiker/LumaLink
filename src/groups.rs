// SPDX-License-Identifier: GPL-3.0-only

use crate::config::{Config, fresh_id};
use lumalink::{
    model::{
        Candidate, Capabilities, Command, DeviceId, DeviceRecord, EndpointId, Group, GroupId,
        Output, Profile,
    },
    protocol,
};
use std::io;

#[derive(Clone, Debug)]
pub struct Target {
    pub id: DeviceId,
    pub candidate: Option<Candidate>,
    pub profile: Option<Profile>,
    pub label: String,
}

impl Target {
    pub fn endpoint(&self) -> EndpointId {
        EndpointId {
            device: self.id,
            output: Output::Main,
        }
    }
}

pub fn roster(data: &Config, scan: &[Candidate]) -> Vec<Target> {
    let mut list = Vec::new();
    for record in &data.devices {
        let found = scan
            .iter()
            .find(|c| Some(&c.binding) == record.binding.as_ref());
        let candidate = found.filter(|c| {
            protocol::identify(c).is_ok_and(|m| {
                record
                    .profile_hint
                    .as_ref()
                    .is_none_or(|k| *k == m.profile.key)
            })
        });
        let profile = candidate
            .and_then(|c| protocol::identify(c).ok().map(|m| m.profile))
            .or_else(|| {
                let name = record.last_ble_name.as_deref()?;
                match record.profile_hint.as_ref() {
                    Some(hint) => protocol::profile_for(hint.driver, name),
                    None => protocol::profile(name),
                }
            });
        let suffix = record
            .binding
            .as_ref()
            .map_or(crate::i18n::text("bez powiązania", "unbound"), |b| {
                b.peripheral.as_str()
            });
        let status = if candidate.is_some() {
            ""
        } else if found.is_some() {
            crate::i18n::text(" · niezgodny profil", " · incompatible profile")
        } else {
            crate::i18n::text(" · poza skanem", " · not found in scan")
        };
        list.push(Target {
            id: record.id(),
            candidate: candidate.cloned(),
            profile,
            label: format!("{} · {suffix}{status}", record.alias),
        });
    }
    for c in scan.iter().filter(|c| data.known(c).is_none()) {
        if let Ok(m) = protocol::identify(c) {
            list.push(Target {
                id: fresh_id(),
                candidate: Some(c.clone()),
                profile: Some(m.profile),
                label: crate::control::label(c),
            });
        }
    }
    list
}

pub fn common<'a>(targets: impl IntoIterator<Item = &'a Target>) -> Capabilities {
    let mut it = targets.into_iter().map(|t| {
        t.profile
            .as_ref()
            .and_then(|p| p.outputs.get(&Output::Main))
            .cloned()
            .unwrap_or_default()
    });
    let Some(mut caps) = it.next() else {
        return Capabilities::default();
    };
    for other in it {
        caps.power &= other.power;
        caps.rgb &= other.rgb;
        caps.white &= other.white;
        caps.ct &= other.ct;
        caps.microphone &= other.microphone;
        caps.candle &= other.candle;
        caps.effect_brightness &= other.effect_brightness;
        if caps.effects != other.effects
            && [caps.effects, other.effects].contains(&Some(lumalink::model::Catalog::LednetWf))
        {
            caps.speed = None;
            caps.microphone = false;
        }
        caps.hardware_scenes &= other.hardware_scenes;
        if caps.effects != other.effects {
            caps.effects = None;
            caps.hardware_scenes = false;
        }
        for (range, rhs) in [
            (&mut caps.brightness, other.brightness),
            (&mut caps.speed, other.speed),
        ] {
            *range = range.take().zip(rhs).and_then(|(a, b)| {
                let low = *a.start().max(b.start());
                let high = *a.end().min(b.end());
                (low <= high).then_some(low..=high)
            });
        }
    }
    caps
}

pub fn permits(targets: &[&Target], cmd: Command) -> bool {
    !targets.is_empty()
        && targets.iter().all(|t| {
            t.profile
                .as_ref()
                .is_some_and(|p| p.validate_command(Output::Main, cmd).is_ok())
        })
        && targets.iter().all(|t| {
            t.candidate.as_ref().is_none_or(|c| {
                protocol::identify(c)
                    .ok()
                    .and_then(|m| m.encoder())
                    .is_some_and(|enc| enc.encode(Output::Main, cmd).is_ok())
            })
        })
}

#[derive(Default)]
pub struct Selection {
    pub ids: Vec<DeviceId>,
    anchor: Option<DeviceId>,
}
impl Selection {
    pub fn add(&mut self, ids: impl IntoIterator<Item = DeviceId>) {
        for id in ids {
            if !self.ids.contains(&id) {
                self.ids.push(id);
            }
        }
    }
    pub fn pick(&mut self, rows: &[Target], i: usize, toggle: bool, range: bool) {
        let Some(row) = rows.get(i) else { return };
        if !toggle {
            self.ids.clear();
        }
        if range {
            let a = self
                .anchor
                .and_then(|id| rows.iter().position(|row| row.id == id))
                .unwrap_or(i);
            self.add(rows[a.min(i)..=a.max(i)].iter().map(|r| r.id));
        } else {
            self.anchor = Some(row.id);
            if self.ids.contains(&row.id) {
                self.ids.retain(|id| *id != row.id);
            } else {
                self.ids.push(row.id);
            }
        }
    }
}

pub fn save(
    data: &mut Config,
    targets: &[Target],
    name: &str,
    replace: Option<GroupId>,
) -> io::Result<()> {
    let mut next = data.clone();
    for t in targets {
        if next.devices.iter().any(|d| d.id() == t.id) {
            continue;
        }
        let c = t.candidate.as_ref().ok_or_else(|| {
            io::Error::other(crate::i18n::text(
                "Wyszukaj urządzenie ponownie.",
                "Scan for the device again.",
            ))
        })?;
        let m = protocol::identify(c).map_err(|_| {
            io::Error::other(crate::i18n::text("Nieznany profil.", "Unknown profile."))
        })?;
        let mut d = DeviceRecord::new(t.id, m.name.chars().take(64).collect());
        d.last_ble_name = Some(m.name.into());
        d.profile_hint = Some(m.profile.key);
        d.binding = Some(c.binding.clone());
        next.devices.push(d);
    }
    let id = replace.unwrap_or_else(|| GroupId(fresh_id().0));
    let group = Group::new(id, name.trim().into(), targets.iter().map(Target::endpoint));
    if replace.is_some() {
        *next.groups.iter_mut().find(|g| g.id == id).ok_or_else(|| {
            io::Error::other(crate::i18n::text("Brak grupy.", "Group missing."))
        })? = group;
    } else {
        next.groups.push(group);
    }
    next.validate()?;
    *data = next;
    Ok(())
}

#[derive(Clone, Default)]
pub struct Values(pub [Option<Command>; 6]);
impl Values {
    pub fn record(&mut self, cmd: Command) {
        let index = match cmd {
            Command::Power(_) => 0,
            Command::Brightness(_) => 1,
            Command::Mode(_) => 2,
            Command::Speed(_) => 3,
            Command::Microphone(_) => 4,
            Command::Sensitivity(_) => 5,
        };
        self.0[index] = Some(cmd);
    }
    pub fn power(&self) -> Option<bool> {
        match self.0[0] {
            Some(Command::Power(on)) => Some(on),
            _ => None,
        }
    }
    pub fn differences(values: &[&Self]) -> String {
        let Some(first) = values.first() else {
            return String::new();
        };
        let fields = [
            crate::i18n::text("zasilanie", "power"),
            crate::i18n::text("jasność", "brightness"),
            crate::i18n::text("kolor / tryb", "colour / mode"),
            crate::i18n::text("szybkość", "speed"),
            crate::i18n::text("mikrofon", "microphone"),
            crate::i18n::text("czułość", "sensitivity"),
        ];
        fields
            .iter()
            .enumerate()
            .filter(|(i, _)| values.iter().any(|v| v.0[*i] != first.0[*i]))
            .map(|(_, label)| *label)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::config::Store;
    use lumalink::model::{
        Binding, Catalog, Driver, EffectKey, EffectKind, Mode, Observation, Percent,
    };

    pub fn lamp(id: &str, name: &str) -> Candidate {
        Candidate {
            binding: Binding {
                adapter: "radio".into(),
                peripheral: id.into(),
            },
            local_name: Some(name.into()),
            system_name: None,
            services: Default::default(),
            service_data: Default::default(),
            manufacturer_data: Default::default(),
            rssi: None,
            source: Observation::Advertisement,
        }
    }

    pub fn effect(catalog: Catalog, kind: EffectKind) -> Command {
        Command::Mode(Mode::Effect {
            brightness: None,
            key: EffectKey {
                driver: Driver::Fff0,
                catalog,
                kind,
                id: 135,
            },
            speed: None,
        })
    }

    #[test]
    fn overlapping_groups_are_flat_ordered_and_persist_across_rebinding() {
        let mut data = Config::default();
        let scan = [lamp("A", "MELK-X"), lamp("B", "MELK-X"), lamp("C", "ELK-X")];
        let rows = roster(&data, &scan);
        let [a, b, c] = [rows[0].id, rows[1].id, rows[2].id];
        assert_ne!(a, b);
        save(&mut data, &rows[..2], "Pokój", None).unwrap();
        save(&mut data, &rows[1..], "Piętro", None).unwrap();
        assert_eq!(data.devices.len(), 3);
        let mut selection = Selection::default();
        selection.add([b]);
        for group in &data.groups {
            selection.add(group.members().iter().map(|e| e.device));
        }
        assert_eq!(selection.ids, [b, a, c]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let (mut store, _) = Store::open(path.clone()).unwrap();
        store.save(&data).unwrap();
        let (_, mut loaded) = Store::open(path).unwrap();
        assert_eq!(loaded, data);
        loaded
            .remember(&lamp("D", "MELK-X"), "Biurko", Some(a))
            .unwrap();
        assert_eq!(loaded.groups, data.groups);
        let changed = roster(&loaded, &[lamp("D", "ELK-X")]);
        assert!(changed[0].candidate.is_none());
        let id = loaded.groups[0].id;
        save(&mut loaded, &rows[2..], "Lampka", Some(id)).unwrap();
        assert_eq!(loaded.groups[0].id, id);
        assert_eq!(loaded.groups[0].members(), [rows[2].endpoint()]);
        assert!(save(&mut loaded, &rows, "lampka", None).is_err());
        assert!(save(&mut loaded, &[], "Pusta", None).is_err());
        loaded.devices.pop();
        assert!(loaded.validate().is_err());
    }

    #[test]
    fn v2_migrates_with_backup_and_invalid_members_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let bytes =
            br#"{"version":2,"config":{"settings":{"theme":"dark","selected":null},"devices":[]}}"#;
        std::fs::write(&path, bytes).unwrap();
        let (mut store, mut data) = Store::open(path.clone()).unwrap();
        assert!(store.migrate && data.groups.is_empty());
        assert_eq!(data.settings.theme, crate::config::Theme::Dark);
        let rows = roster(&data, &[lamp("A", "MELK-A")]);
        save(&mut data, &rows, "Lampa", None).unwrap();
        store.save(&data).unwrap();
        assert_eq!(std::fs::read(path.with_extension("v2.bak")).unwrap(), bytes);
        let mut doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let members = doc["config"]["groups"][0]["members"]
            .as_array_mut()
            .unwrap();
        members.push(members[0].clone());
        std::fs::write(&path, doc.to_string()).unwrap();
        assert!(Store::open(path).is_err());
    }

    #[test]
    fn lednetwf_groups_only_offer_shared_effect_settings() {
        let rows = roster(
            &Config::default(),
            &[
                lamp("A", "LEDnetWF010008AABBCC"),
                lamp("B", "LEDnetWF010033AABBCC"),
                lamp("C", "LEDnetWF010035AABBCC"),
                lamp("D", "MELK-X"),
            ],
        );
        assert!(common(&rows[..2]).effect_brightness && !common(&rows[..2]).candle);
        assert!(!common(&rows[..3]).effect_brightness && common(&rows[..3]).speed.is_some());
        assert!(common(&rows).speed.is_none());
    }

    #[test]
    fn range_toggle_and_common_capabilities_follow_selection() {
        let rows = roster(
            &Config::default(),
            &[
                lamp("A", "MELK-OA21 A1"),
                lamp("B", "MELK-XWCT"),
                lamp("C", "ELK-X"),
            ],
        );
        let mut s = Selection::default();
        s.pick(&rows, 0, false, false);
        s.pick(&rows, 2, false, true);
        assert_eq!(s.ids.len(), 3);
        s.pick(&rows, 1, true, false);
        assert_eq!(s.ids, [rows[0].id, rows[2].id]);
        let caps = common(&rows);
        assert!(caps.rgb && caps.power && caps.brightness.is_some());
        assert!(!caps.white && !caps.ct && !caps.hardware_scenes && caps.effects.is_none());
        assert!(common(&rows[1..]).white && common(&rows[1..]).ct);
        assert_eq!(common(&rows[..2]).effects, Some(Catalog::Melk));
        for family in [Catalog::Melk, Catalog::Lotus] {
            for kind in [EffectKind::Effect, EffectKind::Sound] {
                assert!(!permits(&[&rows[0], &rows[2]], effect(family, kind)));
            }
        }
        assert!(permits(
            &[&rows[0], &rows[1]],
            effect(Catalog::Melk, EffectKind::Effect)
        ));
        let mut first = Values::default();
        let mut second = Values::default();
        first.record(Command::Power(true));
        second.record(Command::Power(false));
        for v in [&mut first, &mut second] {
            v.record(Command::Brightness(Percent::FULL));
        }
        assert_eq!(
            Values::differences(&[&first, &second]),
            crate::i18n::text("zasilanie", "power")
        );
    }
}
