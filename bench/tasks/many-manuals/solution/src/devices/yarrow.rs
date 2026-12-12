//! Decoder for the Yarrow (manual revision D1).

use crate::reading::{nearest, reading};
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 10 {
        return Err(DecodeError::Length);
    }
    if frame[9] != checksum::sum(&frame[1..9]).wrapping_add(169) {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(i16::from_be_bytes([frame[7], frame[8]]));
    let temperature = (raw != -32768).then_some(nearest((raw * 10 - 3200) * 5, 9));
    let raw = i32::from(frame[4]);
    let humidity = (raw != 255).then_some(nearest(raw * 1000, 255));
    let raw = i32::from(u16::from_be_bytes([frame[5], frame[6]]));
    let battery = (raw != 65535).then_some(raw);
    Ok(reading(temperature, humidity, battery))
}
