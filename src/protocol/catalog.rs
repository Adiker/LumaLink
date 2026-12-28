// SPDX-License-Identifier: GPL-3.0-only

//! Ordered fff0 catalogs. Numeric IDs overlap between families and scenes.

use crate::model::{Catalog, Driver, EffectKey, EffectKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub key: EffectKey,
    pub group: Option<&'static str>,
    pub name: &'static str,
}

const fn entry(
    driver: Driver,
    catalog: Catalog,
    kind: EffectKind,
    id: u16,
    group: Option<&'static str>,
    name: &'static str,
) -> Entry {
    Entry {
        key: EffectKey {
            driver,
            catalog,
            kind,
            id,
        },
        group,
        name,
    }
}

const fn melk(id: u16, group: &'static str, name: &'static str) -> Entry {
    entry(
        Driver::Fff0,
        Catalog::Melk,
        EffectKind::Effect,
        id,
        Some(group),
        name,
    )
}

const fn scene(id: u16, name: &'static str) -> Entry {
    entry(
        Driver::Fff0,
        Catalog::Melk,
        EffectKind::HardwareScene,
        id,
        Some("Scenes"),
        name,
    )
}

const fn lotus(id: u16, name: &'static str) -> Entry {
    entry(
        Driver::Fff0,
        Catalog::Lotus,
        EffectKind::Effect,
        id,
        None,
        name,
    )
}

const fn triones(id: u16, name: &'static str) -> Entry {
    entry(
        Driver::Triones,
        Catalog::Triones,
        EffectKind::Effect,
        id,
        Some("Triones"),
        name,
    )
}

const fn magic_home(id: u16, name: &'static str) -> Entry {
    entry(
        Driver::MagicHome,
        Catalog::MagicHome,
        EffectKind::Effect,
        id,
        Some("MagicHome"),
        name,
    )
}

const fn lednetwf(id: u16, name: &'static str) -> Entry {
    entry(
        Driver::LednetWf,
        Catalog::LednetWf,
        EffectKind::Effect,
        id,
        Some("LEDnetWF"),
        name,
    )
}

const TRIONES: &[Entry] = &[
    triones(0x25, "Seven-Color Cross Fade"),
    triones(0x26, "Red Gradual Change"),
    triones(0x27, "Green Gradual Change"),
    triones(0x28, "Blue Gradual Change"),
    triones(0x29, "Yellow Gradual Change"),
    triones(0x2A, "Cyan Gradual Change"),
    triones(0x2B, "Purple Gradual Change"),
    triones(0x2C, "White Gradual Change"),
    triones(0x2D, "Red-Green Cross Fade"),
    triones(0x2E, "Red-Blue Cross Fade"),
    triones(0x2F, "Green-Blue Cross Fade"),
    triones(0x30, "Seven-Color Strobe Flash"),
    triones(0x31, "Red Strobe Flash"),
    triones(0x32, "Green Strobe Flash"),
    triones(0x33, "Blue Strobe Flash"),
    triones(0x34, "Yellow Strobe Flash"),
    triones(0x35, "Cyan Strobe Flash"),
    triones(0x36, "Purple Strobe Flash"),
    triones(0x37, "White Strobe Flash"),
    triones(0x38, "Seven-Color Jumping Change"),
];

const MAGIC_HOME: &[Entry] = &[
    magic_home(0x25, "Seven-Color Cross Fade"),
    magic_home(0x26, "Red Gradual Change"),
    magic_home(0x27, "Green Gradual Change"),
    magic_home(0x28, "Blue Gradual Change"),
    magic_home(0x29, "Yellow Gradual Change"),
    magic_home(0x2A, "Cyan Gradual Change"),
    magic_home(0x2B, "Purple Gradual Change"),
    magic_home(0x2C, "White Gradual Change"),
    magic_home(0x2D, "Red-Green Cross Fade"),
    magic_home(0x2E, "Red-Blue Cross Fade"),
    magic_home(0x2F, "Green-Blue Cross Fade"),
    magic_home(0x30, "Seven-Color Strobe Flash"),
    magic_home(0x31, "Red Strobe Flash"),
    magic_home(0x32, "Green Strobe Flash"),
    magic_home(0x33, "Blue Strobe Flash"),
    magic_home(0x34, "Yellow Strobe Flash"),
    magic_home(0x35, "Cyan Strobe Flash"),
    magic_home(0x36, "Purple Strobe Flash"),
    magic_home(0x37, "White Strobe Flash"),
    magic_home(0x38, "Seven-Color Jumping Change"),
];

const LEDNETWF: &[Entry] = &[
    lednetwf(0x25, "Seven-Color Cross Fade"),
    lednetwf(0x26, "Red Gradual Change"),
    lednetwf(0x27, "Green Gradual Change"),
    lednetwf(0x28, "Blue Gradual Change"),
    lednetwf(0x29, "Yellow Gradual Change"),
    lednetwf(0x2A, "Cyan Gradual Change"),
    lednetwf(0x2B, "Purple Gradual Change"),
    lednetwf(0x2C, "White Gradual Change"),
    lednetwf(0x2D, "Red-Green Cross Fade"),
    lednetwf(0x2E, "Red-Blue Cross Fade"),
    lednetwf(0x2F, "Green-Blue Cross Fade"),
    lednetwf(0x30, "Seven-Color Strobe Flash"),
    lednetwf(0x31, "Red Strobe Flash"),
    lednetwf(0x32, "Green Strobe Flash"),
    lednetwf(0x33, "Blue Strobe Flash"),
    lednetwf(0x34, "Yellow Strobe Flash"),
    lednetwf(0x35, "Cyan Strobe Flash"),
    lednetwf(0x36, "Purple Strobe Flash"),
    lednetwf(0x37, "White Strobe Flash"),
    lednetwf(0x38, "Seven-Color Jumping Change"),
];

pub const CANDLES: &[Entry] = &[
    lednetwf(101, "Amber Candle · Low"),
    lednetwf(102, "Amber Candle · Medium"),
    lednetwf(103, "Amber Candle · High"),
];

include!("catalog_data.rs");

pub fn entries(catalog: Catalog) -> &'static [Entry] {
    match catalog {
        Catalog::Melk => MELK,
        Catalog::Lotus => LOTUS,
        Catalog::Triones => TRIONES,
        Catalog::MagicHome => MAGIC_HOME,
        Catalog::LednetWf => LEDNETWF,
    }
}

pub fn find(key: EffectKey) -> Option<&'static Entry> {
    entries(key.catalog)
        .iter()
        .chain(CANDLES)
        .find(|e| e.key == key)
}
