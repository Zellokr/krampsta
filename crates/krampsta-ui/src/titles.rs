//! Titles the model writes: after a session's first message the engine it runs with is asked,
//! in a hidden request (`krampsta_agent::title`), for a few words saying what it is about. Until
//! the answer lands the session shows its first line; a name the user gave it meanwhile wins.

use std::path::PathBuf;

use krampsta_agent::TitleAnswer;
use krampsta_core::SessionId;

use crate::state::KrampstaApp;

/// A title being written for a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Titling {
    /// The title it had when asked: if it changes meanwhile (a rename), the answer is dropped.
    pub(crate) provisional: String,
    /// Where and with which model, to count its tokens there.
    pub(crate) project: Option<PathBuf>,
    pub(crate) provider: String,
    pub(crate) model: Option<String>,
}

impl KrampstaApp {
    /// Asks for `id`'s title, its conversation started with `first`. Only with a real model:
    /// the simulated agent would answer with its canned reply.
    pub(crate) fn ask_title(&mut self, id: SessionId, first: &str) {
        if self.agent.engine_name() == "mock" || first.trim().is_empty() {
            return;
        }
        let Some(provisional) = self.session(id).map(|s| s.title.clone()) else { return };
        let selection = self.engine.selection.clone();
        let project = self.root_of(id);
        // The run just started on the same runtime, so this only fails if that is gone, and
        // then the run says so: the first line stays as the title.
        let Ok(()) = self.agent.propose_title(id, first.to_owned()) else { return };
        self.view_mut(id).titling =
            Some(Titling { provisional, project, provider: selection.provider, model: selection.model });
    }

    /// `pump`: the titles that arrived. True when one changed on screen.
    pub(crate) fn land_titles(&mut self, answers: Vec<TitleAnswer>) -> bool {
        let mut changed = false;
        for TitleAnswer { session, result } in answers {
            let Some(asked) = self.views.get_mut(&session).and_then(|v| v.titling.take()) else { continue };
            let Ok((title, usage)) = result else { continue };
            self.count_side_usage(asked.project, asked.provider, asked.model, usage);
            let Some(s) = self.session_mut(session).filter(|s| s.title == asked.provisional) else { continue };
            if s.title != title {
                s.title = title;
                changed = true;
                self.persist(session);
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};
    use krampsta_core::Usage;

    use super::*;

    fn asked(app: &mut KrampstaApp, id: SessionId) {
        let provisional = app.session(id).unwrap().title.clone();
        app.view_mut(id).titling =
            Some(Titling { provisional, project: None, provider: "openai".into(), model: Some("gpt".into()) });
    }

    fn answer(session: SessionId, title: &str) -> TitleAnswer {
        TitleAnswer { session, result: Ok((title.into(), Usage { input: 40, output: 5 })) }
    }

    #[test]
    fn the_written_title_replaces_the_first_line_unless_renamed_meanwhile() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        app.new_session();
        let id = app.selected;
        app.session_mut(id).unwrap().title = "how do i add jitter to the retries in client.rs".into();
        asked(&mut app, id);
        assert!(app.land_titles(vec![answer(id, "Retry jitter in the client")]));
        assert_eq!(app.session(id).unwrap().title, "Retry jitter in the client");
        assert_eq!(app.side_usage.len(), 1, "its tokens count on the side");

        asked(&mut app, id);
        app.session_mut(id).unwrap().title = "My name".into();
        assert!(!app.land_titles(vec![answer(id, "Something else")]));
        assert_eq!(app.session(id).unwrap().title, "My name", "a rename wins");

        assert!(!app.land_titles(vec![answer(id, "Unasked")]), "nothing asked, nothing changes");
        asked(&mut app, id);
        let failed = TitleAnswer { session: id, result: Err("quota".into()) };
        assert!(!app.land_titles(vec![failed]));
        assert_eq!(app.session(id).unwrap().title, "My name");
    }

    #[test]
    fn the_simulated_agent_writes_no_title() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        app.new_session();
        let id = app.selected;
        app.ask_title(id, "hello");
        assert!(app.views.get(&id).is_none_or(|v| v.titling.is_none()));
    }
}
