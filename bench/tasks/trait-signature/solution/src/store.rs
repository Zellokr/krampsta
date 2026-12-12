/// Why a store has no price for an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PriceError {
    /// Nobody here sells the item named.
    Unknown(String),
    /// The store can't be reached.
    Unavailable,
}

/// Somewhere that sells things, each at a price in cents.
pub trait Store {
    fn name(&self) -> &str;

    /// What `item` costs here.
    fn price(&self, item: &str) -> Result<u32, PriceError>;
}

impl<S: Store + ?Sized> Store for Box<S> {
    fn name(&self) -> &str {
        (**self).name()
    }

    fn price(&self, item: &str) -> Result<u32, PriceError> {
        (**self).price(item)
    }
}
