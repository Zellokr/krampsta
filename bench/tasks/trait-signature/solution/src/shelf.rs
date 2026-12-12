use std::collections::HashMap;

use crate::{PriceError, Store};

/// A store whose prices are all in memory.
#[derive(Default)]
pub struct Shelf {
    name: String,
    prices: HashMap<String, u32>,
}

impl Shelf {
    pub fn new(name: &str) -> Self {
        Shelf { name: name.to_owned(), prices: HashMap::new() }
    }

    pub fn with(mut self, item: &str, price: u32) -> Self {
        self.prices.insert(item.to_owned(), price);
        self
    }
}

impl Store for Shelf {
    fn name(&self) -> &str {
        &self.name
    }

    fn price(&self, item: &str) -> Result<u32, PriceError> {
        self.prices.get(item).copied().ok_or_else(|| PriceError::Unknown(item.to_owned()))
    }
}
