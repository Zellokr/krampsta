//! `/` at the start of the composer: a list over it of Krampsta's commands (the palette's, as
//! `/new-session`, plus `/compact` and `/fork` for the session) and of the skills the project offers
//! (`Toolbox::skills`), filtered by what follows the `/`. ↑/↓ move, Enter or Tab picks, Escape
//! closes it for that draft. A command runs and the `/word` goes; a skill puts a line asking the
//! agent to use it, with its guide's path, in place of the `/word`. Text that matches nothing
//! (`/fail` to the simulated agent) is sent as it is.
//!
//! The matches are worked out when the draft changes, never in `view`.

use krampsta_core::SessionId;
use rune::{Key, KeyEvent, TextEdit, Tx};

use crate::keymap::Command;
use crate::state::KrampstaApp;

/// How many matches the list shows.
pub const SHOWN: usize = 8;

/// What a row does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlashAction {
    Run(Command),
    /// Sums up the session's conversation now (`context.rs`).
    Compact,
    /// Opens a new session with a copy of this conversation (`fork.rs`).
    Fork,
    /// Asks the agent to use the skill whose guide is at this path.
    Skill {
        name: String,
        path: String,
    },
}

/// One row: its name as typed (`/new-session`), what it does, and what it says beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlashItem {
    pub name: String,
    pub detail: String,
    pub action: SlashAction,
}

/// The `/word` being typed and what it matches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Slash {
    /// What follows the `/`, up to the caret.
    pub query: String,
    pub matches: Vec<SlashItem>,
    /// The row Enter would pick.
    pub active: usize,
}

/// What follows a `/` that starts `text`, when the caret is still in that first word.
pub fn token(text: &str, caret: usize) -> Option<&str> {
    let before = text.get(..caret)?;
    let query = before.strip_prefix('/')?;
    (!query.contains(char::is_whitespace)).then_some(query)
}

/// A command's name as typed: its `keymap.json` id with dashes (`new_session` → `/new-session`).
pub fn command_name(command: Command) -> String {
    format!("/{}", command.name().replace('_', "-"))
}

/// How well `item` matches `query` (lower case): its name starting with it first, then its name
/// holding it, then its description; `None` is no match.
fn score(item: &SlashItem, query: &str) -> Option<u8> {
    let name = item.name.trim_start_matches('/').to_lowercase();
    if name.starts_with(query) {
        Some(0)
    } else if name.contains(query) {
        Some(1)
    } else if item.detail.to_lowercase().contains(query) {
        Some(2)
    } else {
        None
    }
}

/// The [`SHOWN`] items that match `query` best, in their own order at equal score.
pub fn rank(items: Vec<SlashItem>, query: &str) -> Vec<SlashItem> {
    let query = query.to_lowercase();
    let mut found: Vec<(u8, SlashItem)> = items.into_iter().filter_map(|i| score(&i, &query).map(|s| (s, i))).collect();
    found.sort_by_key(|(s, _)| *s);
    found.into_iter().take(SHOWN).map(|(_, i)| i).collect()
}

impl KrampstaApp {
    /// The `/word` open in `session`'s composer, if its list shows.
    pub fn slash(&self, session: SessionId) -> Option<&Slash> {
        self.views.get(&session)?.slash.as_ref()
    }

    /// Every command, then the session's, then its project's skills.
    fn slash_items(&self, session: SessionId) -> Vec<SlashItem> {
        let mut items: Vec<SlashItem> = vec![
            SlashItem {
                name: "/compact".into(),
                detail: "Sum up the conversation now, keeping the last turn".into(),
                action: SlashAction::Compact,
            },
            SlashItem {
                name: "/fork".into(),
                detail: "Continue this conversation in a new session, leaving this one as it is".into(),
                action: SlashAction::Fork,
            },
        ];
        items.extend(Command::ALL.into_iter().filter(|c| *c != Command::Palette).map(|c| SlashItem {
            name: command_name(c),
            detail: c.label().to_owned(),
            action: SlashAction::Run(c),
        }));
        if let Some(tools) = self.tools_for(self.root_of(session).as_deref()) {
            items.extend(tools.skills().iter().map(|skill| SlashItem {
                name: format!("/{}", skill.name),
                detail: skill.description.clone(),
                action: SlashAction::Skill { name: skill.name.clone(), path: skill.path.clone() },
            }));
        }
        items
    }

    /// The draft changed: works out the `/word` at its start and its matches.
    pub(crate) fn update_slash(&mut self, session: SessionId) {
        let found = self.views.get(&session).and_then(|view| {
            let (start, end) = view.draft.range();
            let query = (start == end).then(|| token(&view.draft.text, end)).flatten()?;
            (!view.slash_closed).then(|| query.to_owned())
        });
        let Some(query) = found else {
            if let Some(view) = self.views.get_mut(&session) {
                view.slash = None;
                // A new `/` (after clearing the draft) opens the list again.
                if !view.draft.text.starts_with('/') {
                    view.slash_closed = false;
                }
            }
            return;
        };
        let matches = rank(self.slash_items(session), &query);
        let view = self.view_mut(session);
        let active = match &view.slash {
            Some(s) if s.query == query => s.active.min(matches.len().saturating_sub(1)),
            _ => 0,
        };
        view.slash = (!matches.is_empty()).then_some(Slash { query, matches, active });
    }

    /// ↑/↓, Enter, Tab and Escape while the list shows. True if the key was the list's.
    pub(crate) fn slash_key(&mut self, session: SessionId, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let m = ev.mods;
        if m.shift || m.cmd || m.alt || m.ctrl || m.logo {
            return false;
        }
        let Some(slash) = self.views.get_mut(&session).and_then(|v| v.slash.as_mut()) else { return false };
        let count = slash.matches.len();
        match ev.key {
            Key::Up | Key::Down if count > 0 => {
                slash.active =
                    if ev.key == Key::Up { (slash.active + count - 1) % count } else { (slash.active + 1) % count };
                true
            }
            Key::Enter | Key::Tab if count > 0 => {
                let active = slash.active;
                self.pick_slash(session, active, tx);
                true
            }
            Key::Escape => {
                let view = self.view_mut(session);
                view.slash = None;
                view.slash_closed = true;
                true
            }
            _ => false,
        }
    }

    /// Picks the `index`th row: runs its command, or puts its skill in the draft.
    pub fn pick_slash(&mut self, session: SessionId, index: usize, tx: &mut Tx) {
        let Some(view) = self.views.get_mut(&session) else { return };
        let Some(item) = view.slash.take().and_then(|s| s.matches.into_iter().nth(index)) else { return };
        // The `/word` goes: everything up to the caret, the word being typed.
        let (_, caret) = view.draft.range();
        let rest = view.draft.text.get(caret..).unwrap_or_default().trim_start().to_owned();
        match item.action {
            SlashAction::Skill { name, path } => {
                let line = format!("Use the {name} skill ({path}): ");
                view.draft = TextEdit::new(format!("{line}{rest}"));
                view.draft.set_caret(line.len());
                self.focus_composer(session);
            }
            SlashAction::Compact => {
                view.draft = TextEdit::new(rest);
                self.focus_composer(session);
                self.compact_now(session);
            }
            SlashAction::Fork => {
                // What was typed after `/fork` goes to the new session's composer.
                view.draft = TextEdit::new("");
                self.fork_session(session, None, &rest);
            }
            SlashAction::Run(command) => {
                view.draft = TextEdit::new(rest);
                self.focus_composer(session);
                self.run_command(command, tx);
            }
        }
    }
}

/// The `slash` scene: `/s` typed in a new session's composer in a project with two skills, its
/// list open on the commands and skills that match.
pub(crate) fn scene(s: &mut KrampstaApp) {
    use std::sync::Arc;

    use krampsta_agent::{Call, SkillRef, ToolOutput, ToolSpec, Toolbox};

    /// A project that offers skills, and no tools.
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
    let id = s.new_session();
    let view = s.view_mut(id);
    view.draft = TextEdit::new("/s");
    view.draft.focused = true;
    s.update_slash(id);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, detail: &str) -> SlashItem {
        SlashItem { name: name.into(), detail: detail.into(), action: SlashAction::Compact }
    }

    #[test]
    fn only_a_slash_that_starts_the_draft_opens_the_list() {
        assert_eq!(token("/new", 4), Some("new"));
        assert_eq!(token("/", 1), Some(""));
        assert_eq!(token("/new session", 12), None, "past the first word");
        assert_eq!(token("see /new", 8), None, "not at the start");
        assert_eq!(command_name(Command::NewSession), "/new-session");
    }

    #[test]
    fn names_that_start_with_the_query_come_first() {
        let items =
            vec![item("/reopen", "Reopen the last closed"), item("/open-folder", "Open a folder"), item("/x", "open")];
        let names: Vec<String> = rank(items, "OPEN").into_iter().map(|i| i.name).collect();
        assert_eq!(names, ["/open-folder", "/reopen", "/x"]);
    }
}
