//! Decoder for the Nimbus (manual revision B1).

use crate::reading::reading;
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 11 {
        return Err(DecodeError::Length);
    }
    if frame[10] != checksum::sum(&frame[..10]).wrapping_add(3) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(i16::from_le_bytes([frame[5], frame[6]]));
    let temperature = (raw != 32767).then_some(raw);
    let raw = i32::from(u16::from_le_bytes([frame[8], frame[9]]));
    let humidity = (raw != 65535).then_some(raw);
    let raw = i32::from(frame[7]);
    let battery = (raw != 255).then_some(raw * 100);
    Ok(reading(temperature, humidity, battery))
}
