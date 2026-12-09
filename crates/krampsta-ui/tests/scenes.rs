#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Every headless scene (`SCENES` in `app.rs`), drawn at the default and the smallest window:
//! it must show the app and keep everything it draws inside the window. What a scene shows is
//! checked by eye in its still (`scripts/snapshots.sh`); this catches what can be measured.

use krampsta_ui::{KrampstaApp, app, keys, spec};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

fn scene(name: &str, size: (f32, f32)) -> Runtime<KrampstaApp> {
    let spec = spec();
    let (_, stage) = spec.scenes.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no scene {name}"));
    let mut state = (spec.init)();
    stage(&mut state);
    let mut rt = Runtime::new(state, app::view, size, Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

/// What in `rt` is drawn (any part of it) past the window's edges, as `key [x, y, w, h]`.
fn outside(rt: &Runtime<KrampstaApp>, size: (f32, f32)) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.visible[2] > 0.0 && e.visible[3] > 0.0)
        .filter(|e| {
            let [x, y, w, h] = e.visible;
            x < -0.5 || y < -0.5 || x + w > size.0 + 0.5 || y + h > size.1 + 0.5
        })
        .map(|e| format!("{} {:?}", e.key.as_deref().unwrap_or("(no key)"), e.visible))
        .collect()
}

#[test]
fn every_scene_draws_inside_the_window_at_both_sizes() {
    let mut failures = Vec::new();
    for size in [app::SIZE, app::MIN_SIZE] {
        for (name, _) in spec().scenes {
            let rt = scene(name, size);
            let keyed = rt
                .elements()
                .iter()
                .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("krampsta-")))
                .count();
            if keyed < 10 {
                failures.push(format!("{name} at {size:?}: only {keyed} Krampsta elements"));
            }
            let out = outside(&rt, size);
            if !out.is_empty() {
                failures
                    .push(format!("{name} at {size:?} draws past the window: {}", out[..out.len().min(3)].join(", ")));
            }
        }
    }
    assert!(failures.is_empty(), "{} problem(s):\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn the_palette_scrolls_to_its_active_row_in_a_short_window() {
    let mut rt = scene("palette", app::MIN_SIZE);
    let list = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(keys::PALETTE_LIST)).unwrap().visible;
    let (x, y) = rt.find(keys::PALETTE_INPUT).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    // The scene starts on the second row: Up twice wraps to the last, below the fold.
    for _ in 0..2 {
        rt.key(KeyEvent { key: Key::Up, mods: Mods::default() });
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    let last = rt.state.palette.active;
    assert_eq!(last + 1, rt.state.palette.entries.len(), "Up wrapped to the last row");
    let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(keys::palette_item(last).as_str())).unwrap();
    assert!(row.visible[3] > 0.0, "the active row is visible: {:?}", row.visible);
    assert!(
        row.visible[1] + row.visible[3] <= list[1] + list[3] + 0.5,
        "row {:?} inside the list {list:?}",
        row.visible
    );
}
