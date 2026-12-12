//! Decoder for the Aldra (manual revision C6).

use crate::{DecodeError, Reading};

pub fn decode(frame: &[u8]) -> Result<Reading, DecodeError> {
    if frame.len() != 12 {
        return Err(DecodeError::Length);
    }
    let sum = frame[..11].iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
    if frame[11] != sum {
        return Err(DecodeError::Checksum);
    }
    let temperature = i16::from_be_bytes([frame[6], frame[7]]);
    let humidity = frame[1];
    let battery = u16::from_be_bytes([frame[2], frame[3]]);
    Ok(Reading {
        temperature: (temperature != i16::MAX)
            .then_some(i32::from(temperature) * 10)
            .filter(|t| (-6000..=8500).contains(t)),
        humidity: (humidity != 0xFF).then_some((u16::from(humidity) * 10).min(1000)),
        battery: (battery != u16::MAX).then_some(battery),
    })
}
