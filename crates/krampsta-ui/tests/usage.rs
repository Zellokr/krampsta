#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A message sent today shows in the settings' usage, on today and under its project.

use std::sync::Arc;
use std::time::{Duration, Instant};

use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_core::Day;
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Runtime};

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn labels_in(rt: &Runtime<KrampstaApp>, key: &str) -> Vec<String> {
    let card = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).expect("the card shows");
    let inside = |r: [f32; 4]| r[1] >= card.rect[1] && r[1] + r[3] <= card.rect[1] + card.rect[3] + 0.5;
    rt.elements().into_iter().filter(|e| inside(e.rect)).filter_map(|e| e.label).collect()
}

#[test]
fn a_message_sent_today_counts_on_today() {
    let state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
    let mut rt = Runtime::new(state, app::view, (1200.0, 1400.0), Env::new(true, 1.0));
    rt.update(|s, _| s.set_today(Some(Day::from_ymd(2026, 12, 9))));
    settle(&mut rt);
    rt.update(|s, _| s.open_settings());
    settle(&mut rt);
    assert!(rt.find(keys::USAGE_BY_DAY).is_none(), "nothing used yet: no usage section");

    rt.update(|s, _| {
        s.screen = krampsta_ui::state::Screen::Chat;
        s.set_draft("Where is the config loaded?");
        s.send().unwrap();
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.state.current().is_some_and(|s| s.status.is_running()) {
        assert!(Instant::now() < deadline, "the agent never finished");
        rt.update_if(|s, _| s.pump());
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    rt.update(|s, _| s.open_settings());
    settle(&mut rt);

    let used = rt.state.current().unwrap().usage;
    assert!(!used.is_empty());
    let today = format!("Today: {} input tokens, {} output; no cost", used.input, used.output);
    assert!(labels_in(&rt, keys::USAGE_BY_DAY).contains(&today), "{:?}", labels_in(&rt, keys::USAGE_BY_DAY));
    assert_eq!(rt.state.usage_by_project().len(), 1);
    assert!(rt.find(keys::USAGE_BY_PROJECT).is_some());
}
