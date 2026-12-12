//! Decoder for the Wyndham (manual revision E7).

use crate::reading::{nearest, reading};
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 9 {
        return Err(DecodeError::Length);
    }
    if frame[8] != checksum::sum(&frame[..8]).wrapping_add(87) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(frame[7]);
    let temperature = (raw != 255).then_some(raw * 50 - 4000);
    let raw = i32::from(frame[3]);
    let humidity = (raw != 255 && frame[6] & 0x08 == 0).then_some(nearest(raw * 1000, 255));
    let raw = i32::from(frame[1]);
    let battery = (raw != 0).then_some(raw * 100);
    Ok(reading(temperature, humidity, battery))
}
