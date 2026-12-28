// SPDX-License-Identifier: GPL-3.0-only

//! Pure identification, GATT verification, and frame encoding for Zengge
//! `LEDnetWF` BLE controllers (`FFFF` / `FF01`, optional notify `FF02`).
//! Status: Experimental (requires physical hardware verification).

use crate::model::{
    Candidate, Capabilities, Catalog, Command, Driver, EffectKey, EffectKind, Look, Mode,
    ModelError, Output, Parameter, Percent, Profile, ProfileKey, Rgb, Verification, WhiteMix,
    gatt::{Attribute, Service, WriteMode},
};
use crate::protocol::{EncodedFrame, GattError, GattTarget, NameError, NameSource, catalog};
use std::sync::atomic::{AtomicU8, Ordering};

pub const SERVICE: u128 = 0x0000ffff_0000_1000_8000_00805f9b34fb;
pub const WRITE_CHAR: u128 = 0x0000ff01_0000_1000_8000_00805f9b34fb;
pub const NOTIFY_CHAR: u128 = 0x0000ff02_0000_1000_8000_00805f9b34fb;

const CMD_FAMILY_NO_RESPONSE: u8 = 0x0B;
const POWER_FADE_DELAY_10MS: u8 = 0x32; // 0.5 s soft on/off used by LEDnetWF 0x3B power frames

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChannelLayout {
    Rgb,
    Rgbw,
    Rgbcw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Spec {
    layout: ChannelLayout,
    uses_0x38_effects: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Match<'a> {
    pub name: &'a str,
    pub source: NameSource,
    pub profile: Profile,
}

/// Extract the 16-bit Zengge product ID from the 20-character `LEDnetWF` name format:
/// `"LEDnetWF"` (8) + generation (2 hex) + product ID (4 hex) + MAC suffix (6 hex),
/// e.g. `"LEDnetWF010033C5C1F6"` -> `Some(0x0033)`.
pub fn parse_product_id(name: &str) -> Option<u16> {
    let trimmed = name.trim_end_matches('\0');
    if trimmed.len() != 20 {
        return None;
    }
    let prefix = trimmed.get(..8)?;
    if !prefix.eq_ignore_ascii_case("LEDNETWF") {
        return None;
    }
    let tail = trimmed.get(8..20)?;
    if !tail.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(&trimmed[10..14], 16).ok()
}

fn is_lednetwf_name(name: &str) -> bool {
    let trimmed = name.trim_end_matches('\0');
    trimmed
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("LEDNETWF"))
}

fn spec_for_name(name: &str) -> Option<Spec> {
    if !is_lednetwf_name(name) {
        return None;
    }
    let spec = match parse_product_id(name) {
        // RGB-only SIMPLE controllers using 0x38 effects (0x33 = Ctrl_Mini_RGB, 0x3C = Ctrl_Mini_RGB_Mic)
        Some(0x0008 | 0x0033 | 0x003C | 0x005B) => Spec {
            layout: ChannelLayout::Rgb,
            uses_0x38_effects: true,
        },
        // Christmas and spray lights using 0x61 effects
        Some(0x0010 | 0x001A | 0x001B) => Spec {
            layout: ChannelLayout::Rgb,
            uses_0x38_effects: false,
        },
        // RGBW SIMPLE controllers using 0x38 effects (0x54 = Downlight_RGBW)
        Some(0x0054) => Spec {
            layout: ChannelLayout::Rgbw,
            uses_0x38_effects: true,
        },
        // RGBW SIMPLE controllers using 0x61 effects
        Some(0x0004 | 0x0006 | 0x0020 | 0x0026 | 0x0027 | 0x0044 | 0x0048) => Spec {
            layout: ChannelLayout::Rgbw,
            uses_0x38_effects: false,
        },
        // RGBCW SIMPLE controllers and bulbs using 0x61 effects
        Some(0x0007 | 0x000E | 0x001E | 0x0025 | 0x0029 | 0x0035 | 0x003B) => Spec {
            layout: ChannelLayout::Rgbcw,
            uses_0x38_effects: false,
        },
        // Conservative baseline for unrecognized/short LEDnetWF names: RGB + 0x38 effects.
        _ => Spec {
            layout: ChannelLayout::Rgb,
            uses_0x38_effects: true,
        },
    };
    Some(spec)
}

pub fn profile(name: &str) -> Option<Profile> {
    let spec = spec_for_name(name)?;
    let (variant, white, ct) = match spec.layout {
        ChannelLayout::Rgb => ("lednetwf_rgb", false, false),
        ChannelLayout::Rgbw => ("lednetwf_rgbw", true, false),
        ChannelLayout::Rgbcw => ("lednetwf_rgbcw", true, true),
    };
    let product = parse_product_id(name);
    let candle = matches!(product, Some(0x08 | 0x3C | 0x54 | 0x5B));
    let caps = Capabilities {
        candle,
        effect_brightness: candle || product == Some(0x33),
        power: true,
        brightness: matches!(product, Some(0x08 | 0x3C)).then_some(Percent::ZERO..=Percent::FULL),
        rgb: true,
        white,
        ct,
        effects: Some(Catalog::LednetWf),
        hardware_scenes: false,
        custom_sequence: false,
        microphone: matches!(product, Some(0x08 | 0x3C | 0x48)),
        speed: Some(Percent::ZERO..=Percent::FULL),
    };
    Some(Profile {
        key: ProfileKey {
            driver: Driver::LednetWf,
            variant: variant.into(),
        },
        outputs: [(Output::Main, caps)].into(),
        verification: Verification::Experimental,
    })
}

pub fn identify(candidate: &Candidate) -> Result<Match<'_>, NameError> {
    let mut found: Option<Match<'_>> = None;
    let mut error = NameError::Missing;
    for (source, name) in [
        (NameSource::Local, candidate.local_name.as_deref()),
        (NameSource::System, candidate.system_name.as_deref()),
    ] {
        let Some(name) = name.filter(|s| !s.is_empty()) else {
            continue;
        };
        error = NameError::Unrecognized;
        let Some(p) = profile(name) else {
            continue;
        };
        if let Some(previous) = &found {
            match (parse_product_id(previous.name), parse_product_id(name)) {
                (None, Some(_)) => {
                    found = Some(Match {
                        name,
                        source,
                        profile: p,
                    });
                    continue;
                }
                (Some(_), None) => continue,
                (Some(a), Some(b)) if a != b => return Err(NameError::Conflict),
                _ => {}
            }
            if previous.profile != p {
                return Err(NameError::Conflict);
            }
        } else {
            found = Some(Match {
                name,
                source,
                profile: p,
            });
        }
    }
    found.ok_or(error)
}

pub fn verify_gatt(services: &[Service]) -> Result<GattTarget, GattError> {
    let mut targets = services
        .iter()
        .filter(|s| s.uuid == SERVICE)
        .flat_map(|s| &s.characteristics)
        .filter(|c| c.uuid == WRITE_CHAR);
    let mode = if targets.clone().any(|c| c.write_without_response) {
        WriteMode::WithoutResponse
    } else if targets.clone().any(|c| c.write) {
        WriteMode::WithResponse
    } else if targets.next().is_some() {
        return Err(GattError::NotWritable);
    } else if services
        .iter()
        .any(|s| s.characteristics.iter().any(|c| c.uuid == WRITE_CHAR))
    {
        return Err(GattError::WrongParent);
    } else if services.iter().any(|s| s.uuid == SERVICE) {
        return Err(GattError::MissingCharacteristic);
    } else {
        return Err(GattError::MissingService);
    };
    let notify = services
        .iter()
        .filter(|s| s.uuid == SERVICE)
        .flat_map(|s| &s.characteristics)
        .any(|c| c.uuid == NOTIFY_CHAR && c.notify)
        .then_some(Attribute {
            service: SERVICE,
            characteristic: NOTIFY_CHAR,
        });
    Ok(GattTarget {
        write: Attribute {
            service: SERVICE,
            characteristic: WRITE_CHAR,
        },
        mode,
        notify,
    })
}

fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |acc, &b| acc.wrapping_add(b))
}

fn percent_to_u8(pct: Percent) -> u8 {
    ((u16::from(pct.value()) * 255 + 50) / 100) as u8
}

fn u8_to_percent(byte: u8) -> Percent {
    let pct = ((u16::from(byte) * 100 + 127) / 255).min(100) as u8;
    Percent::try_from(pct).unwrap_or(Percent::FULL)
}

/// LEDnetWF SIMPLE effect speed byte is inverted: 1 (fastest) ..= 31 (slowest).
fn speed_byte(speed: Option<Percent>) -> u8 {
    let pct = speed.map_or(50, Percent::value);
    (1 + 30 * u16::from(100 - pct) / 100) as u8
}

fn decode_speed_byte(byte: u8) -> Percent {
    let clamped = byte.clamp(1, 31);
    let pct = ((u16::from(31 - clamped) * 100 + 15) / 30).min(100) as u8;
    Percent::try_from(pct).unwrap_or(Percent::FULL)
}

/// Wrap a raw command payload (already including its trailing checksum) in the
/// 8-byte LEDnetWF BLE transport header (`cmd_family = 0x0B`).
fn wrap_frame(raw: &[u8], seq: u8) -> EncodedFrame {
    let payload_len = raw.len() as u16;
    let mut buf = [0u8; crate::protocol::MAX_FRAME_LEN];
    buf[0] = 0x00; // Header version 0, unsegmented
    buf[1] = seq;
    buf[2] = 0x80; // Frag control hi: single complete segment
    buf[3] = 0x00; // Frag control lo
    buf[4] = (payload_len >> 8) as u8;
    buf[5] = payload_len as u8;
    buf[6] = (payload_len + 1) as u8; // Payload length + 1 (cmdId)
    buf[7] = CMD_FAMILY_NO_RESPONSE;
    buf[8..8 + raw.len()].copy_from_slice(raw);
    EncodedFrame::from_slice(&buf[..8 + raw.len()])
        .expect("LEDnetWF command frame fits within MAX_FRAME_LEN")
}

pub struct Encoder {
    profile: Profile,
    uses_0x38_effects: bool,
    compact_rgb_mini: bool,
    compact_power: bool,
    seq: AtomicU8,
}

impl Encoder {
    pub fn new(name: &str) -> Option<Self> {
        let spec = spec_for_name(name)?;
        let profile = profile(name)?;
        Some(Self {
            profile,
            uses_0x38_effects: spec.uses_0x38_effects,
            compact_power: matches!(parse_product_id(name), Some(0x33 | 0x44 | 0x54)),
            compact_rgb_mini: parse_product_id(name) == Some(0x0033),
            seq: AtomicU8::new(0),
        })
    }

    fn next_seq(&self) -> u8 {
        self.seq.fetch_add(1, Ordering::Relaxed)
    }

    /// Read-only status request frame (`81 8A 8B 96` wrapped in the 8-byte BLE header).
    /// Never alters light state.
    pub fn state_query_frame(&self) -> Option<EncodedFrame> {
        let mut raw = [0x81, 0x8A, 0x8B, 0x00];
        raw[3] = checksum(&raw[..3]);
        Some(wrap_frame(&raw, self.next_seq()))
    }

    /// Parse a LEDnetWF SIMPLE `0x81` status notification from `FF02` (wrapped or raw 14-byte).
    pub fn parse_notification(&self, payload: &[u8]) -> Option<Look> {
        let raw = if payload.len() >= 22
            && payload[0] == 0x00
            && (payload[2] & 0x80) != 0
            && payload[8] == 0x81
        {
            &payload[8..22]
        } else if payload.len() == 14 && payload[0] == 0x81 {
            payload
        } else {
            return None;
        };
        if checksum(&raw[..13]) != raw[13] {
            return None;
        }
        let power = match raw[2] {
            0x23 => Some(true),
            0x24 => Some(false),
            _ => return None,
        };
        let caps = self.profile.outputs.get(&Output::Main)?;
        let mode = match raw[3] {
            0x61 => {
                let (r, g, b, ww, cw) = (raw[6], raw[7], raw[8], raw[9], raw[11]);
                if r == 0 && g == 0 && b == 0 && (ww > 0 || cw > 0) {
                    if caps.ct {
                        let sum = u16::from(ww) + u16::from(cw);
                        let warm_pct = ((u16::from(ww) * 100 + sum / 2) / sum).min(100) as u8;
                        Some(Mode::Ct(WhiteMix {
                            warm: Percent::try_from(warm_pct).unwrap_or(Percent::FULL),
                        }))
                    } else if caps.white {
                        Some(Mode::White(u8_to_percent(ww)))
                    } else {
                        None
                    }
                } else {
                    Some(Mode::Rgb(Rgb {
                        red: r,
                        green: g,
                        blue: b,
                    }))
                }
            }
            id @ 0x25..=0x38 => {
                let key = EffectKey {
                    driver: Driver::LednetWf,
                    catalog: Catalog::LednetWf,
                    kind: EffectKind::Effect,
                    id: u16::from(id),
                };
                catalog::find(key).map(|_| Mode::Effect {
                    key,
                    speed: Some(decode_speed_byte(raw[5])),
                    brightness: None,
                })
            }
            _ => None,
        };
        Some(Look {
            power,
            brightness: None,
            mode,
        })
    }

    pub fn encode(
        &self,
        output: Output,
        command: Command,
    ) -> Result<Vec<EncodedFrame>, ModelError> {
        self.profile.validate_command(output, command)?;
        let frame = match command {
            // Ctrl_Mini_RGB (0x0033) accepts effects on firmware that ignores
            // extended RGB. Use its short colour_data and switch_led templates.
            Command::Power(on) if self.compact_power => {
                let mut raw = [0x71, if on { 0x23 } else { 0x24 }, 0x0F, 0];
                raw[3] = checksum(&raw[..3]);
                wrap_frame(&raw, self.next_seq())
            }
            Command::Mode(Mode::Rgb(rgb)) if self.compact_rgb_mini => {
                let mut raw = [0x31, rgb.red, rgb.green, rgb.blue, 0, 0, 0x0F, 0];
                raw[7] = checksum(&raw[..7]);
                wrap_frame(&raw, self.next_seq())
            }
            Command::Power(on) => {
                let mut raw = [
                    0x3B,
                    if on { 0x23 } else { 0x24 },
                    0x00,
                    0x00,
                    0x00,
                    0x00,
                    0x00,
                    0x00,
                    0x00,
                    POWER_FADE_DELAY_10MS,
                    0x00,
                    0x00,
                    0x00,
                ];
                raw[12] = checksum(&raw[..12]);
                wrap_frame(&raw, self.next_seq())
            }
            Command::Mode(Mode::Rgb(rgb)) => {
                let mut raw = [
                    0x31, rgb.red, rgb.green, rgb.blue, 0x00, 0x00, 0xF0, 0x0F, 0x00,
                ];
                raw[8] = checksum(&raw[..8]);
                wrap_frame(&raw, self.next_seq())
            }
            Command::Mode(Mode::White(pct)) => {
                let mut raw = [
                    0x31,
                    0x00,
                    0x00,
                    0x00,
                    percent_to_u8(pct),
                    0x00,
                    0x0F,
                    0x0F,
                    0x00,
                ];
                raw[8] = checksum(&raw[..8]);
                wrap_frame(&raw, self.next_seq())
            }
            Command::Mode(Mode::Ct(mix)) => {
                let mut raw = [
                    0x31,
                    0x00,
                    0x00,
                    0x00,
                    percent_to_u8(mix.warm),
                    percent_to_u8(mix.cool()),
                    0x0F,
                    0x0F,
                    0x00,
                ];
                raw[8] = checksum(&raw[..8]);
                wrap_frame(&raw, self.next_seq())
            }
            Command::Mode(Mode::Effect {
                key,
                speed,
                brightness,
            }) => {
                if key.driver != Driver::LednetWf
                    || key.kind != EffectKind::Effect
                    || catalog::find(key).is_none()
                {
                    return Err(ModelError::IncompatibleEffect(key));
                }
                let level = brightness.unwrap_or(Percent::FULL).value();
                if (101..=103).contains(&key.id) {
                    // Local candle presets: warm amber, low to high flicker amplitude.
                    let mut raw = [
                        0x39,
                        0xD1,
                        255,
                        96,
                        12,
                        speed_byte(speed),
                        level,
                        (key.id - 100) as u8,
                        0,
                    ];
                    raw[8] = checksum(&raw[..8]);
                    return Ok(vec![wrap_frame(&raw, self.next_seq())]);
                }
                let mut raw = if self.uses_0x38_effects {
                    [0x38, key.id as u8, speed_byte(speed), level, 0x00]
                } else {
                    [0x61, key.id as u8, speed_byte(speed), 0x0F, 0x00]
                };
                raw[4] = checksum(&raw[..4]);
                wrap_frame(&raw, self.next_seq())
            }
            Command::Brightness(p) => {
                let mut raw = [0x3B, 1, 0, 0, p.value(), 0, p.value(), 0, 0, 0, 0, 0, 0];
                raw[12] = checksum(&raw[..12]);
                wrap_frame(&raw, self.next_seq())
            }
            Command::Speed(_) => return Err(ModelError::Unsupported(Parameter::Speed)),
            Command::Microphone(_) | Command::Sensitivity(_) => {
                let (on, gain) = match command {
                    Command::Microphone(on) => (on, 50),
                    Command::Sensitivity(p) => (true, p.value()),
                    _ => unreachable!(),
                };
                let mut raw = [0x73, u8::from(on), gain, 0x0F, 0];
                raw[4] = checksum(&raw[..4]);
                wrap_frame(&raw, self.next_seq())
            }
        };
        Ok(vec![frame])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverted_speed_byte_maps_percent_to_1_through_31() {
        assert_eq!(speed_byte(None), 16);
        assert_eq!(speed_byte(Some(Percent::ZERO)), 31);
        assert_eq!(speed_byte(Some(Percent::try_from(50).unwrap())), 16);
        assert_eq!(speed_byte(Some(Percent::FULL)), 1);
    }
}
