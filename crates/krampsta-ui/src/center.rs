//! What fills the middle of the window: the conversation, the "Agents" view or the repository
//! map. The side panes stay whichever it is.

use crate::state::KrampstaApp;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Center {
    /// The selected session's conversation (and its split).
    #[default]
    Conversation,
    /// Every agent at work, a card each (`views/agents.rs`).
    Agents,
    /// The project's files as rectangles by size (`views/repo_map.rs`).
    Map,
}

impl KrampstaApp {
    /// Whether the "Agents" view is on screen.
    pub fn agents_shown(&self) -> bool {
        self.center == Center::Agents
    }

    /// Shows `view` in the middle, or the conversation again if it already is.
    pub fn toggle_center(&mut self, view: Center) {
        self.center = if self.center == view { Center::Conversation } else { view };
    }
}
