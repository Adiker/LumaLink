// SPDX-License-Identifier: GPL-3.0-only

//! Pure identification, GATT verification, 20-byte XOR-checksummed frame
//! encoding, and `0xAA` notification parsing for Govee BLE lights
//! (`Govee_H*`, `ihoment_H*`, `GBK_H*`).
//!
//! GATT layout (Telink-style Govee BLE):
//! - Service: `00010203-0405-0607-0809-0a0b0c0d1910`
//! - Write:   `00010203-0405-0607-0809-0a0b0c0d2b11`
//! - Notify:  `00010203-0405-0607-0809-0a0b0c0d2b10` (optional)
//!
//! Status: Experimental (requires physical hardware verification).

use crate::model::{
    Candidate, Capabilities, Command, Driver, Look, Mode, ModelError, Output, Parameter, Percent,
    Profile, ProfileKey, Rgb, Verification,
    gatt::{Attribute, Service, WriteMode},
};
use crate::protocol::{EncodedFrame, GattError, GattTarget, NameError, NameSource};

pub const SERVICE: u128 = 0x00010203_0405_0607_0809_0a0b0c0d1910;
pub const WRITE_CHAR: u128 = 0x00010203_0405_0607_0809_0a0b0c0d2b11;
pub const NOTIFY_CHAR: u128 = 0x00010203_0405_0607_0809_0a0b0c0d2b10;

const FRAME_LEN: usize = 20;
const CMD_WRITE: u8 = 0x33;
const CMD_QUERY: u8 = 0xAA;

const OP_POWER: u8 = 0x01;
const OP_BRIGHTNESS: u8 = 0x04;
const OP_COLOR: u8 = 0x05;

const COLOR_MODE_RGB: u8 = 0x02;
const COLOR_MODE_RGBIC: u8 = 0x15;

/// Govee RGBIC models known to use segmented color frames (`33 05 15 01 ... FF 7F`)
/// and 0–100 brightness scale.
const RGBIC_MODELS: &[&str] = &[
    "H617A", "H617C", "H617E", "H618A", "H618C", "H618E", "H618F", "H619A", "H619B", "H619C",
    "H619D", "H619E", "H619Z", "H61A0", "H61A1", "H61A2", "H61A3", "H61A5", "H61A8", "H61B2",
    "H61E1", "H61F2",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Variant {
    Rgb,
    Rgbic,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Match<'a> {
    pub name: &'a str,
    pub source: NameSource,
    pub profile: Profile,
}

/// Extract the uppercase Govee model code (e.g. `"H6159"`, `"H617A"`) from
/// names starting with `Govee_H`, `ihoment_H`, or `GBK_H`.
pub fn parse_model(name: &str) -> Option<String> {
    let trimmed = name.trim_end_matches('\0');
    let upper = trimmed.to_ascii_uppercase();
    let tail = upper
        .strip_prefix("GOVEE_")
        .or_else(|| upper.strip_prefix("IHOMENT_"))
        .or_else(|| upper.strip_prefix("GBK_"))?;
    let model = tail.split('_').next().unwrap_or(tail);
    if model.len() >= 5
        && model.starts_with('H')
        && model[1..].bytes().all(|b| b.is_ascii_alphanumeric())
    {
        Some(model.to_string())
    } else {
        None
    }
}

fn variant_for_name(name: &str) -> Option<Variant> {
    let model = parse_model(name)?;
    if RGBIC_MODELS.contains(&model.as_str()) {
        Some(Variant::Rgbic)
    } else {
        Some(Variant::Rgb)
    }
}

pub fn profile(name: &str) -> Option<Profile> {
    let variant = match variant_for_name(name)? {
        Variant::Rgb => "govee_rgb",
        Variant::Rgbic => "govee_rgbic",
    };
    let caps = Capabilities {
        power: true,
        brightness: Some(Percent::ZERO..=Percent::FULL),
        rgb: true,
        white: false,
        ct: false,
        effects: None,
        hardware_scenes: false,
        custom_sequence: false,
        microphone: false,
        candle: false,
        effect_brightness: false,
        speed: None,
    };
    Some(Profile {
        key: ProfileKey {
            driver: Driver::Govee,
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

fn xor_checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |acc, &b| acc ^ b)
}

fn build_frame(body: &[u8]) -> EncodedFrame {
    let mut buf = [0u8; FRAME_LEN];
    let n = body.len().min(FRAME_LEN - 1);
    buf[..n].copy_from_slice(&body[..n]);
    buf[FRAME_LEN - 1] = xor_checksum(&buf[..FRAME_LEN - 1]);
    EncodedFrame::from_array(buf)
}

fn percent_to_u8(pct: Percent) -> u8 {
    ((u16::from(pct.value()) * 255 + 50) / 100) as u8
}

fn u8_to_percent(byte: u8) -> Percent {
    let pct = ((u16::from(byte) * 100 + 127) / 255).min(100) as u8;
    Percent::try_from(pct).unwrap_or(Percent::FULL)
}

pub struct Encoder {
    profile: Profile,
    variant: Variant,
}

impl Encoder {
    pub fn new(name: &str) -> Option<Self> {
        let variant = variant_for_name(name)?;
        let profile = profile(name)?;
        Some(Self { profile, variant })
    }

    /// Read-only power state query frame (`AA 01 ... AB`). Never alters light state.
    pub fn state_query_frame(&self) -> Option<EncodedFrame> {
        Some(build_frame(&[CMD_QUERY, OP_POWER]))
    }

    /// Parse a 20-byte Govee `0xAA` status notification from `...2b10`.
    pub fn parse_notification(&self, payload: &[u8]) -> Option<Look> {
        if payload.len() != FRAME_LEN
            || payload[0] != CMD_QUERY
            || xor_checksum(&payload[..FRAME_LEN - 1]) != payload[FRAME_LEN - 1]
        {
            return None;
        }
        match payload[1] {
            OP_POWER => match payload[2] {
                0x00 => Some(Look {
                    power: Some(false),
                    ..Default::default()
                }),
                0x01 => Some(Look {
                    power: Some(true),
                    ..Default::default()
                }),
                _ => None,
            },
            OP_BRIGHTNESS => {
                let level = if self.variant == Variant::Rgbic && payload[2] <= 100 {
                    Percent::try_from(payload[2]).ok()?
                } else {
                    u8_to_percent(payload[2])
                };
                Some(Look {
                    brightness: Some(level),
                    ..Default::default()
                })
            }
            OP_COLOR => match payload[2] {
                COLOR_MODE_RGB => Some(Look {
                    mode: Some(Mode::Rgb(Rgb {
                        red: payload[3],
                        green: payload[4],
                        blue: payload[5],
                    })),
                    ..Default::default()
                }),
                COLOR_MODE_RGBIC if payload[3] == 0x01 => Some(Look {
                    mode: Some(Mode::Rgb(Rgb {
                        red: payload[4],
                        green: payload[5],
                        blue: payload[6],
                    })),
                    ..Default::default()
                }),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn encode(
        &self,
        output: Output,
        command: Command,
    ) -> Result<Vec<EncodedFrame>, ModelError> {
        self.profile.validate_command(output, command)?;
        let frame = match command {
            Command::Power(on) => build_frame(&[CMD_WRITE, OP_POWER, u8::from(on)]),
            Command::Brightness(p) => {
                let raw = match self.variant {
                    Variant::Rgbic => p.value(),
                    Variant::Rgb => percent_to_u8(p),
                };
                build_frame(&[CMD_WRITE, OP_BRIGHTNESS, raw])
            }
            Command::Mode(Mode::Rgb(rgb)) => match self.variant {
                Variant::Rgb => build_frame(&[
                    CMD_WRITE,
                    OP_COLOR,
                    COLOR_MODE_RGB,
                    rgb.red,
                    rgb.green,
                    rgb.blue,
                ]),
                Variant::Rgbic => build_frame(&[
                    CMD_WRITE,
                    OP_COLOR,
                    COLOR_MODE_RGBIC,
                    0x01,
                    rgb.red,
                    rgb.green,
                    rgb.blue,
                    0x00,
                    0x00,
                    0x00,
                    0x00,
                    0x00,
                    0xFF,
                    0x7F,
                ]),
            },
            Command::Mode(Mode::White(_)) => return Err(ModelError::Unsupported(Parameter::White)),
            Command::Mode(Mode::Ct(_)) => return Err(ModelError::Unsupported(Parameter::Ct)),
            Command::Mode(Mode::Effect { key, .. }) => {
                return Err(ModelError::IncompatibleEffect(key));
            }
            Command::Speed(_) => return Err(ModelError::Unsupported(Parameter::Speed)),
            Command::Microphone(_) => return Err(ModelError::Unsupported(Parameter::Microphone)),
            Command::Sensitivity(_) => return Err(ModelError::Unsupported(Parameter::Sensitivity)),
        };
        Ok(vec![frame])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_govee_model_codes_and_classifies_variants() {
        assert_eq!(parse_model("Govee_H6159_A1B2").as_deref(), Some("H6159"));
        assert_eq!(parse_model("ihoment_H6104_1234").as_deref(), Some("H6104"));
        assert_eq!(parse_model("GBK_H617A_99AA").as_deref(), Some("H617A"));
        assert_eq!(parse_model("Govee_H618A_0011\0").as_deref(), Some("H618A"));
        assert_eq!(parse_model("Govee_1234"), None);
        assert_eq!(parse_model("MELK-OA21 A1"), None);
        assert_eq!(variant_for_name("Govee_H6159_A1B2"), Some(Variant::Rgb));
        assert_eq!(variant_for_name("Govee_H617A_A1B2"), Some(Variant::Rgbic));
    }
}
