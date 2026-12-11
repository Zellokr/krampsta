#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The module graph's line under the map: how many files are on the session's path, or, with
//! none lit, why (a session that only ran commands left the graph grey with no word on it).

use krampsta_ui::{KrampstaApp, app, keys, spec};
use rune::{Env, Runtime};

fn scene(name: &str) -> Runtime<KrampstaApp> {
    let spec = spec();
    let (_, stage) = spec.scenes.iter().find(|(n, _)| *n == name).unwrap();
    let mut state = (spec.init)();
    stage(&mut state);
    let mut rt = Runtime::new(state, app::view, app::SIZE, Env::new(true, 1.0));
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn info(rt: &Runtime<KrampstaApp>) -> String {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(keys::REPO_MAP_INFO)).and_then(|e| e.text.clone()).unwrap()
}

#[test]
fn the_line_counts_the_path_or_says_why_nothing_is_lit() {
    assert_eq!(info(&scene("module-graph")), "8 linked files · 3 on the session's path");
    // The replay's first step, before any file: grey, and the line says so.
    assert_eq!(info(&scene("module-graph-no-path")), "8 linked files · no source file on the session's path yet");
}
