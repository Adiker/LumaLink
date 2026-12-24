// SPDX-License-Identifier: GPL-3.0-only

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

// The single window and its BLE and configuration workers share one language.
// The flag only selects text and does not synchronise any other state.
static ENGLISH: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Pl,
    En,
}

impl Language {
    pub fn from_index(index: i32) -> Self {
        if index == 1 { Self::En } else { Self::Pl }
    }

    pub fn apply(self, ui: &crate::MainWindow) {
        let english = self == Self::En;
        slint::select_bundled_translation(if english { "en" } else { "pl" })
            .expect("both UI languages are bundled");
        ENGLISH.store(english, Ordering::Relaxed);
        ui.set_language_index(i32::from(english));
    }
}

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn text(pl: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { pl }
}

// Keep Rust's compile-time format checks and evaluate arguments only once.
macro_rules! tr_format {
    ($pl:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::english() {
            format!($en $(, $arg)*)
        } else {
            format!($pl $(, $arg)*)
        }
    };
}
