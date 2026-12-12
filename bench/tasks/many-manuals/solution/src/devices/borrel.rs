//! Decoder for the Borrel (manual revision E1).

use crate::reading::{nearest, reading};
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 11 {
        return Err(DecodeError::Length);
    }
    if frame[10] != checksum::xor(&frame[..10]) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(i16::from_be_bytes([frame[2], frame[3]]));
    let temperature = (raw != -32768).then_some(nearest((raw * 10 - 3200) * 5, 9));
    let raw = i32::from(frame[9]);
    let humidity = (raw != 254).then_some(nearest(raw * 1000, 255));
    let raw = i32::from(u16::from_be_bytes([frame[4], frame[5]]));
    let battery = (raw != 65535).then_some(raw);
    Ok(reading(temperature, humidity, battery))
}
