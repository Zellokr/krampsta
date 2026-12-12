//! Decoder for the Kestrel (manual revision B2).

use crate::reading::{nearest, reading};
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 10 {
        return Err(DecodeError::Length);
    }
    if frame[9] != checksum::xor(&frame[..9]) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(i16::from_le_bytes([frame[6], frame[7]]));
    let temperature = (raw != 32767).then_some(raw * 10);
    let raw = i32::from(frame[2]);
    let humidity = (raw != 255 && frame[1] & 0x08 == 0).then_some(nearest(raw * 1000, 255));
    let raw = i32::from(frame[5]);
    let battery = (raw != 0).then_some(raw * 100);
    Ok(reading(temperature, humidity, battery))
}
