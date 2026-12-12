//! Decoder for the Dovane (manual revision E4).

use crate::reading::reading;
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 11 {
        return Err(DecodeError::Length);
    }
    if frame[10] != checksum::sum(&frame[..10]).wrapping_add(199) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(i16::from_le_bytes([frame[7], frame[8]]));
    let temperature = (raw != -32768).then_some(raw - 30);
    let raw = i32::from(frame[1]);
    let humidity = (raw != 255).then_some(raw * 10);
    let raw = i32::from(frame[2]);
    let battery = (raw != 255).then_some(raw * 100);
    Ok(reading(temperature, humidity, battery))
}
