//! Decoder for the Rasmus (manual revision E2).

use crate::reading::{nearest, reading};
use crate::{DecodeError, Reading, checksum};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 10 {
        return Err(DecodeError::Length);
    }
    if frame[9] != checksum::sum(&frame[..9]).wrapping_neg() {
        return Err(DecodeError::Checksum);
    }
    let raw = i32::from(i16::from_be_bytes([frame[7], frame[8]]));
    let temperature = (raw != -32768).then_some(raw * 10);
    let raw = i32::from(frame[1]);
    let humidity = (raw != 255 && frame[6] & 0x02 == 0).then_some(nearest(raw * 1000, 255));
    let raw = i32::from(frame[5]);
    let battery = (raw != 0).then_some(raw * 100);
    Ok(reading(temperature, humidity, battery))
}
