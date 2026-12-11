#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The Git panel when the diff reads but the branches don't: the reason shows where the branch
//! picker was, with "Retry", and the diff stays.

use krampsta_ui::files::Listing;
use krampsta_ui::{KrampstaApp, app, keys, spec};
use rune::{Env, Runtime};

fn scene(name: &str) -> Runtime<KrampstaApp> {
    let spec = spec();
    let (_, stage) = spec.scenes.iter().find(|(n, _)| *n == name).unwrap();
    let mut state = (spec.init)();
    stage(&mut state);
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn text_of(rt: &Runtime<KrampstaApp>, key: &str) -> Option<String> {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text.clone())
}

#[test]
fn a_branch_failure_says_why_keeps_the_diff_and_retries() {
    let mut rt = scene("git-branches-failed");
    let said = text_of(&rt, keys::GIT_BRANCHES_FAILED).unwrap();
    assert!(said.starts_with("The branches can't be read: fatal: cannot lock ref"), "{said}");
    assert!(rt.find(keys::GIT_DIFF).is_some(), "the diff still shows");
    assert!(rt.find(&format!("{}-trigger", keys::GIT_BRANCH)).is_none(), "no picker without branches");

    let (x, y) = rt.find(keys::GIT_BRANCHES_RETRY).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    // No folder in a test: Git's answer comes back at once, a new reason.
    rt.update(|s, _| {
        s.pump();
    });
    settle(&mut rt);
    assert!(matches!(&rt.state.repo.branches.listing, Listing::Failed(why) if why.contains("no project folder")));
    assert!(text_of(&rt, keys::GIT_BRANCHES_FAILED).unwrap().contains("no project folder"));
}

#[test]
fn branches_that_read_show_the_picker() {
    let rt = scene("git");
    assert!(rt.find(&format!("{}-trigger", keys::GIT_BRANCH)).is_some());
    assert!(rt.find(keys::GIT_BRANCHES_FAILED).is_none());
}
