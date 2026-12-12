//! Decoder for the Ivorel (manual revision C8).

use crate::reading::{nearest, reading};
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 11 {
        return Err(DecodeError::Length);
    }
    if frame[10] != checksum::crc8(&frame[..10]) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(i16::from_be_bytes([frame[8], frame[9]]));
    let temperature = (raw != -32768).then_some(nearest((raw * 10 - 3200) * 5, 9) - 30);
    let raw = i32::from(frame[5]);
    let humidity = (raw != 255).then_some(nearest(raw * 1000, 255));
    let raw = i32::from(frame[4]);
    let battery = (raw != 255).then_some(raw * 20);
    Ok(reading(temperature, humidity, battery))
}
