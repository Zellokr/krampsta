//! What the task asked for, checked apart from the tests the agent may have changed.

use prices::{Bakery, Discounted, Kiosk, PriceError, Remote, Shelf, Store, cheapest, report, total};

fn unknown(item: &str) -> PriceError {
    PriceError::Unknown(item.to_owned())
}

fn offline() -> Remote {
    let mut remote = Remote::new(Shelf::new("Web").with("tea", 280));
    remote.set_online(false);
    remote
}

#[test]
fn every_store_says_why_it_has_no_price() {
    assert_eq!(Shelf::new("Corner").with("tea", 300).price("tea"), Ok(300));
    assert_eq!(Shelf::new("Corner").price("tea"), Err(unknown("tea")));
    assert_eq!(Bakery.price("cake"), Ok(950));
    assert_eq!(Kiosk.price("cake"), Err(unknown("cake")));
    assert_eq!(Remote::new(Shelf::new("Web")).price("tea"), Err(unknown("tea")));
    assert_eq!(offline().price("tea"), Err(PriceError::Unavailable));
    assert_eq!(offline().price("gold"), Err(PriceError::Unavailable));
}

#[test]
fn wrappers_pass_the_error_on() {
    assert_eq!(Discounted::new(Bakery, 50).price("bread"), Ok(60));
    assert_eq!(Discounted::new(Bakery, 50).price("gum"), Err(unknown("gum")));
    assert_eq!(Discounted::new(offline(), 50).price("tea"), Err(PriceError::Unavailable));
    let boxed: Box<dyn Store> = Box::new(offline());
    assert_eq!(boxed.price("tea"), Err(PriceError::Unavailable));
}

#[test]
fn the_cheapest_skips_every_error() {
    let stores: Vec<Box<dyn Store>> = vec![Box::new(offline()), Box::new(Kiosk), Box::new(Bakery)];
    assert_eq!(cheapest(&stores, "bread"), Some(("Bakery", 120)));
    assert_eq!(cheapest(&stores, "gold"), None);
}

#[test]
fn a_total_is_its_first_error() {
    assert_eq!(total(&Bakery, &["bread", "bun"]), Ok(180));
    assert_eq!(total(&Bakery, &[]), Ok(0));
    assert_eq!(total(&Bakery, &["bread", "gum", "paper"]), Err(unknown("gum")));
    assert_eq!(total(&offline(), &["tea"]), Err(PriceError::Unavailable));
}

#[test]
fn a_report_tells_the_two_apart() {
    assert_eq!(report(&Bakery, &["bread", "gum"]), "bread: 120\ngum: not sold\n");
    assert_eq!(report(&offline(), &["tea"]), "tea: try later\n");
}
