use prices::{Bakery, Discounted, PriceError, Remote, Shelf, Store, cheapest, report, total};

/// A store that only knows one thing, as a program using the library would write it.
struct Stall;

impl Store for Stall {
    fn name(&self) -> &str {
        "Stall"
    }

    fn price(&self, item: &str) -> Result<u32, PriceError> {
        (item == "bread").then_some(100).ok_or_else(|| PriceError::Unknown(item.to_owned()))
    }
}

#[test]
fn the_cheapest_store_wins() {
    let stores: Vec<Box<dyn Store>> = vec![Box::new(Bakery), Box::new(Stall)];
    assert_eq!(cheapest(&stores, "bread"), Some(("Stall", 100)));
    assert_eq!(cheapest(&stores, "cake"), Some(("Bakery", 950)));
    assert_eq!(cheapest(&stores, "gold"), None);
}

#[test]
fn a_total_needs_every_item() {
    let shelf = Shelf::new("Corner").with("tea", 300).with("milk", 150);
    assert_eq!(total(&shelf, &["tea", "milk"]), Ok(450));
    assert_eq!(total(&shelf, &["tea", "gold"]), Err(PriceError::Unknown("gold".into())));
}

#[test]
fn a_remote_store_sells_nothing_while_offline() {
    let mut remote = Remote::new(Shelf::new("Web").with("tea", 280));
    assert_eq!(remote.price("tea"), Ok(280));
    remote.set_online(false);
    assert_eq!(remote.price("tea"), Err(PriceError::Unavailable));
}

#[test]
fn a_report_says_what_is_not_sold() {
    assert_eq!(report(&Discounted::new(Bakery, 50), &["bread", "gum"]), "bread: 60\ngum: not sold\n");
}
