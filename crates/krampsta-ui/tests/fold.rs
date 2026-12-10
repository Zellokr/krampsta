#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A long message of the user's shows its first lines and a button that unfolds the rest; a
//! short one shows whole, with no button.

use std::sync::Arc;
use std::time::{Duration, Instant};

use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_core::{MessageId, MessageRole};
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Runtime};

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

/// Sends `text` in a new session and waits for the simulated reply. The message's id.
fn sent(rt: &mut Runtime<KrampstaApp>, text: &str) -> MessageId {
    let id = rt.state.new_session();
    let text = text.to_owned();
    rt.update(move |s, _| {
        s.select(id);
        s.set_draft(&text);
        s.submit();
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    while rt.state.current().is_some_and(|s| s.status.is_running()) {
        assert!(Instant::now() < deadline, "the run never finished");
        rt.state.pump();
        std::thread::sleep(Duration::from_millis(2));
    }
    settle(rt);
    rt.state.current().unwrap().messages.iter().find(|m| m.role == MessageRole::User).unwrap().id
}

#[test]
fn a_long_message_folds_and_its_button_unfolds_it() {
    let state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);

    let short = sent(&mut rt, "Explain the retry loop");
    assert!(!has(&rt, &keys::message_fold(short)), "a short message has no button");

    let log: String = (1..=40).map(|n| format!("line {n}\n")).collect();
    let long = sent(&mut rt, &format!("Why?\n{log}"));
    let session = rt.state.selected;
    assert!(has(&rt, &keys::message_fold(long)));
    assert!(!rt.state.is_unfolded(session, long));

    click(&mut rt, &keys::message_fold(long));
    assert!(rt.state.is_unfolded(session, long), "pressed, it unfolds");
    click(&mut rt, &keys::message_fold(long));
    assert!(!rt.state.is_unfolded(session, long), "pressed again, it folds");
}
