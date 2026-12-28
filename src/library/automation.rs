// SPDX-License-Identifier: GPL-3.0-only

//! UI state and persistence bindings for the Automation & Settings view
//! (desktop hooks, offline NOAA location, and schedule rules).

use super::{Library, Shared, model};
use crate::{
    MainWindow, ScheduleRow,
    config::{AutomationAction, Config, Location, ScheduleRule, ScheduleTrigger, SolarEvent},
    scheduler,
};
use lumalink::model::Scene;
use slint::{ComponentHandle, ModelRc, SharedString};
use std::io;

pub(super) fn hook_to_index(action: Option<AutomationAction>, scenes: &[Scene]) -> i32 {
    match action {
        None => 0,
        Some(AutomationAction::PowerAll { on: false }) => 1,
        Some(AutomationAction::PowerAll { on: true }) => 2,
        Some(AutomationAction::Scene { id }) => scenes
            .iter()
            .position(|s| s.id == id)
            .map_or(0, |i| 3 + i as i32),
    }
}

pub(super) fn hook_from_index(index: i32, scenes: &[Scene]) -> Option<AutomationAction> {
    match index {
        1 => Some(AutomationAction::PowerAll { on: false }),
        2 => Some(AutomationAction::PowerAll { on: true }),
        i if i >= 3 => scenes
            .get((i - 3) as usize)
            .map(|s| AutomationAction::Scene { id: s.id }),
        _ => None,
    }
}

fn sched_action_to_index(action: AutomationAction, scenes: &[Scene]) -> i32 {
    match action {
        AutomationAction::PowerAll { on: false } => 0,
        AutomationAction::PowerAll { on: true } => 1,
        AutomationAction::Scene { id } => scenes
            .iter()
            .position(|s| s.id == id)
            .map_or(0, |i| 2 + i as i32),
    }
}

fn sched_action_from_index(index: i32, scenes: &[Scene]) -> Option<AutomationAction> {
    match index {
        0 => Some(AutomationAction::PowerAll { on: false }),
        1 => Some(AutomationAction::PowerAll { on: true }),
        i if i >= 2 => scenes
            .get((i - 2) as usize)
            .map(|s| AutomationAction::Scene { id: s.id }),
        _ => None,
    }
}

fn describe_days(mask: u8) -> String {
    if mask == 0x7F {
        return crate::i18n::text("Codziennie", "Every day").into();
    }
    if mask == 0x1F {
        return crate::i18n::text("Pn–Pt", "Mon–Fri").into();
    }
    if mask == 0x60 {
        return crate::i18n::text("Sb–Nd", "Sat–Sun").into();
    }
    let names = if crate::i18n::english() {
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    } else {
        ["Pn", "Wt", "Śr", "Cz", "Pt", "Sb", "Nd"]
    };
    let mut parts = Vec::new();
    for (bit, label) in names.iter().enumerate() {
        if (mask & (1u8 << bit)) != 0 {
            parts.push(*label);
        }
    }
    parts.join(", ")
}

fn describe_trigger(trigger: ScheduleTrigger) -> String {
    match trigger {
        ScheduleTrigger::FixedTime { hour, minute } => format!("{hour:02}:{minute:02}"),
        ScheduleTrigger::Solar { event, offset_min } => {
            let base = match event {
                SolarEvent::Sunrise => crate::i18n::text("Wschód", "Sunrise"),
                SolarEvent::Sunset => crate::i18n::text("Zachód", "Sunset"),
            };
            if offset_min == 0 {
                base.into()
            } else if offset_min > 0 {
                format!("{base} +{offset_min} min")
            } else {
                format!("{base} {offset_min} min")
            }
        }
    }
}

fn describe_action(action: AutomationAction, scenes: &[Scene]) -> String {
    match action {
        AutomationAction::PowerAll { on: false } => {
            crate::i18n::text("Wyłącz wszystkie", "Power off all").into()
        }
        AutomationAction::PowerAll { on: true } => {
            crate::i18n::text("Włącz wszystkie", "Power on all").into()
        }
        AutomationAction::Scene { id } => match scenes.iter().find(|s| s.id == id) {
            Some(s) => tr_format!("Scena: {}", "Scene: {}", s.name),
            None => crate::i18n::text("Brak sceny", "Missing scene").into(),
        },
    }
}

fn format_minutes(mins: i32) -> String {
    let m = mins.rem_euclid(1440);
    format!("{:02}:{:02}", m / 60, m % 60)
}

pub(super) fn render(ui: &MainWindow, data: &Config, sync_location_fields: bool) {
    let scenes = &data.scenes;
    let mut hook_labels = vec![
        crate::i18n::text("Bez akcji", "Do nothing").to_string(),
        crate::i18n::text("Wyłącz wszystkie", "Power off all").to_string(),
        crate::i18n::text("Włącz wszystkie", "Power on all").to_string(),
    ];
    let mut sched_labels = vec![
        crate::i18n::text("Wyłącz wszystkie", "Power off all").to_string(),
        crate::i18n::text("Włącz wszystkie", "Power on all").to_string(),
    ];
    for s in scenes {
        let label = tr_format!("Scena: {}", "Scene: {}", s.name);
        hook_labels.push(label.clone());
        sched_labels.push(label);
    }
    ui.set_hook_actions(model(hook_labels.into_iter()));
    ui.set_sched_actions(model(sched_labels.into_iter()));
    ui.set_lock_hook_index(hook_to_index(data.settings.desktop_hooks.on_lock, scenes));
    ui.set_unlock_hook_index(hook_to_index(data.settings.desktop_hooks.on_unlock, scenes));
    ui.set_suspend_hook_index(hook_to_index(
        data.settings.desktop_hooks.on_suspend,
        scenes,
    ));

    if sync_location_fields {
        match data.settings.location {
            Some(loc) => {
                ui.set_location_lat(format!("{:.4}", loc.lat).into());
                ui.set_location_lon(format!("{:.4}", loc.lon).into());
            }
            None => {
                ui.set_location_lat(SharedString::default());
                ui.set_location_lon(SharedString::default());
            }
        }
    }

    let now = scheduler::local_now();
    let solar_today = match data.settings.location {
        Some(loc) => {
            let sr = scheduler::solar_minutes_local(now, loc, SolarEvent::Sunrise)
                .map(format_minutes)
                .unwrap_or_else(|| "—".into());
            let ss = scheduler::solar_minutes_local(now, loc, SolarEvent::Sunset)
                .map(format_minutes)
                .unwrap_or_else(|| "—".into());
            tr_format!(
                "Dziś (NOAA offline): wschód {sr} · zachód {ss}",
                "Today (offline NOAA): sunrise {sr} · sunset {ss}"
            )
        }
        None => String::new(),
    };
    ui.set_solar_today(solar_today.into());

    let next_text =
        match scheduler::next_event_system(&data.settings.schedules, data.settings.location) {
            Some(ev) => {
                let t = ev.local_time;
                let day_label = if t.year == now.year && t.month == now.month && t.day == now.day {
                    crate::i18n::text("dziś", "today").to_string()
                } else {
                    format!("{:04}-{:02}-{:02}", t.year, t.month, t.day)
                };
                tr_format!(
                    "Następne zdarzenie: {} · {} {:02}:{:02}",
                    "Next event: {} · {} {:02}:{:02}",
                    ev.rule_name,
                    day_label,
                    t.hour,
                    t.minute
                )
            }
            None => crate::i18n::text(
                "Brak zaplanowanych zdarzeń w ciągu najbliższych 7 dni.",
                "No scheduled events in the next 7 days.",
            )
            .into(),
        };
    ui.set_next_schedule(next_text.into());

    let rows: Vec<ScheduleRow> = data
        .settings
        .schedules
        .iter()
        .map(|rule| ScheduleRow {
            name: rule.name.clone().into(),
            detail: format!(
                "{} · {} · {}",
                describe_days(rule.days),
                describe_trigger(rule.trigger),
                describe_action(rule.action, scenes),
            )
            .into(),
            enabled: rule.enabled,
        })
        .collect();
    ui.set_schedule_rows(ModelRc::from(rows.as_slice()));
    let editing = ui.get_schedule_editing();
    if editing >= 0 && (editing as usize) >= data.settings.schedules.len() {
        clear_form(ui);
    }
    let max_action = (scenes.len() + 1) as i32;
    if ui.get_sched_action_index() > max_action || ui.get_sched_action_index() < 0 {
        ui.set_sched_action_index(0);
    }
}

pub(super) fn clear_form(ui: &MainWindow) {
    ui.set_schedule_editing(-1);
    ui.set_sched_name(SharedString::default());
    ui.set_sched_mon(true);
    ui.set_sched_tue(true);
    ui.set_sched_wed(true);
    ui.set_sched_thu(true);
    ui.set_sched_fri(true);
    ui.set_sched_sat(true);
    ui.set_sched_sun(true);
    ui.set_sched_trigger_kind(0);
    ui.set_sched_time("22:00".into());
    ui.set_sched_offset("0".into());
    ui.set_sched_action_index(0);
    ui.set_automation_note(SharedString::default());
}

fn read_day_mask(ui: &MainWindow) -> u8 {
    let flags = [
        ui.get_sched_mon(),
        ui.get_sched_tue(),
        ui.get_sched_wed(),
        ui.get_sched_thu(),
        ui.get_sched_fri(),
        ui.get_sched_sat(),
        ui.get_sched_sun(),
    ];
    flags
        .iter()
        .enumerate()
        .fold(0u8, |acc, (i, &on)| acc | (u8::from(on) << i))
}

fn set_day_mask(ui: &MainWindow, mask: u8) {
    ui.set_sched_mon((mask & (1 << 0)) != 0);
    ui.set_sched_tue((mask & (1 << 1)) != 0);
    ui.set_sched_wed((mask & (1 << 2)) != 0);
    ui.set_sched_thu((mask & (1 << 3)) != 0);
    ui.set_sched_fri((mask & (1 << 4)) != 0);
    ui.set_sched_sat((mask & (1 << 5)) != 0);
    ui.set_sched_sun((mask & (1 << 6)) != 0);
}

fn parse_hhmm(input: &str) -> io::Result<(u8, u8)> {
    let trimmed = input.trim();
    let (h, m) = trimmed.split_once(':').ok_or_else(|| {
        io::Error::other(crate::i18n::text(
            "Podaj godzinę w formacie GG:MM, np. 22:30.",
            "Enter time as HH:MM, e.g. 22:30.",
        ))
    })?;
    let hour = h.trim().parse::<u8>().map_err(|_| {
        io::Error::other(crate::i18n::text(
            "Nieprawidłowa godzina (00–23).",
            "Invalid hour (00–23).",
        ))
    })?;
    let minute = m.trim().parse::<u8>().map_err(|_| {
        io::Error::other(crate::i18n::text(
            "Nieprawidłowa minuta (00–59).",
            "Invalid minute (00–59).",
        ))
    })?;
    if hour >= 24 || minute >= 60 {
        return Err(io::Error::other(crate::i18n::text(
            "Godzina musi mieścić się w zakresie 00:00–23:59.",
            "Time must be between 00:00 and 23:59.",
        )));
    }
    Ok((hour, minute))
}

impl Library {
    pub fn render_automation(&self, ui: &MainWindow, sync_location_fields: bool) {
        render(ui, &self.data, sync_location_fields);
    }

    pub fn set_lock_hook(&mut self, ui: &MainWindow, index: i32) {
        self.data.settings.desktop_hooks.on_lock = hook_from_index(index, &self.data.scenes);
        ui.set_lock_hook_index(index);
        if !ui.get_read_only() {
            self.save(ui);
        }
    }

    pub fn set_unlock_hook(&mut self, ui: &MainWindow, index: i32) {
        self.data.settings.desktop_hooks.on_unlock = hook_from_index(index, &self.data.scenes);
        ui.set_unlock_hook_index(index);
        if !ui.get_read_only() {
            self.save(ui);
        }
    }

    pub fn set_suspend_hook(&mut self, ui: &MainWindow, index: i32) {
        self.data.settings.desktop_hooks.on_suspend = hook_from_index(index, &self.data.scenes);
        ui.set_suspend_hook_index(index);
        if !ui.get_read_only() {
            self.save(ui);
        }
    }

    fn save_location(&mut self, ui: &MainWindow, lat_s: &str, lon_s: &str) -> io::Result<()> {
        if ui.get_read_only() {
            return Ok(());
        }
        let lat = lat_s.trim().replace(',', ".").parse::<f64>().map_err(|_| {
            io::Error::other(crate::i18n::text(
                "Podaj poprawną szerokość geograficzną (-90..90).",
                "Enter a valid latitude (-90..90).",
            ))
        })?;
        let lon = lon_s.trim().replace(',', ".").parse::<f64>().map_err(|_| {
            io::Error::other(crate::i18n::text(
                "Podaj poprawną długość geograficzną (-180..180).",
                "Enter a valid longitude (-180..180).",
            ))
        })?;
        let mut next = self.data.clone();
        next.settings.location = Some(Location { lat, lon });
        next.validate()?;
        self.data = next;
        self.render_automation(ui, true);
        self.notify_scheduler();
        self.save(ui);
        ui.set_automation_note(
            crate::i18n::text("Zapisano lokalizację NOAA.", "Saved NOAA location.").into(),
        );
        Ok(())
    }

    fn clear_location(&mut self, ui: &MainWindow) {
        if ui.get_read_only() {
            return;
        }
        self.data.settings.location = None;
        self.render_automation(ui, true);
        self.notify_scheduler();
        self.save(ui);
        ui.set_automation_note(
            crate::i18n::text("Wyczyszczono lokalizację.", "Location cleared.").into(),
        );
    }

    fn toggle_schedule(&mut self, ui: &MainWindow, idx: usize) {
        if ui.get_read_only() {
            return;
        }
        if let Some(rule) = self.data.settings.schedules.get_mut(idx) {
            rule.enabled = !rule.enabled;
            self.render_automation(ui, false);
            self.notify_scheduler();
            self.save(ui);
        }
    }

    fn edit_schedule(&self, ui: &MainWindow, idx: usize) {
        let Some(rule) = self.data.settings.schedules.get(idx) else {
            return;
        };
        ui.set_schedule_editing(idx as i32);
        ui.set_sched_name(rule.name.clone().into());
        set_day_mask(ui, rule.days);
        match rule.trigger {
            ScheduleTrigger::FixedTime { hour, minute } => {
                ui.set_sched_trigger_kind(0);
                ui.set_sched_time(format!("{hour:02}:{minute:02}").into());
                ui.set_sched_offset("0".into());
            }
            ScheduleTrigger::Solar { event, offset_min } => {
                ui.set_sched_trigger_kind(if event == SolarEvent::Sunrise { 1 } else { 2 });
                ui.set_sched_offset(offset_min.to_string().into());
            }
        }
        ui.set_sched_action_index(sched_action_to_index(rule.action, &self.data.scenes));
        ui.set_automation_note(SharedString::default());
    }

    fn delete_schedule(&mut self, ui: &MainWindow, idx: usize) {
        if ui.get_read_only() || idx >= self.data.settings.schedules.len() {
            return;
        }
        self.data.settings.schedules.remove(idx);
        let editing = ui.get_schedule_editing();
        if editing == idx as i32 {
            clear_form(ui);
        } else if editing > idx as i32 {
            ui.set_schedule_editing(editing - 1);
        }
        self.render_automation(ui, false);
        self.notify_scheduler();
        self.save(ui);
        ui.set_automation_note(
            crate::i18n::text("Usunięto regułę harmonogramu.", "Deleted schedule rule.").into(),
        );
    }

    fn save_schedule(&mut self, ui: &MainWindow) -> io::Result<()> {
        if ui.get_read_only() {
            return Ok(());
        }
        let name = ui.get_sched_name().trim().to_string();
        if name.is_empty() || name.chars().count() > 64 {
            return Err(io::Error::other(crate::i18n::text(
                "Podaj nazwę reguły (1–64 znaki).",
                "Enter a rule name (1–64 characters).",
            )));
        }
        let days = read_day_mask(ui);
        if days == 0 {
            return Err(io::Error::other(crate::i18n::text(
                "Zaznacz co najmniej jeden dzień tygodnia.",
                "Select at least one day of the week.",
            )));
        }
        let trigger = match ui.get_sched_trigger_kind() {
            0 => {
                let (hour, minute) = parse_hhmm(&ui.get_sched_time())?;
                ScheduleTrigger::FixedTime { hour, minute }
            }
            kind @ (1 | 2) => {
                let offset_str = ui.get_sched_offset();
                let trimmed = offset_str.trim();
                let offset_min = if trimmed.is_empty() {
                    0i16
                } else {
                    trimmed.parse::<i16>().map_err(|_| {
                        io::Error::other(crate::i18n::text(
                            "Podaj przesunięcie w minutach od -360 do 360.",
                            "Enter an offset in minutes from -360 to 360.",
                        ))
                    })?
                };
                if !(-360..=360).contains(&offset_min) {
                    return Err(io::Error::other(crate::i18n::text(
                        "Przesunięcie słoneczne musi mieścić się w ±360 min.",
                        "Solar offset must be within ±360 minutes.",
                    )));
                }
                ScheduleTrigger::Solar {
                    event: if kind == 1 {
                        SolarEvent::Sunrise
                    } else {
                        SolarEvent::Sunset
                    },
                    offset_min,
                }
            }
            _ => {
                return Err(io::Error::other(crate::i18n::text(
                    "Nieznany typ wyzwalacza.",
                    "Unknown trigger type.",
                )));
            }
        };
        let action = sched_action_from_index(ui.get_sched_action_index(), &self.data.scenes)
            .ok_or_else(|| {
                io::Error::other(crate::i18n::text(
                    "Wybierz poprawną akcję harmonogramu.",
                    "Select a valid schedule action.",
                ))
            })?;
        let editing = ui.get_schedule_editing();
        let enabled = if editing >= 0 {
            self.data
                .settings
                .schedules
                .get(editing as usize)
                .is_none_or(|r| r.enabled)
        } else {
            true
        };
        let rule = ScheduleRule {
            name,
            enabled,
            days,
            trigger,
            action,
        };
        let mut next = self.data.clone();
        if editing >= 0 && (editing as usize) < next.settings.schedules.len() {
            next.settings.schedules[editing as usize] = rule;
        } else {
            next.settings.schedules.push(rule);
        }
        next.validate()?;
        self.data = next;
        clear_form(ui);
        self.render_automation(ui, false);
        self.notify_scheduler();
        self.save(ui);
        if matches!(trigger, ScheduleTrigger::Solar { .. }) && self.data.settings.location.is_none()
        {
            ui.set_automation_note(
                crate::i18n::text(
                    "Zapisano regułę. Ustaw lokalizację NOAA, aby uruchamiać reguły słoneczne.",
                    "Rule saved. Set a NOAA location to enable solar triggers.",
                )
                .into(),
            );
        } else {
            ui.set_automation_note(
                crate::i18n::text("Zapisano regułę harmonogramu.", "Saved schedule rule.").into(),
            );
        }
        Ok(())
    }
}

pub fn bind_automation(ui: &MainWindow, library: Shared) {
    let weak = ui.as_weak();
    let lib = library.clone();
    ui.on_change_lock_hook(move |index| {
        let ui = weak.unwrap();
        lib.lock().unwrap().set_lock_hook(&ui, index);
    });
    let weak = ui.as_weak();
    let lib = library.clone();
    ui.on_change_unlock_hook(move |index| {
        let ui = weak.unwrap();
        lib.lock().unwrap().set_unlock_hook(&ui, index);
    });
    let weak = ui.as_weak();
    let lib = library.clone();
    ui.on_change_suspend_hook(move |index| {
        let ui = weak.unwrap();
        lib.lock().unwrap().set_suspend_hook(&ui, index);
    });
    let weak = ui.as_weak();
    let lib = library.clone();
    ui.on_save_location(move |lat, lon| {
        let ui = weak.unwrap();
        if let Err(e) = lib.lock().unwrap().save_location(&ui, &lat, &lon) {
            ui.set_automation_note(e.to_string().into());
        }
    });
    let weak = ui.as_weak();
    let lib = library.clone();
    ui.on_clear_location(move || {
        let ui = weak.unwrap();
        lib.lock().unwrap().clear_location(&ui);
    });
    let weak = ui.as_weak();
    let lib = library.clone();
    ui.on_schedule_toggle(move |i| {
        let ui = weak.unwrap();
        if let Ok(idx) = usize::try_from(i) {
            lib.lock().unwrap().toggle_schedule(&ui, idx);
        }
    });
    let weak = ui.as_weak();
    let lib = library.clone();
    ui.on_schedule_edit(move |i| {
        let ui = weak.unwrap();
        if let Ok(idx) = usize::try_from(i) {
            lib.lock().unwrap().edit_schedule(&ui, idx);
        }
    });
    let weak = ui.as_weak();
    let lib = library.clone();
    ui.on_schedule_delete(move |i| {
        let ui = weak.unwrap();
        if let Ok(idx) = usize::try_from(i) {
            lib.lock().unwrap().delete_schedule(&ui, idx);
        }
    });
    let weak = ui.as_weak();
    let lib = library.clone();
    ui.on_schedule_save(move || {
        let ui = weak.unwrap();
        if let Err(e) = lib.lock().unwrap().save_schedule(&ui) {
            ui.set_automation_note(e.to_string().into());
        }
    });
    let weak = ui.as_weak();
    ui.on_schedule_clear(move || {
        clear_form(&weak.unwrap());
    });
}
