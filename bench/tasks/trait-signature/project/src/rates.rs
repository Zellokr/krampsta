// Generated from the finance team's sheet. Do not edit.

pub const BAKERY: [(&str, u32); 3] = [("bread", 120), ("cake", 950), ("bun", 60)];
pub const KIOSK: [(&str, u32); 2] = [("paper", 200), ("gum", 45)];

/// What is left of `price` after `percent` off.
pub fn after_discount(price: u32, percent: u32) -> u32 {
    price - price * percent.min(100) / 100
}
