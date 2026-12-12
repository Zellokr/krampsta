use crate::Store;

/// The name of the store that sells `item` for the least, and its price there.
pub fn cheapest<'a>(stores: &'a [Box<dyn Store>], item: &str) -> Option<(&'a str, u32)> {
    stores.iter().filter_map(|store| Some((store.name(), store.price(item)?))).min_by_key(|(_, price)| *price)
}

/// What all of `items` cost in `store`, if it has them all.
pub fn total(store: &dyn Store, items: &[&str]) -> Option<u32> {
    items.iter().map(|item| store.price(item)).sum()
}
