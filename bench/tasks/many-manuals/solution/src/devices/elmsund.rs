//! Decoder for the Elmsund (manual revision B3).

use crate::reading::{nearest, reading};
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 9 {
        return Err(DecodeError::Length);
    }
    if frame[8] != checksum::sum(&frame[..8]) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(frame[5]);
    let temperature = (raw != 254).then_some(raw * 50 - 4000);
    let raw = i32::from(frame[1]);
    let humidity = (raw != 255 && frame[2] & 0x80 == 0).then_some(nearest(raw * 1000, 255));
    let raw = i32::from(frame[6]);
    let battery = (raw != 255).then_some(raw * 100);
    Ok(reading(temperature, humidity, battery))
}
