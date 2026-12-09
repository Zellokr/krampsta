#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The diagram viewer: a reply's diagram opens larger from its Open button, zooms and pans
//! there, and closes with Escape.

use krampsta_ui::{KrampstaApp, app, keys, spec};
use rune::runtime::ElementInfo;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

const SIZE: (f32, f32) = (1200.0, 800.0);

fn scene(name: &str) -> Runtime<KrampstaApp> {
    let spec = spec();
    let (_, stage) = spec.scenes.iter().find(|(n, _)| *n == name).unwrap();
    let mut state = (spec.init)();
    stage(&mut state);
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

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// The drawn rect of the diagram's node labelled `label`, in the viewer.
fn node(rt: &Runtime<KrampstaApp>, label: &str) -> [f32; 4] {
    let canvas = element(rt, keys::DIAGRAM_CANVAS).unwrap().visible;
    rt.elements()
        .into_iter()
        .filter(|e| e.text.as_deref() == Some(label))
        .map(|e| e.visible)
        .find(|r| r[0] >= canvas[0] && r[0] <= canvas[0] + canvas[2])
        .unwrap_or_else(|| panic!("no node {label} in the viewer"))
}

#[test]
fn a_diagram_opens_larger_from_its_button_and_closes_with_escape() {
    let mut rt = scene("mermaid");
    assert!(element(&rt, keys::DIAGRAM).is_none(), "closed at first");
    let open = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find(|k| k.starts_with("krampsta-diagram-open-"))
        .expect("an Open button on the diagram");
    click(&mut rt, &open);
    let canvas = element(&rt, keys::DIAGRAM_CANVAS).expect("the viewer is open").visible;
    assert!(canvas[2] > 1000.0 && canvas[3] > 500.0, "nearly the whole window: {canvas:?}");
    assert!(node(&rt, "Composer")[2] > 0.0, "the diagram shows in it");

    let ev = KeyEvent { key: Key::Escape, mods: Mods::default() };
    rt.update(|s, tx| {
        app::on_key(s, &ev, tx);
    });
    settle(&mut rt);
    assert!(element(&rt, keys::DIAGRAM).is_none(), "Escape closes it");
}

#[test]
fn the_viewer_zooms_with_its_keys_and_fits_again() {
    let mut rt = scene("diagram");
    click(&mut rt, keys::DIAGRAM_CANVAS);
    let (fit, fitted) = rt.state.diagram_zoom().unwrap();
    assert!(fitted, "it opens fitted to the window");
    rt.key(KeyEvent { key: Key::Text("+".into()), mods: Mods::default() });
    settle(&mut rt);
    let (zoomed, fitted) = rt.state.diagram_zoom().unwrap();
    assert!(zoomed > fit * 1.3 && !fitted, "+ zooms in: {fit} → {zoomed}");
    rt.key(KeyEvent { key: Key::Text("0".into()), mods: Mods::default() });
    settle(&mut rt);
    let (refit, fitted) = rt.state.diagram_zoom().unwrap();
    assert!(fitted && (refit - fit).abs() < 0.01, "0 fits again: {fit} → {refit}");
}

#[test]
fn a_press_on_the_diagram_itself_opens_it_too() {
    let mut rt = scene("mermaid");
    let card = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find(|k| k.starts_with("krampsta-diagram-card-"))
        .expect("the diagram in the reply");
    click(&mut rt, &card);
    assert!(element(&rt, keys::DIAGRAM_CANVAS).is_some(), "a press on it opens the viewer");
}
