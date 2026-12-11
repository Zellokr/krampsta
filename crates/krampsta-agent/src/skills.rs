//! A skill fetched from the web to add to a project (`Toolbox::fetch_skill`), shown whole to the
//! person before `Toolbox::install_skill` writes it. A skill is text the agent follows: nothing in
//! it runs when it is fetched or installed, and its commands still ask as any other.

/// A skill as it came, not yet written anywhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchedSkill {
    /// From its `SKILL.md` header, or its folder's name.
    pub name: String,
    pub description: String,
    /// Where it came from, as the person can open it (`https://github.com/…/tree/main/skills/x`).
    pub source: String,
    /// The project folder it would go in (`.agents/skills/x`).
    pub dir: String,
    /// Its text files, `SKILL.md` first, by their path inside the skill's folder.
    pub files: Vec<SkillFile>,
    /// Files it holds that won't be installed, and why (a binary, too large).
    pub skipped: Vec<(String, String)>,
}

/// One file of a [`FetchedSkill`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillFile {
    /// Relative to the skill's folder, with `/` (`SKILL.md`, `scripts/check.sh`).
    pub path: String,
    pub text: String,
}

impl FetchedSkill {
    /// Every installed byte, for the review's summary.
    pub fn size(&self) -> usize {
        self.files.iter().map(|f| f.text.len()).sum()
    }
}

/// What a step of adding a skill came to (`AgentHost::fetch_skill`, `install_skill`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkillStep {
    /// Fetched, to review.
    Fetched(FetchedSkill),
    /// Written in the project, under this folder.
    Installed { name: String, dir: String },
}
