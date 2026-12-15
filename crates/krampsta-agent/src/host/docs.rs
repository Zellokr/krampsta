//! The host's side of reading a guide (`Toolbox::read_doc`): a document read off the UI thread,
//! back through [`AgentHost::drain_docs`].

use std::sync::Arc;

use super::AgentHost;
use crate::{AgentError, Toolbox};

/// The answer to [`AgentHost::read_doc`]: which request it answers, the document, its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocAnswer {
    /// The number the caller gave the request (see [`crate::FileList::ask`]).
    pub ask: u64,
    pub path: String,
    pub result: Result<Arc<str>, String>,
}

impl AgentHost {
    /// Reads document `path` through `tools`, off the UI thread; the answer, tagged `ask`,
    /// arrives through [`drain_docs`](Self::drain_docs).
    pub fn read_doc(&mut self, tools: Option<Arc<dyn Toolbox>>, ask: u64, path: String) -> Result<(), AgentError> {
        let (tx, notify) = (self.docs_tx.clone(), self.notify.clone());
        let Some(tools) = tools else {
            if tx.send(DocAnswer { ask, path, result: Err("no project folder is open".into()) }).is_ok() {
                notify();
            }
            return Ok(());
        };
        self.runtime()?.spawn(async move {
            let asked = path.clone();
            let job = tokio::task::spawn_blocking(move || tools.read_doc(&asked).map(Arc::from));
            let result = job.await.unwrap_or_else(|e| Err(format!("reading the document stopped abnormally: {e}")));
            if tx.send(DocAnswer { ask, path, result }).is_ok() {
                notify();
            }
        });
        Ok(())
    }

    /// Takes every answer to [`read_doc`](Self::read_doc), without blocking.
    pub fn drain_docs(&mut self) -> Vec<DocAnswer> {
        self.docs_rx.try_iter().collect()
    }
}
