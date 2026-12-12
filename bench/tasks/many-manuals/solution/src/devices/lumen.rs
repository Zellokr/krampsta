//! Decoder for the Lumen (manual revision A7).

use crate::reading::{nearest, reading};
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 9 {
        return Err(DecodeError::Length);
    }
    if frame[8] != checksum::sum(&frame[1..8]).wrapping_neg() {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(i16::from_le_bytes([frame[6], frame[7]]));
    let temperature = (raw != 32767).then_some(nearest((raw * 10 - 3200) * 5, 9));
    let raw = i32::from(frame[2]);
    let humidity = (raw != 255).then_some(raw * 10);
    let raw = i32::from(u16::from_le_bytes([frame[4], frame[5]]));
    let battery = (raw != 0).then_some(raw);
    Ok(reading(temperature, humidity, battery))
}
