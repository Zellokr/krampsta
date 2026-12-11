#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A finished command's card says how it ran: "No output" when it printed nothing, and whether
//! the sandbox held it, read from the line its result ends with.

use krampsta_core::ToolCallId;
use krampsta_ui::{KrampstaApp, app, keys, spec};
use rune::{Env, Runtime};

fn scene(name: &str) -> Runtime<KrampstaApp> {
    let spec = spec();
    let (_, stage) = spec.scenes.iter().find(|(n, _)| *n == name).unwrap();
    let mut state = (spec.init)();
    stage(&mut state);
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

/// The texts drawn inside the element keyed `key`; empty when there is none.
fn texts_in(rt: &Runtime<KrampstaApp>, key: &str) -> Vec<String> {
    let elements = rt.elements();
    let Some(at) = elements.iter().position(|e| e.key.as_deref() == Some(key)) else { return Vec::new() };
    let [x, y, w, h] = elements[at].visible;
    elements
        .iter()
        .filter(|e| !e.exiting)
        .filter(|e| {
            let [ex, ey, _, _] = e.visible;
            ex >= x && ey >= y && ex < x + w && ey < y + h
        })
        .filter_map(|e| e.text.clone())
        .collect()
}

fn ran(id: &str) -> String {
    keys::tool_ran(&ToolCallId(id.into()))
}

#[test]
fn a_silent_command_in_the_sandbox_says_both() {
    let rt = scene("tools");
    assert_eq!(texts_in(&rt, &ran("scene-add")), ["No output", "sandbox"]);
}

#[test]
fn a_command_the_system_could_not_confine_says_so() {
    let rt = scene("tools");
    assert_eq!(texts_in(&rt, &ran("scene-bash")), ["no sandbox"], "it failed, so no \"No output\"");
}

#[test]
fn a_command_that_printed_in_the_sandbox_shows_only_the_sandbox() {
    let rt = scene("user-command");
    assert_eq!(texts_in(&rt, &ran("scene-user-command")), ["sandbox"]);
}

#[test]
fn other_tools_say_nothing_of_it() {
    let rt = scene("tools");
    assert!(rt.find(&ran("scene-read")).is_none());
}
