#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The sidebar's width and folding, used as a person would: its edge dragged wider, and folded
//! away into a bar of icons that still makes a session, searches and opens the settings.

use std::sync::Arc;

use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_ui::state::Screen;
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Runtime};

fn runtime(folded: bool) -> Runtime<KrampstaApp> {
    let mut state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_sample_sessions();
    if folded {
        state.sidebar.set_open(false);
    }
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn dragging_the_sidebars_edge_makes_it_wider() {
    let mut rt = runtime(false);
    let before = rt.state.sidebar.width();
    let (x, y) = rt.find("sidebar-grip").expect("the sidebar's edge has a grip");
    rt.pointer_down(x, y);
    for step in 1..=8 {
        rt.pointer_move(x + step as f32 * 10.0, y);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(x + 80.0, y);
    settle(&mut rt);
    let after = rt.state.sidebar.width();
    assert!((after - before - 80.0).abs() < 2.0, "{before} → {after}");
}

#[test]
fn the_open_sidebar_shows_no_rail() {
    let rt = runtime(false);
    assert!(rt.find(keys::RAIL).is_none());
}

#[test]
fn folded_the_sidebar_leaves_its_icons() {
    let mut rt = runtime(true);
    assert!(rt.find(keys::RAIL).is_some(), "the bar of icons stands in for it");
    let sessions = rt.state.sessions.len();
    click(&mut rt, keys::RAIL_NEW);
    assert_eq!(rt.state.sessions.len(), sessions + 1, "a new session");
    click(&mut rt, keys::RAIL_SETTINGS);
    assert_eq!(rt.state.screen, Screen::Settings);
}

#[test]
fn searching_from_the_rail_opens_the_sidebar_on_its_field() {
    let mut rt = runtime(true);
    click(&mut rt, keys::RAIL_SEARCH);
    assert!(rt.state.sidebar.is_open(), "the sidebar opens");
    assert!(rt.state.search.query.focused, "with the caret in the search field");
    assert!(rt.find(keys::RAIL).is_none(), "and the bar gives way to it");
}
