// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{
    DeviceRow, Request, SceneAction,
    scenes::{self, Play},
};
use lumalink::{
    model::{
        Command, Driver, EffectKey, EffectKind, EndpointId, Look, Mode, Outcome, Output, Percent,
        Rgb, Scene, SceneId, WhiteMix,
    },
    protocol::catalog,
};
use std::collections::HashSet;
use tokio::sync::mpsc as channel;

#[derive(Default)]
pub(super) struct Editor {
    draft: Vec<(EndpointId, Look)>,
    editing: Option<SceneId>,
    playing: String,
    plays: Vec<Play>,
    selected: HashSet<DeviceId>,
    scene_catalog: Vec<&'static catalog::Entry>,
}

fn alias(data: &Config, id: DeviceId) -> String {
    data.devices.iter().find(|d| d.id() == id).map_or_else(
        || crate::i18n::text("Brak urządzenia", "Device missing").into(),
        |d| {
            format!(
                "{} · {}",
                d.alias,
                d.binding
                    .as_ref()
                    .map_or(crate::i18n::text("bez powiązania", "unbound"), |b| b
                        .peripheral
                        .as_str())
            )
        },
    )
}
fn hex(c: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", c.red, c.green, c.blue)
}
fn describe_command(cmd: Command) -> String {
    match cmd {
        Command::Power(on) => {
            if on {
                crate::i18n::text("włącz", "on").into()
            } else {
                crate::i18n::text("wyłącz", "off").into()
            }
        }
        Command::Brightness(b) => tr_format!("jasność {}%", "brightness {}%", b.value()),
        Command::Mode(Mode::Rgb(c)) => hex(c),
        Command::Mode(Mode::White(w)) => tr_format!("biel {}%", "white {}%", w.value()),
        Command::Mode(Mode::Ct(m)) => tr_format!("ciepła {}%", "warm {}%", m.warm.value()),
        Command::Mode(Mode::Effect {
            key,
            speed,
            brightness,
        }) => {
            let kind = match key.kind {
                EffectKind::Effect => crate::i18n::text("efekt", "effect"),
                EffectKind::Sound => "EQ",
                EffectKind::HardwareScene => crate::i18n::text("scena sprzętowa", "built-in scene"),
            };
            format!(
                "{:?} {kind} #{}{}{}",
                key.catalog,
                key.id,
                speed.map_or_else(String::new, |s| tr_format!(
                    " · szybkość {}%",
                    " · speed {}%",
                    s.value()
                )),
                brightness.map_or_else(String::new, |b| tr_format!(
                    " · jasność {}%",
                    " · brightness {}%",
                    b.value()
                ))
            )
        }
        Command::Speed(s) => tr_format!("szybkość {}%", "speed {}%", s.value()),
        _ => String::new(),
    }
}

fn description(look: Look) -> String {
    let parts = look
        .commands()
        .into_iter()
        .map(describe_command)
        .collect::<Vec<_>>();
    if parts.is_empty() {
        crate::i18n::text("ustaw wartości", "set values").into()
    } else {
        parts.join(" · ")
    }
}

// A scene contains at most one command for each parameter. The last confirmed
// frame therefore identifies the complete prefix, including effect speed.
fn report_detail(progress: scenes::Progress) -> String {
    let status = scenes::status(progress.outcome);
    if !matches!(
        progress.outcome,
        Some(Outcome::Unknown(_) | Outcome::PartiallySent(_))
    ) {
        return format!("{} · {status}", description(progress.look));
    }
    let mut steps = Vec::new();
    for cmd in progress.look.commands() {
        if let Command::Mode(Mode::Effect {
            brightness: None,
            key,
            speed: Some(speed),
        }) = cmd
            && key.driver == Driver::Fff0
        {
            steps.push(Command::Speed(speed));
            steps.push(Command::Mode(Mode::Effect {
                key,
                speed: None,
                brightness: None,
            }));
        } else {
            steps.push(cmd);
        }
    }
    let done = progress
        .last
        .and_then(|last| steps.iter().position(|c| *c == last))
        .map_or(0, |i| i + 1);
    let mut details = vec![status];
    if done > 0 {
        let sent = steps[..done]
            .iter()
            .copied()
            .map(describe_command)
            .collect::<Vec<_>>()
            .join(", ");
        details.push(tr_format!("Ukończono {sent}", "Completed {sent}"));
    }
    let mut next = done;
    if matches!(progress.outcome, Some(Outcome::Unknown(_)))
        && let Some(cmd) = steps.get(next)
    {
        details.push(tr_format!(
            "Niepewny zapis — {}",
            "Uncertain write — {}",
            describe_command(*cmd)
        ));
        next += 1;
    }
    if next < steps.len() {
        let rest = steps[next..]
            .iter()
            .copied()
            .map(describe_command)
            .collect::<Vec<_>>()
            .join(", ");
        details.push(tr_format!("Nie wysłano — {rest}", "Not sent — {rest}"));
    }
    details.join(" · ")
}

fn pct(value: &str) -> io::Result<Percent> {
    value
        .trim()
        .parse::<i32>()
        .ok()
        .and_then(|v| Percent::try_from(v).ok())
        .ok_or_else(|| {
            io::Error::other(crate::i18n::text(
                "Podaj liczbę całkowitą od 0 do 100.",
                "Enter an integer from 0 to 100.",
            ))
        })
}
fn read(ui: &MainWindow, target: &groups::Target, data: &Config) -> io::Result<Look> {
    let mut look = Look {
        power: match ui.get_local_power() {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        },
        ..Default::default()
    };
    if look.power == Some(false) {
        return Ok(look);
    }
    let brightness = ui.get_local_brightness();
    if !brightness.trim().is_empty() {
        look.brightness = Some(pct(&brightness)?);
    }
    let v = ui.get_local_value();
    look.mode = match ui.get_local_mode() {
        0 => None,
        1 => {
            let c = crate::panel::parse_hex(&v).ok_or_else(|| {
                io::Error::other(crate::i18n::text(
                    "Podaj kolor w formacie #RRGGBB.",
                    "Enter a colour in #RRGGBB format.",
                ))
            })?;
            Some(Mode::Rgb(Rgb {
                red: c.red(),
                green: c.green(),
                blue: c.blue(),
            }))
        }
        2 => Some(Mode::White(pct(&v)?)),
        3 => Some(Mode::Ct(WhiteMix { warm: pct(&v)? })),
        i => {
            let catalog = groups::common([target]).effects.ok_or_else(|| {
                io::Error::other(crate::i18n::text(
                    "Brak katalogu efektów.",
                    "No effect catalogue.",
                ))
            })?;
            let driver = target
                .profile
                .as_ref()
                .map_or(Driver::Fff0, |p| p.key.driver);
            let key = EffectKey {
                driver,
                catalog,
                kind: match i {
                    4 => EffectKind::Effect,
                    5 => EffectKind::HardwareScene,
                    _ => EffectKind::Sound,
                },
                id: v.trim().parse().map_err(|_| {
                    io::Error::other(crate::i18n::text(
                        "Podaj numer z katalogu.",
                        "Enter a catalogue ID.",
                    ))
                })?,
            };
            let speed = ui.get_local_speed();
            Some(Mode::Effect {
                brightness: if driver == Driver::LednetWf {
                    look.brightness.take()
                } else {
                    None
                },
                key,
                speed: if speed.trim().is_empty() {
                    None
                } else {
                    Some(pct(&speed)?)
                },
            })
        }
    };
    let cmds = look.commands();
    let encoder = data
        .devices
        .iter()
        .find(|d| d.id() == target.id)
        .and_then(|d| {
            let name = d.last_ble_name.as_deref()?;
            protocol::encoder_for_name(d.profile_hint.as_ref().map(|k| k.driver), name)
        });
    if cmds.is_empty()
        || cmds.into_iter().any(|cmd| {
            !groups::permits(&[target], cmd)
                || encoder
                    .as_ref()
                    .is_none_or(|e| e.encode(Output::Main, cmd).is_err())
        })
    {
        return Err(io::Error::other(crate::i18n::text(
            "Wybierz co najmniej jedno ustawienie zgodne z profilem i katalogiem urządzenia.",
            "Choose at least one setting supported by the device profile and catalogue.",
        )));
    }
    Ok(look)
}

impl Editor {
    pub(super) fn load(&mut self, ui: &MainWindow, data: &Config, i: usize) {
        ui.set_deleting(false);
        ui.set_local_scenes(model(
            data.scenes
                .iter()
                .map(|s| format!("{} · {}", s.name, s.entries().len())),
        ));
        let current = data.scenes.get(i);
        ui.set_local_index(current.map_or(-1, |_| i as i32));
        self.editing = current.map(|s| s.id);
        self.draft = current.map_or_else(Vec::new, |s| s.entries().to_vec());
        ui.set_scene_name(current.map_or_else(Default::default, |s| s.name.clone().into()));
        self.preview(ui, data);
        self.edit(ui, 0);
        self.sync_catalog(ui, data);
    }
    pub(super) fn preview(&self, ui: &MainWindow, data: &Config) {
        let colors = self
            .draft
            .iter()
            .map(|(_, l)| match l.mode {
                Some(Mode::Rgb(c)) if l.power != Some(false) => {
                    slint::Color::from_rgb_u8(c.red, c.green, c.blue)
                }
                _ => slint::Color::default(),
            })
            .collect::<Vec<_>>();
        ui.set_preview_colors(ModelRc::from(colors.as_slice()));
        ui.set_preview(model(self.draft.iter().map(|(e, look)| {
            format!("{}  —  {}", alias(data, e.device), description(*look))
        })));
    }
    fn edit(&self, ui: &MainWindow, i: usize) {
        let Some((_, look)) = self.draft.get(i) else {
            ui.set_edit_index(-1);
            return;
        };
        ui.set_edit_index(i as i32);
        ui.set_local_power(match look.power {
            Some(true) => 1,
            Some(false) => 2,
            None => 0,
        });
        ui.set_local_brightness(
            look.brightness
                .map_or_else(String::new, |v| v.value().to_string())
                .into(),
        );
        ui.set_local_speed("".into());
        let (mode, value) = match look.mode {
            None => (0, String::new()),
            Some(Mode::Rgb(c)) => (1, hex(c)),
            Some(Mode::White(v)) => (2, v.value().to_string()),
            Some(Mode::Ct(m)) => (3, m.warm.value().to_string()),
            Some(Mode::Effect {
                key,
                speed,
                brightness,
            }) => {
                if let Some(b) = brightness {
                    ui.set_local_brightness(b.value().to_string().into());
                }
                ui.set_local_speed(
                    speed
                        .map_or_else(String::new, |v| v.value().to_string())
                        .into(),
                );
                (
                    match key.kind {
                        EffectKind::Effect => 4,
                        EffectKind::HardwareScene => 5,
                        EffectKind::Sound => 6,
                    },
                    key.id.to_string(),
                )
            }
        };
        ui.set_local_mode(mode);
        ui.set_local_value(value.into());
    }

    pub(super) fn sync_catalog(&mut self, ui: &MainWindow, data: &Config) {
        let mode = ui.get_local_mode();
        let edit_i = usize::try_from(ui.get_edit_index()).ok();
        let catalog = edit_i
            .and_then(|i| self.draft.get(i))
            .and_then(|(e, _)| data.devices.iter().find(|d| d.id() == e.device))
            .and_then(|d| {
                let name = d.last_ble_name.as_deref()?;
                match d.profile_hint.as_ref() {
                    Some(hint) => protocol::profile_for(hint.driver, name),
                    None => protocol::profile(name),
                }
            })
            .and_then(|p| {
                p.outputs
                    .get(&Output::Main)
                    .and_then(|c| c.effects.map(|family| (family, c.candle)))
            });
        let scenes = match mode {
            4 => false,
            5 => true,
            _ => {
                self.scene_catalog.clear();
                ui.set_scene_effects(ModelRc::default());
                ui.set_scene_effect_index(-1);
                return;
            }
        };
        let Some((family, candle)) = catalog else {
            self.scene_catalog.clear();
            ui.set_scene_effects(ModelRc::default());
            ui.set_scene_effect_index(-1);
            return;
        };
        let (model, list) = crate::panel::catalog_model(family, scenes, "", candle);
        let current_id = ui.get_local_value().trim().parse::<u16>().ok();
        let idx = current_id
            .and_then(|id| list.iter().position(|e| e.key.id == id))
            .map_or(-1, |i| i as i32);
        self.scene_catalog = list;
        ui.set_scene_effects(model);
        ui.set_scene_effect_index(idx);
    }

    pub(super) fn pick_catalog(&self, ui: &MainWindow, index: i32) {
        if let Ok(i) = usize::try_from(index)
            && let Some(entry) = self.scene_catalog.get(i)
        {
            ui.set_local_value(entry.key.id.to_string().into());
        }
    }
    pub(super) fn results(&self, ui: &MainWindow, data: &Config) {
        let mut sent = 0;
        let mut pending = 0;
        let rows: Vec<_> = self
            .plays
            .iter()
            .map(|p| {
                let progress = p.progress();
                if progress.outcome == Some(Outcome::Sent) {
                    sent += 1;
                }
                if progress.outcome.is_none() {
                    pending += 1;
                }
                DeviceRow {
                    label: alias(data, p.id).into(),
                    detail: report_detail(progress).into(),
                    available: progress
                        .outcome
                        .is_some_and(|o| !matches!(o, Outcome::Sent | Outcome::Superseded)),
                    selected: self.selected.contains(&p.id),
                }
            })
            .collect();
        ui.set_result_title(
            tr_format!(
                "{} · wysłano {sent}/{} · oczekuje {pending}",
                "{} · sent {sent}/{} · pending {pending}",
                self.playing,
                rows.len()
            )
            .into(),
        );
        ui.set_results(ModelRc::from(rows.as_slice()));
        ui.set_scene_pending(pending > 0);
        ui.set_retry_enabled(!self.selected.is_empty());
    }
}

impl Library {
    fn scene(
        &mut self,
        ui: &MainWindow,
        action: SceneAction,
        i: usize,
        tx: &channel::WeakSender<Request>,
    ) -> io::Result<()> {
        use SceneAction::*;
        ui.set_scene_note("".into());
        if action != Retry {
            ui.set_confirm_retry(false);
        }
        let editor = &mut self.editor;
        match action {
            Clear => editor.load(ui, &self.data, usize::MAX),
            Load => editor.load(ui, &self.data, i),
            Edit => editor.edit(ui, i),
            Remove => {
                if i < editor.draft.len() {
                    editor.draft.remove(i);
                    editor.edit(ui, 0);
                }
            }
            Add | Selection => {
                let ids = if action == Selection {
                    self.selection.ids.clone()
                } else {
                    self.data
                        .devices
                        .get(i)
                        .map(|d| vec![d.id()])
                        .unwrap_or_default()
                };
                if ids
                    .iter()
                    .any(|id| !self.data.devices.iter().any(|d| d.id() == *id))
                {
                    return Err(io::Error::other(crate::i18n::text(
                        "Najpierw zapamiętaj urządzenia lub zapisz grupę.",
                        "Save the devices or a group first.",
                    )));
                }
                for id in ids {
                    let index = editor
                        .draft
                        .iter()
                        .position(|(e, _)| e.device == id)
                        .unwrap_or_else(|| {
                            let mut look = Look::default();
                            if let Some(report) = self.reports.iter().find(|r| r.id == id) {
                                for cmd in report.values.0.iter().flatten() {
                                    look.adjust(*cmd);
                                }
                            }
                            editor.draft.push((
                                EndpointId {
                                    device: id,
                                    output: Output::Main,
                                },
                                look,
                            ));
                            editor.draft.len() - 1
                        });
                    editor.edit(ui, index);
                }
            }
            Set | Save | Delete | Copy => {
                if ui.get_read_only() {
                    return Err(io::Error::other(crate::i18n::text(
                        "Konfiguracja tylko do odczytu.",
                        "Configuration is read only.",
                    )));
                }
                if matches!(action, Set | Save)
                    && let Some((e, look)) = editor.draft.get_mut(ui.get_edit_index() as usize)
                {
                    let row = self.rows.iter().find(|r| r.id == e.device).ok_or_else(|| {
                        io::Error::other(crate::i18n::text(
                            "Usuń brakujący cel lub napraw powiązanie.",
                            "Remove the missing target or fix its binding.",
                        ))
                    })?;
                    *look = read(ui, row, &self.data)?;
                }
                if action == Set {
                    editor.preview(ui, &self.data);
                    return Ok(());
                }
                let mut next = self.data.clone();
                let index = match action {
                    Delete => {
                        if i >= next.scenes.len() {
                            return Ok(());
                        }
                        next.scenes.remove(i);
                        next.prune_automation_scenes();
                        0
                    }
                    Copy => {
                        let Some(mut scene) = next.scenes.get(i).cloned() else {
                            return Ok(());
                        };
                        scene.id = SceneId(config::fresh_id().0);
                        let base = scene.name.chars().take(48).collect::<String>();
                        let mut n = 1;
                        loop {
                            scene.name = tr_format!("{base} · kopia {n}", "{base} · copy {n}");
                            if !next
                                .scenes
                                .iter()
                                .any(|s| s.name.to_lowercase() == scene.name.to_lowercase())
                            {
                                break;
                            }
                            n += 1;
                        }
                        next.scenes.push(scene);
                        next.scenes.len() - 1
                    }
                    _ => {
                        let id = editor
                            .editing
                            .unwrap_or_else(|| SceneId(config::fresh_id().0));
                        let scene =
                            Scene::new(id, ui.get_scene_name().trim().into(), editor.draft.clone())
                                .map_err(|_| {
                                    io::Error::other(crate::i18n::text(
                                        "Powtórzony cel.",
                                        "Duplicate target.",
                                    ))
                                })?;
                        if let Some(idx) = next.scenes.iter().position(|s| s.id == id) {
                            next.scenes[idx] = scene;
                            idx
                        } else {
                            next.scenes.push(scene);
                            next.scenes.len() - 1
                        }
                    }
                };
                next.validate()?;
                self.data = next;
                editor.load(ui, &self.data, index);
                self.render_automation(ui, false);
                self.notify_scheduler();
                self.save(ui);
                return Ok(());
            }
            Toggle => {
                if let Some(p) = editor.plays.get(i)
                    && p.retry().is_some()
                    && !editor.selected.remove(&p.id)
                {
                    editor.selected.insert(p.id);
                }
            }
            Cancel => {
                tx.upgrade()
                    .ok_or_else(|| {
                        io::Error::other(crate::i18n::text(
                            "Brak wątku BLE.",
                            "BLE worker unavailable.",
                        ))
                    })?
                    .try_send(Request::Cancel(editor.plays.clone()))
                    .map_err(|_| {
                        io::Error::other(crate::i18n::text(
                            "Nie udało się anulować sceny.",
                            "Could not cancel the scene.",
                        ))
                    })?;
            }
            Play | Retry => {
                if ui.get_scanning() || ui.get_closing() {
                    return Ok(());
                }
                let mut next;
                let title;
                if action == Play {
                    let Some(scene) = self.data.scenes.get(i) else {
                        return Ok(());
                    };
                    next = scenes::prepare(&self.data, &self.rows, scene);
                    title = scene.name.clone();
                } else {
                    next = editor.plays.clone();
                    title = editor.playing.clone();
                    if !ui.get_confirm_retry()
                        && next.iter().any(|p| {
                            editor.selected.contains(&p.id)
                                && matches!(p.progress().outcome, Some(Outcome::Unknown(_)))
                        })
                    {
                        ui.set_confirm_retry(true);
                        return Ok(());
                    }
                    for p in &mut next {
                        if editor.selected.contains(&p.id)
                            && let Some(mut retry) = p.retry()
                        {
                            retry.target = self.rows.iter().find(|r| r.id == p.id).cloned();
                            retry.binding = self
                                .data
                                .devices
                                .iter()
                                .find(|r| r.id() == p.id)
                                .and_then(|r| r.binding.clone());
                            *p = retry;
                        }
                    }
                }
                let batch: Vec<_> = next
                    .iter()
                    .filter(|p| {
                        action == Play
                            || editor.selected.contains(&p.id) && p.progress().outcome.is_none()
                    })
                    .cloned()
                    .collect();
                if batch.is_empty() {
                    return Ok(());
                }
                tx.upgrade()
                    .ok_or_else(|| {
                        io::Error::other(crate::i18n::text(
                            "Brak wątku BLE.",
                            "BLE worker unavailable.",
                        ))
                    })?
                    .try_send(Request::Apply(batch))
                    .map_err(|_| {
                        io::Error::other(crate::i18n::text(
                            "Nie udało się dodać sceny do kolejki.",
                            "Could not queue the scene.",
                        ))
                    })?;
                ui.set_idle(false);
                editor.selected.clear();
                editor.plays = next;
                editor.playing = title;
                ui.set_confirm_retry(false);
                {
                    ui.set_multi(true);
                    self.selection = Default::default();
                    self.selection.add(editor.plays.iter().map(|p| p.id));
                    self.render_selection(ui);
                }
                self.editor.results(ui, &self.data);
                return Ok(());
            }
        }
        editor.preview(ui, &self.data);
        editor.sync_catalog(ui, &self.data);
        editor.results(ui, &self.data);
        Ok(())
    }
}

pub fn bind_scenes(ui: &MainWindow, tx: &channel::Sender<Request>, library: Shared) {
    let weak = ui.as_weak();
    let sender = tx.downgrade();
    let lib = library.clone();
    ui.on_scene_action(move |action, index| {
        let ui = weak.unwrap();
        if let Err(e) = lib
            .lock()
            .unwrap()
            .scene(&ui, action, index as usize, &sender)
        {
            ui.set_scene_note(e.to_string().into());
        }
    });
    let weak = ui.as_weak();
    let lib = library.clone();
    ui.on_sync_scene_catalog(move || {
        let ui = weak.unwrap();
        let mut guard = lib.lock().unwrap();
        let data = guard.data.clone();
        guard.editor.sync_catalog(&ui, &data);
    });
    let weak = ui.as_weak();
    ui.on_pick_scene_effect(move |index| {
        let ui = weak.unwrap();
        library.lock().unwrap().editor.pick_catalog(&ui, index);
    });
}

#[test]
fn report_separates_completed_uncertain_and_unsent_steps() {
    use lumalink::model::{Catalog, OperationError, Phase};
    let mut look = Look {
        power: Some(true),
        brightness: Some(Percent::FULL),
        mode: None,
    };
    look.adjust(groups::tests::effect(Catalog::Melk, EffectKind::Effect));
    look.adjust(Command::Speed(Percent::ZERO));
    let mut progress = scenes::Progress {
        look,
        last: Some(Command::Brightness(Percent::FULL)),
        outcome: Some(Outcome::Unknown(OperationError::Timeout(Phase::Write))),
    };
    let text = report_detail(progress);
    assert!(text.contains("Ukończono włącz, jasność 100%"));
    assert!(text.contains("Niepewny zapis — szybkość 0%"));
    assert!(text.contains("Nie wysłano — Melk efekt #135"));
    progress.outcome = Some(Outcome::PartiallySent(OperationError::Interrupted));
    let text = report_detail(progress);
    assert!(text.contains("Częściowo wysłano"));
    assert!(text.contains("Nie wysłano — szybkość 0%, Melk efekt #135"));
    assert!(!text.contains("Niepewny"));
}
