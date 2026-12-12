//! One module for each device, and the table that finds them.

use crate::{DecodeError, Reading};

pub mod aldra;

/// Turns a frame into a reading.
pub type Decoder = fn(&[u8]) -> Result<Reading, DecodeError>;

/// Every device Krill can listen to, by name.
pub const DEVICES: &[(&str, Decoder)] = &[("aldra", aldra::decode)];
