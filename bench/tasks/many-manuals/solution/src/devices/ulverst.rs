//! Decoder for the Ulverst (manual revision D4).

use crate::reading::reading;
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 10 {
        return Err(DecodeError::Length);
    }
    if frame[9] != checksum::xor(&frame[..9]) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(i16::from_le_bytes([frame[3], frame[4]]));
    let temperature = (raw != 32767).then_some(raw - 40);
    let raw = i32::from(frame[2]);
    let humidity = (raw != 255).then_some(raw * 10);
    let raw = i32::from(frame[8]);
    let battery = (raw != 0).then_some(raw * 20);
    Ok(reading(temperature, humidity, battery))
}
