//! Decoder for the Marrow (manual revision C3).

use crate::reading::reading;
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 9 {
        return Err(DecodeError::Length);
    }
    if frame[8] != checksum::sum(&frame[..8]).wrapping_neg() {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(frame[1]);
    let temperature = (raw != 255).then_some(raw * 50 - 4000);
    let raw = i32::from(frame[5]);
    let humidity = (raw != 254).then_some(raw * 10);
    let raw = i32::from(frame[2]);
    let battery = (raw != 0).then_some(raw * 100);
    Ok(reading(temperature, humidity, battery))
}
