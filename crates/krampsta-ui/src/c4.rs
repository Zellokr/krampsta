//! "Generate C4 architecture" in the Docs view: a new session in which the agent writes, or
//! brings up to date, the repository's C4 document ([`DOC`]) with Mermaid diagrams. The agent
//! follows the project's own C4 skill when it has one (a skill whose name says "c4"), else
//! Krampsta's ([`GUIDE`], sent after the request). The document is proposed like any edit: it
//! waits in the Changes panel, and once accepted the Docs view draws it.

use krampsta_agent::SkillRef;

use crate::state::{KrampstaApp, Source};

/// Where the C4 document lives in the project.
pub const DOC: &str = "docs/architecture-c4.md";
/// Krampsta's own C4 skill, for a project with none.
pub const GUIDE: &str = include_str!("c4_skill.md");

/// What the new session asks: write or update [`DOC`], with the project's `skill` or Krampsta's.
pub fn prompt(skill: Option<&SkillRef>, exists: bool) -> String {
    let ask = if exists {
        format!("Update the C4 architecture document `{DOC}` so it matches the code as it is now.")
    } else {
        format!("Write the repository's C4 architecture document at `{DOC}`.")
    };
    match skill {
        Some(skill) => format!("{ask} Use the {} skill ({}).", skill.name, skill.path),
        // The request first: a long message folds after its first lines.
        None => format!("{ask} Follow this guide.\n\n{GUIDE}"),
    }
}

impl KrampstaApp {
    /// The project's own C4 skill: the first whose name says "c4".
    pub fn c4_skill(&self) -> Option<SkillRef> {
        let skills = self.tools.as_ref()?.skills();
        skills.iter().find(|s| s.name.to_lowercase().contains("c4")).cloned()
    }

    /// Whether the project already has the C4 document.
    pub fn has_c4(&self) -> bool {
        self.files.paths.iter().any(|p| p == DOC)
    }

    /// Opens a session in the project on screen and asks its agent for the C4 document.
    pub fn write_c4(&mut self) {
        if self.project.is_none() {
            self.notice = Some("Open a project folder to write its C4 architecture.".to_owned());
            return;
        }
        let text = prompt(self.c4_skill().as_ref(), self.has_c4());
        let id = self.new_session();
        if let Err(e) = self.start_run(id, &text, Source::Queue) {
            self.notice = Some(e.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_names_the_document_and_the_skill_it_follows() {
        let skill =
            SkillRef { name: "c4-model".into(), description: String::new(), path: ".agents/skills/c4/SKILL.md".into() };
        assert_eq!(
            prompt(Some(&skill), false),
            "Write the repository's C4 architecture document at `docs/architecture-c4.md`. \
             Use the c4-model skill (.agents/skills/c4/SKILL.md)."
        );
        let own = prompt(None, true);
        assert!(own.starts_with("Update the C4 architecture document `docs/architecture-c4.md`"), "{own}");
        assert!(own.ends_with(GUIDE), "with no skill of the project's, Krampsta's guide goes along");
        for level in ["C4Context", "C4Container", "C4Component"] {
            assert!(GUIDE.contains(level), "{level}");
        }
    }
}
