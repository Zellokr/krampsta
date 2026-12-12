//! What the window keeps for each session it shows, apart from the conversation itself: the
//! composer's unsent text and the reply being paced out. Kept per session, a draft survives
//! switching to another session and back, and sessions shown side by side stream on their own.

use std::collections::HashMap;

use krampsta_core::{MessageId, SessionId};
use rune::{TextEdit, Tx};
use rune_kit::ZoomPan;

use crate::components::diagram_open::{DiagramId, Start, first_view};
use crate::images::{DraftImage, MessageImage, SentImage};
use crate::pace::Pace;
use crate::state::KrampstaApp;

/// One session's view state.
/// A conversation that couldn't be summed up: why, and whether its oldest turns were left out of
/// what the model was sent (or it was sent whole, near the limit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotSummarized {
    pub why: String,
    pub trimmed: bool,
}

#[derive(Debug)]
pub struct SessionView {
    /// The composer's text.
    pub draft: TextEdit,
    /// The images attached to the draft, once read, in order (#1, #2…).
    pub(crate) attachments: Vec<DraftImage>,
    /// How many pasted or dropped images, and attached text files, are still being read.
    pub(crate) attaching: usize,
    /// The last draft sent with images, until its run ends.
    pub(crate) sent: Option<SentImage>,
    /// Its messages' images, in order, decoded off the UI thread (`images.rs`).
    pub(crate) images: HashMap<MessageId, Vec<MessageImage>>,
    /// Its streaming reply, while it comes out at a steady pace.
    pub(crate) pace: Option<Pace>,
    /// Messages written while it ran, sent when the run completes (`queue.rs`).
    pub(crate) queued: Vec<String>,
    /// Queued messages sent to the agent while it works, waiting for its next step to read them
    /// (`queue.rs`). Its run ending first puts them back at the head of the queue.
    pub(crate) steering: Vec<String>,
    /// When a first Escape asked to stop its run, waiting for the second (window clock).
    pub(crate) stop_armed: Option<f64>,
    /// How many prompts back ↑ took the composer (`recall.rs`), while it still holds that one.
    pub(crate) recall: Option<usize>,
    /// Its transcript is read more than a screen above the latest messages: the button that
    /// goes back down shows.
    pub(crate) far_up: bool,
    /// Long pastes folded into chips over the composer (`pastes.rs`), sent after its text.
    pub(crate) pasted: Vec<crate::pastes::Paste>,
    /// Where each diagram in its replies was moved and zoomed to (`diagram_open.rs`).
    pub(crate) diagrams: HashMap<DiagramId, ZoomPan>,
    /// The `@word` being typed in its composer and the files it matches (`mentions.rs`).
    pub(crate) mention: Option<crate::mentions::Mention>,
    /// The `@` whose list Escape closed (its offset), so it stays closed while typed on.
    pub(crate) mention_closed: Option<usize>,
    /// The `/word` that starts the draft and its matches (`slash.rs`).
    pub(crate) slash: Option<crate::slash::Slash>,
    /// Escape closed the `/` list: it stays closed until the draft no longer starts with `/`.
    pub(crate) slash_closed: bool,
    /// The files it changed, over its composer (`touched.rs`).
    pub(crate) touched: crate::touched::Touched,
    /// How much of the context its conversation takes (`context.rs`).
    pub(crate) context: crate::context::ContextUse,
    /// The context menu over the composer is open (`components/context_menu.rs`).
    pub(crate) context_open: bool,
    /// The skills its agent read, and whether their menu is open (`loaded_skills.rs`).
    pub(crate) skills: crate::loaded_skills::Loaded,
    /// Its timeline over the composer is open (`components/timeline.rs`).
    pub(crate) timeline_open: bool,
    /// What is typed on its card in the "Agents" view (`agents.rs`).
    pub(crate) card_draft: TextEdit,
    /// The agent's plan over the conversation, and whether its steps show (`plan_pill.rs`).
    pub(crate) plan: crate::plan_pill::PlanPill,
    /// The title the model is writing for it (`titles.rs`).
    pub(crate) titling: Option<crate::titles::Titling>,
    /// Why its conversation couldn't be summed up, from then until its next run starts
    /// (`AgentEvent::NotSummarized`).
    pub(crate) not_summarized: Option<NotSummarized>,
    /// Its long messages the user unfolded (`fold.rs`).
    pub(crate) unfolded: std::collections::HashSet<MessageId>,
}

impl Default for SessionView {
    fn default() -> Self {
        SessionView {
            draft: TextEdit::new(""),
            card_draft: TextEdit::new(""),
            attachments: Vec::new(),
            attaching: 0,
            sent: None,
            images: HashMap::new(),
            pace: None,
            queued: Vec::new(),
            steering: Vec::new(),
            stop_armed: None,
            recall: None,
            far_up: false,
            pasted: Vec::new(),
            diagrams: HashMap::new(),
            mention: None,
            mention_closed: None,
            slash: None,
            slash_closed: false,
            touched: crate::touched::Touched::default(),
            context: crate::context::ContextUse::default(),
            context_open: false,
            skills: crate::loaded_skills::Loaded::default(),
            timeline_open: false,
            plan: crate::plan_pill::PlanPill::default(),
            titling: None,
            unfolded: std::collections::HashSet::new(),
            not_summarized: None,
        }
    }
}

impl KrampstaApp {
    /// The composer's text in the selected session.
    pub fn draft(&self) -> &TextEdit {
        self.draft_of(self.selected)
    }

    /// The composer's text in `session` (empty until typed into).
    pub fn draft_of(&self, session: SessionId) -> &TextEdit {
        self.views.get(&session).map_or(&self.blank_draft, |v| &v.draft)
    }

    /// The composer's text in the selected session, to edit.
    pub fn draft_mut(&mut self) -> &mut TextEdit {
        let selected = self.selected;
        &mut self.view_mut(selected).draft
    }

    /// Replaces the selected session's composer text (tests, scenes).
    pub fn set_draft(&mut self, text: &str) {
        let draft = self.draft_mut();
        *draft = TextEdit::new(text);
        draft.focused = true;
    }

    pub(crate) fn view_mut(&mut self, session: SessionId) -> &mut SessionView {
        self.views.entry(session).or_default()
    }

    /// Why `session`'s conversation couldn't be summed up on its last run, if it couldn't.
    pub fn not_summarized(&self, session: SessionId) -> Option<&NotSummarized> {
        self.views.get(&session).and_then(|v| v.not_summarized.as_ref())
    }

    /// How a diagram in `session`'s replies was moved and zoomed, once it was.
    pub(crate) fn inline_diagram(&self, session: SessionId, id: DiagramId) -> Option<&ZoomPan> {
        self.views.get(&session).and_then(|v| v.diagrams.get(&id))
    }

    /// That view, made on the first gesture measured as its canvas is and held at the scale it
    /// first showed at (`start`).
    pub(crate) fn inline_diagram_mut(
        &mut self,
        session: SessionId,
        id: DiagramId,
        start: Start,
        tx: &mut Tx,
    ) -> &mut ZoomPan {
        self.view_mut(session).diagrams.entry(id).or_insert_with(|| first_view(start, Some(tx)))
    }

    /// That view for the canvas's own handlers, which every gesture reaches after
    /// [`Self::inline_diagram_mut`] made it.
    pub(crate) fn inline_diagram_lens(&mut self, session: SessionId, id: DiagramId, start: Start) -> &mut ZoomPan {
        self.view_mut(session).diagrams.entry(id).or_insert_with(|| first_view(start, None))
    }

    /// The scales of the selected session's diagrams that were moved (tests).
    pub fn inline_diagram_scales(&self) -> Vec<f32> {
        self.views.get(&self.selected).map(|v| v.diagrams.values().map(|z| z.scale()).collect()).unwrap_or_default()
    }

    /// The pans of the selected session's diagrams that were moved, in points (tests).
    pub fn inline_diagram_pans(&self) -> Vec<[f32; 2]> {
        self.views
            .get(&self.selected)
            .map(|v| v.diagrams.values().map(|z| z.resolved().1).collect())
            .unwrap_or_default()
    }

    pub(crate) fn pace_of(&self, session: SessionId) -> Option<Pace> {
        self.views.get(&session).and_then(|v| v.pace)
    }

    /// The sessions on screen now.
    pub(crate) fn visible_sessions(&self) -> Vec<SessionId> {
        match self.screen {
            crate::state::Screen::Chat => self.panes().into_iter().map(|(id, _)| id).collect(),
            crate::state::Screen::Settings => Vec::new(),
        }
    }

    /// Puts the caret in `session`'s composer and takes it out of every other.
    pub(crate) fn focus_composer(&mut self, session: SessionId) {
        for (id, view) in &mut self.views {
            view.draft.focused = *id == session;
        }
        self.view_mut(session).draft.focused = true;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};

    use super::*;

    #[test]
    fn a_draft_stays_with_its_session() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let first = app.selected;
        app.set_draft("half a thought");
        let second = app.new_session();
        assert_eq!(app.draft().text, "", "a new session starts blank");
        app.set_draft("another");
        app.select(first);
        assert_eq!(app.draft().text, "half a thought");
        assert!(app.draft().focused && !app.draft_of(second).focused, "the caret follows the selection");
    }
}
