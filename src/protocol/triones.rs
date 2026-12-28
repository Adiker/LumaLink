// SPDX-License-Identifier: GPL-3.0-only

//! Pure identification, GATT verification, frame encoding, and state
//! notification parsing for Triones / HappyLighting (FFD5/FFD9, optional
//! notify FFD0/FFD4) and Magic Home / Zengge BLE (FFE5/FFE9, optional notify
//! FFE0/FFE4) controllers.
//! Status: Experimental (requires physical hardware verification).

use crate::model::{
    Candidate, Capabilities, Catalog, Command, Driver, EffectKey, EffectKind, Look, Mode,
    ModelError, Output, Parameter, Percent, Profile, ProfileKey, Rgb, Verification,
    gatt::{Attribute, Service, WriteMode},
};
use crate::protocol::{EncodedFrame, GattError, GattTarget, NameError, NameSource, catalog};

pub const TRIONES_SERVICE: u128 = 0x0000ffd5_0000_1000_8000_00805f9b34fb;
pub const TRIONES_WRITE_CHAR: u128 = 0x0000ffd9_0000_1000_8000_00805f9b34fb;
pub const TRIONES_NOTIFY_SERVICE: u128 = 0x0000ffd0_0000_1000_8000_00805f9b34fb;
pub const TRIONES_NOTIFY_CHAR: u128 = 0x0000ffd4_0000_1000_8000_00805f9b34fb;

pub const MAGICHOME_SERVICE: u128 = 0x0000ffe5_0000_1000_8000_00805f9b34fb;
pub const MAGICHOME_WRITE_CHAR: u128 = 0x0000ffe9_0000_1000_8000_00805f9b34fb;
pub const MAGICHOME_NOTIFY_SERVICE: u128 = 0x0000ffe0_0000_1000_8000_00805f9b34fb;
pub const MAGICHOME_NOTIFY_CHAR: u128 = 0x0000ffe4_0000_1000_8000_00805f9b34fb;

#[derive(Debug, PartialEq, Eq)]
pub struct Match<'a> {
    pub driver: Driver,
    pub name: &'a str,
    pub source: NameSource,
    pub profile: Profile,
}

fn driver_for_name(name: &str) -> Option<Driver> {
    let upper = name.to_ascii_uppercase();
    if ["TRIONES-", "TRIONES+", "QHM-", "LEDBLUE-"]
        .iter()
        .any(|p| upper.starts_with(p))
    {
        Some(Driver::Triones)
    } else if upper.starts_with("LEDNET") && !upper.starts_with("LEDNETWF") {
        Some(Driver::MagicHome)
    } else {
        None
    }
}

pub fn profile(driver: Driver, name: &str) -> Option<Profile> {
    if driver_for_name(name) != Some(driver) {
        return None;
    }
    let (catalog, variant) = match driver {
        Driver::Triones => (Catalog::Triones, "triones"),
        Driver::MagicHome => (Catalog::MagicHome, "magichome"),
        _ => return None,
    };
    let caps = Capabilities {
        candle: false,
        effect_brightness: false,
        power: true,
        brightness: None,
        rgb: true,
        white: true,
        ct: false,
        effects: Some(catalog),
        hardware_scenes: false,
        custom_sequence: false,
        microphone: false,
        speed: Some(Percent::ZERO..=Percent::FULL),
    };
    Some(Profile {
        key: ProfileKey {
            driver,
            variant: variant.into(),
        },
        outputs: [(Output::Main, caps)].into(),
        verification: Verification::Experimental,
    })
}

pub fn identify(driver: Driver, candidate: &Candidate) -> Result<Match<'_>, NameError> {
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
        let Some(p) = profile(driver, name) else {
            continue;
        };
        if let Some(previous) = &found {
            if previous.profile != p {
                return Err(NameError::Conflict);
            }
        } else {
            found = Some(Match {
                driver,
                name,
                source,
                profile: p,
            });
        }
    }
    found.ok_or(error)
}

pub fn verify_gatt(driver: Driver, services: &[Service]) -> Result<GattTarget, GattError> {
    let (service_uuid, char_uuid, notify_service_uuid, notify_char_uuid) = match driver {
        Driver::Triones => (
            TRIONES_SERVICE,
            TRIONES_WRITE_CHAR,
            TRIONES_NOTIFY_SERVICE,
            TRIONES_NOTIFY_CHAR,
        ),
        Driver::MagicHome => (
            MAGICHOME_SERVICE,
            MAGICHOME_WRITE_CHAR,
            MAGICHOME_NOTIFY_SERVICE,
            MAGICHOME_NOTIFY_CHAR,
        ),
        _ => return Err(GattError::MissingService),
    };
    let mut targets = services
        .iter()
        .filter(|s| s.uuid == service_uuid)
        .flat_map(|s| &s.characteristics)
        .filter(|c| c.uuid == char_uuid);
    let mode = if targets.clone().any(|c| c.write_without_response) {
        WriteMode::WithoutResponse
    } else if targets.clone().any(|c| c.write) {
        WriteMode::WithResponse
    } else if targets.next().is_some() {
        return Err(GattError::NotWritable);
    } else if services
        .iter()
        .any(|s| s.characteristics.iter().any(|c| c.uuid == char_uuid))
    {
        return Err(GattError::WrongParent);
    } else if services.iter().any(|s| s.uuid == service_uuid) {
        return Err(GattError::MissingCharacteristic);
    } else {
        return Err(GattError::MissingService);
    };
    let notify = [notify_service_uuid, service_uuid]
        .into_iter()
        .find_map(|svc| {
            services
                .iter()
                .filter(|s| s.uuid == svc)
                .flat_map(|s| &s.characteristics)
                .any(|c| c.uuid == notify_char_uuid && c.notify)
                .then_some(Attribute {
                    service: svc,
                    characteristic: notify_char_uuid,
                })
        });
    Ok(GattTarget {
        write: Attribute {
            service: service_uuid,
            characteristic: char_uuid,
        },
        mode,
        notify,
    })
}

fn percent_to_u8(pct: Percent) -> u8 {
    ((u16::from(pct.value()) * 255 + 50) / 100) as u8
}

fn u8_to_percent(byte: u8) -> Percent {
    let pct = ((u16::from(byte) * 100 + 127) / 255).min(100) as u8;
    Percent::try_from(pct).unwrap_or(Percent::FULL)
}

/// Triones/MagicHome speed byte is inverted: 1 (fastest) ..= 31 (slowest).
fn speed_byte(speed: Option<Percent>) -> u8 {
    let pct = speed.map_or(50, Percent::value);
    (31 - ((u16::from(pct) * 30 + 50) / 100)) as u8
}

fn decode_speed_byte(byte: u8) -> Percent {
    let clamped = byte.clamp(1, 31);
    let pct = ((u16::from(31 - clamped) * 100 + 15) / 30).min(100) as u8;
    Percent::try_from(pct).unwrap_or(Percent::FULL)
}

pub struct Encoder {
    driver: Driver,
    profile: Profile,
}

impl Encoder {
    pub fn new(driver: Driver, name: &str) -> Option<Self> {
        let profile = profile(driver, name)?;
        Some(Self { driver, profile })
    }

    /// Read-only status request frame (`EF 01 77`). Never alters light state.
    pub fn state_query_frame(&self) -> Option<EncodedFrame> {
        Some(EncodedFrame::from_array([0xEF, 0x01, 0x77]))
    }

    /// Parse a 12-byte Triones / MagicHome status notification (`66 ... 99`).
    pub fn parse_notification(&self, payload: &[u8]) -> Option<Look> {
        if payload.len() != 12 || payload[0] != 0x66 || payload[11] != 0x99 {
            return None;
        }
        let power = match payload[2] {
            0x23 => Some(true),
            0x24 => Some(false),
            _ => return None,
        };
        let mode = match payload[3] {
            0x41 => {
                let (r, g, b, w) = (payload[6], payload[7], payload[8], payload[9]);
                if r == 0 && g == 0 && b == 0 && w > 0 {
                    Some(Mode::White(u8_to_percent(w)))
                } else {
                    Some(Mode::Rgb(Rgb {
                        red: r,
                        green: g,
                        blue: b,
                    }))
                }
            }
            id @ 0x25..=0x38 => {
                let cat = match self.driver {
                    Driver::Triones => Catalog::Triones,
                    Driver::MagicHome => Catalog::MagicHome,
                    _ => return None,
                };
                let key = EffectKey {
                    driver: self.driver,
                    catalog: cat,
                    kind: EffectKind::Effect,
                    id: u16::from(id),
                };
                catalog::find(key).map(|_| Mode::Effect {
                    key,
                    speed: Some(decode_speed_byte(payload[5])),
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
            Command::Power(true) => EncodedFrame::from_array([0xCC, 0x23, 0x33]),
            Command::Power(false) => EncodedFrame::from_array([0xCC, 0x24, 0x33]),
            Command::Mode(Mode::Rgb(rgb)) => {
                EncodedFrame::from_array([0x56, rgb.red, rgb.green, rgb.blue, 0x00, 0xF0, 0xAA])
            }
            Command::Mode(Mode::White(pct)) => {
                EncodedFrame::from_array([0x56, 0x00, 0x00, 0x00, percent_to_u8(pct), 0x0F, 0xAA])
            }
            Command::Mode(Mode::Effect { key, speed, .. }) => {
                if key.driver != self.driver
                    || key.kind != EffectKind::Effect
                    || catalog::find(key).is_none()
                {
                    return Err(ModelError::IncompatibleEffect(key));
                }
                EncodedFrame::from_array([0xBB, key.id as u8, speed_byte(speed), 0x44])
            }
            Command::Brightness(_) => return Err(ModelError::Unsupported(Parameter::Brightness)),
            Command::Mode(Mode::Ct(_)) => return Err(ModelError::Unsupported(Parameter::Ct)),
            Command::Speed(_) => return Err(ModelError::Unsupported(Parameter::Speed)),
            Command::Microphone(_) => return Err(ModelError::Unsupported(Parameter::Microphone)),
            Command::Sensitivity(_) => return Err(ModelError::Unsupported(Parameter::Sensitivity)),
        };
        Ok(vec![frame])
    }
}
