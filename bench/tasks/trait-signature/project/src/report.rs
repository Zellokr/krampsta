use std::fmt::Write as _;

use crate::Store;

/// A line for each of `items` with what it costs in `store`.
pub fn report(store: &dyn Store, items: &[&str]) -> String {
    let mut out = String::new();
    for item in items {
        let _ = match store.price(item) {
            Some(price) => writeln!(out, "{item}: {price}"),
            None => writeln!(out, "{item}: not sold"),
        };
    }
    out
}
