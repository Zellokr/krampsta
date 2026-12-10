//! The host's side of a session's title (`crate::title`): the request, off the UI thread, and
//! its answer through [`AgentHost::drain_titles`].

use krampsta_core::{SessionId, Usage};

use super::AgentHost;
use crate::{AgentError, CancellationToken};

/// The answer to [`AgentHost::propose_title`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleAnswer {
    pub session: SessionId,
    /// The title and the tokens it took, or why there is none.
    pub result: Result<(String, Usage), String>,
}

impl AgentHost {
    /// Asks the engine runs start with now for a title for `session`, whose conversation starts
    /// with `first`. The answer arrives through [`drain_titles`](Self::drain_titles).
    pub fn propose_title(&mut self, session: SessionId, first: String) -> Result<(), AgentError> {
        let (tx, notify) = (self.titles_tx.clone(), self.notify.clone());
        let engine = self.engine.clone();
        let runtime = self.runtime()?;
        let handle = runtime.handle().clone();
        runtime.spawn(async move {
            let result = crate::title::propose(engine, &handle, &first, CancellationToken::new())
                .await
                .map_err(|e| e.to_string());
            if tx.send(TitleAnswer { session, result }).is_ok() {
                notify();
            }
        });
        Ok(())
    }

    /// Takes every answer to [`propose_title`](Self::propose_title), without blocking.
    pub fn drain_titles(&mut self) -> Vec<TitleAnswer> {
        self.titles_rx.try_iter().collect()
    }
}
