//! Decoder for the Tamsin (manual revision D3).

use crate::reading::{nearest, reading};
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 10 {
        return Err(DecodeError::Length);
    }
    if frame[9] != checksum::sum(&frame[..9]) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(u16::from_be_bytes([frame[4], frame[5]]));
    let temperature = (raw != 0).then_some(raw * 10 - 27315);
    let raw = i32::from(frame[8]);
    let humidity = (raw != 254).then_some(nearest(raw * 1000, 255));
    let raw = i32::from(u16::from_be_bytes([frame[2], frame[3]]));
    let battery = (raw != 0).then_some(raw);
    Ok(reading(temperature, humidity, battery))
}
