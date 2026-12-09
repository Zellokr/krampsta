#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The changes panel in the real view: an edit the agent proposes lands there to review, each
//! block and file is rejected from its buttons, and comments on its lines go back to the agent.

use std::sync::Arc;
use std::time::{Duration, Instant};

use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_ui::{KrampstaApp, app, keys};
use rune::runtime::ElementInfo;
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};

const SIZE: (f32, f32) = (1200.0, 800.0);

fn runtime() -> Runtime<KrampstaApp> {
    let state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_sample_sessions();
    let mut rt = Runtime::new(state, app::view, SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn element(rt: &Runtime<KrampstaApp>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn has(rt: &Runtime<KrampstaApp>, key: &str) -> bool {
    element(rt, key).is_some()
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn type_text(rt: &mut Runtime<KrampstaApp>, text: &str) {
    rt.ime(Ime::Commit(text.into()));
    rt.frame(1.0 / 60.0);
}

fn press(rt: &mut Runtime<KrampstaApp>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

/// Runs `poll` (what the agent host's waker triggers in the app) until the run ends.
fn pump_until_finished(rt: &mut Runtime<KrampstaApp>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.state.current().is_some_and(|s| s.status.is_running()) {
        assert!(Instant::now() < deadline, "the agent never finished");
        rt.update_if(|s, _| s.pump());
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    settle(rt);
}

/// An engine that edits one file and says so.
struct Edits;

impl krampsta_agent::AgentEngine for Edits {
    fn name(&self) -> &str {
        "edits"
    }
    fn run(
        self: Arc<Self>,
        _: krampsta_agent::RunRequest,
        ctx: krampsta_agent::RunContext,
    ) -> krampsta_agent::BoxFuture<'static, Result<(), krampsta_agent::AgentError>> {
        Box::pin(async move {
            let id = krampsta_core::ToolCallId("edit-1".into());
            let call = krampsta_core::ToolCall { id, name: "edit_file".into(), arguments: "{}".into() };
            ctx.run_tool(call).await?;
            ctx.text("Done.");
            Ok(())
        })
    }
}

struct EditsCatalog;

impl krampsta_agent::EngineCatalog for EditsCatalog {
    fn providers(&self) -> Vec<krampsta_agent::Provider> {
        MockCatalog::default().providers()
    }
    fn initial(&self) -> krampsta_agent::Selection {
        MockCatalog::default().initial()
    }
    fn engine(&self, _: &str, _: &str) -> Result<Arc<dyn krampsta_agent::AgentEngine>, krampsta_agent::AgentError> {
        Ok(Arc::new(Edits))
    }
    fn models(&self, p: &str) -> krampsta_agent::BoxFuture<'static, Result<Vec<String>, krampsta_agent::AgentError>> {
        MockCatalog::default().models(p)
    }
}

/// `edit_file` proposes "two" in place of "one" in notes.txt.
struct ProposesChange;

impl krampsta_agent::Toolbox for ProposesChange {
    fn specs(&self) -> Arc<[krampsta_agent::ToolSpec]> {
        Arc::from(Vec::new())
    }
    fn run(&self, _: &str, _: &str, _: &krampsta_agent::Call<'_>) -> Result<krampsta_agent::ToolOutput, String> {
        let change =
            krampsta_core::FileChange { path: "notes.txt".into(), before: Some("one\n".into()), after: "two\n".into() };
        Ok(krampsta_agent::ToolOutput {
            text: "Proposed a change to notes.txt.".into(),
            change: Some(change),
            image: None,
        })
    }
}

#[test]
fn an_edit_shows_its_change_in_its_tool_card() {
    let state = KrampstaApp::new(Arc::new(EditsCatalog)).with_tools(Arc::new(ProposesChange));
    let mut rt = Runtime::new(state, app::view, SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    click(&mut rt, keys::COMPOSER);
    type_text(&mut rt, "change the note");
    press(&mut rt, Key::Enter, Mods::default());
    pump_until_finished(&mut rt);

    let call = krampsta_core::ToolCallId("edit-1".into());
    assert!(has(&rt, &keys::tool_diff(&call)), "the card shows the change it proposed");
    let shown: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    for expected in ["notes.txt", "+1", "-1", "one", "two"] {
        assert!(shown.iter().any(|t| t == expected), "the card shows {expected:?}: {shown:?}");
    }
    assert_eq!(rt.state.review.proposals().len(), 1, "and the changes panel has it to review");
}

#[test]
fn the_changes_panel_rejects_a_block_and_a_whole_file_from_their_buttons() {
    let mut rt = runtime();
    let before: String = (1..=20).map(|n| format!("{n}\n")).collect();
    let after = before.replacen("\n2\n", "\ntwo\n", 1).replacen("\n19\n", "\nnineteen\n", 1);
    let edit = krampsta_core::FileChange {
        path: "a.txt".into(),
        before: Some(before.as_str().into()),
        after: after.as_str().into(),
    };
    let created = krampsta_core::FileChange { path: "b.txt".into(), before: None, after: "new\n".into() };
    // As the agent's proposals land through `pump`: the view rebuilds.
    rt.update(|s, _| {
        s.propose(edit);
        s.propose(created);
    });
    settle(&mut rt);
    assert!(!has(&rt, keys::CHANGES_EMPTY));
    assert!(has(&rt, &keys::block_reject(0, 1)), "a file with two blocks offers each its own actions");
    assert!(!has(&rt, &keys::block_reject(1, 0)), "a file with one block is handled from its header");

    click(&mut rt, &keys::block_reject(0, 1));
    settle(&mut rt);
    let left = &rt.state.review.proposals()[0];
    assert_eq!(&*left.after, before.replacen("\n2\n", "\ntwo\n", 1), "the second block is gone");

    click(&mut rt, &keys::change_reject(1));
    settle(&mut rt);
    click(&mut rt, &keys::change_reject(0));
    settle(&mut rt);
    assert!(rt.state.review.proposals().is_empty());
    assert!(has(&rt, keys::CHANGES_EMPTY), "back to the empty state");
}

#[test]
fn a_comment_on_proposed_lines_goes_back_to_the_agent_with_them() {
    use rune_kit::diff::{LineRange, LineRef, Side};

    let state = KrampstaApp::new(Arc::new(EditsCatalog)).with_tools(Arc::new(ProposesChange));
    let mut rt = Runtime::new(state, app::view, SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    click(&mut rt, keys::COMPOSER);
    type_text(&mut rt, "change the note");
    press(&mut rt, Key::Enter, Mods::default());
    pump_until_finished(&mut rt);

    // The "+" by the new line 1.
    rt.update(|s, _| s.start_comment(LineRange::line(0, LineRef::new(Side::New, 1))));
    settle(&mut rt);
    click(&mut rt, keys::COMMENT_DRAFT);
    type_text(&mut rt, "Keep the old wording.");
    click(&mut rt, keys::COMMENT_SAVE);
    assert!(has(&rt, &keys::comment(0)), "the comment stays under its line");
    assert!(!has(&rt, keys::COMMENT_DRAFT), "and its box closes");

    click(&mut rt, keys::COMMENTS_SEND);
    pump_until_finished(&mut rt);
    let sent = rt.state.current().unwrap().messages.iter().rev().find(|m| m.role == krampsta_core::MessageRole::User);
    let sent = &sent.unwrap().content;
    assert!(sent.contains("notes.txt, line 1:\n```\ntwo\n```\nKeep the old wording."), "{sent}");
    assert!(!has(&rt, keys::COMMENTS_BAR), "sent comments leave the panel");
}
