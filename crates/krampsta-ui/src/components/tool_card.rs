//! A tool call in the transcript, as a card: the tool, its main argument and how it went in a
//! header that folds the arguments and output away. A failed call keeps its error in sight.

use krampsta_agent::ask::{self, Question};
use krampsta_agent::command::{self, Confinement, Ended};
use krampsta_agent::plan::{self, Plan, StepStatus};
use krampsta_core::{MessageId, ToolCall, ToolResult, WritingCall};
use rune::{El, col, el, icon, row, text};
use rune_kit::diff::FileDiff;
use rune_kit::{Kit, Spinner, glyphs};

use crate::components::{icons, inline_diff};
use crate::keys;
use crate::state::KrampstaApp;
use crate::theme;

/// Output lines an open card shows; the rest is cut with an ellipsis.
const OUTPUT_LINES: usize = 40;
/// Arguments longer than this (a whole file to write) aren't parsed for the header.
const SUMMARY_SOURCE_MAX: usize = 2048;
/// The argument keys that name what a call is about, most telling first.
const SUMMARY_KEYS: [&str; 6] = ["command", "pattern", "query", "url", "path", "file"];

/// How a call stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Running,
    Done,
    Failed,
}

impl Outcome {
    fn of(result: Option<&ToolResult>) -> Outcome {
        match result {
            None => Outcome::Running,
            Some(r) if r.is_error => Outcome::Failed,
            Some(_) => Outcome::Done,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Outcome::Running => "running",
            Outcome::Done => "done",
            Outcome::Failed => "failed",
        }
    }
}

pub fn view(
    call: &ToolCall,
    result: Option<&ToolResult>,
    live: Option<&str>,
    open: bool,
    pending: bool,
    change: Option<&FileDiff>,
    k: &Kit,
) -> El {
    let outcome = Outcome::of(result);
    // A plan shows as its checklist, drawn from the call (bounded: `plan::MAX_ARGUMENTS`).
    if call.name == plan::TOOL
        && outcome != Outcome::Failed
        && let Ok(plan) = Plan::parse(&call.arguments)
    {
        return plan_card(call, &plan, outcome, k);
    }
    // A question shows what was asked and what the person answered.
    if call.name == ask::TOOL
        && let Ok(question) = Question::parse(&call.arguments)
    {
        return crate::components::question_card::view(call, &question, result, k);
    }
    // Checks show each step: how it ended, how long it took and what is wrong.
    if call.name == krampsta_agent::checks::TOOL
        && let Some(report) = result.and_then(|r| crate::components::checks_card::report(call, r))
    {
        let card = crate::components::checks_card::view(call, &report, header(call, None, outcome, open, k), k);
        return if open { card.child(body(call, result, k)) } else { card };
    }
    let border = if outcome == Outcome::Failed { k.c.danger.icon } else { k.c.border_weak };
    let ended = result.filter(|_| call.name == command::TOOL).and_then(|r| command::ended(&r.output));
    let mut card = col().w_full().radius(k.radius.md).fill(k.c.layer_01).border(1.0, border).child(header(
        call,
        ended.as_ref(),
        outcome,
        open,
        k,
    ));
    if let Some(r) = result.filter(|_| outcome == Outcome::Failed && !open) {
        // A command that printed nothing says how it ended instead.
        let first = match &ended {
            Some(e) => first_line(e.printed).map_or_else(|| format!("Command {}", e.outcome), str::to_owned),
            None => first_line(&r.output).unwrap_or_default().to_owned(),
        };
        card = card.child(text(first).font(k.ty.small).color(k.c.danger.icon).truncate().px(12.0).pb(10.0));
    }
    if pending {
        card = card.child(
            text("Commands read files from disk. Unapplied changes were present when this command was requested.")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .px(12.0)
                .pb(10.0),
        );
    }
    // A running command shows where it is: its last lines, open or not.
    if let Some(live) = live.filter(|l| result.is_none() && !l.trim().is_empty()) {
        let tail = text(last_lines(live, LIVE_LINES).to_owned()).font(k.ty.mono).color(k.c.text_muted).wrap_anywhere();
        let pane = col().w_full().px(10.0).py(8.0).radius(k.radius.sm).fill(k.c.layer_02).child(tail);
        card = card.child(col().key(keys::tool_live(&call.id)).w_full().px(12.0).pb(12.0).child(pane));
    }
    // The change a call proposed shows in its card, open or not: what the agent did, at a glance.
    if let Some(diff) = change {
        card = card
            .child(col().key(keys::tool_diff(&call.id)).w_full().px(12.0).pb(12.0).child(inline_diff::view(diff, k)));
    }
    if open {
        card = card.child(body(call, result, k));
    }
    card
}

/// A call the model is still writing in `message`: the tool, what it is about once known, and how
/// much has arrived, so a long one (a whole file) is seen to move. Nothing to open yet.
pub fn writing(message: MessageId, call: &WritingCall, k: &Kit) -> El {
    let mut title = title(&call.name, k);
    if let Some(about) = &call.about {
        title = title.child(subject(about.clone(), k));
    }
    let progress = if call.bytes == 0 {
        "Writing…".to_owned()
    } else {
        format!("Writing… {}", crate::repo_map::size_text(call.bytes as u64))
    };
    let status = row()
        .gap(12.0)
        .items_center()
        .child(text(progress).font(k.ty.small).color(k.c.text_faint))
        .child(Spinner::new().size(12.0).color(theme::accent(k.dark)).build(k));
    row()
        .key(keys::tool_writing(message))
        .role("group")
        .label(format!("Writing a call to {}", call.name))
        .w_full()
        .h(40.0)
        .px(12.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_weak)
        .child(title)
        .child(status)
}

/// A card's tool, ready for its [`subject`].
fn title(name: &str, k: &Kit) -> El {
    titled(&icons::TOOL, name, k)
}

/// [`title`] with an icon of its own.
fn titled(glyph: &'static rune::Icon, name: &str, k: &Kit) -> El {
    row()
        .gap(8.0)
        .items_center()
        .shrink()
        .min_w(0.0)
        .child(icon(glyph, 14.0).color(k.c.icon_muted))
        .child(text(name.to_owned()).font(k.ty.ui_medium).color(k.c.text_base))
}

/// What a card's call is about, cut to the room there is.
fn subject(about: String, k: &Kit) -> El {
    text(about).font(k.ty.mono).color(k.c.text_muted).truncate().shrink().min_w(0.0)
}

/// The agent's plan: how far along it is, then each step with where it stands.
fn plan_card(call: &ToolCall, plan: &Plan, outcome: Outcome, k: &Kit) -> El {
    let (done, total) = (plan.completed(), plan.steps.len());
    let status = match outcome {
        Outcome::Running => Spinner::new().size(12.0).color(theme::accent(k.dark)).build(k),
        Outcome::Done | Outcome::Failed => icon(&icons::CHECK, 14.0).color(k.c.icon_muted),
    };
    let header = row()
        .key(keys::tool(&call.id))
        .role("group")
        .label(format!("Plan, {done} of {total} steps done"))
        .w_full()
        .h(40.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .child(icon(&icons::CHECKLIST, 14.0).color(k.c.icon_muted))
        .child(text("Plan").font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(format!("{done}/{total}")).font(k.ty.small).color(k.c.text_muted))
        .child(el().grow(1.0))
        .child(status);
    let mut list = col().key(keys::plan(&call.id)).w_full().gap(6.0).px(12.0).pb(12.0).children(plan_steps(plan, k));
    if let Some(note) = &plan.note {
        list = list.child(text(note.clone()).font(k.ty.small).color(k.c.text_faint).wrap().mt(2.0));
    }
    col().w_full().radius(k.radius.md).fill(k.c.layer_01).border(1.0, k.c.border_weak).child(header).child(list)
}

/// A plan's steps, one row each with a mark for where it stands.
pub(crate) fn plan_steps(plan: &Plan, k: &Kit) -> Vec<El> {
    plan.steps
        .iter()
        .map(|step| {
            let (mark, ink, font) = match step.status {
                StepStatus::Completed => {
                    (icon(&icons::CIRCLE_CHECK, 14.0).color(k.c.icon_muted), k.c.text_faint, k.ty.ui)
                }
                StepStatus::InProgress => {
                    (icon(&icons::CHEVRON_RIGHT, 14.0).color(theme::accent(k.dark)), k.c.text_base, k.ty.ui_medium)
                }
                StepStatus::Pending => (icon(&icons::DASH, 14.0).color(k.c.icon_weaker), k.c.text_muted, k.ty.ui),
            };
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(mark)
                .child(text(step.text.clone()).font(font).color(ink).wrap())
        })
        .collect()
}

/// Lines of live output a running call shows.
const LIVE_LINES: usize = 8;

/// The last `n` lines of `text`, found from its end: the cost is the tail, not the whole text.
fn last_lines(text: &str, n: usize) -> &str {
    let text = text.trim_end_matches(['\n', '\r']);
    let start = text.rmatch_indices('\n').nth(n.saturating_sub(1)).map_or(0, |(i, _)| i + 1);
    &text[start..]
}

/// The first line of `text` with something on it.
fn first_line(text: &str) -> Option<&str> {
    text.lines().find(|l| !l.trim().is_empty())
}

/// What a finished command's header says of how it ran: "No output" when it printed nothing,
/// and whether the sandbox held it. Nothing when it printed and the sandbox was off.
fn ran(call: &ToolCall, ended: &Ended<'_>, outcome: Outcome, k: &Kit) -> Option<El> {
    let silent = outcome == Outcome::Done && first_line(ended.printed).is_none();
    // A lock where it held; without it, the word alone (a failed card has its own warning sign).
    let sandbox = match ended.confinement {
        Confinement::Full => Some((Some(&glyphs::LOCK), "sandbox", k.c.text_faint)),
        Confinement::Partial => Some((Some(&glyphs::LOCK), "partly sandboxed", k.c.warning.icon)),
        Confinement::Unavailable => Some((None, "no sandbox", k.c.warning.icon)),
        Confinement::Off => None,
    };
    if !silent && sandbox.is_none() {
        return None;
    }
    let mut note = row().key(keys::tool_ran(&call.id)).gap(10.0).items_center();
    if silent {
        note = note.child(text("No output").font(k.ty.small).color(k.c.text_faint));
    }
    if let Some((glyph, word, ink)) = sandbox {
        let mut badge = row().gap(4.0).items_center();
        if let Some(glyph) = glyph {
            badge = badge.child(icon(glyph, 12.0).color(ink));
        }
        note = note.child(badge.child(text(word).font(k.ty.small).color(ink)));
    }
    Some(note)
}

fn header(call: &ToolCall, ended: Option<&Ended<'_>>, outcome: Outcome, open: bool, k: &Kit) -> El {
    let mark = match outcome {
        Outcome::Running => Spinner::new().size(12.0).color(theme::accent(k.dark)).build(k),
        Outcome::Done => icon(&icons::CHECK, 14.0).color(k.c.icon_muted),
        Outcome::Failed => icon(&icons::WARNING, 14.0).color(k.c.danger.icon),
    };
    let status = match ended.and_then(|e| ran(call, e, outcome, k)) {
        Some(note) => row().gap(12.0).items_center().child(note).child(mark),
        None => mark,
    };
    let id = call.id.clone();
    // Reading a skill's guide is loading it: the card says so, and which.
    let (title, label) = if let Some(names) = crate::loaded_skills::names(call) {
        let word = match outcome {
            Outcome::Running => "Loading skill",
            Outcome::Done => "Skill loaded",
            Outcome::Failed => "Skill not loaded",
        };
        let label = format!("{word}: {names}");
        (titled(&icons::SKILL, word, k).child(subject(names, k)), label)
    } else {
        let about = summary(&call.arguments).map(|s| subject(s, k));
        (title(&call.name, k).children(about), format!("Tool {} {}", call.name, outcome.word()))
    };
    row()
        .key(keys::tool(&call.id))
        .role("button")
        .label(label)
        .expanded(open)
        .focusable(true)
        .focus_ring(2.0, 0.0, k.c.border_focus)
        .w_full()
        .h(40.0)
        .px(12.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .radius(k.radius.md)
        .hover(k.c.hover)
        .on_press(move |s: &mut KrampstaApp| s.toggle_tool(&id))
        .child(title)
        .child(status)
}

fn body(call: &ToolCall, result: Option<&ToolResult>, k: &Kit) -> El {
    let mut body =
        col().w_full().gap(10.0).px(12.0).pb(12.0).child(block(k, "Arguments", call.arguments.clone(), None));
    if let Some(r) = result {
        let ink = r.is_error.then_some(k.c.danger.icon);
        body = body.child(block(k, if r.is_error { "Error" } else { "Output" }, clipped(&r.output), ink));
    }
    body
}

/// A labelled monospaced block, selectable so it can be copied.
fn block(k: &Kit, label: &str, content: String, ink: Option<rune::Color>) -> El {
    let content = if content.is_empty() { "(empty)".to_owned() } else { content };
    col().w_full().gap(4.0).child(text(label.to_owned()).font(k.ty.small_medium).color(k.c.text_faint)).child(
        col().w_full().px(10.0).py(8.0).radius(k.radius.sm).fill(k.c.layer_02).child(
            text(content)
                .font(k.ty.mono)
                .color(ink.unwrap_or(k.c.text_base))
                .wrap_anywhere()
                .selectable(true)
                .selection_color(k.selection()),
        ),
    )
}

/// The first [`OUTPUT_LINES`] lines of `output`, with "…" when there is more.
fn clipped(output: &str) -> String {
    let mut lines = output.lines();
    let kept: Vec<&str> = lines.by_ref().take(OUTPUT_LINES).collect();
    let mut out = kept.join("\n");
    if lines.next().is_some() {
        out.push_str("\n…");
    }
    out
}

/// What the call is about, for its header: the first telling string argument (`path`,
/// `command`…), or the only string one. `None` when the arguments say nothing short.
pub(crate) fn summary(arguments: &str) -> Option<String> {
    if arguments.len() > SUMMARY_SOURCE_MAX {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(arguments).ok()?;
    let object = value.as_object()?;
    let telling = SUMMARY_KEYS.iter().find_map(|key| object.get(*key).and_then(|v| v.as_str()));
    let only = || {
        let mut strings = object.values().filter_map(|v| v.as_str());
        match (strings.next(), strings.next()) {
            (Some(s), None) => Some(s),
            _ => None,
        }
    };
    let line = telling.or_else(only)?.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_output_shows_its_last_lines() {
        assert_eq!(last_lines("a\nb\nc\nd\n", 2), "c\nd");
        assert_eq!(last_lines("only", 8), "only");
        assert_eq!(last_lines("a\r\nb\r\n", 1), "b");
    }

    #[test]
    fn the_summary_picks_the_telling_argument() {
        assert_eq!(summary(r#"{"path": "src/main.rs", "limit": 20}"#).as_deref(), Some("src/main.rs"));
        assert_eq!(summary(r#"{"timeout": 5, "command": "cargo test"}"#).as_deref(), Some("cargo test"));
        assert_eq!(
            summary(r#"{"path": "src", "pattern": "fn total"}"#).as_deref(),
            Some("fn total"),
            "what, not where"
        );
        assert_eq!(summary(r#"{"name": "x"}"#).as_deref(), Some("x"), "the only string");
        assert_eq!(summary(r#"{"a": "x", "b": "y"}"#), None, "two strings, neither telling");
        assert_eq!(summary(r#"{"command": "echo a\necho b"}"#).as_deref(), Some("echo a"), "first line");
        assert_eq!(summary("not json"), None);
        assert_eq!(summary(&format!(r#"{{"path": "{}"}}"#, "a".repeat(3000))), None, "too long to parse");
    }

    #[test]
    fn long_output_is_clipped_with_an_ellipsis() {
        let long: String = (0..50).map(|i| format!("line {i}\n")).collect();
        let shown = clipped(&long);
        assert_eq!(shown.lines().count(), OUTPUT_LINES + 1);
        assert!(shown.ends_with('…'));
        assert_eq!(clipped("a\nb"), "a\nb");
    }
}
