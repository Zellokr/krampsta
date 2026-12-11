//! A session replayed on the repository map, sped up: its steps one after another (the
//! person's prompts, the agent's calls, its changes and the summaries), the files lighting up
//! as it read and changed them, and the context filling as the conversation grew. The steps are
//! worked out once when it starts; `poll` moves through them with the clock (`step_replay`),
//! and the bar under the map (`views/map_replay.rs`) plays, pauses, seeks and changes speed.

use std::collections::HashMap;

use krampsta_agent::replay;
use krampsta_core::{MessageRole, Session, SessionId, ToolCallId};
use rune::Tx;

use crate::agent_map::tree_path;
use crate::center::Center;
use crate::components::timeline::StepKind;
use crate::components::tool_card::summary;
use crate::cut::{Cut, cuts};
use crate::files::Listing;
use crate::repo_map::{Activity, Mark};
use crate::state::KrampstaApp;

/// How long a step shows at 1×, in seconds.
const STEP_SECS: f64 = 0.6;
/// The speeds offered, in steps per [`STEP_SECS`].
pub const SPEEDS: [u8; 3] = [1, 2, 4];
/// The most files one `search` lights on the path; past it, none.
pub const SEARCH_FILES: usize = 5;

/// One step of the replay.
#[derive(Clone, Debug, PartialEq)]
pub struct Beat {
    pub kind: StepKind,
    pub label: String,
    /// The file it read or changed, as the map names it.
    pub path: Option<String>,
    /// It read `path` (else, if `path`, it changed it or tried to).
    pub reads: bool,
    /// The files a `search` found, read as if opened: only for one that found at most
    /// [`SEARCH_FILES`], so a wide search doesn't light half the project.
    pub found: Vec<String>,
    /// A search that found more files than that, none of them drawn.
    pub wide: bool,
    /// The call, for its diff.
    pub call: Option<ToolCallId>,
    /// How much of the context the conversation took once this step was in it.
    pub context: f32,
    /// Where forking or rewinding at this step cuts.
    pub cut: Cut,
}

/// Whether the replay moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Play {
    Paused,
    /// Moving: the clock of the last step it took, once a frame has told it.
    Playing {
        since: Option<f64>,
    },
}

/// A replay in progress.
#[derive(Clone, Debug, PartialEq)]
pub struct Replay {
    pub session: SessionId,
    pub title: String,
    pub beats: Vec<Beat>,
    /// The step on screen.
    pub at: usize,
    pub play: Play,
    /// One of [`SPEEDS`].
    pub speed: u8,
}

/// The steps of `x`, files named from `root`. `diff_of` gives the lines a call changed.
pub fn beats(
    x: &Session,
    root: Option<&std::path::Path>,
    diff_of: impl Fn(&ToolCallId) -> Option<(usize, usize)>,
) -> Vec<Beat> {
    let mut out = Vec::new();
    for ((i, m), cut) in x.messages.iter().enumerate().zip(cuts(&x.messages)) {
        let context = match m.role {
            MessageRole::User | MessageRole::Summary => context(&x.messages[..=i]),
            MessageRole::Assistant if !m.tool_calls.is_empty() => context(&x.messages[..=i]),
            _ => continue,
        };
        match m.role {
            MessageRole::User => {
                let label = m.content.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().to_owned();
                out.push(Beat {
                    kind: StepKind::Prompt,
                    label,
                    path: None,
                    reads: false,
                    found: Vec::new(),
                    wide: false,
                    call: None,
                    context,
                    cut,
                });
            }
            MessageRole::Summary => out.push(Beat {
                kind: StepKind::Summary,
                label: "Summed up the conversation".to_owned(),
                path: None,
                reads: false,
                found: Vec::new(),
                wide: false,
                call: None,
                context,
                cut,
            }),
            _ => {
                for c in &m.tool_calls {
                    let failed = m.result_for(c).is_some_and(|r| r.is_error);
                    let kind = match diff_of(&c.id) {
                        _ if failed => StepKind::Failed,
                        Some((adds, dels)) => StepKind::Change { adds, dels },
                        None => StepKind::Call,
                    };
                    let path = serde_json::from_str::<serde_json::Value>(&c.arguments)
                        .ok()
                        .and_then(|v| v.get("path").and_then(|p| p.as_str()).map(|p| tree_path(p, root)))
                        .filter(|p| !p.is_empty() && p != ".");
                    let reads = c.name == "read_file";
                    let (found, wide) = match m.result_for(c) {
                        Some(r) if c.name == "search" && !r.is_error => searched(&r.output, root),
                        _ => (Vec::new(), false),
                    };
                    let label = summary(&c.arguments).map_or_else(|| c.name.clone(), |s| format!("{} {s}", c.name));
                    let call = Some(c.id.clone());
                    out.push(Beat { kind, label, path, reads, found, wide, call, context, cut });
                }
            }
        }
    }
    out
}

/// The files a `search` answer lists, in its order (a path heads its matching lines, or stands
/// alone with `paths_only`), and whether there were more than [`SEARCH_FILES`]: then none.
fn searched(output: &str, root: Option<&std::path::Path>) -> (Vec<String>, bool) {
    let is_line = |l: &str| {
        let digits = l.trim_start().split(|c: char| !c.is_ascii_digit()).next().unwrap_or("");
        !digits.is_empty() && l.trim_start()[digits.len()..].starts_with([':', '-'])
    };
    let mut files: Vec<String> = Vec::new();
    for line in output.lines() {
        let skip = line.is_empty()
            || line.starts_with([' ', '('])
            || line == "--"
            || line.starts_with("No matches for")
            || is_line(line);
        if !skip {
            let path = tree_path(line, root);
            if !files.contains(&path) {
                files.push(path);
            }
        }
    }
    if files.len() > SEARCH_FILES { (Vec::new(), true) } else { (files, false) }
}

/// The share of the context `history` takes.
fn context(history: &[krampsta_core::Message]) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a share shown as a bar")]
    let share = replay::estimated_bytes(history) as f32 / replay::HISTORY_BUDGET as f32;
    share
}

impl Replay {
    /// The files lit up at the step on screen: what it read and changed so far, the most
    /// pressing mark first; the step's own file is the one "now".
    pub fn marks(&self) -> HashMap<&str, Mark> {
        let mut marks: HashMap<&str, Mark> = HashMap::new();
        for (i, beat) in self.beats.iter().enumerate().take(self.at + 1) {
            // What a search found reads as opened, never over a change.
            for path in &beat.found {
                marks.entry(path).or_insert(Mark { activity: Activity::Read, now: false }).now |= i == self.at;
            }
            let Some(path) = beat.path.as_deref() else { continue };
            let activity = match beat.kind {
                StepKind::Change { .. } => Activity::Changed,
                _ if beat.reads => Activity::Read,
                _ => continue,
            };
            let mark = marks.entry(path).or_insert(Mark { activity, now: false });
            mark.activity = mark.activity.min(activity);
            mark.now |= i == self.at;
        }
        if let Some(path) = self.beats.get(self.at).and_then(|b| b.path.as_deref()) {
            marks.entry(path).or_insert(Mark { activity: Activity::Read, now: true }).now = true;
        }
        marks
    }

    fn interval(&self) -> f64 {
        STEP_SECS / f64::from(self.speed.max(1))
    }
}

impl KrampstaApp {
    /// Replays session `id` on the map from its first step, playing. False if it has none.
    pub fn replay_on_map(&mut self, id: SessionId) -> bool {
        let root = self.project.as_ref().map(|p| p.root.clone());
        let Some(x) = self.session(id) else { return false };
        let diffs = &self.card_diffs;
        let beats = beats(x, root.as_deref(), |call| diffs.get(call).map(crate::components::inline_diff::counts));
        if beats.is_empty() {
            return false;
        }
        let title = x.title.clone();
        self.repo_map.replay =
            Some(Replay { session: id, title, beats, at: 0, play: Play::Playing { since: None }, speed: 1 });
        self.center = Center::Map;
        if self.files.listing == Listing::Stale {
            self.refresh_files();
        }
        true
    }

    /// Plays or pauses; played again at its end, it starts over.
    pub fn toggle_replay(&mut self) {
        let Some(r) = self.repo_map.replay.as_mut() else { return };
        r.play = match r.play {
            Play::Playing { .. } => Play::Paused,
            Play::Paused => {
                if r.at + 1 >= r.beats.len() {
                    r.at = 0;
                }
                Play::Playing { since: None }
            }
        };
    }

    /// Shows step `at`; a playing replay goes on from there.
    pub fn seek_replay(&mut self, at: usize) {
        let Some(r) = self.repo_map.replay.as_mut() else { return };
        r.at = at.min(r.beats.len().saturating_sub(1));
        if let Play::Playing { since } = &mut r.play {
            *since = None;
        }
    }

    pub fn set_replay_speed(&mut self, speed: u8) {
        if let Some(r) = self.repo_map.replay.as_mut() {
            r.speed = speed;
        }
    }

    pub fn close_replay(&mut self) {
        self.repo_map.replay = None;
    }

    /// One frame of a playing replay at `clock`: the steps whose time came, and a wake for the
    /// next. True if the step on screen changed.
    pub(crate) fn step_replay(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(r) = self.repo_map.replay.as_mut() else { return false };
        let Play::Playing { since } = r.play else { return false };
        let interval = r.interval();
        let Some(since) = since else {
            r.play = Play::Playing { since: Some(clock) };
            tx.wake_after(std::time::Duration::from_secs_f64(interval));
            return false;
        };
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "whole steps of a positive time")]
        let due = ((clock - since) / interval).floor().max(0.0) as usize;
        if due == 0 {
            tx.wake_after(std::time::Duration::from_secs_f64((since + interval - clock).max(0.0)));
            return false;
        }
        let last = r.beats.len().saturating_sub(1);
        r.at = (r.at + due).min(last);
        #[expect(clippy::cast_precision_loss, reason = "a few steps")]
        let next = since + due as f64 * interval;
        r.play = if r.at == last { Play::Paused } else { Play::Playing { since: Some(next) } };
        if r.at < last {
            tx.wake_after(std::time::Duration::from_secs_f64((next + interval - clock).max(0.0)));
        }
        true
    }
}

/// The `map-replay` scene: a session that read three files, proposed two changes and ran the
/// tests, replayed on the map and paused on its first change.
pub(crate) fn scene(s: &mut KrampstaApp) {
    use krampsta_core::{AgentEvent, RunId, ToolCall, ToolResult};

    crate::files::scene(s);
    crate::repo_map::with_sizes(s);
    let id = s.new_session();
    let run = RunId(51);
    let changes = crate::sample::changes();
    let calls: [(&str, &str, Option<usize>); 6] = [
        ("read_file", r#"{"path": "src/lib.rs"}"#, None),
        ("read_file", r#"{"path": "src/net/client.rs"}"#, None),
        ("read_file", r#"{"path": "src/net/backoff.rs"}"#, None),
        ("edit_file", r#"{"path": "src/net/backoff.rs"}"#, Some(0)),
        ("edit_file", r#"{"path": "config/retry.toml"}"#, Some(1)),
        ("run_command", r#"{"command": "cargo test retry"}"#, None),
    ];
    if let Some(x) = s.session_mut(id) {
        x.title = "Add jitter to the retry backoff".to_owned();
        if x.submit("Add jitter to the retry backoff", run).is_ok() {
            x.apply(&AgentEvent::Started { run });
        }
    }
    for (n, (name, arguments, change)) in calls.into_iter().enumerate() {
        let call =
            ToolCall { id: ToolCallId(format!("scene-replay-{n}")), name: name.into(), arguments: arguments.into() };
        let result = ToolResult { call_id: call.id.clone(), output: "ok".into(), is_error: false, image: None };
        if let Some(x) = s.session_mut(id) {
            x.apply(&AgentEvent::ToolCallStarted { run, call: call.clone() });
            x.apply(&AgentEvent::ToolCallFinished { run, result });
        }
        if let Some(change) = change.and_then(|i| changes.get(i)) {
            s.card_diffs.insert(call.id, crate::changes::diff_of(change));
        }
    }
    if let Some(x) = s.session_mut(id) {
        x.apply(&AgentEvent::Completed { run });
    }
    s.replay_on_map(id);
    // The prompt, three reads, then the first change.
    s.seek_replay(4);
    s.toggle_replay();
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};
    use krampsta_core::{AgentEvent, RunId, ToolCall, ToolResult};

    use super::*;

    fn app_with_session() -> (KrampstaApp, SessionId) {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let id = app.selected;
        let x = app.session_mut(id).unwrap();
        x.submit("Fix the retry", RunId(1)).unwrap();
        x.apply(&AgentEvent::Started { run: RunId(1) });
        let call = |id: &str, name: &str, path: &str| ToolCall {
            id: ToolCallId(id.into()),
            name: name.into(),
            arguments: format!(r#"{{"path": "{path}"}}"#),
        };
        for c in [
            call("a", "read_file", "src/lib.rs"),
            call("b", "read_file", "src/net/retry.rs"),
            call("c", "edit_file", "src/net/retry.rs"),
        ] {
            x.apply(&AgentEvent::ToolCallStarted { run: RunId(1), call: c.clone() });
            let result = ToolResult { call_id: c.id, output: "ok".into(), is_error: false, image: None };
            x.apply(&AgentEvent::ToolCallFinished { run: RunId(1), result });
        }
        (app, id)
    }

    #[test]
    fn the_steps_name_their_files_and_the_context_only_grows() {
        let (app, id) = app_with_session();
        let x = app.session(id).unwrap();
        let got = beats(x, None, |call| (call.0 == "c").then_some((4, 2)));
        let kinds: Vec<StepKind> = got.iter().map(|b| b.kind).collect();
        assert_eq!(kinds, [StepKind::Prompt, StepKind::Call, StepKind::Call, StepKind::Change { adds: 4, dels: 2 }]);
        assert_eq!(got[2].path.as_deref(), Some("src/net/retry.rs"));
        assert!(got[1].reads && !got[3].reads);
        assert!(got.windows(2).all(|w| w[1].context >= w[0].context), "the context fills");
    }

    #[test]
    fn the_map_lights_what_it_had_read_and_changed_by_the_step_on_screen() {
        let (mut app, id) = app_with_session();
        assert!(app.replay_on_map(id));
        app.seek_replay(1);
        let marks = app.repo_map.replay.as_ref().unwrap().marks();
        assert_eq!(marks.get("src/lib.rs"), Some(&Mark { activity: Activity::Read, now: true }));
        assert!(!marks.contains_key("src/net/retry.rs"), "not read yet");
        app.seek_replay(3);
        let marks = app.repo_map.replay.as_ref().unwrap().marks();
        assert_eq!(marks.get("src/lib.rs"), Some(&Mark { activity: Activity::Read, now: false }));
        assert!(marks.get("src/net/retry.rs").is_some_and(|m| m.now), "the step's own file");
    }

    #[test]
    fn playing_moves_a_step_per_interval_faster_at_a_higher_speed_and_stops_at_the_end() {
        let (mut app, id) = app_with_session();
        assert!(app.replay_on_map(id));
        let mut tx = Tx::default();
        let at = |app: &KrampstaApp| app.repo_map.replay.as_ref().unwrap().at;
        assert!(!app.step_replay(10.0, &mut tx), "the first frame starts the clock");
        assert!(!app.step_replay(10.3, &mut tx));
        assert!(app.step_replay(10.61, &mut tx));
        assert_eq!(at(&app), 1);
        app.set_replay_speed(4);
        assert!(app.step_replay(10.61 + 0.16, &mut tx));
        assert_eq!(at(&app), 2, "a quarter of the time at 4×");
        assert!(app.step_replay(30.0, &mut tx));
        assert_eq!(at(&app), 3, "no further than the last");
        assert_eq!(app.repo_map.replay.as_ref().unwrap().play, Play::Paused);
        app.toggle_replay();
        assert_eq!(at(&app), 0, "played at its end, it starts over");
    }

    #[test]
    fn a_search_answer_gives_its_files_in_order_and_a_wide_one_none() {
        // As `search` writes it: a note, files heading their lines (context, a gap), the page line.
        let answer = "(1 of the 2 files with matches changed since this search ran: …)\n\n\
                      src/net/client.rs\n    12: fn retry() {\n    13- let n = 0;\n--\n    40: retry(n)\n\
                      src\\net\\retry.rs\n     3: pub fn retry() {}\n123456: a line far down\n\n\
                      (Page 1 of 2: matching lines 1–200 of 230; read on with page: 2 and cursor: 1.)";
        assert_eq!(
            searched(answer, None),
            (vec!["src/net/client.rs".to_owned(), "src/net/retry.rs".to_owned()], false)
        );
        assert_eq!(searched("a.rs\nb.rs\n", None).0, ["a.rs", "b.rs"], "paths_only: one path a line");
        assert_eq!(searched("No matches for `retry`.", None), (Vec::new(), false));
        let wide: String = (0..=SEARCH_FILES).map(|n| format!("f{n}.rs\n     1: hit\n")).collect();
        assert_eq!(searched(&wide, None), (Vec::new(), true), "over {SEARCH_FILES} files: none drawn");
    }

    #[test]
    fn a_narrow_search_lights_its_files_on_the_path_and_a_wide_one_is_counted() {
        let (mut app, id) = app_with_session();
        let x = app.session_mut(id).unwrap();
        let search = |id: &str, output: String| {
            let call = ToolCall {
                id: ToolCallId(id.into()),
                name: "search".into(),
                arguments: r#"{"pattern": "retry"}"#.into(),
            };
            (call.clone(), ToolResult { call_id: call.id, output, is_error: false, image: None })
        };
        let wide: String = (0..=SEARCH_FILES).map(|n| format!("src/f{n}.rs\n     1: retry\n")).collect();
        for (call, result) in [
            search("s1", "src/net/client.rs\n    12: retry()\nsrc/net/retry.rs\n     3: fn retry()\n".into()),
            search("s2", wide),
        ] {
            x.apply(&AgentEvent::ToolCallStarted { run: RunId(1), call });
            x.apply(&AgentEvent::ToolCallFinished { run: RunId(1), result });
        }
        assert!(app.replay_on_map(id));
        // The prompt, two reads, the change, then the narrow search.
        app.seek_replay(4);
        let marks = app.repo_map.replay.as_ref().unwrap().marks();
        assert_eq!(marks.get("src/net/client.rs"), Some(&Mark { activity: Activity::Read, now: true }));
        // Read at step 2 already (the fixture's edit has no diff, so no change): found again, and now.
        assert_eq!(marks.get("src/net/retry.rs"), Some(&Mark { activity: Activity::Read, now: true }));
        let (order, wide) = app.graph_order();
        assert_eq!(order, ["src/lib.rs", "src/net/retry.rs", "src/net/client.rs"]);
        assert_eq!(wide, 0);
        app.seek_replay(5);
        let (order, wide) = app.graph_order();
        assert_eq!((order.len(), wide), (3, 1), "the wide search lights nothing, and is counted");
    }
}
