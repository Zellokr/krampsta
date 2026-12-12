#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Another machine's session, as a person uses it: a press on its row under "Machines" opens it
//! in a tab; what its machine sends shows; a message, an approval and a change written all go
//! to that machine; closing the tab stops following it. Nothing of it is listed or kept here.

use std::sync::Arc;

use krampsta_agent::{
    Decision, FixedMachines, REMOTE_IDS, RemoteAct, RemoteModel, RemoteUpdate, RemoteWhat, is_remote,
};
use krampsta_core::{AgentEvent, FileChange, RunId, Session, SessionId, ToolCallId};
use krampsta_ui::picker::{Models, Picker};
use krampsta_ui::remote_engine::At;
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Runtime};

fn runtime() -> (Runtime<KrampstaApp>, Arc<FixedMachines>) {
    let machines = Arc::new(FixedMachines::new(krampsta_ui::machines::sample_statuses()));
    let state = (krampsta_ui::spec().init)().with_machines(machines.clone());
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    (rt, machines)
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// What `machines` sends now lands, as `poll` would land it.
fn send(rt: &mut Runtime<KrampstaApp>, machines: &FixedMachines, session: SessionId, what: RemoteWhat) {
    machines.push(RemoteUpdate { session, what });
    rt.update(|s, _| {
        s.pump();
    });
    settle(rt);
}

#[test]
fn a_session_there_is_opened_followed_and_answered_from_here() {
    let (mut rt, machines) = runtime();
    let local = rt.state.sessions.len();
    click(&mut rt, &keys::remote_session("ana@buildbox", 2));
    let here = rt.state.selected;
    assert!(is_remote(here), "the tab is the session there");
    assert!(rt.state.tabs.contains(&here));
    assert!(rt.find(keys::REMOTE_STRIP).is_some(), "it says where it runs");

    // Its machine sends it whole: the person's message and the run at work.
    let run = RunId(REMOTE_IDS + (1 << 40) + 4);
    let mut session = Session::with_title(here, "Migrate the billing tables");
    session.submit("Move the tables", run).unwrap();
    session.apply(&AgentEvent::Started { run });
    let what = RemoteWhat::Snapshot { session: Box::new(session), pending: Vec::new() };
    send(&mut rt, &machines, here, what);
    assert_eq!(rt.state.current().unwrap().messages[0].content, "Move the tables");
    assert!(rt.state.groups().iter().all(|g| g.sessions.iter().all(|x| !is_remote(x.id))), "not a local one");

    // What the person writes goes there; it comes back with the session.
    rt.update(|s, _| {
        s.cancel();
    });
    let acts = machines.take_acts();
    assert_eq!(acts, [(here, RemoteAct::Cancel)]);

    // It asks; the answer goes there, with its run.
    let call = ToolCallId("call_1".into());
    let asked =
        AgentEvent::ApprovalRequested { run, call: call.clone(), tool: "run_command".into(), what: "ls".into() };
    send(&mut rt, &machines, here, RemoteWhat::Event(asked));
    assert_eq!(rt.state.approvals.len(), 1);
    rt.update(|s, _| s.answer(Decision::Once));
    assert_eq!(machines.take_acts(), [(here, RemoteAct::Approve { run, call, decision: Decision::Once })]);

    // A change it proposes is written there, never here.
    let change = FileChange { path: "notes.md".into(), before: None, after: "hi\n".into() };
    let proposed = AgentEvent::ChangeProposed { run, call: ToolCallId("call_2".into()), change };
    send(&mut rt, &machines, here, RemoteWhat::Event(proposed));
    assert!(rt.state.review.proposals().is_empty(), "not in this machine's review");
    click(&mut rt, &keys::remote_accept("notes.md"));
    let write = RemoteAct::Write { path: "notes.md".into(), expected: None, content: "hi\n".into() };
    assert_eq!(machines.take_acts(), [(here, write)]);
    send(&mut rt, &machines, here, RemoteWhat::Written { path: "notes.md".into() });
    assert!(rt.find(&keys::remote_accept("notes.md")).is_none(), "written: it no longer waits");

    // The run ends there, and a message is sent from the composer.
    send(&mut rt, &machines, here, RemoteWhat::Event(AgentEvent::Completed { run }));
    rt.update(|s, _| {
        s.set_draft("Now the backfill");
        s.submit();
    });
    let acts = machines.take_acts();
    assert!(
        matches!(&acts[..], [(s, RemoteAct::Prompt { text, .. })] if *s == here && text == "Now the backfill"),
        "{acts:?}"
    );
    assert!(rt.state.notice.is_none(), "{:?}", rt.state.notice);

    // Closing its tab stops following it; it was never kept here.
    rt.update(|s, _| s.close_tab(here));
    settle(&mut rt);
    assert!(rt.state.session(here).is_none());
    assert_eq!(rt.state.sessions.len(), local);
    rt.update(|s, _| {
        s.select(here);
    });
    assert_ne!(rt.state.selected, here);
}

#[test]
fn what_only_this_machine_can_do_says_so_in_a_session_there() {
    let (mut rt, _) = runtime();
    click(&mut rt, &keys::remote_session("ana@buildbox", 2));
    let here = rt.state.selected;
    rt.update(|s, _| s.start_rename(here));
    assert!(rt.state.notice.as_deref().unwrap().contains("runs on ana@buildbox"));
}

#[test]
fn a_session_there_chooses_among_the_providers_of_its_machine() {
    let (mut rt, machines) = runtime();
    let local = rt.state.engine.selection.clone();
    click(&mut rt, &keys::remote_session("ana@buildbox", 2));
    let here = rt.state.selected;
    let there = At::Machine("ana@buildbox".into());
    assert_eq!(rt.state.engines_of(here), there);

    // Its composer offers what buildbox runs, on the first model it listed.
    let choice = rt.state.choice(&there);
    assert_eq!(choice.selection.provider, "anthropic");
    assert_eq!(choice.selection.model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(choice.effort_levels().len(), 3, "the efforts its model takes there");
    assert!(rt.find(&format!("{}-trigger", keys::COMPOSER_EFFORT)).is_some(), "Anthropic takes an effort");

    // Another provider there: its models are asked of buildbox, and the first one taken.
    click(&mut rt, &format!("{}-trigger", keys::COMPOSER_PROVIDER));
    assert_eq!(rt.state.choice(&there).open, Some(Picker::ComposerProvider));
    assert_eq!(rt.state.engine.open, None, "this machine's pickers stay shut");
    click(&mut rt, "option1");
    assert_eq!(rt.state.choice(&there).selection.provider, "ollama");
    assert_eq!(machines.take_models_asked(), [("ana@buildbox".to_owned(), "ollama".to_owned())]);
    assert_eq!(rt.state.choice(&there).current_models(), Some(&Models::Loading));
    rt.update(|s, _| {
        s.set_draft("Now the backfill");
        s.submit();
    });
    assert!(machines.take_acts().is_empty(), "no model yet: nothing is sent");
    assert!(rt.state.notice.as_deref().unwrap().contains("Choose a model for Ollama"));

    let qwen = RemoteModel { name: "qwen3".into(), efforts: Vec::new() };
    machines.set_models("ana@buildbox", "ollama", Ok(vec![qwen]));
    rt.update(|s, _| {
        s.pump();
    });
    assert_eq!(rt.state.choice(&there).selection.model.as_deref(), Some("qwen3"));

    // The message goes with buildbox's selection; this machine's is untouched.
    rt.update(|s, _| {
        s.set_draft("Now the backfill");
        s.submit();
    });
    let acts = machines.take_acts();
    assert!(
        matches!(&acts[..], [(_, RemoteAct::Prompt { provider, model: Some(m), effort: None, .. })]
            if provider == "ollama" && m == "qwen3"),
        "{acts:?}"
    );
    assert_eq!(rt.state.engine.selection, local);
}
