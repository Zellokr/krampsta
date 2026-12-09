//! Tokens no session counts: those the agent spends on the side, such as writing a commit
//! message in the Git view (`commit.rs`). They add up by day, project and model, are kept with
//! the settings (`Prefs::side_usage`), and count in the usage lists (`stats.rs`) like a
//! session's tokens.

use std::path::{Path, PathBuf};

use krampsta_core::{Day, DayUsage, Usage};
use serde::{Deserialize, Serialize};

use crate::state::KrampstaApp;

/// One day's side tokens in one project with one model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideUsage {
    /// Days since 1970-01-01 (`Day`).
    pub day: i32,
    pub project: Option<PathBuf>,
    pub provider: String,
    /// `None`: billed to no model (an account's, or the simulated agent's).
    pub model: Option<String>,
    pub input: u64,
    pub output: u64,
}

impl SideUsage {
    /// As a session's day of tokens, for the usage lists to price and add up.
    pub fn day_usage(&self) -> DayUsage {
        DayUsage {
            day: Day(self.day),
            model: self.model.clone().map(|m| (self.provider.clone(), m)),
            usage: self.usage(),
        }
    }

    pub fn usage(&self) -> Usage {
        Usage { input: self.input, output: self.output }
    }

    pub fn project(&self) -> Option<&Path> {
        self.project.as_deref()
    }
}

impl KrampstaApp {
    /// Counts `usage`, spent on the side in `project` with `provider` and `model`, today.
    pub(crate) fn count_side_usage(
        &mut self,
        project: Option<PathBuf>,
        provider: String,
        model: Option<String>,
        usage: Usage,
    ) {
        if usage.is_empty() {
            return;
        }
        let day = self.today().0;
        let same =
            |s: &&mut SideUsage| s.day == day && s.project == project && s.provider == provider && s.model == model;
        match self.side_usage.iter_mut().find(same) {
            Some(s) => {
                s.input = s.input.saturating_add(usage.input);
                s.output = s.output.saturating_add(usage.output);
            }
            None => self.side_usage.push(SideUsage {
                day,
                project,
                provider,
                model,
                input: usage.input,
                output: usage.output,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};

    use super::*;

    #[test]
    fn side_tokens_add_up_by_day_project_and_model() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        app.set_today(Some(Day(20_000)));
        let root = Some(PathBuf::from("/code/api"));
        let used = Usage { input: 1_000, output: 50 };
        app.count_side_usage(root.clone(), "openai".into(), Some("gpt".into()), used);
        app.count_side_usage(root.clone(), "openai".into(), Some("gpt".into()), used);
        app.count_side_usage(None, "openai".into(), Some("gpt".into()), used);
        app.count_side_usage(root, "openai".into(), Some("gpt".into()), Usage::default());
        assert_eq!(app.side_usage.len(), 2, "one line per project, nothing for no tokens");
        assert_eq!(app.side_usage[0].usage(), Usage { input: 2_000, output: 100 });
        assert_eq!(app.side_usage[0].day_usage().model, Some(("openai".into(), "gpt".into())));
    }
}
