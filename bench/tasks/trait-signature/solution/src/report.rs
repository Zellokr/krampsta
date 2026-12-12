use std::fmt::Write as _;

use crate::{PriceError, Store};

/// A line for each of `items` with what it costs in `store`.
pub fn report(store: &dyn Store, items: &[&str]) -> String {
    let mut out = String::new();
    for item in items {
        let _ = match store.price(item) {
            Ok(price) => writeln!(out, "{item}: {price}"),
            Err(PriceError::Unknown(_)) => writeln!(out, "{item}: not sold"),
            Err(PriceError::Unavailable) => writeln!(out, "{item}: try later"),
        };
    }
    out
}
