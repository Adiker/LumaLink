// SPDX-License-Identifier: GPL-3.0-only
// Name and capability rules adapted from LED_UNION (MIT).
// Copyright (c) 2026 LED Union contributors. See LICENSES/LED_UNION-MIT.txt.

//! Pure fff0 identification and frame encoding. Advertised services alone cannot identify the protocol.

use crate::model::{
    Candidate, Capabilities, Catalog, Driver, Output, Percent, Profile, ProfileKey, Verification,
};

pub const SERVICE: u128 = 0x0000fff0_0000_1000_8000_00805f9b34fb;
pub const WRITE_CHAR: u128 = 0x0000fff3_0000_1000_8000_00805f9b34fb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameSource {
    Local,
    System,
}

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Match<'a> {
    pub name: &'a str,
    pub source: NameSource,
    pub profile: Profile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Missing,
    Unrecognized,
    Conflict,
}

/// Match the original ASCII prefixes, preserving the caller's spelling.
pub fn profile(name: &str) -> Option<Profile> {
    let upper = name.to_ascii_uppercase();
    let (catalog, variant, white, ct) = if let Some(model) = upper.strip_prefix("MELK-") {
        // TS uses /.+W/ and /.+CT/ after the prefix. The first character
        // must precede the marker, and a dot cannot cross a line break.
        let line = model
            .split(['\r', '\n', '\u{2028}', '\u{2029}'])
            .next()
            .unwrap_or_default();
        let mut chars = line.chars();
        chars.next();
        let tail = chars.as_str();
        (
            Catalog::Melk,
            "melk",
            tail.contains('W'),
            tail.contains("CT"),
        )
    } else if ["ELK-", "ELK~", "ELK_", "XSL-", "CLK-"]
        .iter()
        .any(|p| upper.starts_with(p))
    {
        (Catalog::Lotus, "lotus", true, true)
    } else {
        return None;
    };
    let caps = Capabilities {
        power: true,
        brightness: Some(Percent::ZERO..=Percent::FULL),
        rgb: true,
        white,
        ct,
        effects: Some(catalog),
        hardware_scenes: catalog == Catalog::Melk,
        custom_sequence: false,
        microphone: true,
        speed: Some(Percent::ZERO..=Percent::FULL),
    };
    Some(Profile {
        key: ProfileKey {
            driver: Driver::Fff0,
            variant: variant.into(),
        },
        outputs: [(Output::Main, caps)].into(),
        verification: Verification::Experimental,
    })
}

/// The application alias is deliberately absent from Candidate.
pub fn identify(candidate: &Candidate) -> Result<Match<'_>, NameError> {
    let mut found: Option<Match<'_>> = None;
    let mut error = NameError::Missing;
    let mut other_protocol = false;
    for (source, name) in [
        (NameSource::Local, candidate.local_name.as_deref()),
        (NameSource::System, candidate.system_name.as_deref()),
    ] {
        let Some(name) = name.filter(|s| !s.is_empty()) else {
            continue;
        };
        error = NameError::Unrecognized;
        let Some(profile) = profile(name) else {
            other_protocol |=
                name.eq_ignore_ascii_case("BLEDIM") || name.eq_ignore_ascii_case("LanQianTech");
            continue;
        };
        if let Some(previous) = &found {
            if previous.profile != profile
                || previous.name.to_ascii_uppercase().contains("INTRO")
                    != name.to_ascii_uppercase().contains("INTRO")
            {
                return Err(NameError::Conflict);
            }
        } else {
            found = Some(Match {
                name,
                source,
                profile,
            });
        }
    }
    if found.is_some() && other_protocol {
        return Err(NameError::Conflict);
    }
    found.ok_or(error)
}

#[derive(Debug, Clone, Copy)]
pub struct Characteristic {
    pub uuid: u128,
    pub write: bool,
    pub write_without_response: bool,
}

/// Discovered GATT service, distinct from an advertised UUID.
#[derive(Debug)]
pub struct Service<'a> {
    pub uuid: u128,
    pub characteristics: &'a [Characteristic],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    WithoutResponse,
    WithResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GattError {
    MissingService,
    MissingCharacteristic,
    WrongParent,
    NotWritable,
}

/// Require a recognized name and a writable FFF3 belonging to FFF0.
impl Match<'_> {
    pub fn verify_gatt(&self, services: &[Service<'_>]) -> Result<WriteMode, GattError> {
        let mut targets = services
            .iter()
            .filter(|s| s.uuid == SERVICE)
            .flat_map(|s| s.characteristics)
            .filter(|c| c.uuid == WRITE_CHAR);
        if targets.clone().any(|c| c.write_without_response) {
            return Ok(WriteMode::WithoutResponse);
        }
        if targets.clone().any(|c| c.write) {
            return Ok(WriteMode::WithResponse);
        }
        if targets.next().is_some() {
            return Err(GattError::NotWritable);
        }
        if services
            .iter()
            .any(|s| s.characteristics.iter().any(|c| c.uuid == WRITE_CHAR))
        {
            return Err(GattError::WrongParent);
        }
        if services.iter().any(|s| s.uuid == SERVICE) {
            return Err(GattError::MissingCharacteristic);
        }
        Err(GattError::MissingService)
    }
}

mod encoder;
pub use encoder::{Encoder, Frame, WireCommand, WireError};
