//! Decoder for the Hestia (manual revision D8).

use crate::reading::{nearest, reading};
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 8 {
        return Err(DecodeError::Length);
    }
    if frame[7] != checksum::sum(&frame[..7]).wrapping_neg() {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(frame[2]);
    let temperature = (raw != 255).then_some(raw * 50 - 4000);
    let raw = i32::from(frame[6]);
    let humidity = (raw != 254).then_some(nearest(raw * 1000, 255));
    let raw = i32::from(frame[1]);
    let battery = (raw != 0).then_some(raw * 100);
    Ok(reading(temperature, humidity, battery))
}
