// SPDX-License-Identifier: GPL-3.0-only

//! Offline DST-aware schedule evaluator with a pure-Rust NOAA solar
//! sunrise/sunset calculator (zero network access, zero external date/time
//! dependencies).

use crate::config::{AutomationAction, Location, ScheduleRule, ScheduleTrigger, SolarEvent};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalDateTime {
    pub year: i32,
    pub month: u8,        // 1..=12
    pub day: u8,          // 1..=31
    pub weekday_mon0: u8, // 0 = Mon .. 6 = Sun
    pub hour: u8,         // 0..=23
    pub minute: u8,       // 0..=59
    pub second: u8,       // 0..=59
    pub utc_offset_min: i32,
}

impl LocalDateTime {
    pub fn day_of_year(self) -> u16 {
        let leap = is_leap_year(self.year);
        const CUM: [u16; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
        let mut d = CUM[usize::from(self.month.saturating_sub(1)).min(11)] + u16::from(self.day);
        if leap && self.month > 2 {
            d += 1;
        }
        d
    }

    pub fn naive_epoch_secs(self) -> i64 {
        naive_secs(
            self.year,
            self.month,
            self.day,
            self.hour,
            self.minute,
            self.second,
        )
    }

    pub fn add_days(self, delta: u8) -> Self {
        let mut year = self.year;
        let mut month = self.month;
        let mut day = self.day;
        let mut weekday_mon0 = (self.weekday_mon0 + delta) % 7;
        for _ in 0..delta {
            let dim = days_in_month(year, month);
            if day < dim {
                day += 1;
            } else {
                day = 1;
                if month < 12 {
                    month += 1;
                } else {
                    month = 1;
                    year += 1;
                }
            }
        }
        weekday_mon0 %= 7;
        Self {
            year,
            month,
            day,
            weekday_mon0,
            hour: 0,
            minute: 0,
            second: 0,
            utc_offset_min: self.utc_offset_min,
        }
    }
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Days since 1970-01-01 (Howard Hinnant civil-from-days / days-from-civil).
pub fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400; // [0, 399]
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Convert Unix epoch seconds to UTC `(year, month, day, weekday_mon0, hour, minute, second)`.
pub fn civil_from_epoch(epoch_secs: i64) -> (i32, u8, u8, u8, u8, u8, u8) {
    let days = epoch_secs.div_euclid(86_400);
    let rem = epoch_secs.rem_euclid(86_400);
    let hour = (rem / 3600) as u8;
    let minute = ((rem % 3600) / 60) as u8;
    let second = (rem % 60) as u8;
    // 1970-01-01 was Thursday (weekday_mon0 = 3).
    let weekday_mon0 = (days + 3).rem_euclid(7) as u8;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = (mp + if mp < 10 { 3 } else { -9 }) as u8;
    let year = (y + i64::from(month <= 2)) as i32;
    (year, month, day, weekday_mon0, hour, minute, second)
}

pub fn naive_secs(year: i32, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> i64 {
    days_from_civil(year, month, day) * 86_400
        + i64::from(hour) * 3600
        + i64::from(minute) * 60
        + i64::from(second)
}

/// Timezone oracle mapping UTC epoch seconds to local wall-clock time.
pub trait LocalZone {
    fn local_at(&self, epoch_secs: i64) -> LocalDateTime;

    /// Resolve a local wall-clock `(year, month, day, hour, minute, 0)` to a UTC epoch second.
    ///
    /// DST rules:
    /// - Skipped spring-forward time (e.g. 02:30 during 02:00 -> 03:00 jump): resolves to the
    ///   first valid instant after the gap (03:00).
    /// - Repeated fall-back time (e.g. 02:30 occurring twice): resolves to the first occurrence
    ///   (pre-transition offset).
    fn resolve_local(&self, year: i32, month: u8, day: u8, hour: u8, minute: u8) -> i64 {
        let target = naive_secs(year, month, day, hour, minute, 0);
        // Probe offsets 16 hours before and after so any offset in [-14h, +14h] brackets
        // a possible DST transition on this date.
        let o_before = self.local_at(target - 16 * 3600).utc_offset_min;
        let o_after = self.local_at(target + 16 * 3600).utc_offset_min;
        let cand_before = target - i64::from(o_before) * 60;
        let cand_after = target - i64::from(o_after) * 60;
        let o_mid = self.local_at(cand_before).utc_offset_min;
        let cand_mid = target - i64::from(o_mid) * 60;

        let mut exact: Option<i64> = None;
        for cand in [cand_before, cand_after, cand_mid] {
            if self.local_at(cand).naive_epoch_secs() == target {
                exact = Some(match exact {
                    Some(prev) => prev.min(cand),
                    None => cand,
                });
            }
        }
        if let Some(t) = exact {
            return t;
        }

        // No exact match => spring-forward gap. Binary search the earliest instant
        // whose local wall-clock time is >= target.
        let mut lo = cand_before.min(cand_after);
        let mut hi = cand_before.max(cand_after);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.local_at(mid).naive_epoch_secs() >= target {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        lo
    }
}

/// System local timezone backed by OS FFI (`localtime_r` on Unix,
/// `SystemTimeToTzSpecificLocalTime` on Windows). Zero external dependencies.
#[derive(Clone, Copy, Default)]
pub struct SystemZone;

impl LocalZone for SystemZone {
    fn local_at(&self, epoch_secs: i64) -> LocalDateTime {
        local_from_epoch(epoch_secs)
    }
}

/// Fixed-offset timezone (useful for tests or explicit fixed-offset baselines).
#[derive(Clone, Copy)]
pub struct FixedOffsetZone {
    pub offset_min: i32,
}

impl LocalZone for FixedOffsetZone {
    fn local_at(&self, epoch_secs: i64) -> LocalDateTime {
        let local_secs = epoch_secs + i64::from(self.offset_min) * 60;
        let (year, month, day, weekday_mon0, hour, minute, second) = civil_from_epoch(local_secs);
        LocalDateTime {
            year,
            month,
            day,
            weekday_mon0,
            hour,
            minute,
            second,
            utc_offset_min: self.offset_min,
        }
    }
}

/// NOAA general solar equations: compute local sunrise or sunset in minutes
/// since local midnight (`0..1440`), or `None` during polar day/night.
pub fn solar_minutes_local(
    date: LocalDateTime,
    location: Location,
    event: SolarEvent,
) -> Option<i32> {
    let doy = f64::from(date.day_of_year());
    let gamma = 2.0 * std::f64::consts::PI / 365.0 * (doy - 1.0);
    // Equation of time (minutes)
    let eqtime = 229.18
        * (0.000075 + 0.001868 * gamma.cos()
            - 0.032077 * gamma.sin()
            - 0.014615 * (2.0 * gamma).cos()
            - 0.040849 * (2.0 * gamma).sin());
    // Solar declination angle (radians)
    let decl = 0.006918 - 0.399912 * gamma.cos() + 0.070257 * gamma.sin()
        - 0.006758 * (2.0 * gamma).cos()
        + 0.000907 * (2.0 * gamma).sin()
        - 0.002697 * (3.0 * gamma).cos()
        + 0.00148 * (3.0 * gamma).sin();

    let lat_rad = location.lat.to_radians();
    // Standard refraction + solar disc radius = 90.833 deg
    let zenith = 90.833_f64.to_radians();
    let cos_ha = (zenith.cos() / (lat_rad.cos() * decl.cos())) - lat_rad.tan() * decl.tan();
    if !(-1.0..=1.0).contains(&cos_ha) {
        return None;
    }
    let ha_deg = cos_ha.acos().to_degrees();
    let utc_minutes = match event {
        SolarEvent::Sunrise => 720.0 - 4.0 * (location.lon + ha_deg) - eqtime,
        SolarEvent::Sunset => 720.0 - 4.0 * (location.lon - ha_deg) - eqtime,
    };
    let local = (utc_minutes + f64::from(date.utc_offset_min)).round() as i32;
    Some(local.rem_euclid(1440))
}

/// Compute solar event UTC epoch seconds for a given local calendar date.
fn solar_utc_epoch(
    date: LocalDateTime,
    location: Location,
    event: SolarEvent,
    offset_min: i16,
) -> Option<i64> {
    let doy = f64::from(date.day_of_year());
    let gamma = 2.0 * std::f64::consts::PI / 365.0 * (doy - 1.0);
    let eqtime = 229.18
        * (0.000075 + 0.001868 * gamma.cos()
            - 0.032077 * gamma.sin()
            - 0.014615 * (2.0 * gamma).cos()
            - 0.040849 * (2.0 * gamma).sin());
    let decl = 0.006918 - 0.399912 * gamma.cos() + 0.070257 * gamma.sin()
        - 0.006758 * (2.0 * gamma).cos()
        + 0.000907 * (2.0 * gamma).sin()
        - 0.002697 * (3.0 * gamma).cos()
        + 0.00148 * (3.0 * gamma).sin();
    let lat_rad = location.lat.to_radians();
    let zenith = 90.833_f64.to_radians();
    let cos_ha = (zenith.cos() / (lat_rad.cos() * decl.cos())) - lat_rad.tan() * decl.tan();
    if !(-1.0..=1.0).contains(&cos_ha) {
        return None;
    }
    let ha_deg = cos_ha.acos().to_degrees();
    let utc_minutes = match event {
        SolarEvent::Sunrise => 720.0 - 4.0 * (location.lon + ha_deg) - eqtime,
        SolarEvent::Sunset => 720.0 - 4.0 * (location.lon - ha_deg) - eqtime,
    };
    let utc_midnight = days_from_civil(date.year, date.month, date.day) * 86_400;
    let total_min = utc_minutes.round() as i64 + i64::from(offset_min);
    Some(utc_midnight + total_min * 60)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextEvent {
    pub wait: Duration,
    pub target_epoch: i64,
    pub local_time: LocalDateTime,
    pub rule_name: String,
    pub action: AutomationAction,
}

/// Find the earliest upcoming scheduled event strictly after `now_epoch` within the next 8 days,
/// using `zone` for exact DST-aware local-to-UTC resolution.
pub fn next_event_with_zone(
    now_epoch: i64,
    zone: &impl LocalZone,
    rules: &[ScheduleRule],
    location: Option<Location>,
) -> Option<NextEvent> {
    let now_local = zone.local_at(now_epoch);
    let mut best: Option<(i64, String, AutomationAction)> = None;

    for day_offset in 0u8..8 {
        let day = now_local.add_days(day_offset);
        let day_bit = 1u8 << day.weekday_mon0;
        for rule in rules {
            if !rule.enabled || (rule.days & day_bit) == 0 {
                continue;
            }
            let target_epoch = match rule.trigger {
                ScheduleTrigger::FixedTime { hour, minute } => {
                    zone.resolve_local(day.year, day.month, day.day, hour, minute)
                }
                ScheduleTrigger::Solar { event, offset_min } => {
                    let Some(epoch) =
                        location.and_then(|loc| solar_utc_epoch(day, loc, event, offset_min))
                    else {
                        continue;
                    };
                    // Ensure the solar event still belongs to this local calendar day
                    // (or keep clamping behaviour consistent when offset pushes past midnight).
                    let local_day_start = zone.resolve_local(day.year, day.month, day.day, 0, 0);
                    let local_day_end = zone.resolve_local(day.year, day.month, day.day, 23, 59);
                    epoch.clamp(local_day_start, local_day_end)
                }
            };
            let delta_sec = target_epoch - now_epoch;
            if delta_sec <= 0 {
                continue;
            }
            if best.as_ref().is_none_or(|(b, _, _)| delta_sec < *b) {
                best = Some((delta_sec, rule.name.clone(), rule.action));
            }
        }
        // Later local dates cannot beat a valid event on an earlier local date.
        if best.is_some() {
            break;
        }
    }

    best.map(|(secs, rule_name, action)| {
        let target_epoch = now_epoch + secs;
        NextEvent {
            wait: Duration::from_secs(secs as u64),
            target_epoch,
            local_time: zone.local_at(target_epoch),
            rule_name,
            action,
        }
    })
}

/// Evaluate the next scheduled event against the host system clock and DST rules.
pub fn next_event_system(rules: &[ScheduleRule], location: Option<Location>) -> Option<NextEvent> {
    let now_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    next_event_with_zone(now_epoch, &SystemZone, rules, location)
}

/// Compatibility helper using a fixed UTC offset derived from `now.utc_offset_min`.
#[cfg_attr(not(test), allow(dead_code))]
pub fn next_event(
    now: LocalDateTime,
    rules: &[ScheduleRule],
    location: Option<Location>,
) -> Option<NextEvent> {
    let zone = FixedOffsetZone {
        offset_min: now.utc_offset_min,
    };
    let now_epoch = now.naive_epoch_secs() - i64::from(now.utc_offset_min) * 60;
    next_event_with_zone(now_epoch, &zone, rules, location)
}

/// Convert a UTC Unix timestamp to local date/time via OS timezone rules.
#[cfg(unix)]
pub fn local_from_epoch(epoch_secs: i64) -> LocalDateTime {
    #[repr(C)]
    struct Tm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        tm_gmtoff: isize,
        tm_zone: *const std::ffi::c_char,
    }
    unsafe extern "C" {
        fn localtime_r(timep: *const i64, result: *mut Tm) -> *mut Tm;
    }
    let mut tm = std::mem::MaybeUninit::<Tm>::zeroed();
    let ptr = unsafe { localtime_r(&epoch_secs, tm.as_mut_ptr()) };
    if ptr.is_null() {
        let (year, month, day, weekday_mon0, hour, minute, second) = civil_from_epoch(epoch_secs);
        return LocalDateTime {
            year,
            month,
            day,
            weekday_mon0,
            hour,
            minute,
            second,
            utc_offset_min: 0,
        };
    }
    let tm = unsafe { tm.assume_init() };
    // POSIX tm_wday: 0 = Sun .. 6 = Sat -> convert to 0 = Mon .. 6 = Sun.
    let weekday_mon0 = ((tm.tm_wday + 6) % 7) as u8;
    LocalDateTime {
        year: tm.tm_year + 1900,
        month: (tm.tm_mon + 1).clamp(1, 12) as u8,
        day: tm.tm_mday.clamp(1, 31) as u8,
        weekday_mon0,
        hour: tm.tm_hour.clamp(0, 23) as u8,
        minute: tm.tm_min.clamp(0, 59) as u8,
        second: tm.tm_sec.clamp(0, 59) as u8,
        utc_offset_min: (tm.tm_gmtoff / 60) as i32,
    }
}

#[cfg(windows)]
pub fn local_from_epoch(epoch_secs: i64) -> LocalDateTime {
    #[repr(C)]
    struct SystemTimeWin {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SystemTimeToTzSpecificLocalTime(
            lp_time_zone_information: *const std::ffi::c_void,
            lp_universal_time: *const SystemTimeWin,
            lp_local_time: *mut SystemTimeWin,
        ) -> i32;
    }
    let (year, month, day, weekday_mon0, hour, minute, second) = civil_from_epoch(epoch_secs);
    let utc_st = SystemTimeWin {
        w_year: year.clamp(1601, 30827) as u16,
        w_month: u16::from(month),
        w_day_of_week: u16::from((weekday_mon0 + 1) % 7),
        w_day: u16::from(day),
        w_hour: u16::from(hour),
        w_minute: u16::from(minute),
        w_second: u16::from(second),
        w_milliseconds: 0,
    };
    let mut local_st = std::mem::MaybeUninit::<SystemTimeWin>::zeroed();
    let ok = unsafe {
        SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc_st, local_st.as_mut_ptr())
    };
    if ok == 0 {
        return LocalDateTime {
            year,
            month,
            day,
            weekday_mon0,
            hour,
            minute,
            second,
            utc_offset_min: 0,
        };
    }
    let st = unsafe { local_st.assume_init() };
    let ly = i32::from(st.w_year);
    let lm = st.w_month.clamp(1, 12) as u8;
    let ld = st.w_day.clamp(1, 31) as u8;
    let lh = st.w_hour.clamp(0, 23) as u8;
    let lmin = st.w_minute.clamp(0, 59) as u8;
    let lsec = st.w_second.clamp(0, 59) as u8;
    let local_naive = naive_secs(ly, lm, ld, lh, lmin, lsec);
    let utc_offset_min = ((local_naive - epoch_secs) / 60) as i32;
    LocalDateTime {
        year: ly,
        month: lm,
        day: ld,
        weekday_mon0: ((st.w_day_of_week + 6) % 7) as u8,
        hour: lh,
        minute: lmin,
        second: lsec,
        utc_offset_min,
    }
}

#[cfg(not(any(unix, windows)))]
pub fn local_from_epoch(epoch_secs: i64) -> LocalDateTime {
    FixedOffsetZone { offset_min: 0 }.local_at(epoch_secs)
}

/// Read the system's current local date/time and UTC offset without external crates.
pub fn local_now() -> LocalDateTime {
    let epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    local_from_epoch(epoch)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic Europe/Warsaw 2026 timezone oracle:
    /// - Spring forward: 2026-03-29 01:00 UTC (02:00 CET -> 03:00 CEST, +60 -> +120)
    /// - Fall back:      2026-10-25 01:00 UTC (03:00 CEST -> 02:00 CET, +120 -> +60)
    struct Warsaw2026;

    impl LocalZone for Warsaw2026 {
        fn local_at(&self, epoch_secs: i64) -> LocalDateTime {
            let spring_utc = naive_secs(2026, 3, 29, 1, 0, 0);
            let fall_utc = naive_secs(2026, 10, 25, 1, 0, 0);
            let offset_min = if (spring_utc..fall_utc).contains(&epoch_secs) {
                120
            } else {
                60
            };
            FixedOffsetZone { offset_min }.local_at(epoch_secs)
        }
    }

    #[test]
    fn noaa_solar_matches_warsaw_solstices_and_equinox() {
        let warsaw = Location {
            lat: 52.2297,
            lon: 21.0122,
        };
        let summer = LocalDateTime {
            year: 2026,
            month: 6,
            day: 21,
            weekday_mon0: 6,
            hour: 12,
            minute: 0,
            second: 0,
            utc_offset_min: 120,
        };
        let sr_sum = solar_minutes_local(summer, warsaw, SolarEvent::Sunrise).unwrap();
        let ss_sum = solar_minutes_local(summer, warsaw, SolarEvent::Sunset).unwrap();
        assert!((240..=270).contains(&sr_sum), "summer sunrise={sr_sum}");
        assert!((1245..=1275).contains(&ss_sum), "summer sunset={ss_sum}");

        let winter = LocalDateTime {
            year: 2026,
            month: 12,
            day: 21,
            weekday_mon0: 0,
            hour: 12,
            minute: 0,
            second: 0,
            utc_offset_min: 60,
        };
        let sr_win = solar_minutes_local(winter, warsaw, SolarEvent::Sunrise).unwrap();
        let ss_win = solar_minutes_local(winter, warsaw, SolarEvent::Sunset).unwrap();
        assert!((450..=480).contains(&sr_win), "winter sunrise={sr_win}");
        assert!((910..=940).contains(&ss_win), "winter sunset={ss_win}");
    }

    #[test]
    fn dst_spring_forward_waits_one_hour_not_two_and_snaps_skipped_hour() {
        // 2026-03-29 01:30 CET = 00:30 UTC.
        let now_utc = naive_secs(2026, 3, 29, 0, 30, 0);
        assert_eq!(Warsaw2026.local_at(now_utc).hour, 1);

        // Rule at 03:30 CEST = 01:30 UTC -> exactly 1 hour (3600 s) later!
        let rules = [ScheduleRule {
            name: "after_jump".into(),
            enabled: true,
            days: 0x7F,
            trigger: ScheduleTrigger::FixedTime {
                hour: 3,
                minute: 30,
            },
            action: AutomationAction::PowerAll { on: true },
        }];
        let ev = next_event_with_zone(now_utc, &Warsaw2026, &rules, None).unwrap();
        assert_eq!(ev.wait, Duration::from_secs(3600));
        assert_eq!(ev.local_time.hour, 3);
        assert_eq!(ev.local_time.minute, 30);
        assert_eq!(ev.local_time.utc_offset_min, 120);

        // Skipped 02:30 snaps to 03:00 CEST (01:00 UTC) -> 30 minutes (1800 s) later.
        let skipped = [ScheduleRule {
            name: "skipped".into(),
            enabled: true,
            days: 0x7F,
            trigger: ScheduleTrigger::FixedTime {
                hour: 2,
                minute: 30,
            },
            action: AutomationAction::PowerAll { on: false },
        }];
        let ev = next_event_with_zone(now_utc, &Warsaw2026, &skipped, None).unwrap();
        assert_eq!(ev.wait, Duration::from_secs(1800));
        assert_eq!(ev.local_time.hour, 3);
        assert_eq!(ev.local_time.minute, 0);
    }

    #[test]
    fn dst_fall_back_waits_three_hours_and_fires_repeated_hour_once() {
        // 2026-10-25 01:30 CEST = 2026-10-24 23:30 UTC.
        let now_utc = naive_secs(2026, 10, 24, 23, 30, 0);
        assert_eq!(Warsaw2026.local_at(now_utc).hour, 1);

        // Rule at 03:30 CET = 02:30 UTC -> exactly 3 hours (10800 s) later!
        let rules = [ScheduleRule {
            name: "after_fallback".into(),
            enabled: true,
            days: 0x7F,
            trigger: ScheduleTrigger::FixedTime {
                hour: 3,
                minute: 30,
            },
            action: AutomationAction::PowerAll { on: true },
        }];
        let ev = next_event_with_zone(now_utc, &Warsaw2026, &rules, None).unwrap();
        assert_eq!(ev.wait, Duration::from_secs(10_800));
        assert_eq!(ev.local_time.hour, 3);
        assert_eq!(ev.local_time.utc_offset_min, 60);

        // Repeated 02:30 fires once at first occurrence (02:30 CEST = 00:30 UTC -> 1 h).
        let repeated = [ScheduleRule {
            name: "repeated".into(),
            enabled: true,
            days: 0x7F,
            trigger: ScheduleTrigger::FixedTime {
                hour: 2,
                minute: 30,
            },
            action: AutomationAction::PowerAll { on: false },
        }];
        let ev = next_event_with_zone(now_utc, &Warsaw2026, &repeated, None).unwrap();
        assert_eq!(ev.wait, Duration::from_secs(3600));
        assert_eq!(ev.local_time.utc_offset_min, 120);

        // Two seconds after first 02:30 CEST -> next occurrence is tomorrow (Monday),
        // NOT the second 02:30 CET one hour later!
        let after_first = ev.target_epoch + 2;
        let ev2 = next_event_with_zone(after_first, &Warsaw2026, &repeated, None).unwrap();
        assert_eq!(ev2.local_time.day, 26);
        assert_eq!(ev2.local_time.hour, 2);
        assert_eq!(ev2.local_time.minute, 30);
    }

    #[test]
    fn dst_solar_rule_uses_target_day_offset() {
        // Evening before spring-forward: 2026-03-28 22:00 CET = 21:00 UTC.
        let now_utc = naive_secs(2026, 3, 28, 21, 0, 0);
        let warsaw = Some(Location {
            lat: 52.2297,
            lon: 21.0122,
        });
        let rules = [ScheduleRule {
            name: "sunrise".into(),
            enabled: true,
            days: 0x7F,
            trigger: ScheduleTrigger::Solar {
                event: SolarEvent::Sunrise,
                offset_min: 0,
            },
            action: AutomationAction::PowerAll { on: true },
        }];
        let ev = next_event_with_zone(now_utc, &Warsaw2026, &rules, warsaw).unwrap();
        assert_eq!(ev.local_time.day, 29);
        // Sunrise in Warsaw on March 29 is ~04:20 UTC = ~06:20 CEST (+120).
        assert_eq!(ev.local_time.utc_offset_min, 120);
        assert_eq!(ev.local_time.hour, 6);
    }

    #[test]
    fn next_event_picks_earliest_matching_day_and_solar_offset() {
        let now = LocalDateTime {
            year: 2026,
            month: 6,
            day: 21,
            weekday_mon0: 6,
            hour: 20,
            minute: 0,
            second: 0,
            utc_offset_min: 120,
        };
        let warsaw = Some(Location {
            lat: 52.2297,
            lon: 21.0122,
        });
        let rules = vec![
            ScheduleRule {
                name: "Night off".into(),
                enabled: true,
                days: 0x7F,
                trigger: ScheduleTrigger::FixedTime {
                    hour: 23,
                    minute: 30,
                },
                action: AutomationAction::PowerAll { on: false },
            },
            ScheduleRule {
                name: "Sunset on".into(),
                enabled: true,
                days: 0x7F,
                trigger: ScheduleTrigger::Solar {
                    event: SolarEvent::Sunset,
                    offset_min: -15,
                },
                action: AutomationAction::PowerAll { on: true },
            },
            ScheduleRule {
                name: "Disabled".into(),
                enabled: false,
                days: 0x7F,
                trigger: ScheduleTrigger::FixedTime {
                    hour: 20,
                    minute: 5,
                },
                action: AutomationAction::PowerAll { on: false },
            },
        ];
        let next = next_event(now, &rules, warsaw).unwrap();
        assert_eq!(next.rule_name, "Sunset on");
        assert_eq!(next.action, AutomationAction::PowerAll { on: true });
        assert!(next.wait < Duration::from_secs(3600));
    }

    fn mixed_rules(location: Option<Location>, solar_first: bool) {
        let now = LocalDateTime {
            year: 2026,
            month: 6,
            day: 21,
            weekday_mon0: 6,
            hour: 12,
            minute: 0,
            second: 1,
            utc_offset_min: 120,
        };
        let mut rules = [
            ScheduleRule {
                name: "clock".into(),
                enabled: true,
                days: 127,
                trigger: ScheduleTrigger::FixedTime {
                    hour: 12,
                    minute: 1,
                },
                action: AutomationAction::PowerAll { on: false },
            },
            ScheduleRule {
                name: "sun".into(),
                enabled: true,
                days: 127,
                trigger: ScheduleTrigger::Solar {
                    event: SolarEvent::Sunset,
                    offset_min: 0,
                },
                action: AutomationAction::PowerAll { on: true },
            },
        ];
        if solar_first {
            rules.reverse();
        }
        let ev = next_event(now, &rules, location).unwrap();
        assert_eq!(ev.wait, Duration::from_secs(59));
        assert_eq!(ev.rule_name, "clock");
        assert_eq!(ev.action, AutomationAction::PowerAll { on: false });
    }

    const TROMSO: Location = Location {
        lat: 69.65,
        lon: 18.96,
    };

    #[test]
    fn mixed_missing_location_first() {
        mixed_rules(None, true);
    }
    #[test]
    fn mixed_missing_location_last() {
        mixed_rules(None, false);
    }
    #[test]
    fn mixed_polar_day_first() {
        mixed_rules(Some(TROMSO), true);
    }
    #[test]
    fn mixed_polar_day_last() {
        mixed_rules(Some(TROMSO), false);
    }
}
