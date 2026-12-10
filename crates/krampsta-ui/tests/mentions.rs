#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Typing `@` in the composer offers the project's files: the arrows choose, Enter (or a click)
//! puts the path in place of the `@word` without sending, and Escape closes the list.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use krampsta_agent::{MockCatalog, MockConfig, OpenedProject, ProjectFiles, Toolbox};
use krampsta_ui::files::Listing;
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};

const FRAME: f64 = 1.0 / 60.0;

/// A project with a few files.
struct Files;

impl Toolbox for Files {
    fn specs(&self) -> Arc<[krampsta_agent::ToolSpec]> {
        Arc::from(Vec::new())
    }
    fn run(&self, _: &str, _: &str, _: &krampsta_agent::Call<'_>) -> Result<krampsta_agent::ToolOutput, String> {
        Err("no tools".into())
    }
    fn files(&self) -> Result<ProjectFiles, String> {
        let paths = ["Cargo.toml", "docs/manual.md", "src/lib.rs", "src/main.rs"];
        Ok(ProjectFiles { paths: paths.iter().map(|p| (*p).to_owned()).collect(), sizes: Vec::new(), truncated: false })
    }
}

/// A new session in the project, `typed` in its composer and the file list read.
fn typed(typed: &str) -> Runtime<KrampstaApp> {
    let mut state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
        .with_project(OpenedProject { root: PathBuf::from("/code/app"), tools: Arc::new(Files) });
    state.new_session();
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(FRAME);
    let (x, y) = rt.find(keys::COMPOSER).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
    rt.ime(Ime::Commit(typed.into()));
    rt.frame(FRAME);
    let deadline = Instant::now() + Duration::from_secs(5);
    while rt.state.files.listing != Listing::Ready {
        assert!(Instant::now() < deadline, "the files never came");
        rt.update(|s, _| {
            s.pump();
        });
        std::thread::sleep(Duration::from_millis(2));
    }
    settle(&mut rt);
    rt
}

/// Half a second: a closed overlay fades out before it leaves the tree.
fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..30 {
        rt.frame(FRAME);
    }
}

fn press(rt: &mut Runtime<KrampstaApp>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

fn list_shows(rt: &Runtime<KrampstaApp>) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(keys::MENTIONS) && e.visible[2] > 0.0 && e.visible[3] > 0.0)
}

#[test]
fn the_arrows_choose_and_enter_mentions_the_file_without_sending() {
    let mut rt = typed("Look at @ma");
    assert!(list_shows(&rt), "the list opens once the files are read");
    let selected = rt.state.selected;
    assert_eq!(rt.state.mention(selected).unwrap().matches, ["src/main.rs", "docs/manual.md"]);

    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    assert_eq!(rt.state.mention(selected).unwrap().active, 0, "↓ wraps around");
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.draft().text, "Look at src/main.rs ");
    assert!(!list_shows(&rt));
    assert!(rt.state.current().unwrap().messages.is_empty(), "Enter picked; it didn't send");
}

#[test]
fn a_click_mentions_and_escape_closes_the_list_for_that_at() {
    let mut rt = typed("@lib");
    let (x, y) = rt.find(&keys::mention(0)).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
    assert_eq!(rt.state.draft().text, "src/lib.rs ");

    let mut rt = typed("see @do");
    assert!(list_shows(&rt));
    press(&mut rt, Key::Escape);
    assert!(!list_shows(&rt));
    rt.ime(Ime::Commit("cs".into()));
    settle(&mut rt);
    assert!(!list_shows(&rt), "closed for that @ while typed on");
    rt.ime(Ime::Commit(" and @Car".into()));
    settle(&mut rt);
    assert!(list_shows(&rt), "a new @ opens it again");
    assert_eq!(rt.state.mention(rt.state.selected).unwrap().matches, ["Cargo.toml"]);
}
