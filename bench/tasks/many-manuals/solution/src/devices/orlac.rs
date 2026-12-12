//! Decoder for the Orlac (manual revision C5).

use crate::reading::{nearest, reading};
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 8 {
        return Err(DecodeError::Length);
    }
    if frame[7] != checksum::crc8(&frame[..7]) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(frame[3]);
    let temperature = (raw != 254).then_some(raw * 50 - 4000);
    let raw = i32::from(frame[1]);
    let humidity = (raw != 255).then_some(nearest(raw * 1000, 255));
    let raw = i32::from(u16::from_le_bytes([frame[5], frame[6]]));
    let battery = (raw != 65535).then_some(raw);
    Ok(reading(temperature, humidity, battery))
}
