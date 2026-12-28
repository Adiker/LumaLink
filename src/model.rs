// SPDX-License-Identifier: GPL-3.0-only

//! Domain data shared by the UI, coordinator and device drivers.
//! Persistent IDs are assigned once by the caller, independently of discovery.

pub mod gatt;

use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU8, NonZeroU128};
use std::ops::RangeInclusive;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct DeviceId(#[serde(with = "uuid_text")] pub NonZeroU128);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct GroupId(#[serde(with = "uuid_text")] pub NonZeroU128);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneId(#[serde(with = "uuid_text")] pub NonZeroU128);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OperationId(pub u64);

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(deny_unknown_fields)]
pub enum Output {
    Main,
    Channel(NonZeroU8),
    Spi,
}

/// A group ID cannot stand in for the physical controller of an output.
///
/// ```compile_fail,E0308
/// use lumalink::model::{EndpointId, GroupId, Output};
/// let group = GroupId(std::num::NonZeroU128::MIN);
/// let endpoint = EndpointId { device: group, output: Output::Main };
/// ```
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(deny_unknown_fields)]
pub struct EndpointId {
    pub device: DeviceId,
    pub output: Output,
}

/// An opaque, replaceable locator, never a permanent application ID.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub adapter: String,
    pub peripheral: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceRecord {
    id: DeviceId,
    pub alias: String,
    pub last_ble_name: Option<String>,
    pub profile_hint: Option<ProfileKey>,
    pub binding: Option<Binding>,
}

impl DeviceRecord {
    pub fn new(id: DeviceId, alias: String) -> Self {
        Self {
            id,
            alias,
            last_ble_name: None,
            binding: None,
            profile_hint: None,
        }
    }

    /// Renaming or rebinding a record must never invalidate saved endpoints.
    pub fn id(&self) -> DeviceId {
        self.id
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observation {
    Advertisement,
    SystemCache,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub binding: Binding,
    pub local_name: Option<String>,
    pub system_name: Option<String>,
    /// Canonical 128-bit service UUIDs.
    pub services: BTreeSet<u128>,
    pub service_data: BTreeMap<u128, Vec<u8>>,
    pub manufacturer_data: BTreeMap<u16, Vec<u8>>,
    pub rssi: Option<i16>,
    pub source: Observation,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(try_from = "u8")]
pub struct Percent(u8);

impl TryFrom<u8> for Percent {
    type Error = &'static str;
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::try_from(i32::from(value)).map_err(|_| "percentage outside 0..100")
    }
}

impl Percent {
    pub const ZERO: Self = Self(0);
    pub const FULL: Self = Self(100);

    pub const fn value(self) -> u8 {
        self.0
    }
}

impl TryFrom<i32> for Percent {
    type Error = ModelError;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            0..=100 => Ok(Self(value as u8)),
            _ => Err(ModelError::InvalidPercent(value)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl TryFrom<[i32; 3]> for Rgb {
    type Error = ModelError;

    fn try_from([red, green, blue]: [i32; 3]) -> Result<Self, Self::Error> {
        let channel = |value| u8::try_from(value).map_err(|_| ModelError::InvalidChannel(value));
        Ok(Self {
            red: channel(red)?,
            green: channel(green)?,
            blue: channel(blue)?,
        })
    }
}

/// A relative mix, independent of overall brightness and Kelvin calibration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WhiteMix {
    pub warm: Percent,
}

impl WhiteMix {
    pub const fn cool(self) -> Percent {
        Percent(100 - self.warm.value())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Driver {
    Fff0,
    Triones,
    MagicHome,
    LednetWf,
    Govee,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileKey {
    pub driver: Driver,
    pub variant: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Catalog {
    Melk,
    Lotus,
    Triones,
    MagicHome,
    LednetWf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum EffectKind {
    Effect,
    HardwareScene,
    Sound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectKey {
    pub driver: Driver,
    pub catalog: Catalog,
    pub kind: EffectKind,
    pub id: u16,
}

/// A single output cannot be in two modes at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Mode {
    Rgb(Rgb),
    White(Percent),
    Ct(WhiteMix),
    Effect {
        key: EffectKey,
        speed: Option<Percent>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        brightness: Option<Percent>,
    },
}

/// Missing values are unknown or unchanged. Zero is an explicit value.
///
/// ```compile_fail,E0308
/// use lumalink::model::{Look, Mode, Percent, WhiteMix};
/// let white = Mode::White(Percent::FULL);
/// let ct = Mode::Ct(WhiteMix { warm: Percent::ZERO });
/// let look = Look { mode: Some((white, ct)), ..Look::default() };
/// ```
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    pub power: Option<bool>,
    pub brightness: Option<Percent>,
    pub mode: Option<Mode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verification {
    Experimental,
    Verified,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub power: bool,
    pub brightness: Option<RangeInclusive<Percent>>,
    pub rgb: bool,
    pub white: bool,
    pub ct: bool,
    pub effects: Option<Catalog>,
    pub hardware_scenes: bool,
    pub custom_sequence: bool,
    pub microphone: bool,
    pub candle: bool,
    pub effect_brightness: bool,
    pub speed: Option<RangeInclusive<Percent>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub key: ProfileKey,
    pub outputs: BTreeMap<Output, Capabilities>,
    pub verification: Verification,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parameter {
    Power,
    Brightness,
    Rgb,
    White,
    Ct,
    Speed,
    Microphone,
    Sensitivity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelError {
    InvalidPercent(i32),
    InvalidChannel(i32),
    MissingOutput(Output),
    Unsupported(Parameter),
    OutsideProfile(Parameter),
    IncompatibleEffect(EffectKey),
    DuplicateTarget(EndpointId),
}

fn check_range(
    parameter: Parameter,
    value: Percent,
    range: Option<&RangeInclusive<Percent>>,
) -> Result<(), ModelError> {
    let range = range.ok_or(ModelError::Unsupported(parameter))?;
    if !range.contains(&value) {
        return Err(ModelError::OutsideProfile(parameter));
    }
    Ok(())
}

impl Profile {
    /// Checks the output and effect namespace. Individual IDs belong to the driver catalog.
    pub fn validate(&self, output: Output, look: &Look) -> Result<(), ModelError> {
        let caps = self
            .outputs
            .get(&output)
            .ok_or(ModelError::MissingOutput(output))?;
        if let Some(value) = look.power {
            self.check(caps, Command::Power(value))?;
        }
        if let Some(value) = look.brightness {
            self.check(caps, Command::Brightness(value))?;
        }
        if let Some(mode) = look.mode {
            self.check(caps, Command::Mode(mode))?;
        }
        Ok(())
    }

    pub fn validate_command(&self, output: Output, command: Command) -> Result<(), ModelError> {
        let caps = self
            .outputs
            .get(&output)
            .ok_or(ModelError::MissingOutput(output))?;
        self.check(caps, command)
    }

    fn check(&self, caps: &Capabilities, command: Command) -> Result<(), ModelError> {
        use ModelError::Unsupported;
        match command {
            Command::Power(_) if !caps.power => Err(Unsupported(Parameter::Power)),
            Command::Brightness(value) => {
                check_range(Parameter::Brightness, value, caps.brightness.as_ref())
            }
            Command::Speed(_)
                if matches!(
                    self.key.driver,
                    Driver::LednetWf | Driver::Triones | Driver::MagicHome
                ) =>
            {
                Err(Unsupported(Parameter::Speed))
            }
            Command::Speed(value) => check_range(Parameter::Speed, value, caps.speed.as_ref()),
            Command::Microphone(_) if !caps.microphone => Err(Unsupported(Parameter::Microphone)),
            Command::Sensitivity(Percent::ZERO)
                if caps.microphone && self.key.driver == Driver::LednetWf =>
            {
                Err(ModelError::OutsideProfile(Parameter::Sensitivity))
            }
            Command::Sensitivity(_) if !caps.microphone => Err(Unsupported(Parameter::Sensitivity)),
            Command::Mode(Mode::Rgb(_)) if !caps.rgb => Err(Unsupported(Parameter::Rgb)),
            Command::Mode(Mode::White(_)) if !caps.white => Err(Unsupported(Parameter::White)),
            Command::Mode(Mode::Ct(_)) if !caps.ct => Err(Unsupported(Parameter::Ct)),
            Command::Mode(Mode::Effect {
                key,
                speed,
                brightness,
            }) => {
                if key.driver != self.key.driver
                    || caps.effects != Some(key.catalog)
                    || (key.kind == EffectKind::HardwareScene && !caps.hardware_scenes)
                    || (key.kind == EffectKind::Sound
                        && (!caps.microphone || key.driver == Driver::LednetWf))
                    || (key.catalog == Catalog::LednetWf
                        && (101..=103).contains(&key.id)
                        && !caps.candle)
                {
                    return Err(ModelError::IncompatibleEffect(key));
                }
                if let Some(level) = brightness {
                    if !caps.effect_brightness {
                        return Err(Unsupported(Parameter::Brightness));
                    }
                    if level == Percent::ZERO {
                        return Err(ModelError::OutsideProfile(Parameter::Brightness));
                    }
                }
                if let Some(value) = speed {
                    check_range(Parameter::Speed, value, caps.speed.as_ref())?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Generation(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StampedLook {
    pub generation: Generation,
    pub look: Look,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OutputState {
    pub selected: Look,
    pub last_sent: Option<StampedLook>,
    pub reported: Option<StampedLook>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub id: GroupId,
    pub name: String,
    members: Vec<EndpointId>,
}

impl Group {
    pub fn new(id: GroupId, name: String, members: impl IntoIterator<Item = EndpointId>) -> Self {
        let mut seen = BTreeSet::new();
        let members = members.into_iter().filter(|id| seen.insert(*id)).collect();
        Self { id, name, members }
    }

    pub fn members(&self) -> &[EndpointId] {
        &self.members
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub id: SceneId,
    pub name: String,
    entries: Vec<(EndpointId, Look)>,
}

impl Look {
    /// Build a single ordered batch. The fff0 encoder emits speed before the effect.
    pub fn commands(self) -> Vec<Command> {
        if self.power == Some(false) {
            return vec![Command::Power(false)];
        }
        self.power
            .map(Command::Power)
            .into_iter()
            .chain(self.brightness.map(Command::Brightness))
            .chain(self.mode.map(Command::Mode))
            .collect()
    }
    pub fn adjust(&mut self, command: Command) -> bool {
        match command {
            Command::Power(false) => {
                *self = Self {
                    power: Some(false),
                    ..Self::default()
                }
            }
            Command::Power(true) => self.power = Some(true),
            Command::Brightness(b) if self.power != Some(false) => self.brightness = Some(b),
            Command::Mode(m) if self.power != Some(false) => self.mode = Some(m),
            Command::Speed(value) => {
                let Some(Mode::Effect { ref mut speed, .. }) = self.mode else {
                    return false;
                };
                *speed = Some(value);
            }
            _ => return false,
        }
        true
    }
}

impl Scene {
    pub fn new(
        id: SceneId,
        name: String,
        entries: Vec<(EndpointId, Look)>,
    ) -> Result<Self, ModelError> {
        let mut seen = BTreeSet::new();
        for &(target, _) in &entries {
            if !seen.insert(target) {
                return Err(ModelError::DuplicateTarget(target));
            }
        }
        Ok(Self { id, name, entries })
    }

    pub fn entries(&self) -> &[(EndpointId, Look)] {
        &self.entries
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Power(bool),
    Brightness(Percent),
    Mode(Mode),
    Speed(Percent),
    Microphone(bool),
    Sensitivity(Percent),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    StartScan,
    StopScan,
    Connect(DeviceId),
    Disconnect(DeviceId),
    SetValue(EndpointId, Command),
    SaveGroup(Group),
    SaveScene(Scene),
    ApplyScene(SceneId),
    RetryTargets(OperationId, Vec<EndpointId>),
    Cancel(OperationId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Offline,
    Connecting,
    Discovering,
    Initializing,
    Ready,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Scan,
    Connect,
    Discover,
    Initialize,
    Subscribe,
    Write,
    Disconnect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationError {
    Interrupted,
    InvalidBatch,
    Invalid(ModelError),
    AdapterUnavailable,
    PermissionDenied,
    NeedsRebinding,
    ProfileMismatch,
    Busy,
    Disconnected,
    Timeout(Phase),
    Transport(Phase),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Sent,
    Skipped(OperationError),
    Failed(OperationError),
    PartiallySent(OperationError),
    Unknown(OperationError),
    Cancelled,
    Superseded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OperationResult {
    pub operation: OperationId,
    pub target: EndpointId,
    pub generation: Generation,
    pub last_completed: Option<Command>,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    CandidateChanged(Candidate),
    SessionChanged(DeviceId, Generation, SessionState),
    CapabilitiesChanged(DeviceId, Generation, Profile),
    TargetFinished(OperationResult),
    OperationFinished(OperationId),
    ConfigError(String),
}

mod uuid_text {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use std::num::NonZeroU128;
    use uuid::Uuid;
    pub fn serialize<S: Serializer>(value: &NonZeroU128, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&Uuid::from_u128(value.get()))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<NonZeroU128, D::Error> {
        let id = String::deserialize(deserializer)?
            .parse::<Uuid>()
            .map_err(D::Error::custom)?;
        NonZeroU128::new(id.as_u128()).ok_or_else(|| D::Error::custom("nil device id"))
    }
}
