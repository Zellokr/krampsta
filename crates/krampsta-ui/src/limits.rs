//! A subscription's limits beside the model picker (ChatGPT's 5-hour and weekly windows):
//! asked for when its provider is chosen, after each run and when they grow old, off the UI
//! thread; they land through [`KrampstaApp::pump`].

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use krampsta_agent::LimitsAnswer;
use krampsta_agent::limits::Limits;

use crate::state::KrampstaApp;

/// How old limits may grow before they are asked for again, in seconds: a window's reset is
/// counted from when they arrived.
const STALE_AFTER: i64 = 10 * 60;

/// A provider's limits, as far as we know them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanLimits {
    /// Asked for, none known yet.
    Loading,
    /// As they were at `at` (Unix seconds); asked again while `refreshing`.
    Ready { limits: Limits, at: i64, refreshing: bool },
    /// The last ask failed; the chip shows nothing, and the next run asks again.
    Failed(String),
}

/// The limits of every provider that has them, by provider id.
#[derive(Debug, Default)]
pub struct LimitsByProvider(HashMap<String, PlanLimits>);

impl LimitsByProvider {
    pub fn get(&self, provider: &str) -> Option<&PlanLimits> {
        self.0.get(provider)
    }

    pub fn set(&mut self, provider: &str, limits: PlanLimits) {
        self.0.insert(provider.to_owned(), limits);
    }

    /// Forgets `provider`'s (signed in or out): the next `poll` asks again.
    pub fn forget(&mut self, provider: &str) {
        self.0.remove(provider);
    }
}

/// Unix seconds now.
pub(crate) fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

impl KrampstaApp {
    /// The selected provider's limits, if it has any known.
    pub fn plan_limits(&self) -> Option<(&Limits, i64)> {
        match self.limits.get(&self.engine.selection.provider)? {
            PlanLimits::Ready { limits, at, .. } if !limits.windows.is_empty() => Some((limits, *at)),
            _ => None,
        }
    }

    /// Asks for the selected provider's limits unless they are known and fresh, or on their way.
    /// Cheap enough for every `poll`: a failed ask waits for the next run to ask again.
    pub fn ensure_limits(&mut self) {
        let fresh = match self.limits.get(&self.engine.selection.provider) {
            Some(PlanLimits::Loading | PlanLimits::Ready { refreshing: true, .. } | PlanLimits::Failed(_)) => true,
            Some(PlanLimits::Ready { at, .. }) => now() - at < STALE_AFTER,
            None => false,
        };
        if !fresh {
            self.refresh_limits();
        }
    }

    /// Asks the catalog for the selected provider's limits, in the background; known ones stay
    /// shown until the new ones land. A provider without them (or signed out) keeps none, asked
    /// again once they grow old.
    pub fn refresh_limits(&mut self) {
        let provider = self.engine.selection.provider.clone();
        let Some(lookup) = self.catalog.limits(&provider) else {
            self.limits.set(&provider, PlanLimits::Ready { limits: Limits::default(), at: now(), refreshing: false });
            return;
        };
        let state = match (self.agent.fetch_limits(&provider, lookup), self.limits.0.remove(&provider)) {
            (Err(e), _) => PlanLimits::Failed(e.to_string()),
            (Ok(()), Some(PlanLimits::Ready { limits, at, .. })) => PlanLimits::Ready { limits, at, refreshing: true },
            (Ok(()), _) => PlanLimits::Loading,
        };
        self.limits.set(&provider, state);
    }

    /// Stores limits that arrived. A failed ask keeps none: stale numbers would mislead.
    pub(crate) fn land_limits(&mut self, answers: Vec<LimitsAnswer>) -> bool {
        let changed = !answers.is_empty();
        let at = now();
        for LimitsAnswer { provider, limits } in answers {
            let state = match limits {
                Ok(limits) => PlanLimits::Ready { limits, at, refreshing: false },
                Err(e) => PlanLimits::Failed(e.to_string()),
            };
            self.limits.set(&provider, state);
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use krampsta_agent::limits::{LimitWindow, Limits};
    use krampsta_agent::{LimitsAnswer, MOCK_PROVIDER};

    use super::{PlanLimits, now};
    use crate::state::KrampstaApp;

    fn limits() -> Limits {
        Limits { windows: vec![LimitWindow { used_percent: 23, minutes: 300, resets_at: 0 }] }
    }

    #[test]
    fn a_provider_without_limits_asks_nothing_and_shows_nothing() {
        let mut app = KrampstaApp::with_mock();
        app.ensure_limits();
        let none = app.limits.get(MOCK_PROVIDER).unwrap();
        assert!(matches!(none, PlanLimits::Ready { limits, .. } if limits.windows.is_empty()), "{none:?}");
        assert_eq!(app.plan_limits(), None);
    }

    #[test]
    fn landed_limits_show_and_a_failure_hides_them() {
        let mut app = KrampstaApp::with_mock();
        let answer = |limits| LimitsAnswer { provider: MOCK_PROVIDER.into(), limits };
        assert!(app.land_limits(vec![answer(Ok(limits()))]));
        let (shown, at) = app.plan_limits().unwrap();
        assert_eq!((shown, (now() - at).abs() < 5), (&limits(), true));
        assert!(app.land_limits(vec![answer(Err(krampsta_agent::AgentError::Provider("down".into())))]));
        assert_eq!(app.plan_limits(), None, "old numbers would mislead");
        assert!(matches!(app.limits.get(MOCK_PROVIDER), Some(PlanLimits::Failed(_))));
        assert!(!app.land_limits(Vec::new()), "nothing arrived, nothing changed");
    }
}
