//! One module for each device, and the table that finds them.

use crate::{DecodeError, Reading};

pub mod aldra;
pub mod borrel;
pub mod cindral;
pub mod dovane;
pub mod elmsund;
pub mod fennick;
pub mod garrow;
pub mod hestia;
pub mod ivorel;
pub mod jorvik;
pub mod kestrel;
pub mod lumen;
pub mod marrow;
pub mod nimbus;
pub mod orlac;
pub mod pellan;
pub mod quillon;
pub mod rasmus;
pub mod sorrel;
pub mod tamsin;
pub mod ulverst;
pub mod vesper;
pub mod wyndham;
pub mod yarrow;
pub mod zephyrin;

/// Turns a frame into a reading.
pub type Decoder = fn(&[u8]) -> Result<Reading, DecodeError>;

/// Every device Krill can listen to, by name.
pub const DEVICES: &[(&str, Decoder)] = &[
    ("aldra", aldra::decode),
    ("borrel", borrel::decode),
    ("cindral", cindral::decode),
    ("dovane", dovane::decode),
    ("elmsund", elmsund::decode),
    ("fennick", fennick::decode),
    ("garrow", garrow::decode),
    ("hestia", hestia::decode),
    ("ivorel", ivorel::decode),
    ("jorvik", jorvik::decode),
    ("kestrel", kestrel::decode),
    ("lumen", lumen::decode),
    ("marrow", marrow::decode),
    ("nimbus", nimbus::decode),
    ("orlac", orlac::decode),
    ("pellan", pellan::decode),
    ("quillon", quillon::decode),
    ("rasmus", rasmus::decode),
    ("sorrel", sorrel::decode),
    ("tamsin", tamsin::decode),
    ("ulverst", ulverst::decode),
    ("vesper", vesper::decode),
    ("wyndham", wyndham::decode),
    ("yarrow", yarrow::decode),
    ("zephyrin", zephyrin::decode),
];
