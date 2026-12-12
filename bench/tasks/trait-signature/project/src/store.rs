/// Somewhere that sells things, each at a price in cents.
pub trait Store {
    fn name(&self) -> &str;

    /// What `item` costs here.
    fn price(&self, item: &str) -> Option<u32>;
}

impl<S: Store + ?Sized> Store for Box<S> {
    fn name(&self) -> &str {
        (**self).name()
    }

    fn price(&self, item: &str) -> Option<u32> {
        (**self).price(item)
    }
}
