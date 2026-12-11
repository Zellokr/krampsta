#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A `run_checks` call in the transcript: each step as a row with how it ended, a failed one with
//! what is wrong; opening the card adds its output, as other tools' cards do.

use krampsta_core::ToolCallId;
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

fn texts_under(rt: &Runtime<KrampstaApp>, key: &str) -> Vec<String> {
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

#[test]
fn each_step_shows_how_it_ended_and_a_failure_says_why() {
    let mut rt = scene("checks");
    let call = ToolCallId("scene-checks".into());
    let fmt = texts_under(&rt, &keys::check_step(&call, 0));
    assert!(fmt.contains(&"fmt".to_owned()) && fmt.contains(&"0.4 s".to_owned()), "{fmt:?}");
    let clippy = texts_under(&rt, &keys::check_step(&call, 1)).join("\n");
    assert!(clippy.contains("exit code 101 · 38.6 s"), "{clippy}");
    assert!(clippy.contains("--> crates/net/src/backoff.rs:41:13"), "the place of the error: {clippy}");
    assert!(texts_under(&rt, &keys::check_step(&call, 2)).contains(&"skipped".to_owned()));
    let all: Vec<String> = rt.elements().iter().filter_map(|e| e.text.clone()).collect();
    assert!(all.contains(&"1 of 3 passed".to_owned()), "{all:?}");
    assert!(all.contains(&"· full, from .krampsta/checks.json (also: quick)".to_owned()), "where the steps came from");

    // Opening the card adds the raw output under the steps.
    let (x, y) = rt.find(&keys::tool(&call)).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    let shown: Vec<String> = rt.elements().iter().filter(|e| !e.exiting).filter_map(|e| e.text.clone()).collect();
    assert!(shown.iter().any(|t| t.starts_with("Checks: 1 passed, 1 failed, 1 skipped")), "{shown:?}");
    assert!(rt.find(&keys::checks(&call)).is_some(), "the steps stay");
}

#[test]
fn the_checks_ask_once_as_commands_in_the_project_folder() {
    let rt = scene("approval-checks");
    let shown: Vec<String> = rt.elements().iter().filter(|e| !e.exiting).filter_map(|e| e.text.clone()).collect();
    assert!(shown.iter().any(|t| t == "Krampsta wants to run this in the project folder:"), "{shown:?}");
    assert!(
        shown.iter().any(|t| t.starts_with("run the checks:\n`cargo fmt") && t.ends_with("`cargo test --workspace`"))
    );
}
