//! Decoder for the Vesper (manual revision B3).

use crate::reading::reading;
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 11 {
        return Err(DecodeError::Length);
    }
    if frame[10] != checksum::xor(&frame[..10]) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(u16::from_be_bytes([frame[1], frame[2]]));
    let temperature = (raw != 65535).then_some(raw * 10 - 27315);
    let raw = i32::from(frame[9]);
    let humidity = (raw != 255).then_some(raw * 10);
    let raw = i32::from(u16::from_le_bytes([frame[3], frame[4]]));
    let battery = (raw != 0).then_some(raw);
    Ok(reading(temperature, humidity, battery))
}
