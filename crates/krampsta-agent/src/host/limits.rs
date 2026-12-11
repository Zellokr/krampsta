//! The host's side of a subscription's limits ([`EngineCatalog::limits`](crate::EngineCatalog::limits)):
//! looked up off the UI thread, back through [`AgentHost::drain_limits`].

use super::AgentHost;
use crate::limits::Limits;
use crate::{AgentError, BoxFuture};

/// The answer to [`AgentHost::fetch_limits`]: whose limits, and what they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitsAnswer {
    pub provider: String,
    pub limits: Result<Limits, AgentError>,
}

impl AgentHost {
    /// Resolves `lookup` (a catalog's limits) in the background; the answer arrives through
    /// [`drain_limits`](Self::drain_limits) and wakes the UI like a run event.
    pub fn fetch_limits(
        &mut self,
        provider: &str,
        lookup: BoxFuture<'static, Result<Limits, AgentError>>,
    ) -> Result<(), AgentError> {
        let (tx, notify, provider) = (self.limits_tx.clone(), self.notify.clone(), provider.to_owned());
        self.runtime()?.spawn(async move {
            let limits = lookup.await;
            if tx.send(LimitsAnswer { provider, limits }).is_ok() {
                notify();
            }
        });
        Ok(())
    }

    /// Takes every answer to [`fetch_limits`](Self::fetch_limits), without blocking.
    pub fn drain_limits(&mut self) -> Vec<LimitsAnswer> {
        self.limits_rx.try_iter().collect()
    }
}
