//! Decoder for the Quillon (manual revision E2).

use crate::reading::reading;
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 9 {
        return Err(DecodeError::Length);
    }
    if frame[8] != checksum::sum(&frame[1..8]).wrapping_neg() {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(u16::from_be_bytes([frame[2], frame[3]]));
    let temperature = (raw != 0).then_some(raw * 10 - 27315);
    let raw = i32::from(u16::from_be_bytes([frame[4], frame[5]]));
    let humidity = (raw != 65535).then_some(raw);
    let raw = i32::from(frame[1]);
    let battery = (raw != 0).then_some(raw * 20);
    Ok(reading(temperature, humidity, battery))
}
