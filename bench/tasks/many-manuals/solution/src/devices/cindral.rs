//! Decoder for the Cindral (manual revision C5).

use crate::reading::reading;
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 10 {
        return Err(DecodeError::Length);
    }
    if frame[9] != checksum::sum(&frame[1..9]).wrapping_add(128) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(frame[4]);
    let temperature = (raw != 255).then_some(raw * 50 - 4000);
    let raw = i32::from(frame[1]);
    let humidity = (raw != 255).then_some(raw * 10);
    let raw = i32::from(frame[3]);
    let battery = (raw != 0).then_some(raw * 100);
    Ok(reading(temperature, humidity, battery))
}
