// SPDX-License-Identifier: GPL-3.0-only

use crate::{MainWindow, Request};
use lumalink::{
    model::{
        Catalog, Command, Driver, EffectKey, EffectKind, Mode, Output, Percent, Profile, WhiteMix,
    },
    protocol::catalog,
};
use slint::{Color, ComponentHandle, Model, ModelNotify, ModelRc, ModelTracker, SharedString};
use std::{any::Any, cell::RefCell, rc::Rc, time::Duration};

/// Zero-copy view over static catalog entries. Formats each row on demand
/// instead of allocating up to 213 `SharedString`s on every filter change.
struct CatalogModel {
    entries: Vec<&'static catalog::Entry>,
    notify: ModelNotify,
}

impl CatalogModel {
    fn model(entries: Vec<&'static catalog::Entry>) -> ModelRc<SharedString> {
        ModelRc::new(Self {
            entries,
            notify: ModelNotify::default(),
        })
    }
}

pub fn catalog_model(
    family: Catalog,
    scenes: bool,
    query: &str,
    candle: bool,
) -> (ModelRc<SharedString>, Vec<&'static catalog::Entry>) {
    let list = matching_entries(family, scenes, query, candle);
    let model = CatalogModel::model(list.clone());
    (model, list)
}

impl Model for CatalogModel {
    type Data = SharedString;

    fn row_count(&self) -> usize {
        self.entries.len()
    }

    fn row_data(&self, row: usize) -> Option<Self::Data> {
        let e = self.entries.get(row)?;
        Some(
            format!(
                "{}  ·  {}  ·  #{}",
                e.group.unwrap_or("Lotus"),
                e.name,
                e.key.id
            )
            .into(),
        )
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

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

pub fn describe_reported(look: lumalink::model::Look) -> String {
    let mut parts = Vec::new();
    if let Some(on) = look.power {
        parts.push(
            if on {
                crate::i18n::text("Włączone", "On")
            } else {
                crate::i18n::text("Wyłączone", "Off")
            }
            .to_string(),
        );
    }
    if let Some(b) = look.brightness {
        parts.push(tr_format!("jasność {}%", "brightness {}%", b.value()));
    }
    match look.mode {
        Some(Mode::Rgb(c)) => parts.push(format!("#{:02X}{:02X}{:02X}", c.red, c.green, c.blue)),
        Some(Mode::White(w)) => parts.push(tr_format!("biel {}%", "white {}%", w.value())),
        Some(Mode::Ct(m)) => parts.push(tr_format!("ciepła {}%", "warm {}%", m.warm.value())),
        Some(Mode::Effect { key, speed, .. }) => {
            let mut s = tr_format!("efekt #{}", "effect #{}", key.id);
            if let Some(sp) = speed {
                s.push_str(&tr_format!(" · {}%", " · {}%", sp.value()));
            }
            parts.push(s);
        }
        None => {}
    }
    if parts.is_empty() {
        String::new()
    } else {
        tr_format!(
            "Stan kontrolera: {}",
            "Controller state: {}",
            parts.join(" · ")
        )
    }
}

pub fn apply_reported(ui: &MainWindow, look: lumalink::model::Look) {
    if let Some(b) = look.brightness {
        ui.set_light(f32::from(b.value()));
    }
    match look.mode {
        Some(Mode::Rgb(c)) => {
            set_color(ui, Color::from_rgb_u8(c.red, c.green, c.blue), false);
            ui.set_tab(0);
        }
        Some(Mode::White(w)) => {
            ui.set_white_level(f32::from(w.value()));
            if ui.get_can_white() {
                ui.set_tab(1);
            }
        }
        Some(Mode::Ct(m)) => {
            ui.set_warm(f32::from(m.warm.value()));
            if ui.get_can_ct() {
                ui.set_tab(1);
            }
        }
        Some(Mode::Effect {
            key,
            speed,
            brightness,
        }) => {
            if let Some(sp) = speed {
                ui.set_speed(f32::from(sp.value()));
            }
            if let Some(br) = brightness {
                ui.set_effect_light(f32::from(br.value()));
            }
            if let Some(cat) = ui.get_effects().as_any().downcast_ref::<CatalogModel>()
                && let Some(pos) = cat.entries.iter().position(|e| e.key == key)
            {
                ui.set_effect_index(pos as i32);
            }
            ui.set_tab(2);
        }
        None => {}
    }
}

fn family(ui: &MainWindow) -> Option<Catalog> {
    match ui.get_family().as_str() {
        "MELK" => Some(Catalog::Melk),
        "Lotus" => Some(Catalog::Lotus),
        "Triones" => Some(Catalog::Triones),
        "MagicHome" => Some(Catalog::MagicHome),
        "LEDnetWF" => Some(Catalog::LednetWf),
        _ => None,
    }
}

pub fn profile(ui: &MainWindow, p: Option<&Profile>) {
    let caps = p
        .and_then(|p| p.outputs.get(&Output::Main))
        .cloned()
        .unwrap_or_default();
    capabilities(ui, caps);
    let label = match p {
        None => "",
        Some(p) => match p.key.driver {
            Driver::Fff0 => match p.outputs.get(&Output::Main).and_then(|c| c.effects) {
                Some(Catalog::Melk) => "fff0 / MELK",
                Some(Catalog::Lotus) => "fff0 / Lotus",
                _ => "fff0",
            },
            Driver::Triones => "triones / Triones",
            Driver::MagicHome => "magichome / MagicHome",
            Driver::LednetWf => "lednetwf / LEDnetWF",
            Driver::Govee => {
                if p.key.variant == "govee_rgbic" {
                    "govee / Govee RGBIC"
                } else {
                    "govee / Govee RGB"
                }
            }
        },
    };
    ui.set_driver_label(label.into());
}

pub fn capabilities(ui: &MainWindow, caps: lumalink::model::Capabilities) {
    ui.invoke_cancel_live();
    ui.set_driver_label(SharedString::default());
    ui.set_family(
        match caps.effects {
            Some(Catalog::Melk) => "MELK",
            Some(Catalog::Lotus) => "Lotus",
            Some(Catalog::Triones) => "Triones",
            Some(Catalog::MagicHome) => "MagicHome",
            Some(Catalog::LednetWf) => "LEDnetWF",
            None => "",
        }
        .into(),
    );
    ui.set_can_brightness(caps.brightness.is_some());
    ui.set_can_white(caps.white);
    ui.set_can_ct(caps.ct);
    ui.set_can_mic(caps.microphone);
    ui.set_can_speed(caps.speed.is_some());
    ui.set_can_candle(caps.candle);
    ui.set_can_effect_brightness(caps.effect_brightness);
    ui.set_can_scene(caps.hardware_scenes);
    ui.set_tab(0);
    ui.set_scenes(false);
    ui.set_query("".into());
    filter(ui);
}

fn matching_entries(
    family: Catalog,
    scenes: bool,
    query: &str,
    candle: bool,
) -> Vec<&'static catalog::Entry> {
    let q = query.trim().to_lowercase();
    catalog::entries(family)
        .iter()
        .chain(
            catalog::CANDLES
                .iter()
                .filter(|_| candle && family == Catalog::LednetWf),
        )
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
        .map(|c| matching_entries(c, ui.get_scenes(), &ui.get_query(), ui.get_can_candle()))
        .unwrap_or_default();
    ui.set_effects(CatalogModel::model(list));
    ui.set_effect_index(0);
}

fn effect(ui: &MainWindow) -> Option<EffectKey> {
    ui.get_effects()
        .as_any()
        .downcast_ref::<CatalogModel>()?
        .entries
        .get(usize::try_from(ui.get_effect_index()).ok()?)
        .map(|entry| entry.key)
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

fn adjustment(ui: &MainWindow, action: crate::Adjustment, value: i32) -> Option<Command> {
    let pct = Percent::try_from(value).ok();
    match action {
        crate::Adjustment::White if ui.get_can_white() => {
            pct.map(|p| Command::Mode(Mode::White(p)))
        }
        crate::Adjustment::Ct if ui.get_can_ct() => {
            pct.map(|warm| Command::Mode(Mode::Ct(WhiteMix { warm })))
        }
        crate::Adjustment::Speed | crate::Adjustment::Effect
            if matches!(
                family(ui),
                Some(Catalog::LednetWf | Catalog::Triones | Catalog::MagicHome)
            ) =>
        {
            let speed = if action == crate::Adjustment::Speed {
                pct?
            } else {
                Percent::try_from(ui.get_speed().round() as i32).ok()?
            };
            let brightness = if ui.get_can_effect_brightness() {
                Some(Percent::try_from(ui.get_effect_light().round() as i32).ok()?)
            } else {
                None
            };
            Some(Command::Mode(Mode::Effect {
                key: effect(ui)?,
                speed: Some(speed),
                brightness,
            }))
        }
        crate::Adjustment::Speed if ui.get_can_speed() => pct.map(Command::Speed),
        crate::Adjustment::Effect => effect(ui).map(|key| {
            Command::Mode(Mode::Effect {
                key,
                speed: None,
                brightness: None,
            })
        }),
        crate::Adjustment::Mic if ui.get_can_mic() => Some(Command::Microphone(value != 0)),
        crate::Adjustment::Sensitivity if ui.get_can_mic() => pct.map(Command::Sensitivity),
        crate::Adjustment::Eq
            if family(ui) != Some(Catalog::LednetWf)
                && ui.get_can_mic()
                && (0..=255).contains(&value) =>
        {
            family(ui).map(|catalog| {
                Command::Mode(Mode::Effect {
                    brightness: None,
                    key: EffectKey {
                        driver: Driver::Fff0,
                        catalog,
                        kind: EffectKind::Sound,
                        id: value as u16,
                    },
                    speed: None,
                })
            })
        }
        _ => None,
    }
}

// One final value per independent control. All modes share the same output.
// Keep the order of the last edits, e.g. select an effect before setting speed.
#[derive(Default)]
struct LiveEdits(Vec<Command>);

impl LiveEdits {
    fn supersede(&mut self, cmd: Command) {
        self.0.retain(|old| match cmd {
            Command::Power(_) => false,
            Command::Microphone(_) => !matches!(old, Command::Mode(Mode::Effect { key, .. }) if key.kind == EffectKind::Sound),
            _ => std::mem::discriminant(old) != std::mem::discriminant(&cmd),
        });
    }

    fn push(&mut self, cmd: Command) {
        self.supersede(cmd);
        self.0.push(cmd);
    }
}

pub fn bind(
    ui: &MainWindow,
    send: impl Fn(Request) + 'static,
) -> impl Fn(Command) + Clone + 'static {
    let send = Rc::new(send);
    let pending_live = Rc::new(RefCell::new(LiveEdits::default()));
    let live_timer = Rc::new(slint::Timer::default());
    let pending = pending_live.clone();
    let timer = live_timer.clone();
    ui.on_cancel_live(move || {
        timer.stop();
        pending.borrow_mut().0.clear();
    });
    let schedule_live = {
        let weak = ui.as_weak();
        let pending = pending_live.clone();
        let timer = live_timer.clone();
        let send = send.clone();
        move |cmd: Command| {
            let Some(ui) = weak.upgrade() else { return };
            if !ui.get_live_control() || !ui.get_live() {
                return;
            }
            if matches!(cmd, Command::Brightness(_)) && !ui.get_can_brightness() {
                return;
            }
            pending.borrow_mut().push(cmd);
            if !timer.running() {
                let weak_fire = weak.clone();
                let pending_fire = pending.clone();
                let send_fire = send.clone();
                timer.start(
                    slint::TimerMode::SingleShot,
                    Duration::from_millis(60),
                    move || {
                        let Some(ui) = weak_fire.upgrade() else {
                            return;
                        };
                        if !ui.get_live_control() || !ui.get_live() {
                            pending_fire.borrow_mut().0.clear();
                            return;
                        }
                        let edits = std::mem::take(&mut pending_fire.borrow_mut().0);
                        for cmd in edits {
                            send_fire(Request::Send(cmd));
                        }
                    },
                );
            }
        }
    };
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
    let live_pick = schedule_live.clone();
    ui.on_pick(move |c| {
        set_color(&weak.unwrap(), c, false);
        live_pick(Command::Mode(Mode::Rgb(lumalink::model::Rgb {
            red: c.red(),
            green: c.green(),
            blue: c.blue(),
        })));
    });
    let weak = ui.as_weak();
    let live_hsv = schedule_live.clone();
    ui.on_pick_hsv(move |h, s, v| {
        let ui = weak.unwrap();
        ui.set_hue(h);
        ui.set_sat(s);
        ui.set_val(v);
        let c = Color::from_hsva(h, s, v, 1.);
        set_color(&ui, c, true);
        live_hsv(Command::Mode(Mode::Rgb(lumalink::model::Rgb {
            red: c.red(),
            green: c.green(),
            blue: c.blue(),
        })));
    });
    let live_bright = schedule_live.clone();
    ui.on_live_brightness(move |value| {
        if let Ok(p) = Percent::try_from(value) {
            live_bright(Command::Brightness(p));
        }
    });
    let weak = ui.as_weak();
    let live_adj = schedule_live;
    ui.on_live_adjust(move |action, value| {
        let ui = weak.unwrap();
        if ui.get_live_control()
            && ui.get_live()
            && !matches!(action, crate::Adjustment::Mic)
            && let Some(cmd) = adjustment(&ui, action, value)
        {
            live_adj(cmd);
        }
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
    let manual = move |cmd: Command| {
        pending_live.borrow_mut().supersede(cmd);
        if pending_live.borrow().0.is_empty() {
            live_timer.stop();
        }
        send(Request::Send(cmd));
    };
    let adjust = manual.clone();
    ui.on_adjust(move |action, value| {
        let ui = weak.unwrap();
        if ui.get_live()
            && let Some(cmd) = adjustment(&ui, action, value)
        {
            adjust(cmd);
        }
    });
    manual
}

#[allow(dead_code)]
pub fn recent(ui: &MainWindow, c: Color) {
    let list: Vec<_> = std::iter::once(c)
        .chain(ui.get_recent().iter().filter(|old| *old != c))
        .take(6)
        .collect();
    ui.set_recent(ModelRc::from(list.as_slice()));
}

pub enum ReportExport {
    Clipboard,
    SavedFile(std::path::PathBuf),
}

/// Build an anonymized Markdown diagnostic report suitable for F6/hardware bug reports.
/// Never includes device aliases, Bluetooth addresses, or peripheral identifiers.
pub fn diagnostic_report(ui: &MainWindow, events: &[String]) -> String {
    let size = ui.window().size();
    let scale = (ui.window().scale_factor() * 100.0).round() as i32;
    let family = ui.get_family();
    let driver_label = ui.get_driver_label();
    let profile = if ui.get_multi() && ui.get_target_count() > 0 && family.is_empty() {
        "mixed".to_string()
    } else if !driver_label.is_empty() {
        driver_label.to_string()
    } else if family.is_empty() {
        "none".to_string()
    } else {
        match family.as_str() {
            "MELK" | "Lotus" => format!("fff0 / {family}"),
            "Triones" => "triones / Triones".to_string(),
            "MagicHome" => "magichome / MagicHome".to_string(),
            "LEDnetWF" => "lednetwf / LEDnetWF".to_string(),
            other => other.to_string(),
        }
    };
    let mut caps = vec!["RGB"];
    if ui.get_can_brightness() {
        caps.push("Brightness");
    }
    if ui.get_can_white() {
        caps.push("W");
    }
    if ui.get_can_ct() {
        caps.push("CT");
    }
    if ui.get_can_mic() {
        caps.push("Microphone");
    }
    if ui.get_can_scene() {
        caps.push("Built-in scenes");
    }
    let gatt_mode = ui.get_gatt_mode();
    let gatt_target = ui.get_gatt_target();
    let gatt_ep = if gatt_target.is_empty() {
        "endpoint unavailable"
    } else {
        gatt_target.as_str()
    };
    let gatt = if ui.get_ready() {
        if gatt_mode.is_empty() {
            format!("{gatt_ep} · ready")
        } else {
            format!("{gatt_ep} · ready ({gatt_mode})")
        }
    } else if ui.get_idle() || ui.get_scanning() {
        "no session".to_string()
    } else if ui.get_closing() {
        "closing".to_string()
    } else {
        "connecting and verifying".to_string()
    };
    let mut out = format!(
        "# LumaLink Diagnostic Report\n\
         - Version: {}\n\
         - Source: {}\n\
         - OS / Arch: {} / {}\n\
         - Renderer: {}\n\
         - Window: {}x{} px @ {}%\n\
         - Profile: {profile}\n\
         - Capabilities: {}\n\
         - GATT: {gatt}\n\
         - Recent events (newest first, redacted):\n",
        env!("CARGO_PKG_VERSION"),
        env!("LUMALINK_SOURCE"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        ui.get_renderer(),
        size.width,
        size.height,
        scale,
        caps.join(", "),
    );
    if events.is_empty() {
        out.push_str("  - (none)\n");
    } else {
        for line in events.iter().rev().take(32) {
            out.push_str("  - ");
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn try_clipboard_cmd(program: &str, args: &[&str], text: &str) -> bool {
    use std::{
        io::Write,
        process::{Command as Process, Stdio},
    };
    let Ok(mut child) = Process::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take()
        && stdin.write_all(text.as_bytes()).is_err()
    {
        return false;
    }
    child.wait().is_ok_and(|s| s.success())
}

pub fn export_report(report: &str) -> std::io::Result<ReportExport> {
    #[cfg(windows)]
    {
        if try_clipboard_cmd("clip.exe", &[], report) {
            return Ok(ReportExport::Clipboard);
        }
    }
    #[cfg(not(windows))]
    {
        let candidates: &[(&str, &[&str])] = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            &[
                ("wl-copy", &[]),
                ("xclip", &["-selection", "clipboard"]),
                ("xsel", &["--clipboard", "--input"]),
            ]
        } else {
            &[
                ("xclip", &["-selection", "clipboard"]),
                ("xsel", &["--clipboard", "--input"]),
                ("wl-copy", &[]),
            ]
        };
        for &(prog, args) in candidates {
            if try_clipboard_cmd(prog, args, report) {
                return Ok(ReportExport::Clipboard);
            }
        }
    }
    let path = std::env::temp_dir().join("lumalink-diagnostics.md");
    std::fs::write(&path, report)?;
    Ok(ReportExport::SavedFile(path))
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
            let entries = matching_entries(family, scenes, "", false);
            assert_eq!(entries.len(), count);
            let encoder = Encoder::new(name).unwrap();
            for entry in entries {
                assert_eq!(entry.key.catalog, family);
                assert_eq!(entry.key.kind == EffectKind::HardwareScene, scenes);
                assert!(
                    matching_entries(family, scenes, &entry.key.id.to_string(), false)
                        .contains(&entry)
                );
                assert!(matching_entries(family, scenes, entry.name, false).contains(&entry));
                let frames = encoder
                    .encode(
                        Output::Main,
                        Command::Mode(Mode::Effect {
                            brightness: None,
                            key: entry.key,
                            speed: None,
                        }),
                    )
                    .unwrap();
                assert_eq!(frames.len(), 1);
                assert_eq!(frames[0][2], if scenes { 0x31 } else { 3 });
            }
        }
        assert!(!matching_entries(Catalog::Melk, false, "bASic", false).is_empty());
        assert!(matching_entries(Catalog::Melk, false, "does not exist", false).is_empty());
    }

    #[test]
    fn live_edits_preserve_independent_values_and_manual_overrides() {
        let mut edits = LiveEdits::default();
        for n in 0..=100 {
            let p = Percent::try_from(n).unwrap();
            edits.push(Command::Brightness(p));
            edits.push(Command::Speed(p));
            edits.push(Command::Sensitivity(p));
        }
        assert_eq!(
            edits.0,
            [
                Command::Brightness(Percent::FULL),
                Command::Speed(Percent::FULL),
                Command::Sensitivity(Percent::FULL),
            ]
        );
        edits.supersede(Command::Speed(Percent::ZERO));
        assert_eq!(
            edits.0,
            [
                Command::Brightness(Percent::FULL),
                Command::Sensitivity(Percent::FULL)
            ]
        );
        edits.supersede(Command::Power(false));
        assert!(edits.0.is_empty());
    }

    #[test]
    fn actionable_errors_are_distinct() {
        use OperationError::*;
        for (error, hint) in [
            (PermissionDenied, "uprawnienia"),
            (AdapterUnavailable, "adaptera"),
            (Disconnected, "Utracono"),
            (ProfileMismatch, "GATT"),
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
        let _manual = bind(&ui, move |r| tx.send(r).unwrap());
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
        profile(
            &ui,
            lumalink::protocol::lednetwf::profile("LEDnetWF010033AABBCC").as_ref(),
        );
        assert!(!ui.get_can_brightness() && !ui.get_can_mic());
        assert!(!diagnostic_report(&ui, &[]).contains("FFF0 / FFF3"));
        ui.invoke_adjust(Eq, 1);
        ui.invoke_adjust(Sensitivity, 100);
        assert!(rx.try_recv().is_err());
        ui.invoke_adjust(Effect, 0);
        assert!(
            matches!(next(), Command::Mode(Mode::Effect { key, .. }) if key.driver == Driver::LednetWf)
        );
        assert!(ui.get_can_speed() && ui.get_can_effect_brightness());
        ui.set_effect_index(7);
        ui.set_effect_light(42.);
        ui.set_speed(80.);
        for action in [Speed, Effect] {
            ui.invoke_adjust(action, 80);
            assert!(
                matches!(next(),Command::Mode(Mode::Effect{key,speed:Some(s),brightness:Some(b)}) if key.id == 44 && s.value()==80 && b.value()==42)
            );
        }
        profile(
            &ui,
            lumalink::protocol::lednetwf::profile("LEDnetWF010035AABBCC").as_ref(),
        );
        assert!(ui.get_can_speed() && !ui.get_can_effect_brightness());
        ui.invoke_adjust(Speed, 0);
        assert!(matches!(
            next(),
            Command::Mode(Mode::Effect {
                speed: Some(Percent::ZERO),
                brightness: None,
                ..
            })
        ));
        profile(
            &ui,
            lumalink::protocol::lednetwf::profile("LEDnetWF010008AABBCC").as_ref(),
        );
        assert!(ui.get_can_mic() && ui.get_can_brightness());
        assert_eq!(ui.get_effects().row_count(), 23);
        ui.invoke_adjust(Eq, 2);
        assert!(rx.try_recv().is_err());
        // Live effect adjustment must stay silent when live_control is off or not live.
        profile(&ui, fff0::profile("MELK-OA21 A1").as_ref());
        ui.set_effect_index(1);
        ui.set_live_control(false);
        ui.set_ready(true);
        ui.invoke_live_adjust(Effect, 0);
        assert!(rx.try_recv().is_err());
        ui.set_live_control(true);
        ui.set_ready(false);
        ui.invoke_live_adjust(Effect, 0);
        assert!(rx.try_recv().is_err());
    }
}
