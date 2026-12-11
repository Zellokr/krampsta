#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A plan's limits under the model picker: each window's share, and when it starts over in
//! the tooltip; nothing for a provider without limits.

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

#[test]
fn the_plans_windows_show_with_their_resets_in_the_tooltip() {
    let rt = scene("limits");
    let elements = rt.elements();
    let chip = elements.iter().find(|e| e.key.as_deref() == Some(keys::LIMITS)).expect("the limits show");
    let [x, y, w, h] = chip.visible;
    let shown: Vec<String> = elements
        .iter()
        .filter(|e| {
            let [ex, ey, _, _] = e.visible;
            ex >= x && ey >= y && ex < x + w && ey < y + h
        })
        .filter_map(|e| e.text.clone())
        .collect();
    assert_eq!(shown, ["5h 23%", "·", "wk 82%"]);
    let help = chip.help.clone().unwrap_or_default();
    assert!(help.contains("5-hour limit: 23% used, resets in 2 h 10 min"), "{help}");
    assert!(help.contains("Weekly limit: 82% used, resets in 3 d 4 h"), "{help}");
}

#[test]
fn a_provider_without_limits_shows_none() {
    let rt = scene("effort-picker");
    assert!(rt.find(keys::LIMITS).is_none());
}
