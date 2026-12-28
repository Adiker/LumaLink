// SPDX-License-Identifier: GPL-3.0-only

//! Static-dispatch BLE protocol registry.
//!
//! New controller families plug in here via [`Driver`], [`DriverEncoder`], and
//! [`identify`] with zero heap overhead for unused protocols.

pub mod catalog;
pub mod fff0;
pub mod govee;
pub mod lednetwf;
pub mod triones;

pub use crate::model::gatt::{Attribute, Characteristic, Service, WriteMode};
pub use fff0::{GattError, NameError, NameSource};

use crate::model::{Candidate, Command, Driver, Look, ModelError, Output, Profile};

/// Maximum BLE ATT write payload supported inline without heap allocation.
pub const MAX_FRAME_LEN: usize = 24;

/// Stack-allocated protocol frame (Copy, zero heap allocation on hot slider paths).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodedFrame {
    bytes: [u8; MAX_FRAME_LEN],
    len: u8,
}

impl EncodedFrame {
    pub fn from_slice(data: &[u8]) -> Option<Self> {
        if data.len() > MAX_FRAME_LEN {
            return None;
        }
        let mut bytes = [0u8; MAX_FRAME_LEN];
        bytes[..data.len()].copy_from_slice(data);
        Some(Self {
            bytes,
            len: data.len() as u8,
        })
    }

    pub fn from_array<const N: usize>(data: [u8; N]) -> Self {
        const { assert!(N <= MAX_FRAME_LEN) };
        let mut bytes = [0u8; MAX_FRAME_LEN];
        bytes[..N].copy_from_slice(&data);
        Self {
            bytes,
            len: N as u8,
        }
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }
}

impl AsRef<[u8]> for EncodedFrame {
    fn as_ref(&self) -> &[u8] {
        self.as_slice()
    }
}

/// Verified GATT target characteristics and write mode for a connected session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GattTarget {
    pub write: Attribute,
    pub mode: WriteMode,
    pub notify: Option<Attribute>,
}

const BT_BASE_MASK: u128 = 0x0000_0000_ffff_ffff_ffff_ffff_ffff_ffff;
const BT_BASE_UUID: u128 = 0x0000_0000_0000_1000_8000_0080_5f9b_34fb;

/// Format a Bluetooth UUID concisely for diagnostics (4-hex 16-bit SIG UUID when standard).
pub fn short_uuid(uuid: u128) -> String {
    if (uuid & BT_BASE_MASK) == BT_BASE_UUID && (uuid >> 112) == 0 {
        format!("{:04X}", (uuid >> 96) as u16)
    } else {
        format!("{:08X}", (uuid >> 96) as u32)
    }
}

/// Format a Bluetooth UUID in canonical 128-bit dashed form (or 4-hex SIG short form).
pub fn full_uuid(uuid: u128) -> String {
    if (uuid & BT_BASE_MASK) == BT_BASE_UUID && (uuid >> 112) == 0 {
        format!("{:04X}", (uuid >> 96) as u16)
    } else {
        let b = uuid.to_be_bytes();
        format!(
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            b[0],
            b[1],
            b[2],
            b[3],
            b[4],
            b[5],
            b[6],
            b[7],
            b[8],
            b[9],
            b[10],
            b[11],
            b[12],
            b[13],
            b[14],
            b[15]
        )
    }
}

impl GattTarget {
    pub fn label(self) -> String {
        format!(
            "{} / {}",
            short_uuid(self.write.service),
            short_uuid(self.write.characteristic)
        )
    }
}

/// Protocol-agnostic candidate match returned by [`identify`].
#[derive(Debug, PartialEq, Eq)]
pub struct Match<'a> {
    pub driver: Driver,
    pub name: &'a str,
    pub source: NameSource,
    pub profile: Profile,
}

impl Match<'_> {
    /// Verify the discovered GATT layout for the matched driver and return the write target.
    pub fn verify_gatt(&self, services: &[Service]) -> Result<GattTarget, GattError> {
        match self.driver {
            Driver::Fff0 => {
                let mode = fff0::verify_gatt(services)?;
                Ok(GattTarget {
                    write: Attribute {
                        service: fff0::SERVICE,
                        characteristic: fff0::WRITE_CHAR,
                    },
                    mode,
                    notify: None,
                })
            }
            Driver::Triones | Driver::MagicHome => triones::verify_gatt(self.driver, services),
            Driver::LednetWf => lednetwf::verify_gatt(services),
            Driver::Govee => govee::verify_gatt(services),
        }
    }

    /// Construct the static-dispatch command encoder for this matched device.
    pub fn encoder(&self) -> Option<DriverEncoder> {
        encoder(self.driver, self.name)
    }
}

/// Static-dispatch command encoder across all supported BLE protocols.
pub enum DriverEncoder {
    Fff0(fff0::Encoder),
    Triones(triones::Encoder),
    MagicHome(triones::Encoder),
    LednetWf(lednetwf::Encoder),
    Govee(govee::Encoder),
}

impl DriverEncoder {
    pub const fn driver(&self) -> Driver {
        match self {
            Self::Fff0(_) => Driver::Fff0,
            Self::Triones(_) => Driver::Triones,
            Self::MagicHome(_) => Driver::MagicHome,
            Self::LednetWf(_) => Driver::LednetWf,
            Self::Govee(_) => Driver::Govee,
        }
    }

    /// Optional non-lighting initialization frames sent before entering Ready.
    pub const fn init_frames(&self) -> &'static [EncodedFrame] {
        match self {
            Self::Fff0(_)
            | Self::Triones(_)
            | Self::MagicHome(_)
            | Self::LednetWf(_)
            | Self::Govee(_) => &[],
        }
    }

    /// Optional read-only state query frame for on-demand status readback.
    /// `FFF0` strictly returns `None` to preserve its zero-write-on-connect guarantee.
    pub fn state_query_frame(&self) -> Option<EncodedFrame> {
        match self {
            Self::Fff0(_) => None,
            Self::Triones(enc) | Self::MagicHome(enc) => enc.state_query_frame(),
            Self::LednetWf(enc) => enc.state_query_frame(),
            Self::Govee(enc) => enc.state_query_frame(),
        }
    }

    /// Parse a GATT notification payload into a reported [`Look`] when supported.
    pub fn parse_notification(&self, _attr: Attribute, payload: &[u8]) -> Option<Look> {
        match self {
            Self::Fff0(_) => None,
            Self::Triones(enc) | Self::MagicHome(enc) => enc.parse_notification(payload),
            Self::LednetWf(enc) => enc.parse_notification(payload),
            Self::Govee(enc) => enc.parse_notification(payload),
        }
    }

    pub fn encode(
        &self,
        output: Output,
        command: Command,
    ) -> Result<Vec<EncodedFrame>, ModelError> {
        match self {
            Self::Fff0(enc) => enc
                .encode(output, command)
                .map(|frames| frames.into_iter().map(EncodedFrame::from_array).collect()),
            Self::Triones(enc) | Self::MagicHome(enc) => enc.encode(output, command),
            Self::LednetWf(enc) => enc.encode(output, command),
            Self::Govee(enc) => enc.encode(output, command),
        }
    }
}

/// Canonical short identifier of a protocol driver for diagnostics and UI.
pub const fn driver_name(driver: Driver) -> &'static str {
    match driver {
        Driver::Fff0 => "fff0",
        Driver::Triones => "triones",
        Driver::MagicHome => "magichome",
        Driver::LednetWf => "lednetwf",
        Driver::Govee => "govee",
    }
}

/// Identify a BLE scan candidate across all registered protocol drivers.
///
/// Rejects candidates that match more than one driver with [`NameError::Conflict`].
pub fn identify(candidate: &Candidate) -> Result<Match<'_>, NameError> {
    let mut matched: Option<Match<'_>> = None;
    let mut saw_conflict = false;
    let mut saw_unrecognized = false;

    let results = [
        fff0::identify(candidate).map(|m| Match {
            driver: Driver::Fff0,
            name: m.name,
            source: m.source,
            profile: m.profile,
        }),
        triones::identify(Driver::Triones, candidate).map(|m| Match {
            driver: m.driver,
            name: m.name,
            source: m.source,
            profile: m.profile,
        }),
        triones::identify(Driver::MagicHome, candidate).map(|m| Match {
            driver: m.driver,
            name: m.name,
            source: m.source,
            profile: m.profile,
        }),
        lednetwf::identify(candidate).map(|m| Match {
            driver: Driver::LednetWf,
            name: m.name,
            source: m.source,
            profile: m.profile,
        }),
        govee::identify(candidate).map(|m| Match {
            driver: Driver::Govee,
            name: m.name,
            source: m.source,
            profile: m.profile,
        }),
    ];

    for res in results {
        match res {
            Ok(m) => {
                if matched.is_some() {
                    saw_conflict = true;
                } else {
                    matched = Some(m);
                }
            }
            Err(NameError::Conflict) => saw_conflict = true,
            Err(NameError::Unrecognized) => saw_unrecognized = true,
            Err(NameError::Missing) => {}
        }
    }

    if saw_conflict {
        return Err(NameError::Conflict);
    }
    if let Some(found) = matched {
        return Ok(found);
    }
    if saw_unrecognized {
        Err(NameError::Unrecognized)
    } else {
        Err(NameError::Missing)
    }
}

/// Resolve a device profile by explicit driver and advertised/BLE name.
pub fn profile_for(driver: Driver, name: &str) -> Option<Profile> {
    match driver {
        Driver::Fff0 => fff0::profile(name),
        Driver::Triones | Driver::MagicHome => triones::profile(driver, name),
        Driver::LednetWf => lednetwf::profile(name),
        Driver::Govee => govee::profile(name),
    }
}

/// Resolve a device profile across all registered drivers by BLE name.
/// Returns `None` if zero or multiple drivers claim the name.
pub fn profile(name: &str) -> Option<Profile> {
    let mut found = None;
    for driver in [
        Driver::Fff0,
        Driver::Triones,
        Driver::MagicHome,
        Driver::LednetWf,
        Driver::Govee,
    ] {
        if let Some(p) = profile_for(driver, name) {
            if found.is_some() {
                return None;
            }
            found = Some(p);
        }
    }
    found
}

/// Build a static-dispatch encoder for an explicit driver and BLE name.
pub fn encoder(driver: Driver, name: &str) -> Option<DriverEncoder> {
    match driver {
        Driver::Fff0 => fff0::Encoder::new(name).map(DriverEncoder::Fff0),
        Driver::Triones => triones::Encoder::new(Driver::Triones, name).map(DriverEncoder::Triones),
        Driver::MagicHome => {
            triones::Encoder::new(Driver::MagicHome, name).map(DriverEncoder::MagicHome)
        }
        Driver::LednetWf => lednetwf::Encoder::new(name).map(DriverEncoder::LednetWf),
        Driver::Govee => govee::Encoder::new(name).map(DriverEncoder::Govee),
    }
}

/// Build a static-dispatch encoder from a saved BLE name (and optional driver hint).
pub fn encoder_for_name(driver: Option<Driver>, name: &str) -> Option<DriverEncoder> {
    if let Some(d) = driver {
        return encoder(d, name);
    }
    let p = profile(name)?;
    encoder(p.key.driver, name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Binding, Mode, Observation, Rgb};

    fn cand(local: Option<&str>, system: Option<&str>) -> Candidate {
        Candidate {
            binding: Binding {
                adapter: "hci0".into(),
                peripheral: "dev-1".into(),
            },
            local_name: local.map(String::from),
            system_name: system.map(String::from),
            services: Default::default(),
            service_data: Default::default(),
            manufacturer_data: Default::default(),
            rssi: Some(-62),
            source: Observation::Advertisement,
        }
    }

    #[test]
    fn encoded_frame_bounds_and_slice_roundtrip() {
        let f = EncodedFrame::from_array([0x7e, 0x04, 0x04, 0x01, 0x00, 0x01, 0xff, 0x00, 0xef]);
        assert_eq!(f.as_slice().len(), 9);
        assert_eq!(f.as_slice()[0], 0x7e);
        assert_eq!(f.as_slice()[8], 0xef);
        assert!(EncodedFrame::from_slice(&[0u8; MAX_FRAME_LEN]).is_some());
        assert!(EncodedFrame::from_slice(&[0u8; MAX_FRAME_LEN + 1]).is_none());
    }

    #[test]
    fn gatt_target_formats_sig_and_custom_uuids() {
        let sig = GattTarget {
            write: Attribute {
                service: fff0::SERVICE,
                characteristic: fff0::WRITE_CHAR,
            },
            mode: WriteMode::WithoutResponse,
            notify: None,
        };
        assert_eq!(sig.label(), "FFF0 / FFF3");
        let custom = GattTarget {
            write: Attribute {
                service: 0x1234_5678_9abc_def0_1234_5678_9abc_def0,
                characteristic: 0xabcd_ef01_2345_6789_abcd_ef01_2345_6789,
            },
            mode: WriteMode::WithResponse,
            notify: None,
        };
        assert_eq!(custom.label(), "12345678 / ABCDEF01");
    }

    #[test]
    fn registry_identifies_verifies_and_encodes_fff0() {
        assert_eq!(driver_name(Driver::Fff0), "fff0");
        assert_eq!(identify(&cand(None, None)), Err(NameError::Missing));
        assert_eq!(
            identify(&cand(Some("UnknownLamp"), None)),
            Err(NameError::Unrecognized)
        );
        assert_eq!(
            identify(&cand(Some("MELK-OA21 A1"), Some("BLEDIM"))),
            Err(NameError::Conflict)
        );

        let c = cand(Some("MELK-OA21 A1"), None);
        let matched = identify(&c).expect("should match fff0");
        assert_eq!(matched.driver, Driver::Fff0);
        let services = vec![Service {
            uuid: fff0::SERVICE,
            characteristics: vec![Characteristic {
                uuid: fff0::WRITE_CHAR,
                write: false,
                write_without_response: true,
                notify: false,
            }],
        }];
        let target = matched.verify_gatt(&services).expect("valid GATT");
        assert_eq!(target.label(), "FFF0 / FFF3");
        assert_eq!(target.mode, WriteMode::WithoutResponse);
        assert_eq!(target.notify, None);

        let enc = matched.encoder().expect("encoder");
        assert_eq!(enc.driver(), Driver::Fff0);
        assert!(enc.init_frames().is_empty());
        let frames = enc
            .encode(
                Output::Main,
                Command::Mode(Mode::Rgb(Rgb {
                    red: 255,
                    green: 112,
                    blue: 32,
                })),
            )
            .expect("rgb frame");
        assert_eq!(frames.len(), 1);
        assert_eq!(
            frames[0].as_slice(),
            &[0x7e, 0x07, 0x05, 0x03, 0xff, 0x70, 0x20, 0x10, 0xef]
        );
        assert!(encoder_for_name(None, "ELK-BLEDOM").is_some());
        assert!(encoder_for_name(Some(Driver::Fff0), "ELK-BLEDOM").is_some());
        assert!(profile("MELK-OA21 A1").is_some());
    }
}
