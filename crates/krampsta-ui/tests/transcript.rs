#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The transcript's scroll: a session opens on its latest messages, and when it is read far up a
//! button takes it back down.

use std::sync::Arc;

use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_core::{MessageId, MessageRole};
use krampsta_ui::{KrampstaApp, app, keys};
use rune::runtime::ElementInfo;
use rune::{Env, Runtime};

const SIZE: (f32, f32) = (1200.0, 800.0);

/// Both sample sessions, each long enough to scroll; returns each one's last message.
fn runtime() -> (Runtime<KrampstaApp>, Vec<MessageId>) {
    let mut state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_sample_sessions();
    let mut last = Vec::new();
    for (n, session) in state.sessions.iter_mut().enumerate() {
        let mut id = None;
        for i in 0..30 {
            let role = if i % 2 == 0 { MessageRole::User } else { MessageRole::Assistant };
            let body = if i % 2 == 0 {
                format!("Session {n}, question {i}: why does this happen?")
            } else {
                format!(
                    "Session {n}, answer {i}:\n\n- one\n- two\n\n```rust\nfn main() {{\n    println!(\"{i}\");\n}}\n```\n\nA **closing** line that is long enough to wrap across the column at least once or twice."
                )
            };
            id = Some(session.push_message(role, body));
        }
        last.push(id.unwrap());
    }
    let mut rt = Runtime::new(state, app::view, SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    (rt, last)
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn element(rt: &Runtime<KrampstaApp>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// Whether `message` shows at the bottom of the transcript's viewport.
fn shows_latest(rt: &Runtime<KrampstaApp>, message: MessageId) -> bool {
    let viewport = element(rt, keys::TRANSCRIPT_SCROLL).unwrap().visible;
    element(rt, &keys::message(message)).is_some_and(|m| {
        let [_, y, _, h] = m.visible;
        h > 0.0 && y + h >= viewport[1] + viewport[3] - 80.0
    })
}

#[test]
fn a_session_opens_on_its_latest_messages() {
    let (mut rt, last) = runtime();
    assert!(shows_latest(&rt, last[0]), "the first session opens at its end");
    // Read far up in the first one: the next still opens at its end.
    rt.update(|_, tx| tx.scroll_to_y(keys::TRANSCRIPT_SCROLL, 0.0));
    settle(&mut rt);
    let other = rt.state.sessions[1].id;
    click(&mut rt, &keys::session(other));
    assert!(shows_latest(&rt, last[1]), "the second session opens at its end");
    let first = rt.state.sessions[0].id;
    click(&mut rt, &keys::session(first));
    assert!(shows_latest(&rt, last[0]), "and back to the first, at its end again");
}

#[test]
fn scrolled_far_up_a_button_goes_back_to_the_latest() {
    let (mut rt, last) = runtime();
    assert!(element(&rt, keys::JUMP_TO_LATEST).is_none(), "no button at the end");
    rt.update(|_, tx| tx.scroll_to_y(keys::TRANSCRIPT_SCROLL, 0.0));
    settle(&mut rt);
    assert!(!shows_latest(&rt, last[0]), "scrolled to the top");
    click(&mut rt, keys::JUMP_TO_LATEST);
    assert!(shows_latest(&rt, last[0]), "the button goes back to the end");
    assert!(element(&rt, keys::JUMP_TO_LATEST).is_none(), "and hides there");
}
