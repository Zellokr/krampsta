use crate::{PriceError, Shelf, Store};

/// A store reached over a network that isn't always there.
pub struct Remote {
    stock: Shelf,
    online: bool,
}

impl Remote {
    pub fn new(stock: Shelf) -> Self {
        Remote { stock, online: true }
    }

    pub fn set_online(&mut self, online: bool) {
        self.online = online;
    }
}

impl Store for Remote {
    fn name(&self) -> &str {
        self.stock.name()
    }

    fn price(&self, item: &str) -> Result<u32, PriceError> {
        if !self.online {
            return Err(PriceError::Unavailable);
        }
        self.stock.price(item)
    }
}
