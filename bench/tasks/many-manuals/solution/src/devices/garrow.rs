//! Decoder for the Garrow (manual revision D1).

use crate::reading::{nearest, reading};
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 12 {
        return Err(DecodeError::Length);
    }
    if frame[11] != checksum::xor(&frame[..11]) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(i16::from_be_bytes([frame[6], frame[7]]));
    let temperature = (raw != -32768).then_some(nearest((raw * 10 - 3200) * 5, 9));
    let raw = i32::from(u16::from_be_bytes([frame[1], frame[2]]));
    let humidity = (raw != 65535).then_some(raw);
    let raw = i32::from(u16::from_le_bytes([frame[4], frame[5]]));
    let battery = (raw != 65535).then_some(raw);
    Ok(reading(temperature, humidity, battery))
}
