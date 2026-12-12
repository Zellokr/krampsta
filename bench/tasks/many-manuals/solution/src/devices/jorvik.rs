//! Decoder for the Jorvik (manual revision B8).

use crate::reading::reading;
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
    let raw = i32::from(frame[4]);
    let humidity = (raw != 255).then_some(raw * 10);
    let raw = i32::from(frame[1]);
    let battery = (raw != 255).then_some(raw * 100);
    Ok(reading(temperature, humidity, battery))
}
