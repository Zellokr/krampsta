#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Adding a skill from GitHub, as a person would: the Docs view lists the project's skills,
//! "Add from GitHub…" asks for a URL, the fetched skill shows whole, and only "Add skill" writes
//! it. A failed fetch says why and keeps the URL.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use krampsta_agent::{Call, FetchedSkill, SkillFile, SkillRef, ToolOutput, ToolSpec, Toolbox};
use krampsta_ui::files::Inspector;
use krampsta_ui::skills::Step;
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Ime, Runtime};

/// A project whose skills are those it was given, which fetches one skill and records installs.
#[derive(Default)]
struct Project {
    installed: Mutex<Vec<FetchedSkill>>,
}

fn fetched() -> FetchedSkill {
    FetchedSkill {
        name: "changelog".into(),
        description: "Write the changelog entry.".into(),
        source: "https://github.com/acme/skills/tree/main/changelog".into(),
        dir: ".agents/skills/changelog".into(),
        files: vec![
            SkillFile { path: "SKILL.md".into(), text: "---\nname: changelog\n---\nGroup the commits.".into() },
            SkillFile { path: "notes.md".into(), text: "Second file's text".into() },
        ],
        skipped: Vec::new(),
    }
}

impl Toolbox for Project {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::from([])
    }
    fn run(&self, _: &str, _: &str, _: &Call<'_>) -> Result<ToolOutput, String> {
        Err("no tools".into())
    }
    fn skills(&self) -> Arc<[SkillRef]> {
        let installed = self.installed.lock().unwrap();
        installed
            .iter()
            .map(|s| SkillRef {
                name: s.name.clone(),
                description: s.description.clone(),
                path: format!("{}/SKILL.md", s.dir),
            })
            .collect()
    }
    fn fetch_skill(&self, url: &str) -> Result<FetchedSkill, String> {
        if url.ends_with("/changelog") { Ok(fetched()) } else { Err(format!("`{url}` holds no SKILL.md")) }
    }
    fn install_skill(&self, skill: &FetchedSkill) -> Result<(), String> {
        self.installed.lock().unwrap().push(skill.clone());
        Ok(())
    }
}

fn runtime() -> (Runtime<KrampstaApp>, Arc<Project>) {
    let project = Arc::new(Project::default());
    // The `docs` scene lists a project's documents; its tools are these.
    let spec = krampsta_ui::spec();
    let (_, docs) = spec.scenes.iter().find(|(n, _)| *n == "docs").unwrap();
    let mut state = (spec.init)();
    docs(&mut state);
    let state = state.with_tools(project.clone());
    assert_eq!(state.inspector, Inspector::Docs);
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    (rt, project)
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// Runs `poll` until the dialog stops waiting on the tools.
fn wait(rt: &mut Runtime<KrampstaApp>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while matches!(rt.state.add_skill.step, Step::Fetching { .. } | Step::Installing { .. }) {
        assert!(Instant::now() < deadline, "the tools never answered");
        rt.update(|s, _| {
            s.pump();
        });
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(rt);
}

fn text_of(rt: &Runtime<KrampstaApp>, key: &str) -> String {
    let found = rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text.clone());
    found.unwrap_or_else(|| panic!("no text keyed {key}"))
}

fn fetch(rt: &mut Runtime<KrampstaApp>, url: &str) {
    click(rt, keys::SKILL_URL);
    rt.ime(Ime::Commit(url.into()));
    settle(rt);
    click(rt, keys::SKILL_FETCH);
    wait(rt);
}

#[test]
fn a_skill_is_read_whole_before_it_is_added_and_then_listed() {
    let (mut rt, project) = runtime();
    assert!(rt.find(keys::SKILLS).is_some(), "the Docs view lists the skills");
    assert!(rt.find(&keys::skill_row("changelog")).is_none());
    click(&mut rt, keys::SKILLS_ADD);
    assert!(matches!(rt.state.add_skill.step, Step::Asking { .. }), "{:?}", rt.state.add_skill.step);
    assert!(rt.find(&format!("{}-dialog", keys::SKILL_DIALOG)).is_some());

    fetch(&mut rt, "https://github.com/acme/skills/tree/main/changelog");
    assert!(matches!(rt.state.add_skill.step, Step::Review { file: 0, .. }));
    assert!(project.installed.lock().unwrap().is_empty(), "fetching writes nothing");
    assert!(text_of(&rt, keys::SKILL_TEXT).contains("Group the commits."));
    click(&mut rt, &keys::skill_file(1));
    assert_eq!(text_of(&rt, keys::SKILL_TEXT), "Second file's text");

    click(&mut rt, keys::SKILL_INSTALL);
    wait(&mut rt);
    assert_eq!(rt.state.add_skill.step, Step::Closed);
    assert_eq!(project.installed.lock().unwrap().as_slice(), [fetched()]);
    assert!(rt.state.notice.as_deref().unwrap().contains("/changelog"));
    assert!(rt.find(&keys::skill_row("changelog")).is_some(), "the new skill is listed");
}

#[test]
fn a_failed_fetch_says_why_and_cancel_writes_nothing() {
    let (mut rt, project) = runtime();
    click(&mut rt, keys::SKILLS_ADD);
    fetch(&mut rt, "https://github.com/acme/skills");
    assert!(text_of(&rt, keys::SKILL_ERROR).ends_with("holds no SKILL.md"));
    assert_eq!(rt.state.add_skill.url.text, "https://github.com/acme/skills", "the URL stays to fix");

    click(&mut rt, keys::SKILL_URL);
    rt.ime(Ime::Commit("/changelog".into()));
    settle(&mut rt);
    click(&mut rt, keys::SKILL_FETCH);
    wait(&mut rt);
    click(&mut rt, keys::SKILL_CANCEL);
    assert_eq!(rt.state.add_skill.step, Step::Closed);
    assert!(rt.find(&format!("{}-dialog", keys::SKILL_DIALOG)).is_none());
    assert!(project.installed.lock().unwrap().is_empty());
}
