#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The Docs view: a document opens from the list and the arrow goes back; "Generate C4
//! architecture" opens a session whose agent is asked for the C4 document, with Krampsta's skill.

use std::sync::Arc;
use std::time::{Duration, Instant};

use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_core::MessageRole;
use krampsta_ui::docs::Shown;
use krampsta_ui::projects::ProjectInfo;
use krampsta_ui::{KrampstaApp, app, c4, keys, spec};
use rune::{Env, Runtime};

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// The `docs` scene on the simulated agent, in a project.
fn docs() -> Runtime<KrampstaApp> {
    let mut state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
    state.project = Some(ProjectInfo { root: "/Users/you/code/krampsta".into(), name: "krampsta".into() });
    let (_, stage) = spec().scenes.iter().find(|(n, _)| *n == "docs").unwrap();
    stage(&mut state);
    let mut rt = Runtime::new(state, app::view, app::SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

#[test]
fn generate_c4_opens_a_session_that_asks_for_the_document() {
    let mut rt = docs();
    let before = rt.state.sessions.len();
    assert!(rt.find(keys::DOCS_C4_SKILL).is_some(), "it says which skill it follows");
    click(&mut rt, keys::DOCS_C4);
    assert_eq!(rt.state.sessions.len(), before + 1, "a new session");
    let first = rt.state.current().unwrap().messages.iter().find(|m| m.role == MessageRole::User).unwrap();
    assert!(first.content.starts_with("Write the repository's C4 architecture document at `docs/architecture-c4.md`."));
    assert!(first.content.ends_with(c4::GUIDE.trim_end()), "Krampsta's skill goes along");
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.state.current().is_some_and(|s| s.status.is_running()) {
        assert!(Instant::now() < deadline, "the agent never finished");
        rt.update_if(|s, _| s.pump());
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_document_opens_from_the_list_and_the_arrow_goes_back() {
    let mut rt = docs();
    rt.update(|s, _| s.open_doc("docs/architecture.md"));
    settle(&mut rt);
    assert!(rt.find(keys::DOCS_TITLE).is_some(), "the header names it");
    click(&mut rt, keys::DOCS_BACK);
    assert_eq!(rt.state.docs.shown, Shown::List);
    assert!(rt.find(keys::DOCS_TREE).is_some());
}
