//! A session's timeline: a chip beside the composer that opens, over it, every step of the
//! conversation in order (the person's prompts, the calls the agent made and
//! whether they failed, the changes it proposed and the summaries), and a press on one scrolls the
//! conversation to it. Hovered (or reached with Tab), a step offers to fork the session there or
//! rewind it (`cut.rs`). Built only while open: the chip itself is a count.

use krampsta_core::{Message, MessageRole, Session, SessionId};
use rune::{Color, El, Icon, Tx, col, icon, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit, Placement, Popover};

use crate::components::icons;
use crate::components::tool_card::summary;
use crate::cut::{Cut, cuts};
use crate::keys;
use crate::state::KrampstaApp;

/// The tallest the list gets before it scrolls, in points.
const LIST_MAX_H: f32 = 420.0;

/// One step on the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub kind: StepKind,
    pub label: String,
    /// What a press scrolls to.
    pub target: String,
    /// Where forking or rewinding here cuts.
    pub cut: Cut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    Prompt,
    Call,
    Failed,
    Change { adds: usize, dels: usize },
    Summary,
}

/// The steps of `x`, in order. `diff_of` gives the lines a call changed, if it changed any.
pub fn steps(x: &Session, diff_of: impl Fn(&krampsta_core::ToolCallId) -> Option<(usize, usize)>) -> Vec<Step> {
    let mut out = Vec::new();
    for (m, cut) in x.messages.iter().zip(cuts(&x.messages)) {
        match m.role {
            MessageRole::User => out.push(Step {
                kind: StepKind::Prompt,
                label: first_line(&m.content),
                target: keys::message(m.id),
                cut,
            }),
            MessageRole::Summary => out.push(Step {
                kind: StepKind::Summary,
                label: "Summed up the conversation".to_owned(),
                target: keys::message(m.id),
                cut,
            }),
            MessageRole::Assistant => out.extend(calls(m, cut, &diff_of)),
            MessageRole::System | MessageRole::Tool => {}
        }
    }
    out
}

fn calls<'a>(
    m: &'a Message,
    cut: Cut,
    diff_of: &'a impl Fn(&krampsta_core::ToolCallId) -> Option<(usize, usize)>,
) -> impl Iterator<Item = Step> + 'a {
    m.tool_calls.iter().map(move |c| {
        let about = summary(&c.arguments).map_or_else(|| c.name.clone(), |s| format!("{} {s}", c.name));
        let failed = m.result_for(c).is_some_and(|r| r.is_error);
        let kind = match diff_of(&c.id) {
            Some((adds, dels)) if !failed => StepKind::Change { adds, dels },
            _ if failed => StepKind::Failed,
            _ => StepKind::Call,
        };
        // The card inside its message's row: the row first, built if it isn't (the transcript
        // is virtual), then the card in it.
        Step { kind, label: about, target: format!("{}/{}", keys::message(m.id), keys::tool(&c.id)), cut }
    })
}

fn first_line(text: &str) -> String {
    text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().to_owned()
}

/// The chip, and the timeline when open; nothing while the session has no step.
pub fn chip(s: &KrampstaApp, session: SessionId, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let x = s.session(session)?;
    let open = s.views.get(&session).is_some_and(|v| v.timeline_open);
    // Counted without building the steps: the prompts and the calls.
    let count: usize = x
        .messages
        .iter()
        .map(|m| match m.role {
            MessageRole::User | MessageRole::Summary => 1,
            MessageRole::Assistant => m.tool_calls.len(),
            _ => 0,
        })
        .sum();
    if count < 2 {
        return None;
    }
    let help = format!("{count} steps. Press for the session's timeline.");
    let trigger = row()
        .key(keys::TIMELINE)
        .role("button")
        .label(help.clone())
        .help(help)
        .gap(6.0)
        .px(6.0)
        .py(3.0)
        .items_center()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .child(icon(&icons::TIMELINE, 14.0).color(k.c.text_faint))
        .child(text(count.to_string()).font(k.ty.small).color(k.c.text_faint));
    let body = if open { col().w_full().gap(8.0).child(list(s, x, k)).children(replay_button(x, k)) } else { col() };
    let built = Popover::new(keys::TIMELINE_MENU)
        .trigger(trigger)
        .title("Timeline")
        .placement(Placement::TopStart)
        .width(360.0)
        .open(open)
        .on_close(move |s: &mut KrampstaApp| s.view_mut(session).timeline_open = false)
        .child(body)
        .build(k, layer)
        .on_press(move |s: &mut KrampstaApp| {
            let open = &mut s.view_mut(session).timeline_open;
            *open = !*open;
        });
    Some(built)
}

/// The steps in order, the latest at the bottom, scrolled to it.
fn list(s: &KrampstaApp, x: &Session, k: &Kit) -> El {
    let session = x.id;
    let running = x.status.is_running();
    let all = steps(x, |id| s.card_diffs.get(id).map(crate::components::inline_diff::counts));
    let rows = all.into_iter().enumerate().map(|(i, step)| {
        let cut = step.cut;
        let (mark, ink): (&'static Icon, Color) = match step.kind {
            StepKind::Prompt => (&icons::SESSION, k.c.text_base),
            StepKind::Call => (&icons::TOOL, k.c.icon_muted),
            StepKind::Failed => (&icons::WARNING, k.c.danger.icon),
            StepKind::Change { .. } => (&icons::PENCIL, k.c.success.icon),
            StepKind::Summary => (&icons::ARCHIVE, k.c.icon_muted),
        };
        let mut line = row()
            .key(keys::timeline_step(i))
            .role("button")
            .label(step.label.clone())
            .grow(1.0)
            .min_w(0.0)
            .gap(10.0)
            .px(8.0)
            .py(5.0)
            .items_center()
            .radius(k.radius.sm)
            .hover(k.c.hover)
            .child(
                // What kind of step, by its icon.
                col().w(18.0).items_center().child(icon(mark, 13.0).color(ink)),
            )
            .child(
                text(step.label)
                    .font(if step.kind == StepKind::Prompt { k.ty.small_medium } else { k.ty.small })
                    .color(if step.kind == StepKind::Prompt { k.c.text_strong } else { k.c.text_base })
                    .truncate()
                    .shrink()
                    .min_w(0.0),
            );
        if let StepKind::Change { adds, dels } = step.kind {
            line = line
                .child(text(format!("+{adds}")).font(k.ty.small).color(k.c.success.icon))
                .child(text(format!("−{dels}")).font(k.ty.small).color(k.c.danger.icon));
        }
        let target = step.target;
        let line = line.on_press_tx(move |s: &mut KrampstaApp, tx: &mut Tx| {
            s.view_mut(session).timeline_open = false;
            tx.scroll_into_view(target.clone());
        });
        let fork = cut_action(&icons::BRANCH, cut.fork_label(), cut.fork_blocked(running))
            .on_press(move |s: &mut KrampstaApp| {
                s.view_mut(session).timeline_open = false;
                s.fork_at(session, cut);
            })
            .build(k)
            .key(keys::timeline_fork(i));
        let rewind = cut_action(&icons::UNDO, cut.rewind_label(), cut.rewind_blocked(running))
            .on_press(move |s: &mut KrampstaApp| {
                s.view_mut(session).timeline_open = false;
                s.rewind_at(session, cut);
            })
            .build(k)
            .key(keys::timeline_rewind(i));
        row()
            .w_full()
            .gap(2.0)
            .items_center()
            .hover_group()
            .child(line)
            .child(fork.group_opacity(0.0, 1.0))
            .child(rewind.group_opacity(0.0, 1.0))
    });
    col()
        .key(keys::TIMELINE_LIST)
        .w_full()
        .max_h(LIST_MAX_H)
        .min_h(0.0)
        .scroll(rune::ScrollSpec { stick_bottom: true })
        .scroll_edge_fade(12.0)
        .child(col().w_full().gap(2.0).children(rows))
}

/// A step's small action (here and on the replay's bar): `label` names it, and `blocked` says
/// why it is off, if it is.
pub(crate) fn cut_action(glyph: &'static Icon, label: &str, blocked: Option<&str>) -> IconButton {
    let help = blocked.map_or_else(|| label.trim_end_matches('…').to_owned(), |why| format!("{label} ({why})"));
    IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(rune_kit::ControlSize::Small)
        .label(label.trim_end_matches('…').to_owned())
        .help(help)
        .disabled(blocked.is_some())
}

/// Replays the session on the repository map, if it called anything.
fn replay_button(x: &Session, k: &Kit) -> Option<El> {
    let session = x.id;
    x.messages.iter().any(|m| !m.tool_calls.is_empty()).then(|| {
        rune_kit::Button::new("Replay on the map")
            .variant(rune_kit::ButtonVariant::Outline)
            .control_size(rune_kit::ControlSize::Small)
            .on_press(move |s: &mut KrampstaApp| {
                s.view_mut(session).timeline_open = false;
                s.replay_on_map(session);
            })
            .build(k)
            .key(keys::REPLAY_FROM_TIMELINE)
    })
}

#[cfg(test)]
mod tests {
    use krampsta_core::{AgentEvent, RunId, ToolCall, ToolCallId, ToolResult};

    use super::*;

    #[test]
    fn steps_follow_the_conversation_calls_failures_and_changes_told_apart() {
        let mut x = Session::new(SessionId(1));
        x.submit("Fix the parser\nplease", RunId(1)).unwrap();
        x.apply(&AgentEvent::Started { run: RunId(1) });
        let call = |id: &str, name: &str, args: &str| ToolCall {
            id: ToolCallId(id.into()),
            name: name.into(),
            arguments: args.into(),
        };
        for c in [
            call("r", "read_file", r#"{"path": "src/parse.rs"}"#),
            call("e", "edit_file", r#"{"path": "src/parse.rs"}"#),
            call("x", "run_command", r#"{"command": "cargo test"}"#),
        ] {
            x.apply(&AgentEvent::ToolCallStarted { run: RunId(1), call: c });
        }
        x.apply(&AgentEvent::ToolCallFinished {
            run: RunId(1),
            result: ToolResult {
                call_id: ToolCallId("x".into()),
                output: "failed".into(),
                is_error: true,
                image: None,
            },
        });
        let got = steps(&x, |id| (id.0 == "e").then_some((3, 1)));
        let kinds: Vec<StepKind> = got.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, [StepKind::Prompt, StepKind::Call, StepKind::Change { adds: 3, dels: 1 }, StepKind::Failed]);
        assert_eq!(got[0].label, "Fix the parser");
        assert_eq!(got[1].label, "read_file src/parse.rs");
        let reply = x.messages.iter().find(|m| m.role == MessageRole::Assistant).unwrap().id;
        let card = keys::tool(&ToolCallId("r".into()));
        assert_eq!(got[1].target, format!("{}/{card}", keys::message(reply)), "the card in its row");
    }
}
