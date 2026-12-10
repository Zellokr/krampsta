#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A real shell in a real pseudo-terminal: what is typed runs, and the screen shows it.

use std::time::{Duration, Instant};

use krampsta_agent::{TermKey, TermPoint, TermScreen, TermSelect, Terminals};
use krampsta_terminal::Shells;

fn text(screen: &TermScreen) -> String {
    screen.lines.iter().map(|line| line.iter().map(|r| r.text.as_str()).collect::<String>() + "\n").collect()
}

/// Waits until the screen of `id` holds `wanted`.
fn wait_for(shells: &Shells, id: u64, wanted: &str) -> TermScreen {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let screen = shells.screen(id).expect("the shell is open");
        if text(&screen).contains(wanted) {
            return (*screen).clone();
        }
        assert!(Instant::now() < deadline, "never showed {wanted:?}; the screen:\n{}", text(&screen));
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_shell_runs_what_is_typed_in_its_folder_and_resizes() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("marker-krampsta.txt"), "").unwrap();
    let shells = Shells::new();
    let id = shells.open(folder.path(), 80, 24).unwrap();
    let before = shells.version();
    // The answer, not the echo of what was typed, holds "42".
    let sum = if cfg!(windows) { "echo hola-$(40+2)" } else { "echo hola-$((40+2))" };
    shells.key(id, TermKey::Text(sum.into()));
    shells.key(id, TermKey::Enter);
    let screen = wait_for(&shells, id, "hola-42");
    // The answer's own line (not the command's, which holds `$(`).
    let row = text(&screen).lines().position(|l| l.trim() == "hola-42").expect("the answer has a line") as u16;
    shells.select(id, TermPoint { row, col: 2, right: false }, TermSelect::Start { clicks: 3 });
    assert_eq!(shells.selection(id).map(|t| t.trim().to_owned()).as_deref(), Some("hola-42"));
    assert!(shells.screen(id).unwrap().lines[usize::from(row)].iter().all(|r| r.selected));
    shells.select(id, TermPoint { row, col: 0, right: false }, TermSelect::Start { clicks: 1 });
    shells.select(id, TermPoint { row, col: 3, right: true }, TermSelect::Extend);
    assert_eq!(shells.selection(id).as_deref(), Some("hola"));
    shells.clear_selection(id);
    assert_eq!(shells.selection(id), None);
    assert!(shells.version() > before);
    shells.key(id, TermKey::Text(if cfg!(windows) { "Get-ChildItem -Name" } else { "ls" }.into()));
    shells.key(id, TermKey::Enter);
    wait_for(&shells, id, "marker-krampsta.txt");
    shells.resize(id, 100, 30);
    let screen = shells.screen(id).unwrap();
    assert_eq!((screen.cols, screen.rows), (100, 30));
    shells.key(id, TermKey::Text("exit".into()));
    shells.key(id, TermKey::Enter);
    let deadline = Instant::now() + Duration::from_secs(20);
    while shells.screen(id).unwrap().ended.is_none() {
        assert!(Instant::now() < deadline, "the shell never ended");
        std::thread::sleep(Duration::from_millis(50));
    }
    shells.close(id);
    assert!(shells.screen(id).is_none());
}
