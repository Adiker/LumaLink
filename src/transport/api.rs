// SPDX-License-Identifier: GPL-3.0-only

//! Asynchronous BLE operations. No retry, timeout or protocol policy here.

use crate::model::{
    Binding, Candidate, OperationError,
    gatt::{Attribute, Service, WriteMode},
};

pub type Result<T> = std::result::Result<T, OperationError>;

pub trait Scanner {
    fn start(&mut self) -> impl Future<Output = Result<()>> + Send;
    /// Observations may repeat a binding as advertisement data arrives.
    /// None signals the end of the observation stream.
    fn next(&mut self) -> impl Future<Output = Result<Option<Candidate>>> + Send;
    fn stop(&mut self) -> impl Future<Output = Result<()>> + Send;
    /// One final refresh after a successful scan, including late names.
    fn snapshot(&mut self) -> impl Future<Output = Result<Vec<Candidate>>> + Send {
        async { Ok(Vec::new()) }
    }
}

pub trait Link {
    fn binding(&self) -> &Binding;
    fn connect(&mut self) -> impl Future<Output = Result<()>> + Send;
    fn discover(&mut self) -> impl Future<Output = Result<Vec<Service>>> + Send;
    fn write(
        &mut self,
        target: Attribute,
        bytes: &[u8],
        mode: WriteMode,
    ) -> impl Future<Output = Result<()>> + Send;
    fn subscribe(&mut self, target: Attribute) -> impl Future<Output = Result<()>> + Send;
    fn next_notification(
        &mut self,
    ) -> impl Future<Output = Result<Option<(Attribute, Vec<u8>)>>> + Send;
    fn disconnect(&mut self) -> impl Future<Output = Result<()>> + Send;
}
