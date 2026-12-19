// SPDX-License-Identifier: GPL-3.0-only

//! Ordered fff0 catalogs. Numeric IDs overlap between families and scenes.

use crate::model::{Catalog, Driver, EffectKey, EffectKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub key: EffectKey,
    pub group: Option<&'static str>,
    pub name: &'static str,
}

const fn melk(id: u16, group: &'static str, name: &'static str) -> Entry {
    entry(Catalog::Melk, EffectKind::Effect, id, Some(group), name)
}

const fn scene(id: u16, name: &'static str) -> Entry {
    entry(
        Catalog::Melk,
        EffectKind::HardwareScene,
        id,
        Some("Scenes"),
        name,
    )
}

const fn lotus(id: u16, name: &'static str) -> Entry {
    entry(Catalog::Lotus, EffectKind::Effect, id, None, name)
}

const fn entry(
    catalog: Catalog,
    kind: EffectKind,
    id: u16,
    group: Option<&'static str>,
    name: &'static str,
) -> Entry {
    Entry {
        key: EffectKey {
            driver: Driver::Fff0,
            catalog,
            kind,
            id,
        },
        group,
        name,
    }
}

include!("catalog_data.rs");

pub fn entries(catalog: Catalog) -> &'static [Entry] {
    match catalog {
        Catalog::Melk => MELK,
        Catalog::Lotus => LOTUS,
    }
}

pub fn find(key: EffectKey) -> Option<&'static Entry> {
    entries(key.catalog).iter().find(|e| e.key == key)
}
