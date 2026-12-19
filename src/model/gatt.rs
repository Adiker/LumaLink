// SPDX-License-Identifier: GPL-3.0-only

//! Owned GATT discovery data shared by protocol and transport.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attribute {
    pub service: u128,
    pub characteristic: u128,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Characteristic {
    pub uuid: u128,
    pub notify: bool,
    pub write: bool,
    pub write_without_response: bool,
}

/// Discovered GATT service, distinct from an advertised UUID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    pub uuid: u128,
    pub characteristics: Vec<Characteristic>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    WithoutResponse,
    WithResponse,
}
