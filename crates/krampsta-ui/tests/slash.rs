#![allow(clippy::unwrap_used, clippy::expect_used)]

//! `/` in the composer: the list of commands and skills over it, picked with the keyboard.

use std::sync::Arc;
use std::time::{Duration, Instant};

use krampsta_agent::{Call, MockCatalog, MockConfig, SkillRef, ToolOutput, ToolSpec, Toolbox};
use krampsta_ui::files::Inspector;
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};

/// A project with one skill and no tools.
struct OneSkill;

impl Toolbox for OneSkill {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::from([])
    }
    fn run(&self, _: &str, _: &str, _: &Call<'_>) -> Result<ToolOutput, String> {
        Err("no tools".into())
    }
    fn skills(&self) -> Arc<[SkillRef]> {
        Arc::from([SkillRef {
            name: "snapshots".into(),
            description: "Regenerate the stills".into(),
            path: ".agents/skills/snapshots/SKILL.md".into(),
        }])
    }
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn typed(text: &str) -> Runtime<KrampstaApp> {
    let mut state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_tools(Arc::new(OneSkill));
    state.new_session();
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    let (x, y) = rt.find(keys::COMPOSER).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    rt.ime(Ime::Commit(text.into()));
    settle(&mut rt);
    rt
}

fn press(rt: &mut Runtime<KrampstaApp>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

fn list_shows(rt: &Runtime<KrampstaApp>) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(keys::SLASH) && !e.exiting)
}

#[test]
fn enter_runs_the_command_and_empties_the_draft() {
    let mut rt = typed("/show-g");
    assert!(list_shows(&rt), "a slash that starts the draft opens the list");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.inspector, Inspector::Git, "/show-git ran");
    assert_eq!(rt.state.draft().text, "", "and nothing was sent or left");
    assert!(rt.state.current().unwrap().messages.is_empty());
}

#[test]
fn a_skill_puts_a_line_asking_for_it_in_the_draft() {
    let mut rt = typed("/snap");
    press(&mut rt, Key::Tab);
    assert_eq!(rt.state.draft().text, "Use the snapshots skill (.agents/skills/snapshots/SKILL.md): ");
    assert!(!list_shows(&rt));
}

#[test]
fn text_that_matches_nothing_is_sent_as_it_is() {
    let mut rt = typed("/fail");
    assert!(!list_shows(&rt), "no command or skill is called that");
    press(&mut rt, Key::Enter);
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.state.current().unwrap().status.is_running() {
        assert!(Instant::now() < deadline, "the run never ended");
        rt.update_if(|s, _| s.pump());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(rt.state.current().unwrap().messages[0].content, "/fail", "sent to the agent");
}

#[test]
fn escape_closes_the_list_for_that_draft() {
    let mut rt = typed("/s");
    press(&mut rt, Key::Escape);
    assert!(!list_shows(&rt));
    rt.ime(Ime::Commit("e".into()));
    settle(&mut rt);
    assert!(!list_shows(&rt), "typing on doesn't bring it back");
}
