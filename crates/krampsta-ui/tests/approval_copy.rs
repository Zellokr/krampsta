#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Asking to run a command that checks the proposed changes in a temporary copy: the dialog says
//! where it runs, and doesn't offer to apply the changes first, as it does for one in the folder.

use krampsta_ui::{KrampstaApp, app, keys, spec};
use rune::{Env, Runtime};

fn scene(name: &str) -> Runtime<KrampstaApp> {
    let spec = spec();
    let (_, stage) = spec.scenes.iter().find(|(n, _)| *n == name).unwrap();
    let mut state = (spec.init)();
    stage(&mut state);
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn says(rt: &Runtime<KrampstaApp>, start: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.starts_with(start)))
}

#[test]
fn a_check_in_a_copy_says_so_and_offers_no_apply() {
    let rt = scene("approval-copy");
    assert!(rt.state.approvals.front().unwrap().copy, "pending: true in the call");
    assert!(says(&rt, "Krampsta wants to run this in a temporary copy of the project with the proposed changes"));
    assert!(says(&rt, "The copy has the unapplied changes"));
    assert!(!says(&rt, "This command will read files from disk"), "the folder's note would be wrong here");
    assert!(rt.find(keys::APPROVAL_APPLY_AND_VALIDATE).is_none());
    assert!(rt.find(keys::APPROVAL_ONCE).is_some());
}

#[test]
fn a_command_in_the_folder_still_warns_and_offers_to_apply() {
    let rt = scene("approval-apply");
    assert!(!rt.state.approvals.front().unwrap().copy);
    assert!(says(&rt, "Krampsta wants to run this in the project folder"));
    assert!(says(&rt, "This command will read files from disk"));
    assert!(rt.find(keys::APPROVAL_APPLY_AND_VALIDATE).is_some());
}
