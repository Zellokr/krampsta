//! Stores that know prices, and what is computed from them.

mod checkout;
mod discount;
mod fixed;
mod rates;
mod remote;
mod report;
mod shelf;
mod store;

pub use checkout::{cheapest, total};
pub use discount::Discounted;
pub use fixed::{Bakery, Kiosk};
pub use remote::Remote;
pub use report::report;
pub use shelf::Shelf;
pub use store::{PriceError, Store};
