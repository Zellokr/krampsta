//! Decoder for the Sorrel (manual revision A5).

use crate::reading::{nearest, reading};
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 12 {
        return Err(DecodeError::Length);
    }
    if frame[11] != checksum::sum(&frame[..11]).wrapping_add(71) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(i16::from_be_bytes([frame[4], frame[5]]));
    let temperature = (raw != 32767).then_some(nearest((raw * 10 - 3200) * 5, 9));
    let raw = i32::from(frame[8]);
    let humidity = (raw != 255).then_some(raw * 10);
    let raw = i32::from(u16::from_be_bytes([frame[6], frame[7]]));
    let battery = (raw != 0).then_some(raw);
    Ok(reading(temperature, humidity, battery))
}
