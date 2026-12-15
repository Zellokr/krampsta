//! A loaded skill's guide, read inside Krampsta: its `SKILL.md` drawn as Markdown in the Skills
//! view of the right panel, in place of the list, with a back arrow (`views/skills.rs`). Opened
//! from that list or from the menu beside the composer; each session keeps the one it opened
//! (`Loaded::guide`). The text comes from `Toolbox::read_doc` of the session's workspace, off the
//! UI thread, and lands in `pump`; a link in it opens what it points at, from the guide's folder.

use std::path::PathBuf;
use std::sync::Arc;

use krampsta_agent::DocAnswer;
use krampsta_core::SessionId;
use rune::Tx;

use crate::files::Inspector;
use crate::md_media::{is_web, project_file};
use crate::state::KrampstaApp;

/// A guide open in a session's Skills view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenGuide {
    /// Its skill's name (`changelog`).
    pub name: String,
    /// The guide, as the agent read it.
    pub path: String,
    pub text: GuideText,
}

/// The text of the guide open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuideText {
    /// Asked for with this number; the answer to another is stale.
    Reading {
        ask: u64,
    },
    Ready(Arc<str>),
    Failed(String),
}

impl KrampstaApp {
    /// The guide `session`'s Skills view shows, if any.
    pub fn guide(&self, session: SessionId) -> Option<&OpenGuide> {
        self.views.get(&session).and_then(|v| v.skills.guide.as_ref())
    }

    /// Shows the guide `path` of skill `name`, which `session`'s agent read, in the Skills view,
    /// and reads it. The session comes on screen for it; from a card, the "Agents" view stays.
    pub fn open_guide(&mut self, session: SessionId, name: &str, path: &str) {
        let ask = self.next_ask();
        let tools = self.tools_for(self.root_of(session).as_deref());
        let text = match self.agent.read_doc(tools, ask, path.to_owned()) {
            Ok(()) => GuideText::Reading { ask },
            Err(e) => GuideText::Failed(e.to_string()),
        };
        self.view_mut(session).skills.guide = Some(OpenGuide { name: name.to_owned(), path: path.to_owned(), text });
        if self.selected != session {
            let center = self.center;
            self.focus_session(session);
            self.center = center;
        }
        self.show_inspector(Inspector::Skills);
    }

    /// Back from the selected session's guide to its list of skills.
    pub fn close_guide(&mut self) {
        let session = self.selected;
        self.view_mut(session).skills.guide = None;
    }

    /// Lands the text a guide waits for, in whichever session opened it. True if one did.
    pub(crate) fn land_guide(&mut self, answers: Vec<DocAnswer>) -> bool {
        let mut landed = false;
        for answer in answers {
            let waiting = self.views.values_mut().filter_map(|v| v.skills.guide.as_mut());
            let Some(guide) = waiting.into_iter().find(|g| g.text == GuideText::Reading { ask: answer.ask }) else {
                continue;
            };
            guide.text = match answer.result {
                Ok(read) => GuideText::Ready(read),
                Err(why) => GuideText::Failed(why),
            };
            landed = true;
        }
        landed
    }

    /// The folder of the selected session's guide, on disk: where its links and images start.
    fn guide_folder(&self) -> Option<PathBuf> {
        let guide = self.guide(self.selected)?;
        let root = self.root_of(self.selected).or_else(|| self.project.as_ref().map(|p| p.root.clone()))?;
        let file = project_file(&root, &guide.path)?;
        Some(file.parent()?.to_path_buf())
    }

    /// A link pressed in the guide on screen: a web address in the browser, a file of the
    /// project (relative to the guide's folder) with the system's application; `#anchor` nowhere.
    pub fn follow_guide_link(&mut self, url: &str, tx: &mut Tx) {
        let Some(folder) = self.guide_folder() else { return };
        let (session, url) = (self.selected, url.trim());
        if url.starts_with('#') {
            return;
        }
        if is_web(url) {
            self.open_link(session, url, tx);
            return;
        }
        let Some(file) = project_file(&folder, url) else {
            self.notice = Some(format!("Only web links and files of the project open: {url}"));
            return;
        };
        self.open_project_file(session, &file.to_string_lossy());
    }

    /// What the guide on screen shows for an image's source: a picture beside it (in its folder
    /// or below), or nothing (the alt text).
    pub fn guide_images(&self) -> Option<impl Fn(&str) -> Option<rune::Image> + 'static> {
        self.images_under(self.guide_folder()?)
    }
}

/// A guide split at its front matter (the `---` block with `name:` and `description:`, which
/// Markdown would draw as a heading): its description, if it says one, and the rest.
pub fn split_front_matter(md: &str) -> (Option<&str>, &str) {
    let Some(rest) = md.strip_prefix("---").and_then(|r| r.strip_prefix('\n').or_else(|| r.strip_prefix("\r\n")))
    else {
        return (None, md);
    };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            let header = &rest[..at];
            let description = header
                .lines()
                .find_map(|l| l.strip_prefix("description:"))
                .map(|d| d.trim().trim_matches(['"', '\'']))
                .filter(|d| !d.is_empty());
            return (description, rest[at + line.len()..].trim_start());
        }
        at += line.len();
    }
    (None, md)
}

/// A skill's guide, as the `guide` scene shows it.
const SAMPLE: &str = r#"---
name: snapshots
description: Regenerate the UI stills and look at the ones that changed.
---

# Snapshots

Run this after any change to a view, a component or the theme.

1. Render every scene: `bash scripts/snapshots.sh`.
2. Open **each still it lists as changed** and look at it whole.
3. A still you didn't expect to change is a regression: find out why.

| Size | When |
| --- | --- |
| 1200×800 | Always |
| 800×560 | After a layout change |

See [the scene list](scenes.md) for what each one shows.
"#;

/// The `guide` scene: the Skills view (`skills`) showing the guide of its first skill.
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::skills::scene(s);
    let session = s.selected;
    let Some(skill) = s.loaded_skills(session).first() else { return };
    let (name, path) = (skill.name.clone(), skill.path.clone());
    s.view_mut(session).skills.guide = Some(OpenGuide { name, path, text: GuideText::Ready(Arc::from(SAMPLE)) });
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};

    use super::*;

    #[test]
    fn the_front_matter_gives_the_description_and_is_left_out() {
        let md = "---\r\nname: a\r\ndescription: \"Does a thing.\"\r\n---\r\n\r\n# A\n";
        assert_eq!(split_front_matter(md), (Some("Does a thing."), "# A\n"));
        assert_eq!(split_front_matter("---\nname: a\n---\n# A"), (None, "# A"));
        assert_eq!(split_front_matter("# A\n---\n"), (None, "# A\n---\n"), "no front matter");
        assert_eq!(split_front_matter("---\nname: a\n"), (None, "---\nname: a\n"), "never closed");
    }

    #[test]
    fn a_guide_shows_in_the_skills_view_and_only_its_answer_lands() {
        let mut s = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let session = s.selected;
        s.open_guide(session, "changelog", ".agents/skills/changelog/SKILL.md");
        assert_eq!(s.inspector, Inspector::Skills);
        let Some(OpenGuide { text: GuideText::Reading { ask }, .. }) = s.guide(session).cloned() else {
            panic!("it reads the guide: {:?}", s.guide(session))
        };
        let answer = |ask, result| DocAnswer { ask, path: ".agents/skills/changelog/SKILL.md".into(), result };
        assert!(!s.land_guide(vec![answer(ask + 9, Ok(Arc::from("# Old")))]), "another ask");
        assert!(s.land_guide(vec![answer(ask, Ok(Arc::from("# Changelog")))]));
        assert!(matches!(&s.guide(session).unwrap().text, GuideText::Ready(t) if &**t == "# Changelog"));
        s.close_guide();
        assert_eq!(s.guide(session), None, "back to the list");
        assert!(!s.land_guide(vec![answer(ask, Ok(Arc::from("# Late")))]), "nothing open");
    }
}
