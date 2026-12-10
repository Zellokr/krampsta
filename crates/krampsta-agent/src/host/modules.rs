//! The host's side of the module graph (`Toolbox::module_graph`): read off the UI thread, back
//! through [`AgentHost::drain_modules`].

use std::sync::Arc;

use super::AgentHost;
use crate::{AgentError, ModuleGraph, Toolbox};

/// The answer to [`AgentHost::read_modules`]: which request it answers, and the graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModulesAnswer {
    /// The number the caller gave the request (see [`crate::FileList::ask`]).
    pub ask: u64,
    pub result: Result<ModuleGraph, String>,
}

impl AgentHost {
    /// Reads which project file uses which through `tools`, off the UI thread; the answer, tagged
    /// `ask`, arrives through [`drain_modules`](Self::drain_modules).
    pub fn read_modules(&mut self, tools: Option<Arc<dyn Toolbox>>, ask: u64) -> Result<(), AgentError> {
        let (tx, notify) = (self.modules_tx.clone(), self.notify.clone());
        let Some(tools) = tools else {
            if tx.send(ModulesAnswer { ask, result: Err("no project folder is open".into()) }).is_ok() {
                notify();
            }
            return Ok(());
        };
        self.runtime()?.spawn(async move {
            let job = tokio::task::spawn_blocking(move || tools.module_graph());
            let result = job.await.unwrap_or_else(|e| Err(format!("reading the modules stopped abnormally: {e}")));
            if tx.send(ModulesAnswer { ask, result }).is_ok() {
                notify();
            }
        });
        Ok(())
    }

    /// Takes every answer to [`read_modules`](Self::read_modules), without blocking.
    pub fn drain_modules(&mut self) -> Vec<ModulesAnswer> {
        self.modules_rx.try_iter().collect()
    }
}
