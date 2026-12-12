//! What every decoder ends with: the limits of docs/conventions.md.

use crate::Reading;

/// `top / bottom`, to the nearest integer. `bottom` must be positive.
pub fn nearest(top: i32, bottom: i32) -> i32 {
    (2 * top + bottom).div_euclid(2 * bottom)
}

/// A reading from its values in our units, the impossible ones left out.
pub fn reading(temperature: Option<i32>, humidity: Option<i32>, battery: Option<i32>) -> Reading {
    Reading {
        temperature: temperature.filter(|t| (-6000..=8500).contains(t)),
        humidity: humidity.and_then(|h| u16::try_from(h.min(1000)).ok()),
        battery: battery.and_then(|b| u16::try_from(b).ok()),
    }
}
