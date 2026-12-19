// SPDX-License-Identifier: GPL-3.0-only
// Adapted from LED_UNION fff0.ts and types.ts (MIT).
// Copyright (c) 2026 LED Union contributors. See LICENSES/LED_UNION-MIT.txt.

use crate::model::{
    Catalog, Command, Driver, EffectKey, EffectKind, Mode, ModelError, Output, Profile,
};
use crate::protocol::catalog;

pub type Frame = [u8; 9];

/// Direct driver calls for TypeScript interoperability, before capability checks.
/// The two sound sources select the same EQ profile on fff0.
#[derive(Debug, Clone, Copy)]
pub enum WireCommand {
    OnConnect,
    CustomEffect,
    Power(bool),
    Rgb(f64, f64, f64),
    Brightness(f64),
    Speed(f64),
    White(f64),
    Cct(f64, f64),
    SoundEnable(bool),
    SoundSensitivity(f64),
    SoundMode(f64),
    Effect(EffectKey),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireError {
    Unsupported,
    InvalidEffect(EffectKey),
}

/// No transport, connection state or implicit power changes.
pub struct Encoder {
    profile: Profile,
    catalog: Catalog,
    intro: bool,
}

fn bounded(value: f64, max: u8) -> u8 {
    if value.is_finite() {
        value.clamp(0.0, f64::from(max)).round() as u8
    } else {
        0
    }
}

fn scalar(op: u8, value: u8) -> Frame {
    [0x7e, 4, op, value, 0xff, 0xff, 0xff, 0, 0xef]
}

impl Encoder {
    /// Use the original BLE name selected by identification, never an alias.
    pub fn new(name: &str) -> Option<Self> {
        let profile = super::profile(name)?;
        Some(Self {
            catalog: profile.outputs.get(&Output::Main)?.effects?,
            profile,
            intro: name.to_ascii_uppercase().contains("INTRO"),
        })
    }

    pub fn catalog(&self) -> Catalog {
        self.catalog
    }

    /// Validate a domain command before returning any frames. For a combined
    /// effect command, speed precedes mode selection.
    pub fn encode(&self, output: Output, command: Command) -> Result<Vec<Frame>, ModelError> {
        self.profile.validate_command(output, command)?;
        use WireCommand as W;
        let mut frames = Vec::new();
        let call = match command {
            Command::Power(on) => W::Power(on),
            Command::Brightness(v) => W::Brightness(v.value().into()),
            Command::Speed(v) => W::Speed(v.value().into()),
            Command::Microphone(on) => W::SoundEnable(on),
            Command::Sensitivity(v) => W::SoundSensitivity(v.value().into()),
            Command::Mode(Mode::Rgb(c)) => W::Rgb(c.red.into(), c.green.into(), c.blue.into()),
            Command::Mode(Mode::White(v)) => W::White(v.value().into()),
            Command::Mode(Mode::Ct(mix)) => {
                W::Cct(mix.warm.value().into(), mix.cool().value().into())
            }
            Command::Mode(Mode::Effect { key, speed }) => {
                if let Some(speed) = speed {
                    frames.push(scalar(2, speed.value()));
                }
                W::Effect(key)
            }
        };
        match self.encode_wire(call) {
            Ok(Some(frame)) => frames.push(frame),
            Err(WireError::InvalidEffect(key)) => return Err(ModelError::IncompatibleEffect(key)),
            _ => unreachable!("domain commands always produce a frame or an effect error"),
        }
        Ok(frames)
    }

    /// Low-level reference API. Does not gate white/CT by model. Application
    /// commands should use encode(). None means no initialization is required.
    pub fn encode_wire(&self, call: WireCommand) -> Result<Option<Frame>, WireError> {
        use WireCommand::*;
        let pct = |v| bounded(v, 100);
        let byte = |v| bounded(v, 255);
        let frame = match call {
            OnConnect => return Ok(None),
            CustomEffect => return Err(WireError::Unsupported),
            Power(on) => {
                let value = if on && self.intro { 0xff } else { u8::from(on) };
                [0x7e, 4, 4, value, 0, on.into(), 0xff, 0, 0xef]
            }
            Rgb(r, g, b) => [0x7e, 7, 5, 3, byte(r), byte(g), byte(b), 0x10, 0xef],
            Brightness(v) => scalar(1, pct(v)),
            Speed(v) => scalar(2, pct(v)),
            White(v) => [0x7e, 5, 5, 1, pct(v), 0xff, 0xff, 8, 0xef],
            Cct(w, c) => [0x7e, 6, 5, 2, pct(w), pct(c), 0xff, 8, 0xef],
            SoundEnable(on) => scalar(7, on.into()),
            SoundSensitivity(v) => scalar(6, pct(v)),
            SoundMode(v) => self.sound(byte(v)),
            Effect(key) => self.effect(key)?,
        };
        Ok(Some(frame))
    }

    fn sound(&self, id: u8) -> Frame {
        let length = match self.catalog {
            Catalog::Melk => 7,
            Catalog::Lotus => 5,
        };
        [0x7e, length, 3, id | 0x80, 4, 0xff, 0xff, 0, 0xef]
    }

    fn effect(&self, key: EffectKey) -> Result<Frame, WireError> {
        let invalid = WireError::InvalidEffect(key);
        if key.driver != Driver::Fff0 || key.catalog != self.catalog {
            return Err(invalid);
        }
        let id = u8::try_from(key.id).map_err(|_| invalid)?;
        if key.kind == EffectKind::Sound {
            return Ok(self.sound(id));
        }
        let entry = catalog::find(key).ok_or(invalid)?;
        if entry.key.kind == EffectKind::HardwareScene {
            return Ok([0x7e, 5, 0x31, id, 7, 0xff, 0xff, 1, 0xef]);
        }
        let sub = match self.catalog {
            Catalog::Melk => 6,
            Catalog::Lotus => 3,
        };
        Ok([0x7e, 5, 3, id, sub, 0xff, 0xff, 0, 0xef])
    }
}
