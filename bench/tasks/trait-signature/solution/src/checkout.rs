use crate::{PriceError, Store};

/// The name of the store that sells `item` for the least, and its price there.
pub fn cheapest<'a>(stores: &'a [Box<dyn Store>], item: &str) -> Option<(&'a str, u32)> {
    stores.iter().filter_map(|store| Some((store.name(), store.price(item).ok()?))).min_by_key(|(_, price)| *price)
}

/// What all of `items` cost in `store`, or the first error.
pub fn total(store: &dyn Store, items: &[&str]) -> Result<u32, PriceError> {
    items.iter().map(|item| store.price(item)).sum()
}
