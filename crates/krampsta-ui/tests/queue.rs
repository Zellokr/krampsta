#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Writing while the agent works, as a person would: Enter on a running session queues the
//! message above the composer, its × takes it out, and Escape twice stops the run (a second
//! Escape after the window has passed only arms it again).

use std::sync::Arc;
use std::time::{Duration, Instant};

use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_core::AgentStatus;
use krampsta_ui::queue::{RUNNING_HINT, STOP_HINT, STOP_WINDOW};
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};

const FRAME: f64 = 1.0 / 60.0;

/// A run that thinks long enough to be queued on and stopped.
fn runtime() -> Runtime<KrampstaApp> {
    let config = MockConfig { think: Duration::from_secs(30), ..MockConfig::instant() };
    let mut state = KrampstaApp::new(Arc::new(MockCatalog::new(config)));
    state.new_session();
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..30 {
        rt.frame(FRAME);
    }
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn type_and_enter(rt: &mut Runtime<KrampstaApp>, text: &str) {
    rt.ime(Ime::Commit(text.into()));
    rt.frame(FRAME);
    press(rt, Key::Enter);
}

fn press(rt: &mut Runtime<KrampstaApp>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(FRAME);
}

fn has(rt: &Runtime<KrampstaApp>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn shows(rt: &Runtime<KrampstaApp>, needle: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(needle)))
}

fn status(rt: &Runtime<KrampstaApp>) -> AgentStatus {
    rt.state.current().map(|s| s.status.clone()).unwrap()
}

fn pump_until_stopped(rt: &mut Runtime<KrampstaApp>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while status(rt).is_running() {
        assert!(Instant::now() < deadline, "the run never stopped");
        rt.update_if(|s, _| s.pump());
        rt.frame(FRAME);
        std::thread::sleep(Duration::from_millis(2));
    }
    settle(rt);
}

#[test]
fn enter_queues_while_running_and_the_cross_takes_a_message_out() {
    let mut rt = runtime();
    click(&mut rt, keys::COMPOSER);
    type_and_enter(&mut rt, "Find where the configuration is loaded");
    assert!(status(&rt).is_running());
    assert!(shows(&rt, RUNNING_HINT), "the hint says what Enter and Escape do now");

    type_and_enter(&mut rt, "Then add a test");
    type_and_enter(&mut rt, "And update the README");
    settle(&mut rt);
    let id = rt.state.selected;
    assert_eq!(rt.state.queued(id), ["Then add a test", "And update the README"]);
    assert!(has(&rt, &keys::queued(0)) && has(&rt, &keys::queued(1)), "both show above the field");
    assert!(rt.state.draft().text.is_empty());
    assert_eq!(rt.state.notice, None, "no 'already running' error");

    click(&mut rt, &keys::queued_remove(0));
    assert_eq!(rt.state.queued(id), ["And update the README"]);
    assert!(!has(&rt, &keys::queued(1)));
    assert!(rt.state.cancel());
}

#[test]
fn escape_twice_stops_the_run_and_gives_the_queue_back() {
    let mut rt = runtime();
    click(&mut rt, keys::COMPOSER);
    type_and_enter(&mut rt, "Find where the configuration is loaded");
    type_and_enter(&mut rt, "Then add a test");

    press(&mut rt, Key::Escape);
    assert!(rt.state.stop_armed(rt.state.selected));
    assert!(shows(&rt, STOP_HINT), "the first Escape only says what the second does");
    assert!(status(&rt).is_running());

    press(&mut rt, Key::Escape);
    pump_until_stopped(&mut rt);
    assert_eq!(status(&rt), AgentStatus::Cancelled);
    assert_eq!(rt.state.draft().text, "Then add a test", "the queue is back in the composer, unsent");
    assert!(!shows(&rt, STOP_HINT));
}

#[test]
fn a_second_escape_after_the_window_only_arms_the_stop_again() {
    let mut rt = runtime();
    click(&mut rt, keys::COMPOSER);
    type_and_enter(&mut rt, "Find where the configuration is loaded");

    press(&mut rt, Key::Escape);
    let frames = (STOP_WINDOW / FRAME).ceil() as usize + 6;
    for _ in 0..frames {
        rt.frame(FRAME);
    }
    press(&mut rt, Key::Escape);
    assert!(status(&rt).is_running(), "too late: this Escape starts over");
    assert!(rt.state.stop_armed(rt.state.selected));

    // Any other key in between starts over too.
    rt.ime(Ime::Commit("x".into()));
    press(&mut rt, Key::Left);
    assert!(!rt.state.stop_armed(rt.state.selected));
    press(&mut rt, Key::Escape);
    assert!(status(&rt).is_running());
    assert!(rt.state.cancel());
}
