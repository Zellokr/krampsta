//! Adding a skill from GitHub to the project on screen, in a dialog: the person pastes a URL,
//! the tools fetch it off the UI thread (`Toolbox::fetch_skill`), the person reads every file,
//! and only then it is written (`Toolbox::install_skill`). The dialog opens from the Skills view
//! (`views/skills.rs`).

use krampsta_agent::{FetchedSkill, SkillAnswer, SkillStep};
use rune::TextEdit;

use crate::state::KrampstaApp;

/// The dialog: the URL typed, and where the adding stands.
#[derive(Debug, Default)]
pub struct AddSkill {
    pub url: TextEdit,
    pub step: Step,
}

/// Where adding a skill stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Step {
    /// No dialog.
    #[default]
    Closed,
    /// Asking for the URL; why the last one failed, if it did.
    Asking { error: Option<String> },
    /// The tools fetch it; `ask` tells its answer.
    Fetching { ask: u64 },
    /// Every file shown before anything is written: `file` is the one open.
    Review { skill: FetchedSkill, file: usize, error: Option<String> },
    /// Being written.
    Installing { skill: FetchedSkill, file: usize, ask: u64 },
}

impl KrampstaApp {
    /// Opens the dialog on an empty URL.
    pub fn open_add_skill(&mut self) {
        self.add_skill = AddSkill { url: TextEdit::new(""), step: Step::Asking { error: None } };
        self.add_skill.url.focused = true;
    }

    pub fn close_add_skill(&mut self) {
        self.add_skill.step = Step::Closed;
    }

    /// Fetches the skill the URL names, for the project on screen.
    pub fn fetch_skill(&mut self) {
        let url = self.add_skill.url.text.trim().to_owned();
        if url.is_empty() {
            self.add_skill.step = Step::Asking { error: Some("Paste the URL of a skill's folder on GitHub.".into()) };
            return;
        }
        let ask = self.next_ask();
        self.add_skill.step = match self.agent.fetch_skill(self.tools.clone(), ask, url) {
            Ok(()) => Step::Fetching { ask },
            Err(e) => Step::Asking { error: Some(e.to_string()) },
        };
    }

    /// Shows file `file` of the skill under review.
    pub fn show_skill_file(&mut self, index: usize) {
        if let Step::Review { skill, file, .. } = &mut self.add_skill.step
            && index < skill.files.len()
        {
            *file = index;
        }
    }

    /// Writes the reviewed skill in the project.
    pub fn install_skill(&mut self) {
        let Step::Review { skill, file, .. } = std::mem::take(&mut self.add_skill.step) else { return };
        let ask = self.next_ask();
        self.add_skill.step = match self.agent.install_skill(self.tools.clone(), ask, skill.clone()) {
            Ok(()) => Step::Installing { skill, file, ask },
            Err(e) => Step::Review { skill, file, error: Some(e.to_string()) },
        };
    }

    /// Lands the answer the dialog waits for. True if it did.
    pub(crate) fn land_skills(&mut self, answers: Vec<SkillAnswer>) -> bool {
        let waiting = match &self.add_skill.step {
            Step::Fetching { ask } | Step::Installing { ask, .. } => *ask,
            _ => return false,
        };
        let Some(answer) = answers.into_iter().rfind(|a| a.ask == waiting) else { return false };
        let step = std::mem::take(&mut self.add_skill.step);
        self.add_skill.step = match (step, answer.result) {
            (_, Ok(SkillStep::Fetched(skill))) => Step::Review { skill, file: 0, error: None },
            (_, Ok(SkillStep::Installed { name, dir })) => {
                self.notice = Some(format!("Added the {name} skill in {dir}: type /{name} to use it."));
                // The file tree shows its files.
                self.refresh_files();
                Step::Closed
            }
            (Step::Installing { skill, file, .. }, Err(why)) => Step::Review { skill, file, error: Some(why) },
            (_, Err(why)) => Step::Asking { error: Some(why) },
        };
        true
    }
}

/// For scenes: the project on screen offers two skills, and no tools.
pub(crate) fn sample_tools(s: &mut KrampstaApp) {
    use std::sync::Arc;

    use krampsta_agent::{Call, SkillRef, ToolOutput, ToolSpec, Toolbox};

    struct Skills;
    impl Toolbox for Skills {
        fn specs(&self) -> Arc<[ToolSpec]> {
            Arc::from([])
        }
        fn run(&self, _: &str, _: &str, _: &Call<'_>) -> Result<ToolOutput, String> {
            Err("no tools".into())
        }
        fn skills(&self) -> Arc<[SkillRef]> {
            let skill = |name: &str, description: &str| SkillRef {
                name: name.into(),
                description: description.into(),
                path: format!(".agents/skills/{name}/SKILL.md"),
            };
            Arc::from([
                skill("snapshots", "Regenerate the stills and review the ones that changed"),
                skill("ship-release", "Tag a release and write its notes"),
            ])
        }
    }
    let tools: Arc<dyn Toolbox> = Arc::new(Skills);
    s.tools = Some(tools.clone());
    s.loose_tools = Some(tools);
}

/// A skill as GitHub would give it, to review.
pub(crate) fn sample_skill() -> FetchedSkill {
    let guide = "---\nname: changelog\ndescription: Write the changelog entry for the changes since the last tag.\n---\n\n\
        # Changelog\n\n1. List the commits since the last tag: `git log --oneline $(git describe --tags --abbrev=0)..`\n\
        2. Group them as Added, Changed and Fixed, one line each, in the words a user would use.\n\
        3. Put the entry at the top of `CHANGELOG.md`, under the next version.\n\n\
        Check the result with `scripts/check.sh` before proposing it.\n";
    FetchedSkill {
        name: "changelog".into(),
        description: "Write the changelog entry for the changes since the last tag.".into(),
        source: "https://github.com/acme/skills/tree/main/changelog".into(),
        dir: ".agents/skills/changelog".into(),
        files: vec![
            krampsta_agent::SkillFile { path: "SKILL.md".into(), text: guide.into() },
            krampsta_agent::SkillFile {
                path: "scripts/check.sh".into(),
                text: "#!/bin/sh\n# The newest entry names a version.\nhead -n 5 CHANGELOG.md | grep -q '^## ' || exit 1\n".into(),
            },
        ],
        skipped: vec![("demo.gif".into(), "not text".into())],
    }
}

/// The `skills` scene: the Skills view with the three skills the selected session's agent read,
/// one in each state (`loaded-skills`, its menu closed).
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::loaded_skills::scene(s);
    let id = s.selected;
    s.view_mut(id).skills.open = false;
    s.inspector = crate::files::Inspector::Skills;
}

/// The `skill-url` scene: the dialog asking for a skill's URL, after one that failed.
pub(crate) fn scene_url(s: &mut KrampstaApp) {
    scene(s);
    s.open_add_skill();
    s.add_skill.url = TextEdit::new("https://github.com/acme/skills");
    s.add_skill.url.focused = true;
    let why = "the repository's root holds no SKILL.md; give the URL of one of its skills: changelog, release-notes";
    s.add_skill.step = Step::Asking { error: Some(why.into()) };
}

/// The `skill-review` scene: a fetched skill shown whole, before it is added.
pub(crate) fn scene_review(s: &mut KrampstaApp) {
    scene(s);
    s.open_add_skill();
    s.add_skill.step = Step::Review { skill: sample_skill(), file: 0, error: None };
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};

    use super::*;

    fn app() -> KrampstaApp {
        KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
    }

    #[test]
    fn only_the_answer_waited_for_lands() {
        let mut app = app();
        app.open_add_skill();
        app.add_skill.step = Step::Fetching { ask: 7 };
        let fetched = |ask| SkillAnswer { ask, result: Ok(SkillStep::Fetched(sample_skill())) };
        assert!(!app.land_skills(vec![fetched(6)]), "an older request");
        assert!(app.land_skills(vec![fetched(7)]));
        assert!(matches!(&app.add_skill.step, Step::Review { file: 0, error: None, .. }));
        app.close_add_skill();
        assert!(!app.land_skills(vec![fetched(7)]), "closed: nothing lands");
    }

    #[test]
    fn a_failed_install_goes_back_to_the_review_with_why() {
        let mut app = app();
        app.add_skill.step = Step::Installing { skill: sample_skill(), file: 1, ask: 3 };
        let failed = SkillAnswer { ask: 3, result: Err("the project already has `.agents/skills/changelog`".into()) };
        assert!(app.land_skills(vec![failed]));
        let Step::Review { file, error, .. } = &app.add_skill.step else { panic!("{:?}", app.add_skill.step) };
        assert_eq!(*file, 1, "the file shown stays");
        assert!(error.as_deref().unwrap().contains("already has"));
    }

    #[test]
    fn an_empty_url_asks_for_one_without_fetching() {
        let mut app = app();
        app.open_add_skill();
        app.fetch_skill();
        assert!(matches!(&app.add_skill.step, Step::Asking { error: Some(e) } if e.contains("Paste the URL")));
    }
}
