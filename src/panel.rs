// SPDX-License-Identifier: GPL-3.0-only

use crate::{MainWindow, Request};
use lumalink::{
    model::{
        Catalog, Command, Driver, EffectKey, EffectKind, Mode, Output, Percent, Profile, WhiteMix,
    },
    protocol::catalog,
};
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString};

fn documents() -> [(&'static str, &'static str); 13] {
    [
        (
            crate::i18n::text(
                "GNU GPL v3 · LumaLink i Slint",
                "GNU GPL v3 · LumaLink and Slint",
            ),
            include_str!("../COPYING"),
        ),
        (
            "MIT · LED_UNION",
            include_str!("../LICENSES/LED_UNION-MIT.txt"),
        ),
        (
            crate::i18n::text("Autorzy i zmiany", "Authors and changes"),
            include_str!("../THIRD_PARTY_NOTICES.md"),
        ),
        (
            crate::i18n::text("btleplug i Rumble", "btleplug and Rumble"),
            include_str!("../LICENSES/btleplug-0.13.6.md"),
        ),
        (
            "AccessKit",
            include_str!("../LICENSES/AccessKit-Chromium.txt"),
        ),
        ("Apache 2.0", include_str!("../LICENSES/Apache-2.0.txt")),
        ("MIT · serde_json", include_str!("../LICENSES/MIT.txt")),
        (
            "dpi · libm",
            include_str!("../LICENSES/dpi-0.1.2-LIBM-MIT.txt"),
        ),
        (
            "cfg_aliases",
            include_str!("../LICENSES/cfg_aliases-0.2.2-NOTICES.md"),
        ),
        ("MPL 2.0 · Snui", include_str!("../LICENSES/MPL-2.0.txt")),
        (
            crate::i18n::text("OFL 1.1 · Fonty", "OFL 1.1 · Fonts"),
            include_str!("../LICENSES/fonts-OFL-1.1.txt"),
        ),
        (
            crate::i18n::text("Zależności", "Dependencies"),
            include_str!("../docs/license-baseline.tsv"),
        ),
        ("FemtoVG", include_str!("../docs/license-femtovg-delta.tsv")),
    ]
}

pub fn parse_hex(input: &str) -> Option<Color> {
    let s = input.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(Color::from_argb_encoded(
        0xff000000 | u32::from_str_radix(s, 16).ok()?,
    ))
}

fn set_color(ui: &MainWindow, c: Color, from_hsv: bool) {
    if !from_hsv {
        let hsv = c.to_hsva();
        if hsv.saturation > 0. {
            ui.set_hue(hsv.hue);
        }
        ui.set_sat(hsv.saturation);
        ui.set_val(hsv.value);
    }
    ui.set_hue_color(Color::from_hsva(ui.get_hue(), 1., 1., 1.));
    ui.set_sample(c);
    ui.set_hex(format!("#{:02X}{:02X}{:02X}", c.red(), c.green(), c.blue()).into());
}

fn family(ui: &MainWindow) -> Option<Catalog> {
    match ui.get_family().as_str() {
        "MELK" => Some(Catalog::Melk),
        "Lotus" => Some(Catalog::Lotus),
        _ => None,
    }
}

pub fn profile(ui: &MainWindow, p: Option<&Profile>) {
    let caps = p
        .and_then(|p| p.outputs.get(&Output::Main))
        .cloned()
        .unwrap_or_default();
    capabilities(ui, caps);
}

pub fn capabilities(ui: &MainWindow, caps: lumalink::model::Capabilities) {
    ui.set_family(
        match caps.effects {
            Some(Catalog::Melk) => "MELK",
            Some(Catalog::Lotus) => "Lotus",
            None => "",
        }
        .into(),
    );
    ui.set_can_white(caps.white);
    ui.set_can_ct(caps.ct);
    ui.set_can_mic(caps.microphone);
    ui.set_can_speed(caps.speed.is_some());
    ui.set_can_scene(caps.hardware_scenes);
    ui.set_tab(0);
    ui.set_scenes(false);
    ui.set_query("".into());
    filter(ui);
}

fn matches(family: Catalog, scenes: bool, query: &str) -> Vec<&'static catalog::Entry> {
    let q = query.trim().to_lowercase();
    catalog::entries(family)
        .iter()
        .filter(|e| {
            (e.key.kind == EffectKind::HardwareScene) == scenes
                && (e.name.to_lowercase().contains(&q)
                    || e.group.unwrap_or_default().to_lowercase().contains(&q)
                    || e.key.id.to_string() == q)
        })
        .collect()
}

fn filter(ui: &MainWindow) {
    let list = family(ui)
        .map(|c| matches(c, ui.get_scenes(), &ui.get_query()))
        .unwrap_or_default();
    let labels: Vec<SharedString> = list
        .iter()
        .map(|e| {
            format!(
                "{}  ·  {}  ·  #{}",
                e.group.unwrap_or("Lotus"),
                e.name,
                e.key.id
            )
            .into()
        })
        .collect();
    ui.set_effects(ModelRc::from(labels.as_slice()));
    ui.set_effect_index(0);
}

fn effect(ui: &MainWindow) -> Option<EffectKey> {
    matches(family(ui)?, ui.get_scenes(), &ui.get_query())
        .get(ui.get_effect_index() as usize)
        .map(|e| e.key)
}

pub fn document_labels(ui: &MainWindow) {
    ui.set_source(
        env!("LUMALINK_SOURCE")
            .replace(
                "wersja robocza",
                crate::i18n::text("wersja robocza", "development build"),
            )
            .into(),
    );
    ui.set_documents(ModelRc::from(
        documents()
            .iter()
            .map(|d| SharedString::from(d.0))
            .collect::<Vec<_>>()
            .as_slice(),
    ));
}

pub fn bind(ui: &MainWindow, send: impl Fn(Request) + 'static) {
    ui.set_version(env!("CARGO_PKG_VERSION").into());
    let weak = ui.as_weak();
    ui.on_open_source(move || {
        let url = env!("LUMALINK_SOURCE").split_whitespace().next().unwrap();
        let opener = if cfg!(windows) {
            "explorer.exe"
        } else {
            "xdg-open"
        };
        match std::process::Command::new(opener).arg(url).spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            Err(_) => weak.unwrap().set_status(
                crate::i18n::text(
                    "Skopiuj adres źródeł do przeglądarki.",
                    "Copy the source URL into your browser.",
                )
                .into(),
            ),
        }
    });
    document_labels(ui);
    ui.on_document(|i| {
        documents()
            .get(i as usize)
            .map(|d| d.1.into())
            .unwrap_or_default()
    });
    set_color(ui, Color::from_rgb_u8(104, 80, 230), false);
    let weak = ui.as_weak();
    ui.on_pick(move |c| set_color(&weak.unwrap(), c, false));
    let weak = ui.as_weak();
    ui.on_pick_hsv(move |h, s, v| {
        let ui = weak.unwrap();
        ui.set_hue(h);
        ui.set_sat(s);
        ui.set_val(v);
        set_color(&ui, Color::from_hsva(h, s, v, 1.), true);
    });
    let weak = ui.as_weak();
    ui.on_valid_hex(|value| parse_hex(&value).is_some());
    ui.on_apply_hex(move || {
        let ui = weak.unwrap();
        let Some(c) = parse_hex(&ui.get_hex()) else {
            return;
        };
        set_color(&ui, c, false);
        if ui.get_live() {
            ui.invoke_send_rgb(c.red().into(), c.green().into(), c.blue().into());
        }
    });
    let weak = ui.as_weak();
    ui.on_filter(move || filter(&weak.unwrap()));
    let weak = ui.as_weak();
    ui.on_adjust(move |action, value| {
        let ui = weak.unwrap();
        if !ui.get_live() {
            return;
        }
        let pct = Percent::try_from(value).ok();
        let cmd = match action {
            crate::Adjustment::White if ui.get_can_white() => {
                pct.map(|p| Command::Mode(Mode::White(p)))
            }
            crate::Adjustment::Ct if ui.get_can_ct() => {
                pct.map(|warm| Command::Mode(Mode::Ct(WhiteMix { warm })))
            }
            crate::Adjustment::Speed if ui.get_can_speed() => pct.map(Command::Speed),
            crate::Adjustment::Effect => {
                effect(&ui).map(|key| Command::Mode(Mode::Effect { key, speed: None }))
            }
            crate::Adjustment::Mic if ui.get_can_mic() => Some(Command::Microphone(value != 0)),
            crate::Adjustment::Sensitivity if ui.get_can_mic() => pct.map(Command::Sensitivity),
            crate::Adjustment::Eq if ui.get_can_mic() && (0..=255).contains(&value) => family(&ui)
                .map(|catalog| {
                    Command::Mode(Mode::Effect {
                        key: EffectKey {
                            driver: Driver::Fff0,
                            catalog,
                            kind: EffectKind::Sound,
                            id: value as u16,
                        },
                        speed: None,
                    })
                }),
            _ => None,
        };
        if let Some(cmd) = cmd {
            send(Request::Send(cmd));
        }
    });
}

pub fn recent(ui: &MainWindow, c: Color) {
    let list: Vec<_> = std::iter::once(c)
        .chain(ui.get_recent().iter().filter(|old| *old != c))
        .take(6)
        .collect();
    ui.set_recent(ModelRc::from(list.as_slice()));
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use lumalink::{
        model::{OperationError, Phase},
        protocol::fff0::{self, Encoder},
    };

    #[test]
    fn hex_is_exact_and_preserves_bytes() {
        for s in ["#ff7020", "FF7020", "  #Ff7020  "] {
            assert_eq!(parse_hex(s), Some(Color::from_rgb_u8(255, 112, 32)));
        }
        for s in [
            "", "#abc", "##00000", "+ff111", "12345678", "niehex", "żółć",
        ] {
            assert_eq!(parse_hex(s), None);
        }
    }

    #[test]
    fn filtered_catalog_keeps_family_kind_and_id() {
        for (family, scenes, count, name) in [
            (Catalog::Melk, false, 213, "MELK-OA21 A1"),
            (Catalog::Melk, true, 28, "MELK-OA21 A1"),
            (Catalog::Lotus, false, 29, "ELK-X"),
            (Catalog::Lotus, true, 0, "ELK-X"),
        ] {
            let entries = matches(family, scenes, "");
            assert_eq!(entries.len(), count);
            let encoder = Encoder::new(name).unwrap();
            for entry in entries {
                assert_eq!(entry.key.catalog, family);
                assert_eq!(entry.key.kind == EffectKind::HardwareScene, scenes);
                assert!(matches(family, scenes, &entry.key.id.to_string()).contains(&entry));
                assert!(matches(family, scenes, entry.name).contains(&entry));
                let frames = encoder
                    .encode(
                        Output::Main,
                        Command::Mode(Mode::Effect {
                            key: entry.key,
                            speed: None,
                        }),
                    )
                    .unwrap();
                assert_eq!(frames.len(), 1);
                assert_eq!(frames[0][2], if scenes { 0x31 } else { 3 });
            }
        }
        assert!(!matches(Catalog::Melk, false, "bASic").is_empty());
        assert!(matches(Catalog::Melk, false, "does not exist").is_empty());
    }

    #[test]
    fn actionable_errors_are_distinct() {
        use OperationError::*;
        for (error, hint) in [
            (PermissionDenied, "uprawnienia"),
            (AdapterUnavailable, "adaptera"),
            (Disconnected, "Utracono"),
            (ProfileMismatch, "FFF3"),
            (Timeout(Phase::Connect), "zasięg"),
            (Timeout(Phase::Write), "Sprawdź światło"),
        ] {
            assert!(crate::control::explain(error).contains(hint));
        }
    }

    #[test]
    fn bundled_licenses_include_full_gpl_and_upstream_notice() {
        assert!(documents()[0].1.contains("END OF TERMS AND CONDITIONS"));
        assert!(
            documents()[1]
                .1
                .contains("Copyright (c) 2026 LED Union contributors")
        );
        assert!(documents()[1].1.contains("THE SOFTWARE IS PROVIDED"));
        assert!(documents().iter().all(|(_, text)| !text.is_empty()));
    }

    // Run on the same thread and backend as the Slint integration test.
    pub(crate) fn check_callbacks() {
        let ui = MainWindow::new().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        bind(&ui, move |r| tx.send(r).unwrap());
        profile(&ui, fff0::profile("MELK-OA21 A1").as_ref());
        assert!(!ui.get_can_white() && !ui.get_can_ct());
        assert!(ui.get_can_scene() && ui.get_can_mic());
        ui.invoke_adjust(crate::Adjustment::Speed, 20);
        ui.set_ready(true);
        ui.set_hex("ff70".into());
        assert!(ui.get_invalid_hex());
        ui.set_hex("#FF7020".into());
        assert!(!ui.get_invalid_hex());
        ui.set_closing(true);
        ui.invoke_adjust(crate::Adjustment::Speed, 20);
        ui.set_closing(false);
        ui.set_multi(true);
        ui.invoke_adjust(crate::Adjustment::Speed, 20);
        ui.set_multi(false);
        ui.invoke_adjust(crate::Adjustment::White, 30);
        ui.invoke_adjust(crate::Adjustment::Ct, 40);
        ui.invoke_adjust(crate::Adjustment::Speed, 101);
        assert!(rx.try_recv().is_err());
        ui.invoke_pick_hsv(120., 1., 1.);
        assert_eq!(ui.get_hex(), "#00FF00");
        ui.invoke_pick(Color::from_rgb_u8(255, 0, 0));
        assert_eq!(ui.get_hue(), 0.);
        for (name, white, ct) in [
            ("MELK-XW", true, false),
            ("MELK-XCT", false, true),
            ("ELK-X", true, true),
            ("CLK-X", true, true),
            ("XSL-X", true, true),
        ] {
            profile(&ui, fff0::profile(name).as_ref());
            assert_eq!((ui.get_can_white(), ui.get_can_ct()), (white, ct));
        }
        assert!(!ui.get_can_scene());
        let next = || match rx.try_recv().unwrap() {
            Request::Send(c) => c,
            _ => panic!(),
        };
        use crate::Adjustment::*;
        for (action, value) in [
            (White, 30),
            (Ct, 40),
            (Speed, 90),
            (Mic, 1),
            (Sensitivity, 20),
            (Eq, 3),
        ] {
            ui.invoke_adjust(action, value);
            let command = next();
            let frames = Encoder::new("ELK-X")
                .unwrap()
                .encode(Output::Main, command)
                .unwrap();
            let expected = match action {
                White => [5, 1, 30, 255],
                Ct => [5, 2, 40, 60],
                Speed => [2, 90, 255, 255],
                Mic => [7, 1, 255, 255],
                Sensitivity => [6, 20, 255, 255],
                Eq => [3, 131, 4, 255],
                _ => unreachable!(),
            };
            assert_eq!(frames[0][2..6], expected);
        }
        for (name, scene, count) in [
            ("ELK-X", false, 29),
            ("MELK-X", false, 213),
            ("MELK-X", true, 28),
        ] {
            profile(&ui, fff0::profile(name).as_ref());
            ui.set_scenes(scene);
            ui.invoke_filter();
            assert_eq!(ui.get_effects().row_count(), count);
            for i in 0..count {
                ui.set_effect_index(i as i32);
                ui.invoke_adjust(Effect, 0);
                assert!(
                    Encoder::new(name)
                        .unwrap()
                        .encode(Output::Main, next())
                        .is_ok()
                );
            }
        }
    }
}
