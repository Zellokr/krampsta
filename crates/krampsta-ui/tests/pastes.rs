#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A long paste folds into a chip over the composer; pressing it unfolds the text into the
//! field, its × drops it, and on send it follows what was typed.

use std::sync::Arc;
use std::time::{Duration, Instant};

use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_core::MessageRole;
use krampsta_ui::pastes::FOLD_LINES;
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Ime, Runtime};

fn runtime() -> Runtime<KrampstaApp> {
    let state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_sample_sessions();
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    let id = rt.state.new_session();
    rt.update(move |s, _| s.select(id));
    settle(&mut rt);
    click(&mut rt, keys::COMPOSER);
    rt
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn has(rt: &Runtime<KrampstaApp>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn draft(rt: &Runtime<KrampstaApp>) -> &str {
    &rt.state.draft().text
}

fn log(lines: usize) -> String {
    (1..=lines).map(|i| format!("line {i}\n")).collect()
}

#[test]
fn a_long_paste_folds_into_a_chip_and_a_short_one_does_not() {
    let mut rt = runtime();
    rt.paste("cargo test");
    settle(&mut rt);
    assert_eq!(draft(&rt), "cargo test", "a short paste goes in the field");
    rt.paste(log(FOLD_LINES + 5));
    settle(&mut rt);
    assert_eq!(draft(&rt), "cargo test", "a long one stays out of it");
    assert!(has(&rt, &keys::composer_paste(0)), "it shows as a chip");
    let chip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&keys::composer_paste(0))).unwrap();
    assert!(chip.visible[2] > 0.0 && chip.visible[3] > 0.0);
}

#[test]
fn a_chip_unfolds_into_the_field_or_goes_with_its_x() {
    let mut rt = runtime();
    rt.ime(Ime::Commit("Why does this fail?".into()));
    rt.paste(log(20));
    settle(&mut rt);
    click(&mut rt, &keys::composer_paste(0));
    assert!(!has(&rt, &keys::composer_paste(0)));
    assert_eq!(draft(&rt), format!("Why does this fail?\n{}", log(20)), "unfolded after the typed text");

    rt.paste(log(30));
    settle(&mut rt);
    click(&mut rt, &keys::composer_paste_remove(0));
    assert!(!has(&rt, &keys::composer_paste(0)), "its × drops it");
    assert!(rt.state.pasted(rt.state.selected).is_empty());
}

#[test]
fn a_folded_paste_is_sent_after_the_typed_text() {
    let mut rt = runtime();
    rt.ime(Ime::Commit("Why does this fail?".into()));
    rt.paste(log(20));
    settle(&mut rt);
    click(&mut rt, keys::SEND);
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.state.current().is_some_and(|s| s.status.is_running()) {
        assert!(Instant::now() < deadline, "the agent never finished");
        rt.update_if(|s, _| s.pump());
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    let sent = rt.state.current().unwrap().messages.iter().find(|m| m.role == MessageRole::User).unwrap();
    assert_eq!(sent.content, format!("Why does this fail?\n\n{}", log(20).trim_end()));
    assert!(rt.state.pasted(rt.state.selected).is_empty(), "the chip went with it");
    assert_eq!(draft(&rt), "");
}
