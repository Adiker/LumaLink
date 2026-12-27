// SPDX-License-Identifier: GPL-3.0-only

//! Offline schedule evaluator with a pure-Rust NOAA solar sunrise/sunset
//! calculator (zero network access, zero external date/time dependencies).

use crate::config::{AutomationAction, Location, ScheduleRule, ScheduleTrigger, SolarEvent};
use std::time::Duration;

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

    pub fn seconds_since_midnight(self) -> i64 {
        i64::from(self.hour) * 3600 + i64::from(self.minute) * 60 + i64::from(self.second)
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextEvent {
    pub wait: Duration,
    pub rule_name: String,
    pub action: AutomationAction,
}

/// Find the earliest upcoming scheduled event strictly after `now` within the next 8 days.
pub fn next_event(
    now: LocalDateTime,
    rules: &[ScheduleRule],
    location: Option<Location>,
) -> Option<NextEvent> {
    let now_sec = now.seconds_since_midnight();
    let mut best: Option<(i64, String, AutomationAction)> = None;

    for day_offset in 0u8..8 {
        let day = now.add_days(day_offset);
        let day_bit = 1u8 << day.weekday_mon0;
        for rule in rules {
            if !rule.enabled || (rule.days & day_bit) == 0 {
                continue;
            }
            let target_min: i64 = match rule.trigger {
                ScheduleTrigger::FixedTime { hour, minute } => {
                    i64::from(hour) * 60 + i64::from(minute)
                }
                ScheduleTrigger::Solar { event, offset_min } => {
                    let Some(base) = location.and_then(|loc| solar_minutes_local(day, loc, event))
                    else {
                        continue;
                    };
                    (i64::from(base) + i64::from(offset_min)).clamp(0, 1439)
                }
            };
            let delta_sec = i64::from(day_offset) * 86_400 + target_min * 60 - now_sec;
            if delta_sec <= 0 {
                continue;
            }
            if best.as_ref().is_none_or(|(b, _, _)| delta_sec < *b) {
                best = Some((delta_sec, rule.name.clone(), rule.action));
            }
        }
        // Later local dates cannot beat a valid event on this date.
        if best.is_some() {
            break;
        }
    }

    best.map(|(secs, rule_name, action)| NextEvent {
        wait: Duration::from_secs(secs as u64),
        rule_name,
        action,
    })
}

/// Read the system's current local date/time and UTC offset without external crates.
#[cfg(unix)]
pub fn local_now() -> LocalDateTime {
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
    let epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let mut tm = std::mem::MaybeUninit::<Tm>::zeroed();
    let ptr = unsafe { localtime_r(&epoch, tm.as_mut_ptr()) };
    if ptr.is_null() {
        return LocalDateTime {
            year: 2026,
            month: 1,
            day: 1,
            weekday_mon0: 3,
            hour: 0,
            minute: 0,
            second: 0,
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
pub fn local_now() -> LocalDateTime {
    #[repr(C)]
    struct SystemTime {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }
    #[repr(C)]
    struct TimeZoneInformation {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: SystemTime,
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: SystemTime,
        daylight_bias: i32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(lp_system_time: *mut SystemTime);
        fn GetTimeZoneInformation(lp_time_zone_information: *mut TimeZoneInformation) -> u32;
    }
    let mut st = std::mem::MaybeUninit::<SystemTime>::zeroed();
    let mut tzi = std::mem::MaybeUninit::<TimeZoneInformation>::zeroed();
    let tz_state = unsafe {
        GetLocalTime(st.as_mut_ptr());
        GetTimeZoneInformation(tzi.as_mut_ptr())
    };
    let st = unsafe { st.assume_init() };
    let tzi = unsafe { tzi.assume_init() };
    let extra = match tz_state {
        1 => tzi.standard_bias,
        2 => tzi.daylight_bias,
        _ => 0,
    };
    // Windows Bias is UTC - local in minutes.
    let utc_offset_min = -(tzi.bias + extra);
    let weekday_mon0 = ((st.w_day_of_week + 6) % 7) as u8;
    LocalDateTime {
        year: i32::from(st.w_year),
        month: st.w_month.clamp(1, 12) as u8,
        day: st.w_day.clamp(1, 31) as u8,
        weekday_mon0,
        hour: st.w_hour.clamp(0, 23) as u8,
        minute: st.w_minute.clamp(0, 59) as u8,
        second: st.w_second.clamp(0, 59) as u8,
        utc_offset_min,
    }
}

#[cfg(not(any(unix, windows)))]
pub fn local_now() -> LocalDateTime {
    LocalDateTime {
        year: 2026,
        month: 1,
        day: 1,
        weekday_mon0: 3,
        hour: 0,
        minute: 0,
        second: 0,
        utc_offset_min: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noaa_solar_matches_warsaw_solstices_and_equinox() {
        let warsaw = Location {
            lat: 52.2297,
            lon: 21.0122,
        };
        // June 21 (UTC+2 = +120 min): sunrise ~04:15, sunset ~21:00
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

        // Dec 21 (UTC+1 = +60 min): sunrise ~07:43, sunset ~15:25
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
    fn next_event_picks_earliest_matching_day_and_solar_offset() {
        let now = LocalDateTime {
            year: 2026,
            month: 6,
            day: 21,
            weekday_mon0: 6, // Sunday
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
        assert_eq!(
            next_event(now, &rules, location),
            Some(NextEvent {
                wait: Duration::from_secs(59),
                rule_name: "clock".into(),
                action: AutomationAction::PowerAll { on: false },
            })
        );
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
