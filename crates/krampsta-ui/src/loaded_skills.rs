//! The skills a session's agent read, beside its composer: which guides it opened with
//! `read_file` (the model is only given their names, `krampsta-tools/src/guidance.rs`) and how much
//! of each the model still gets. A guide read long ago goes back shortened, then not at all
//! (`replay.rs`), so "it was read" and "the agent has it" are not the same.
//!
//! Known by the path read, so it holds for any session, whatever project is on screen. Only
//! `read_file` counts: a guide printed by a command isn't seen here.
//!
//! Worked out when the conversation changes, in `pump` and when a session is shown, never in
//! the view. `components/skills_menu.rs` draws it.

use std::borrow::Cow;

use krampsta_agent::replay;
use krampsta_core::{Message, MessageId, MessageRole, Session, SessionId, ToolCall, ToolCallId};
use rune::{TextEdit, Tx};

use crate::state::KrampstaApp;

/// The tool that loads a skill, and the file it reads to.
const READ: &str = "read_file";
const GUIDE: &str = "SKILL.md";
/// Arguments longer than this aren't parsed: a list of files to read is short.
const ARGUMENTS_MAX: usize = 8 * 1024;

/// How much of a skill's guide the model gets with its next request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reach {
    /// Nothing: the read is too old, or a summary stands for it.
    Gone,
    /// Some: it was read in part, or goes back shortened.
    Part,
    /// All of it.
    Whole,
}

/// A skill the agent read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedSkill {
    /// Its folder's name (`verify-ui`).
    pub name: String,
    /// Its guide, as the agent read it.
    pub path: String,
    pub reach: Reach,
    /// How many times it was read, from its start: reading on counts as the same read.
    pub reads: usize,
    /// The prompt of the last read, counting from 1.
    pub prompt: usize,
    /// The last read: its message and its call, to scroll to.
    pub at: (MessageId, ToolCallId),
}

/// A session's loaded skills, what they were worked out from, and whether their menu is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    stamp: Option<Stamp>,
    /// The last read first.
    pub skills: Vec<LoadedSkill>,
    pub open: bool,
    /// The guide the Skills view shows in place of the list (`guide.rs`).
    pub guide: Option<crate::guide::OpenGuide>,
}

/// The messages, the last one and its results, and whether the agent works.
type Stamp = (usize, Option<MessageId>, usize, bool);

fn stamp(x: &Session) -> Stamp {
    let last = x.messages.last();
    (x.messages.len(), last.map(|m| m.id), last.map_or(0, |m| m.tool_results.len()), x.status.is_running())
}

/// The skill whose guide is at `path` (`.agents/skills/<name>/SKILL.md`, at any depth).
fn skill_at(path: &str) -> Option<&str> {
    let mut parts = path.rsplit(['/', '\\']);
    let (file, name, skills, home) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    (file == GUIDE && skills == "skills" && matches!(home, ".agents" | ".claude") && !name.is_empty()).then_some(name)
}

/// One file a `read_file` call asks for.
struct Asked {
    path: String,
    /// The first line it asked for.
    from: usize,
    /// It came in a list (`ranges`), whose output has a header for each.
    listed: bool,
}

/// The files `call` reads, if it may read a skill's guide: empty otherwise.
fn asked(call: &ToolCall) -> Vec<Asked> {
    if call.name != READ || call.arguments.len() > ARGUMENTS_MAX || !call.arguments.contains(GUIDE) {
        return Vec::new();
    }
    let Ok(args) = serde_json::from_str::<serde_json::Value>(&call.arguments) else { return Vec::new() };
    let one = |v: &serde_json::Value, listed: bool| {
        let path = v.get("path")?.as_str()?.to_owned();
        let from = v.get("offset").and_then(serde_json::Value::as_u64).and_then(|n| usize::try_from(n).ok());
        Some(Asked { path, from: from.unwrap_or(1).max(1), listed })
    };
    match args.get("ranges").and_then(|r| r.as_array()) {
        Some(ranges) => ranges.iter().filter_map(|r| one(r, true)).collect(),
        None => one(&args, false).into_iter().collect(),
    }
}

/// The skills `call` loads, for its card, when that is all it reads.
pub fn names(call: &ToolCall) -> Option<String> {
    let files = asked(call);
    let mut names: Vec<&str> = files.iter().map(|f| skill_at(&f.path)).collect::<Option<_>>()?;
    names.dedup();
    (!names.is_empty()).then(|| names.join(", "))
}

/// The lines of a guide one read returned.
#[derive(Clone, Copy, Debug)]
struct Piece {
    from: usize,
    /// The last line, or `None` when it got to the file's end.
    to: Option<usize>,
    /// How much of it still goes back to the model.
    sent: Reach,
}

/// The last line reading `file` returned, from the call's output: `None` when it failed, else
/// `Some(None)` at the file's end. `krampsta-tools/src/read.rs` writes what this looks for.
fn last_line(output: &str, file: &Asked) -> Option<Option<usize>> {
    if !file.listed {
        let more = output.lines().next_back().is_some_and(|l| l.contains("; there is more. Read on with offset "));
        // Each line of the file comes as its number, a tab and the line.
        let numbered = || output.lines().rev().find_map(|l| l.split_once('\t')?.0.trim().parse().ok());
        return Some(more.then(|| numbered().unwrap_or(file.from)));
    }
    let failed = format!("{:?}: ", file.path);
    if output.lines().any(|l| l.starts_with(&failed)) {
        return None;
    }
    let shown = file.path.replace('\\', "/");
    let header = format!("{:?} (", shown.trim_start_matches("./"));
    // The same file may come twice in a list: this part is the one that starts where it asked.
    let lines = format!("lines: {}–", file.from);
    let mut about =
        output.lines().skip_while(|l| !l.starts_with(&header)).skip_while(|l| !l.starts_with(&lines)).take(2);
    let to = about.next().and_then(|l| l.strip_prefix(&lines)?.parse().ok());
    let more = about.next().is_some_and(|l| l.starts_with("next_offset: "));
    Some(more.then(|| to.unwrap_or(file.from)))
}

/// How much of a guide the model gets from every `piece` of it read: all, when those that go back
/// whole run from its first line to its end.
fn reach(pieces: &[Piece]) -> Reach {
    let mut whole: Vec<&Piece> = pieces.iter().filter(|p| p.sent == Reach::Whole).collect();
    whole.sort_by_key(|p| p.from);
    let mut next = 1;
    for p in whole {
        if p.from > next {
            break;
        }
        match p.to {
            None => return Reach::Whole,
            Some(to) => next = next.max(to + 1),
        }
    }
    if pieces.iter().any(|p| p.sent != Reach::Gone) { Reach::Part } else { Reach::Gone }
}

/// How much of what `call` returned goes back with `m` at `age`.
fn sent(m: &Message, call: &ToolCall, age: usize, guides: &replay::Guides) -> Reach {
    match replay::calls(m, age, guides).find(|r| r.call.id == call.id) {
        None => Reach::Gone,
        Some(r) if matches!(r.output, Cow::Borrowed(_)) => Reach::Whole,
        Some(_) => Reach::Part,
    }
}

/// The skills `x`'s agent read, the last read first.
pub fn loaded(x: &Session) -> Vec<LoadedSkill> {
    let history = &x.messages;
    let run = x.active_run();
    // What the run at work read, it still has as it came; the rest goes back by its age, which
    // for a session at rest is the one its next prompt will find.
    let ages = if run.is_some() { replay::ages(history) } else { replay::next_ages(history) };
    let start = replay::start(history);
    let guides = replay::guides(history);
    // A summary right before the run's prompt was made mid-run (`compact::during_run`): it
    // stands for steps of the run itself, and which ones isn't known.
    let summed_mid_run = run.is_some()
        && history.get(start).is_some_and(|m| m.role == MessageRole::Summary)
        && !history[start..].iter().any(|m| m.role == MessageRole::Assistant && m.run != run);
    let mut out: Vec<(LoadedSkill, Vec<Piece>)> = Vec::new();
    let mut prompt = 0;
    for (m, age) in history.iter().zip(ages) {
        prompt += usize::from(m.role == MessageRole::User);
        for call in &m.tool_calls {
            let files = asked(call);
            if files.is_empty() {
                continue;
            }
            let Some(result) = m.result_for(call).filter(|r| !r.is_error) else { continue };
            let sent = match run {
                Some(_) if m.run == run && summed_mid_run => Reach::Part,
                Some(_) if m.run == run => Reach::Whole,
                _ => sent(m, call, age, &guides),
            };
            for file in &files {
                let Some(name) = skill_at(&file.path) else { continue };
                let Some(to) = last_line(&result.output, file) else { continue };
                let path = file.path.replace('\\', "/");
                // Read again, it shows at its last read, but every read may add to what it has.
                let before = out.iter().position(|(s, _)| s.path == path).map(|i| out.remove(i));
                let (reads, mut pieces) = before.map_or((0, Vec::new()), |(s, pieces)| (s.reads, pieces));
                let reads = (reads + usize::from(file.from == 1)).max(1);
                pieces.push(Piece { from: file.from, to, sent });
                let (reach, at) = (reach(&pieces), (m.id, call.id.clone()));
                out.push((LoadedSkill { name: name.to_owned(), path, reach, reads, prompt, at }, pieces));
            }
        }
    }
    out.into_iter().rev().map(|(skill, _)| skill).collect()
}

impl KrampstaApp {
    /// Works out again the skills of the sessions shown whose conversation changed. True if one
    /// did.
    pub(crate) fn refresh_loaded_skills(&mut self) -> bool {
        let shown: Vec<SessionId> = self.views.keys().copied().collect();
        let mut changed = false;
        for id in shown {
            let Some(x) = self.session(id) else { continue };
            let now = stamp(x);
            if self.views.get(&id).is_some_and(|v| v.skills.stamp == Some(now)) {
                continue;
            }
            let found = loaded(x);
            let list = &mut self.view_mut(id).skills;
            list.stamp = Some(now);
            if list.skills != found {
                list.open &= !found.is_empty();
                list.skills = found;
                changed = true;
            }
        }
        changed
    }

    /// The skills `session`'s agent read, as last worked out.
    pub fn loaded_skills(&self, session: SessionId) -> &[LoadedSkill] {
        self.views.get(&session).map_or(&[], |v| &v.skills.skills)
    }

    /// Goes to where a skill was read and unfolds its card, so a press shows something even with
    /// the card already in sight. Centred: at the end of the conversation, the scroll would
    /// follow the card's growth and push its header out.
    pub fn show_skill_read(&mut self, session: SessionId, at: &(MessageId, ToolCallId), tx: &mut Tx) {
        self.view_mut(session).skills.open = false;
        // From a card of the "Agents" view, into the conversation first.
        if self.selected != session || self.agents_shown() {
            self.open_agent(session);
        }
        self.open_tools.insert(at.1.clone());
        tx.scroll_center(format!("{}/{}", crate::keys::message(at.0), crate::keys::tool(&at.1)));
    }

    /// Shows skill `name`'s guide, a file of `session`'s project, in the Skills view (`guide.rs`).
    pub fn open_loaded_skill(&mut self, session: SessionId, name: &str, path: &str) {
        self.view_mut(session).skills.open = false;
        if self.here_only(session) {
            return;
        }
        self.open_guide(session, name, path);
    }

    /// Starts the draft with the request to read a skill again, before what was typed: the
    /// composer's or, with the "Agents" view up, its card's. The person sends it, as any message.
    pub fn ask_skill_again(&mut self, session: SessionId, name: &str, path: &str) {
        let line = format!("Read the {name} skill again ({path}) and follow it: ");
        let card = self.agents_shown();
        let view = self.view_mut(session);
        view.skills.open = false;
        let draft = if card { &mut view.card_draft } else { &mut view.draft };
        if !draft.text.starts_with(&line) {
            *draft = TextEdit::new(format!("{line}{}", draft.text));
        }
        draft.set_caret(draft.text.len());
        if card {
            draft.focused = true;
        } else {
            self.focus_composer(session);
        }
    }
}

/// The `loaded-skills` scene: three skills read along a conversation, one in each state, the last
/// one's card in sight and the menu open. The two earlier guides are too long to go back whole
/// (`replay::SKILL_DOCS_MAX`), so they age as other results do: one shortened, one gone.
pub(crate) fn scene(s: &mut KrampstaApp) {
    use krampsta_core::{AgentEvent, RunId, ToolResult};

    crate::skills::sample_tools(s);
    let id = s.new_session();
    let guide = |name: &str| {
        let line = format!("     1\t---\n     2\tname: {name}\n");
        let lines = if name == "snapshots" { 40 } else { replay::SKILL_DOCS_MAX / line.len() + 1 };
        line.repeat(lines)
    };
    let turns = [
        ("Tidy the changelog", Some("changelog"), "Grouped the entries by version."),
        ("Is the parser covered?", None, "Yes: both branches have a test."),
        ("And the lexer?", None, "Its errors weren't; I added two cases."),
        ("Rename the flag", None, "Renamed, with the old name kept as an alias."),
        ("Cut a release", Some("ship-release"), "Tagged it and wrote the notes."),
        ("Bump the date too", None, "Done."),
        ("Update the README", None, "It names the new flag now."),
        ("Is the CI green?", None, "Yes, on the three systems."),
        ("Drop the old alias", None, "Dropped, and its test with it."),
        ("Any warning left?", None, "None."),
        ("Sort the imports", None, "Sorted."),
        ("Anything left?", None, "Only the stills."),
        ("Regenerate the stills", Some("snapshots"), "Three stills changed, all of them expected."),
    ];
    let Some(x) = s.session_mut(id) else { return };
    for (n, (ask, skill, reply)) in (0u64..).zip(turns) {
        let run = RunId(crate::app::SCENE_RUN.0 + n);
        if x.submit(ask, run).is_err() {
            return;
        }
        x.apply(&AgentEvent::Started { run });
        if let Some(name) = skill {
            let call_id = ToolCallId(format!("scene-skill-{n}"));
            let arguments = format!(r#"{{"path": ".agents/skills/{name}/SKILL.md"}}"#);
            let call = ToolCall { id: call_id.clone(), name: READ.into(), arguments };
            let result = ToolResult { call_id, output: guide(name), is_error: false, image: None };
            x.apply(&AgentEvent::ToolCallStarted { run, call });
            x.apply(&AgentEvent::ToolCallFinished { run, result });
        }
        x.apply(&AgentEvent::TextDelta { run, text: reply.into() });
        x.apply(&AgentEvent::Completed { run });
    }
    x.title = "Regenerate the stills".into();
    s.refresh_context();
    s.refresh_loaded_skills();
    s.view_mut(id).skills.open = true;
}

/// The `agent-skills` scene: the "Agents" view with the skills one of its agents read, open from
/// its card (the first, in sight in the smallest window too); the others read none.
pub(crate) fn scene_card(s: &mut KrampstaApp) {
    use krampsta_core::{AgentEvent, ToolResult};

    crate::agents::scene(s);
    let Some((id, run)) = s.agent_sessions().iter().find_map(|x| Some((x.id, x.active_run()?))) else { return };
    let Some(x) = s.session_mut(id) else { return };
    for name in ["changelog", "snapshots"] {
        let call_id = ToolCallId(format!("scene-card-{name}"));
        let arguments = format!(r#"{{"path": ".agents/skills/{name}/SKILL.md"}}"#);
        let call = ToolCall { id: call_id.clone(), name: READ.into(), arguments };
        let result = ToolResult { call_id, output: "     1\t# Guide\n".into(), is_error: false, image: None };
        x.apply(&AgentEvent::ToolCallStarted { run, call });
        x.apply(&AgentEvent::ToolCallFinished { run, result });
    }
    s.view_mut(id).skills.open = true;
    s.refresh_loaded_skills();
}

#[cfg(test)]
mod tests {
    use krampsta_core::{AgentEvent, RunId, ToolResult};

    use super::*;

    const PATH: &str = ".agents/skills/verify-ui/SKILL.md";

    fn call(id: &str, arguments: &str) -> ToolCall {
        ToolCall { id: ToolCallId(id.into()), name: READ.into(), arguments: arguments.into() }
    }

    fn one(path: &str) -> String {
        serde_json::json!({ "path": path }).to_string()
    }

    /// A prompt whose run makes `calls` (arguments, output, failed), and ends unless `working`.
    fn turn(x: &mut Session, n: u64, calls: &[(&str, &str, bool)], working: bool) {
        let run = RunId(n);
        x.submit(&format!("ask {n}"), run).unwrap();
        x.apply(&AgentEvent::Started { run });
        for (i, (arguments, output, is_error)) in calls.iter().enumerate() {
            let call = call(&format!("{n}-{i}"), arguments);
            let result =
                ToolResult { call_id: call.id.clone(), output: (*output).into(), is_error: *is_error, image: None };
            x.apply(&AgentEvent::ToolCallStarted { run, call });
            x.apply(&AgentEvent::ToolCallFinished { run, result });
        }
        x.apply(&AgentEvent::TextDelta { run, text: "ok".into() });
        if !working {
            x.apply(&AgentEvent::Completed { run });
        }
    }

    fn session() -> Session {
        Session::new(SessionId(1))
    }

    #[test]
    fn a_guide_is_told_by_its_path() {
        assert_eq!(skill_at(PATH), Some("verify-ui"));
        assert_eq!(skill_at(r".claude\skills\c4\SKILL.md"), Some("c4"));
        assert_eq!(skill_at("web/.agents/skills/css/SKILL.md"), Some("css"), "a subfolder's");
        assert_eq!(skill_at(".agents/skills/verify-ui/notes.md"), None, "another file of it");
        assert_eq!(skill_at("docs/skills/x/SKILL.md"), None);
        assert_eq!(skill_at("SKILL.md"), None);
    }

    #[test]
    fn a_card_names_skills_only_when_it_reads_nothing_else() {
        assert_eq!(names(&call("a", &one(PATH))).as_deref(), Some("verify-ui"));
        let both = r#"{"ranges":[{"path":".agents/skills/a/SKILL.md"},{"path":".agents/skills/b/SKILL.md"}]}"#;
        assert_eq!(names(&call("a", both)).as_deref(), Some("a, b"));
        let mixed = r#"{"ranges":[{"path":".agents/skills/a/SKILL.md"},{"path":"src/main.rs"}]}"#;
        assert_eq!(names(&call("a", mixed)), None);
        assert_eq!(names(&call("a", &one("src/main.rs"))), None);
        assert_eq!(names(&ToolCall { name: "edit_file".into(), ..call("a", &one(PATH)) }), None, "writing one");
    }

    /// How a guide whose read returned `output` reaches the model as 15 more prompts pass.
    fn reaches(output: &str) -> Vec<Reach> {
        let mut x = session();
        turn(&mut x, 1, &[(&one(PATH), output, false)], false);
        let mut seen = vec![loaded(&x)[0].reach];
        for n in 2..=16 {
            turn(&mut x, n, &[], false);
            let reach = loaded(&x)[0].reach;
            if seen.last() != Some(&reach) {
                seen.push(reach);
            }
        }
        assert_eq!(loaded(&x)[0].prompt, 1);
        seen
    }

    #[test]
    fn a_guide_stays_whole_as_prompts_pass_unless_it_is_past_the_budget() {
        let guide = "a line of the guide\n".repeat(1000); // 20 KB: past what other results keep.
        assert_eq!(reaches(&guide), [Reach::Whole]);
        let huge = "a line of the guide\n".repeat(replay::SKILL_DOCS_MAX / 10);
        assert_eq!(reaches(&huge), [Reach::Part, Reach::Gone], "ages as any other result");
    }

    #[test]
    fn a_guide_past_the_budget_is_whole_only_while_its_run_works() {
        let long = "x".repeat(replay::SKILL_DOCS_MAX + 1);
        let mut x = session();
        turn(&mut x, 1, &[(&one(PATH), &long, false)], true);
        assert_eq!(loaded(&x)[0].reach, Reach::Whole);
        x.apply(&AgentEvent::Completed { run: RunId(1) });
        assert_eq!(loaded(&x)[0].reach, Reach::Part, "the next prompt sends it shortened");
    }

    #[test]
    fn a_failed_read_loads_nothing_and_a_part_is_a_part() {
        let mut x = session();
        turn(&mut x, 1, &[(&one(PATH), "could not open it", true)], false);
        assert!(loaded(&x).is_empty());
        let cut = "     1\tname\n\n(Lines 1–1 of `x`; there is more. Read on with offset 2.)";
        turn(&mut x, 2, &[(&one(PATH), cut, false)], false);
        assert_eq!(loaded(&x)[0].reach, Reach::Part);
    }

    #[test]
    fn a_list_of_files_tells_each_apart() {
        let file = |name: &str| serde_json::json!({ "path": format!(".agents/skills/{name}/SKILL.md") });
        let arguments = serde_json::json!({ "ranges": [file("a"), file("b"), file("c")] }).to_string();
        let output = "\".agents/skills/a/SKILL.md\" (disk)\nlines: 1–1\n     1\tx\n\n\
                      \".agents/skills/b/SKILL.md\" (disk)\nlines: 1–1\nnext_offset: 2\n     1\tx\n\n\
                      \".agents/skills/c/SKILL.md\": not there\n\n";
        let mut x = session();
        turn(&mut x, 1, &[(&arguments, output, false)], false);
        let got: Vec<_> = loaded(&x).into_iter().map(|s| (s.name, s.reach)).collect();
        assert_eq!(got, [("b".to_owned(), Reach::Part), ("a".to_owned(), Reach::Whole)]);
    }

    #[test]
    fn a_guide_read_in_pieces_is_whole_once_they_join_up() {
        let part = |offset: u64| serde_json::json!({ "path": PATH, "offset": offset, "limit": 2 }).to_string();
        let first = "     1\ta\n     2\tb\n\n(Lines 1–2 of `x`; there is more. Read on with offset 3.)";
        let mut x = session();
        turn(&mut x, 1, &[(&part(1), first, false), (&part(4), "     4\td\n", false)], false);
        assert_eq!(loaded(&x)[0].reach, Reach::Part, "line 3 is missing");
        let mut x = session();
        turn(&mut x, 1, &[(&part(1), first, false), (&part(3), "     3\tc\n", false)], false);
        let got = loaded(&x);
        assert_eq!((got[0].reach, got[0].reads), (Reach::Whole, 1), "read once, in two pieces");
    }

    #[test]
    fn a_list_may_hold_two_pieces_of_one_guide() {
        let arguments =
            serde_json::json!({ "ranges": [{ "path": PATH, "offset": 3 }, { "path": PATH, "limit": 2 }] }).to_string();
        let output = format!(
            "{PATH:?} (disk)\nlines: 3–4\n     3\tc\n     4\td\n\n{PATH:?} (disk)\nlines: 1–2\nnext_offset: 3\n     1\ta\n     2\tb\n\n"
        );
        let mut x = session();
        turn(&mut x, 1, &[(&arguments, &output, false)], false);
        assert_eq!(loaded(&x)[0].reach, Reach::Whole);
    }

    #[test]
    fn reading_again_counts_once_at_its_last_read() {
        let mut x = session();
        turn(&mut x, 1, &[(&one(PATH), "guide", false)], false);
        turn(&mut x, 2, &[(&one(".agents/skills/b/SKILL.md"), "guide", false)], false);
        turn(&mut x, 3, &[(&one(PATH), "guide", false)], false);
        let got = loaded(&x);
        assert_eq!(got.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["verify-ui", "b"]);
        assert_eq!((got[0].reads, got[0].prompt, got[0].at.1.0.as_str()), (2, 3, "3-0"));
    }

    #[test]
    fn a_summary_stands_for_the_guides_before_it() {
        let mut x = session();
        turn(&mut x, 1, &[(&one(PATH), "guide", false)], false);
        turn(&mut x, 2, &[], false);
        let at = x.messages.iter().rposition(|m| m.role == MessageRole::User).unwrap();
        x.messages.insert(at, Message::new(MessageId(900), MessageRole::Summary, "what was said"));
        assert_eq!(loaded(&x)[0].reach, Reach::Gone);
    }

    #[test]
    fn a_summary_made_mid_run_leaves_what_the_run_read_in_doubt() {
        let mut x = session();
        turn(&mut x, 1, &[(&one(PATH), "guide", false)], true);
        x.messages.insert(0, Message::new(MessageId(900), MessageRole::Summary, "what it did so far"));
        assert_eq!(loaded(&x)[0].reach, Reach::Part);
    }
}
