#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Comparing an image a change redrew, as a person would: "Compare" in the Git panel opens both
//! versions, the slider moves where they meet, "Differences" lights what changed, and the dialog
//! closes.

use krampsta_ui::shot_compare::{CompareMode, Shown};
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

fn press_at(rt: &mut Runtime<KrampstaApp>, (x, y): (f32, f32)) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let at = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    press_at(rt, at);
}

fn click_text(rt: &mut Runtime<KrampstaApp>, said: &str) {
    let [x, y, w, h] = rt.elements().iter().find(|e| e.text.as_deref() == Some(said)).map(|e| e.visible).unwrap();
    press_at(rt, (x + w / 2.0, y + h / 2.0));
}

#[test]
fn the_git_panel_compares_a_changed_image() {
    let mut rt = scene("git");
    assert!(rt.state.compare.is_none());
    click(&mut rt, &keys::git_compare(0));
    let compare = rt.state.compare.as_ref().unwrap();
    assert_eq!(compare.path, "assets/logo.png");
    // No folder in a test: Git's answer says so, in the dialog.
    rt.update(|s, _| {
        s.pump();
    });
    settle(&mut rt);
    assert!(matches!(rt.state.compare.as_ref().unwrap().shown, Shown::Failed(_)));
    assert!(
        rt.elements().iter().any(|e| e.key.as_deref() == Some(keys::COMPARE_AREA) && !e.exiting),
        "the dialog says it"
    );
}

#[test]
fn the_slider_moves_the_cut_differences_light_the_change_and_it_closes() {
    let mut rt = scene("shot-compare");
    assert!(rt.find(keys::COMPARE_SLIDER_VIEW).is_some());
    let summary = rt.elements().iter().find(|e| e.key.as_deref() == Some(keys::COMPARE_SUMMARY)).unwrap().clone();
    assert_eq!(summary.text.as_deref(), Some("6.0 % of the pixels differ."));

    // Pressing the slider's track near its right end shows mostly the old version.
    let [x, y, w, h] =
        rt.elements().iter().find(|e| e.key.as_deref() == Some(keys::COMPARE_SPLIT)).map(|e| e.visible).unwrap();
    press_at(&mut rt, (x + w * 0.9, y + h / 2.0));
    let split = rt.state.compare.as_ref().unwrap().split;
    assert!(split > 0.8, "{split}");

    click_text(&mut rt, "Differences");
    assert_eq!(rt.state.compare.as_ref().unwrap().mode, CompareMode::Differences);
    assert!(rt.find(keys::COMPARE_DIFFERENCES).is_some() && rt.find(keys::COMPARE_SPLIT).is_none());

    let ev = rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() };
    rt.update(|s, tx| {
        app::on_key(s, &ev, tx);
    });
    settle(&mut rt);
    assert!(rt.state.compare.is_none(), "Escape closes it");
}
