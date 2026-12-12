use crate::{PriceError, Store, rates};

/// Another store, everything in it `percent` off.
pub struct Discounted<S> {
    inner: S,
    percent: u32,
}

impl<S: Store> Discounted<S> {
    pub fn new(inner: S, percent: u32) -> Self {
        Discounted { inner, percent }
    }
}

impl<S: Store> Store for Discounted<S> {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn price(&self, item: &str) -> Result<u32, PriceError> {
        self.inner.price(item).map(|price| rates::after_discount(price, self.percent))
    }
}
