//! Stores whose prices are set for everyone (`rates.rs`).

use crate::rates;

macro_rules! fixed_store {
    ($(#[$doc:meta])* $store:ident, $name:literal, $rates:expr) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default)]
        pub struct $store;

        impl $crate::Store for $store {
            fn name(&self) -> &str {
                $name
            }

            fn price(&self, item: &str) -> Option<u32> {
                $rates.iter().find(|(sold, _)| *sold == item).map(|(_, price)| *price)
            }
        }
    };
}

fixed_store!(
    /// Bread and cakes.
    Bakery,
    "Bakery",
    rates::BAKERY
);
fixed_store!(
    /// Papers and sweets.
    Kiosk,
    "Kiosk",
    rates::KIOSK
);
