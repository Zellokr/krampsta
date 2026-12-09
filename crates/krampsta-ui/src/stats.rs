//! Usage across every session: the tokens used and what they cost, by day and by project, as
//! the settings show them (`views/usage.rs`). Days count from the run each token came from,
//! on the user's calendar; sessions saved before days were kept count in the projects only.

use std::path::Path;

use krampsta_core::{Day, DayUsage, Usage};

use crate::costs::Cost;
use crate::state::KrampstaApp;

/// How many days back the by-day list goes, today included.
pub const DAYS: i32 = 30;

/// One line of the usage lists: a day or a project, its tokens and what they cost.
#[derive(Clone, Debug, PartialEq)]
pub struct UsageRow {
    pub label: String,
    pub usage: Usage,
    pub cost: Cost,
}

/// Today where the user is.
fn local_today() -> Day {
    use chrono::Datelike;
    let now = chrono::Local::now().date_naive();
    Day::from_ymd(now.year(), now.month(), now.day())
}

/// `day` as the list names it: "Today", "Yesterday", "Mon, Dec 7", and the year when not this one.
pub fn day_label(day: Day, today: Day) -> String {
    const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    if day == today {
        return "Today".into();
    }
    if day == today.plus(-1) {
        return "Yesterday".into();
    }
    // 1970-01-01 was a Thursday.
    let weekday = WEEKDAYS[usize::try_from(day.0.rem_euclid(7)).unwrap_or(0)];
    let (year, month, date) = day.ymd();
    let month = MONTHS[usize::try_from(month).unwrap_or(1).saturating_sub(1).min(11)];
    if year == today.ymd().0 {
        format!("{weekday}, {month} {date}")
    } else {
        format!("{weekday}, {month} {date}, {year}")
    }
}

impl KrampstaApp {
    /// Today: where the user is, or the day set for a scene or a test.
    pub fn today(&self) -> Day {
        self.today.unwrap_or_else(local_today)
    }

    /// Fixes what day it is (scenes and tests); `None` goes back to the clock.
    pub fn set_today(&mut self, day: Option<Day>) {
        self.today = day;
    }

    /// What one day's tokens with one model cost.
    fn day_cost(&self, used: &DayUsage) -> Cost {
        match &used.model {
            Some((provider, model)) if self.is_billed(provider) => match self.price(provider, model) {
                Some(price) => Cost::Known(price.of(used.usage)),
                None => Cost::Unpriced(0.0),
            },
            _ => Cost::Free,
        }
    }

    /// Each of the last [`DAYS`] days that used tokens, newest first.
    pub fn usage_by_day(&self) -> Vec<UsageRow> {
        let today = self.today();
        let since = today.plus(1 - DAYS);
        let mut days: Vec<(Day, Usage, Cost)> = Vec::new();
        // With the tokens no session counts (`side_usage.rs`).
        let side: Vec<DayUsage> = self.side_usage.iter().map(|s| s.day_usage()).collect();
        let all = self.sessions.iter().flat_map(|s| &s.by_day).chain(&side);
        for used in all.filter(|d| d.day >= since && d.day <= today) {
            let cost = self.day_cost(used);
            match days.iter_mut().find(|(day, ..)| *day == used.day) {
                Some((_, usage, total)) => {
                    *usage += used.usage;
                    *total = total.plus(cost);
                }
                None => days.push((used.day, used.usage, cost)),
            }
        }
        days.retain(|(_, usage, _)| !usage.is_empty());
        days.sort_by_key(|(day, ..)| std::cmp::Reverse(*day));
        days.into_iter().map(|(day, usage, cost)| UsageRow { label: day_label(day, today), usage, cost }).collect()
    }

    /// Every project that used tokens, the most first; sessions with no folder go together.
    pub fn usage_by_project(&self) -> Vec<UsageRow> {
        let mut projects: Vec<(Option<&Path>, Usage, Cost)> = Vec::new();
        for session in self.sessions.iter().filter(|s| !s.usage.is_empty()) {
            let root = session.project.as_deref();
            let cost = self.cost(session);
            match projects.iter_mut().find(|(r, ..)| *r == root) {
                Some((_, usage, total)) => {
                    *usage += session.usage;
                    *total = total.plus(cost);
                }
                None => projects.push((root, session.usage, cost)),
            }
        }
        for side in &self.side_usage {
            let (usage, cost) = (side.usage(), self.day_cost(&side.day_usage()));
            match projects.iter_mut().find(|(r, ..)| *r == side.project()) {
                Some((_, total_usage, total)) => {
                    *total_usage += usage;
                    *total = total.plus(cost);
                }
                None => projects.push((side.project(), usage, cost)),
            }
        }
        projects.sort_by_key(|(_, usage, _)| std::cmp::Reverse(usage.input + usage.output));
        let name = |root: Option<&Path>| root.map_or_else(|| "No folder".to_owned(), krampsta_agent::project_name);
        projects.into_iter().map(|(root, usage, cost)| UsageRow { label: name(root), usage, cost }).collect()
    }
}

/// The rows added up, as the line under a list.
pub fn total(rows: &[UsageRow]) -> UsageRow {
    let mut usage = Usage::default();
    let mut cost = Cost::Free;
    for row in rows {
        usage += row.usage;
        cost = cost.plus(row.cost);
    }
    UsageRow { label: "Total".into(), usage, cost }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig, Provider, ProviderKind};
    use krampsta_core::{AgentEvent, RunId, Session, SessionId};

    use super::*;
    use crate::costs::Price;

    /// A Tuesday.
    fn today() -> Day {
        Day::from_ymd(2025, 12, 9)
    }

    fn app() -> KrampstaApp {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let cloud = Provider {
            id: "openai".into(),
            label: "OpenAI".into(),
            default_model: Some("m".into()),
            missing: None,
            kind: ProviderKind::Cloud,
            reasoning_effort: false,
            images: false,
            api_key: None,
        };
        app.engine.providers.push(cloud);
        app.prices.insert(("openai".into(), "gpt".into()), Price { input: 1.0, output: 10.0 });
        app.set_today(Some(today()));
        app
    }

    /// A session in `project` that ran once on `day`, billed to `model` of OpenAI if any.
    fn ran(id: u64, project: Option<&str>, day: Day, model: Option<&str>, input: u64, output: u64) -> Session {
        let mut s = Session::new(SessionId(id));
        s.project = project.map(PathBuf::from);
        s.submit("go", RunId(id)).unwrap();
        if let Some(model) = model {
            s.bill_to("openai", model);
        }
        s.date_run(day);
        s.apply(&AgentEvent::Usage { run: RunId(id), usage: Usage { input, output } });
        s.apply(&AgentEvent::Completed { run: RunId(id) });
        s
    }

    #[test]
    fn tokens_spent_on_the_side_count_in_their_day_and_project() {
        let mut app = app();
        app.sessions = vec![ran(1, Some("/code/api"), today(), Some("gpt"), 1_000_000, 0)];
        let used = Usage { input: 0, output: 100_000 };
        app.count_side_usage(Some(PathBuf::from("/code/api")), "openai".into(), Some("gpt".into()), used);
        app.count_side_usage(Some(PathBuf::from("/code/web")), "openai".into(), Some("other".into()), used);
        let days = app.usage_by_day();
        assert_eq!(days[0].usage, Usage { input: 1_000_000, output: 200_000 });
        assert_eq!(days[0].cost, Cost::Unpriced(2.0), "$1 + $1 priced, and a model with no price");
        let projects = app.usage_by_project();
        let api = projects.iter().find(|p| p.label == "api").unwrap();
        assert_eq!((api.usage, api.cost), (Usage { input: 1_000_000, output: 100_000 }, Cost::Known(2.0)));
        assert!(projects.iter().any(|p| p.label == "web"), "a project only the side tokens touched");
    }

    #[test]
    fn days_are_named_from_today() {
        assert_eq!(day_label(today(), today()), "Today");
        assert_eq!(day_label(today().plus(-1), today()), "Yesterday");
        assert_eq!(day_label(today().plus(-2), today()), "Sun, Dec 7");
        assert_eq!(day_label(Day::from_ymd(2024, 12, 25), today()), "Wed, Dec 25, 2024");
    }

    #[test]
    fn days_add_up_every_session_newest_first_within_the_last_thirty() {
        let mut app = app();
        app.sessions = vec![
            ran(1, Some("/code/api"), today(), Some("gpt"), 1_000_000, 0),
            ran(2, Some("/code/web"), today(), None, 500, 500),
            ran(3, Some("/code/api"), today().plus(-2), Some("gpt"), 0, 100_000),
            ran(4, None, today().plus(-DAYS), Some("gpt"), 9, 9),
        ];
        let days = app.usage_by_day();
        assert_eq!(
            days,
            [
                UsageRow {
                    label: "Today".into(),
                    usage: Usage { input: 1_000_500, output: 500 },
                    cost: Cost::Known(1.0)
                },
                UsageRow {
                    label: "Sun, Dec 7".into(),
                    usage: Usage { input: 0, output: 100_000 },
                    cost: Cost::Known(1.0)
                },
            ],
            "the 31st day back is out"
        );
        assert_eq!(total(&days).cost, Cost::Known(2.0));
    }

    #[test]
    fn projects_add_up_their_sessions_the_most_first() {
        let mut app = app();
        app.sessions = vec![
            ran(1, Some("/code/web"), today(), None, 10, 10),
            ran(2, Some("/code/api"), today(), Some("gpt"), 1_000_000, 0),
            ran(3, Some("/code/api"), today().plus(-40), Some("unpriced"), 5, 5),
            ran(4, None, today(), None, 1, 1),
            Session::new(SessionId(5)),
        ];
        let projects = app.usage_by_project();
        let labels: Vec<(&str, Cost)> = projects.iter().map(|r| (r.label.as_str(), r.cost)).collect();
        assert_eq!(labels, [("api", Cost::Unpriced(1.0)), ("web", Cost::Free), ("No folder", Cost::Free)]);
        assert_eq!(projects[0].usage, Usage { input: 1_000_005, output: 5 }, "old days count too");
    }
}
