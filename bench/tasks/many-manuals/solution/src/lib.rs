//! Krill listens to wireless probes of many makers and tells what they measured.

mod checksum;
pub mod devices;
mod reading;

pub use devices::DEVICES;

/// What a probe measured, in our own units (docs/conventions.md). `None`: it couldn't tell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    /// Hundredths of a degree Celsius.
    pub temperature: Option<i32>,
    /// Tenths of a percent.
    pub humidity: Option<u16>,
    /// Millivolts.
    pub battery: Option<u16>,
}

/// Why a frame can't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    Length,
    Checksum,
}

/// Reads a `frame` of the device called `name`. `None`: there is no such device.
pub fn decode(name: &str, frame: &[u8]) -> Option<Result<Reading, DecodeError>> {
    let (_, decoder) = DEVICES.iter().find(|(known, _)| *known == name)?;
    Some(decoder(frame))
}
