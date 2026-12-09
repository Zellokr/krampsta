#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Diagrams: one in a reply moves in place; its Open button shows it larger in the viewer,
//! which zooms and pans and closes with Escape.

use krampsta_ui::{KrampstaApp, app, keys, spec};
use rune::runtime::ElementInfo;
use rune::{Env, Key, KeyEvent, Mods, Runtime, WheelEvent};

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
fn a_diagram_in_the_reply_moves_where_it_is_without_opening() {
    let mut rt = scene("diagram");
    rt.update(|s, _| s.close_diagram());
    settle(&mut rt);
    let card = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find(|k| k.starts_with("krampsta-diagram-card-"))
        .expect("the diagram in the reply");
    let (x, y) = rt.find(&card).unwrap();
    let pan = |rt: &Runtime<KrampstaApp>| rt.state.inline_diagram_pans().first().copied();
    // A plain wheel scrolls the transcript, never the diagram.
    rt.wheel_event(WheelEvent::new(0.0, -40.0).at(x, y));
    settle(&mut rt);
    assert_eq!(pan(&rt), None, "a plain wheel leaves the diagram alone");
    let (x, y) = rt.find(&card).unwrap();
    let shift = Mods { shift: true, ..Mods::default() };
    rt.wheel_event(WheelEvent::new(0.0, 40.0).at(x, y).mods(shift));
    settle(&mut rt);
    let first = pan(&rt).expect("Shift+wheel moves it");
    rt.wheel_event(WheelEvent::new(0.0, 40.0).at(x, y).mods(shift));
    settle(&mut rt);
    let wheeled = pan(&rt).unwrap()[0] - first[0];
    assert!(wheeled.abs() > 1.0, "Shift+wheel keeps moving it sideways: {wheeled}");
    // A drag carries it along with the pointer.
    let before = pan(&rt).unwrap();
    rt.pointer_down(x, y);
    for i in 1..=10 {
        rt.pointer_move(x + wheeled.signum() * 12.0 * i as f32, y);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(x + wheeled.signum() * 120.0, y);
    settle(&mut rt);
    let dragged = pan(&rt).unwrap()[0] - before[0];
    assert!((dragged - wheeled.signum() * 120.0).abs() < 2.0, "a drag carries it 120 pt: {dragged}");
    assert!(element(&rt, keys::DIAGRAM).is_none(), "moving it does not open the viewer");
    let before = pan(&rt).unwrap();
    rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    settle(&mut rt);
    let arrow = pan(&rt).unwrap()[0] - before[0];
    assert!(
        arrow.signum() == wheeled.signum() && arrow.abs() > 1.0,
        "Right moves it as Shift+wheel down does: {arrow}"
    );
}

/// How far `act` moves the open viewer sideways.
fn moves_x(rt: &mut Runtime<KrampstaApp>, act: impl FnOnce(&mut Runtime<KrampstaApp>)) -> f32 {
    let before = rt.state.diagram_pan().unwrap()[0];
    act(rt);
    settle(rt);
    rt.state.diagram_pan().unwrap()[0] - before
}

#[test]
fn shift_wheel_and_the_arrows_move_the_viewer_sideways() {
    let mut rt = scene("diagram");
    click(&mut rt, keys::DIAGRAM_CANVAS);
    // Zoomed in, it overflows the pane both ways.
    for _ in 0..3 {
        rt.key(KeyEvent { key: Key::Text("+".into()), mods: Mods::default() });
    }
    settle(&mut rt);
    let (x, y) = rt.find(keys::DIAGRAM_CANVAS).unwrap();
    // A trackpad's sideways swipe: what rune-kit's canvas does on its own.
    let right = moves_x(&mut rt, |rt| rt.wheel_event(WheelEvent::new(40.0, 0.0).at(x, y)));
    assert!(right.abs() > 1.0, "a sideways wheel moves it: {right}");
    let shift = Mods { shift: true, ..Mods::default() };
    let shifted = moves_x(&mut rt, |rt| rt.wheel_event(WheelEvent::new(0.0, 40.0).at(x, y).mods(shift)));
    assert!(
        shifted.signum() == right.signum() && shifted.abs() > 1.0,
        "Shift+wheel down moves it the same way: {shifted}"
    );
    let arrow = moves_x(&mut rt, |rt| rt.key(KeyEvent { key: Key::Right, mods: Mods::default() }));
    assert!(arrow.signum() == right.signum() && arrow.abs() > 1.0, "Right moves it the same way: {arrow}");
    let back = moves_x(&mut rt, |rt| rt.key(KeyEvent { key: Key::Left, mods: Mods::default() }));
    assert!(back.signum() == -right.signum(), "Left moves it back: {back}");
}

#[test]
fn a_diagram_in_the_reply_zooms_in_and_out() {
    let mut rt = scene("diagram");
    rt.update(|s, _| s.close_diagram());
    settle(&mut rt);
    let find = |rt: &Runtime<KrampstaApp>, prefix: &str| {
        rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.starts_with(prefix)).unwrap()
    };
    let scale = |rt: &Runtime<KrampstaApp>| rt.state.inline_diagram_scales().first().copied();
    let (zoom_in, zoom_out) = (find(&rt, "krampsta-diagram-zoom-in-"), find(&rt, "krampsta-diagram-zoom-out-"));
    click(&mut rt, &zoom_in);
    let first = scale(&rt).expect("the button zooms it");
    assert!(first > 0.76, "it zooms in from where it first showed: {first}");
    for _ in 0..10 {
        click(&mut rt, &zoom_out);
    }
    let out = scale(&rt).unwrap();
    assert!(out < 0.7, "it zooms out past where it first showed, to see it whole: {out}");
    click(&mut rt, &zoom_out);
    assert!((scale(&rt).unwrap() - out).abs() < 0.001, "and no further");
    // Ctrl+wheel zooms about the pointer, both ways.
    let (x, y) = rt.find(&find(&rt, "krampsta-diagram-card-")).unwrap();
    let ctrl = Mods { ctrl: true, ..Mods::default() };
    rt.wheel_event(WheelEvent::new(0.0, 30.0).at(x, y).mods(ctrl));
    settle(&mut rt);
    let wheeled = scale(&rt).unwrap();
    rt.wheel_event(WheelEvent::new(0.0, -30.0).at(x, y).mods(ctrl));
    settle(&mut rt);
    let back = scale(&rt).unwrap();
    assert!(
        (wheeled - out).abs() > 0.01 && (back - out).abs() < 0.01,
        "Ctrl+wheel zooms and comes back: {out} {wheeled} {back}"
    );
    assert!(element(&rt, keys::DIAGRAM).is_none(), "zooming does not open the viewer");
}
