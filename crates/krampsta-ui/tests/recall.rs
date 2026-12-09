#![allow(clippy::unwrap_used, clippy::expect_used)]

//! ↑ and ↓ in the composer bring back the prompts sent earlier, as a person would use them.

use std::sync::Arc;

use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_core::{MessageRole, Session, SessionId};
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};

const FRAME: f64 = 1.0 / 60.0;

/// A session that was asked two things, the second on two lines, and the composer focused.
fn runtime() -> Runtime<KrampstaApp> {
    let mut state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
    let mut session = Session::with_title(SessionId(7), "Build it");
    session.push_message(MessageRole::User, "Build it");
    session.push_message(MessageRole::Assistant, "Built.");
    session.push_message(MessageRole::User, "Test it\nand lint");
    session.push_message(MessageRole::Assistant, "All green.");
    state.sessions.insert(0, session);
    state.select(SessionId(7));
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    for _ in 0..30 {
        rt.frame(FRAME);
    }
    let (x, y) = rt.find(keys::COMPOSER).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
    rt
}

fn press(rt: &mut Runtime<KrampstaApp>, key: Key) -> String {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(FRAME);
    rt.state.draft().text.clone()
}

#[test]
fn up_goes_back_through_the_prompts_and_down_returns_to_an_empty_composer() {
    let mut rt = runtime();
    assert_eq!(press(&mut rt, Key::Up), "Test it\nand lint", "the last prompt first");
    // The caret is at its end: the first ↑ takes it to the first line, the next goes back.
    assert_eq!(press(&mut rt, Key::Up), "Test it\nand lint");
    assert_eq!(press(&mut rt, Key::Up), "Build it");
    assert_eq!(press(&mut rt, Key::Up), "Build it", "nothing older");

    assert_eq!(press(&mut rt, Key::Down), "Test it\nand lint");
    assert_eq!(press(&mut rt, Key::Down), "", "past the newest, the composer is empty again");
    assert_eq!(press(&mut rt, Key::Down), "");
}

#[test]
fn an_edited_prompt_is_a_draft_and_the_arrows_move_its_caret() {
    let mut rt = runtime();
    assert_eq!(press(&mut rt, Key::Up), "Test it\nand lint");
    rt.ime(Ime::Commit(" too".into()));
    rt.frame(FRAME);
    assert_eq!(press(&mut rt, Key::Up), "Test it\nand lint too");
    assert_eq!(press(&mut rt, Key::Up), "Test it\nand lint too", "never replaced by an older prompt");

    // A draft of the user's own is never replaced either.
    let mut rt = runtime();
    rt.ime(Ime::Commit("New idea".into()));
    rt.frame(FRAME);
    assert_eq!(press(&mut rt, Key::Up), "New idea");
}
