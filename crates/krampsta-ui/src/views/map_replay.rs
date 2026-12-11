//! The bar under the repository map while a session is replayed on it (`map_replay.rs`): play
//! or pause, a slider through the steps, the step on screen with its lines and the context it
//! had, the speed, and the change it made as a diff. Without a replay, a button replays the
//! selected session.

use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Progress, SegmentedControl, Slider};

use crate::components::timeline::StepKind;
use crate::components::{icons, inline_diff};
use crate::keys;
use crate::map_replay::{Beat, Play, Replay, SPEEDS};
use crate::state::KrampstaApp;

/// The most lines of a change's diff the bar shows.
const DIFF_LINES: usize = 6;
/// The widest the session's title gets beside its step, so the step keeps the room.
const TITLE_MAX_W: f32 = 140.0;

/// The header's button that replays the selected session, if it has anything to replay.
pub fn start_button(s: &KrampstaApp, k: &Kit) -> Option<El> {
    if s.repo_map.replay.is_some() {
        return None;
    }
    let x = s.session(s.selected).filter(|x| x.messages.iter().any(|m| !m.tool_calls.is_empty()))?;
    let id = x.id;
    Some(
        Button::new("Replay")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .help(format!("Replay “{}” on the map, sped up", x.title))
            .on_press(move |s: &mut KrampstaApp| {
                s.replay_on_map(id);
            })
            .build(k)
            .key(keys::REPLAY_START),
    )
}

/// The bar, while a replay is on.
pub fn bar(s: &KrampstaApp, k: &Kit) -> Option<El> {
    let r = s.repo_map.replay.as_ref()?;
    let beat = r.beats.get(r.at)?;
    let playing = matches!(r.play, Play::Playing { .. });
    let last = r.beats.len().saturating_sub(1);
    #[expect(clippy::cast_precision_loss, reason = "a step count shown on a slider")]
    let (at, end) = (r.at as f32, last.max(1) as f32);
    let controls = row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(
            Button::new(if playing { "Pause" } else { "Play" })
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut KrampstaApp| s.toggle_replay())
                .build(k)
                .key(keys::REPLAY_PLAY),
        )
        .child(
            col().grow(1.0).min_w(0.0).child(
                Slider::new(keys::REPLAY_SLIDER, at)
                    .range(0.0..=end)
                    .step(1.0)
                    .label("Step")
                    .hide_label()
                    .value_text(format!("Step {} of {}", r.at + 1, r.beats.len()))
                    .fill()
                    .on_change(|s: &mut KrampstaApp, value: f32, _done: bool| {
                        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a step index")]
                        s.seek_replay(value.round().max(0.0) as usize);
                    })
                    .build(k),
            ),
        )
        .child(text(format!("{} / {}", r.at + 1, r.beats.len())).font(k.ty.small).color(k.c.text_muted))
        .child(speed(r, k))
        .children(cut_buttons(s, r, beat, k))
        .child(
            Button::new("Close")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut KrampstaApp| s.close_replay())
                .build(k)
                .key(keys::REPLAY_CLOSE),
        );
    let mut step = row()
        .key(keys::REPLAY_STEP)
        .w_full()
        .gap(10.0)
        .items_center()
        .child(
            text(format!("{}:", r.title))
                .font(k.ty.small)
                .color(k.c.text_faint)
                .truncate()
                .shrink()
                .min_w(0.0)
                .max_w(TITLE_MAX_W),
        )
        .child(
            text(beat.label.clone())
                .font(if beat.kind == StepKind::Prompt { k.ty.small_medium } else { k.ty.small })
                .color(if beat.kind == StepKind::Failed { k.c.danger.icon } else { k.c.text_strong })
                .truncate()
                .shrink()
                .min_w(0.0)
                .grow(1.0),
        );
    if let StepKind::Change { adds, dels } = beat.kind {
        step = step
            .child(text(format!("+{adds}")).font(k.ty.small).color(k.c.success.icon))
            .child(text(format!("−{dels}")).font(k.ty.small).color(k.c.danger.icon));
    }
    let used = beat.context;
    step = step
        .child(text("Context").font(k.ty.small).color(k.c.text_faint))
        .child(col().w(64.0).child(Progress::new(Some(used.min(1.0))).build(k)))
        .child(
            text(crate::components::context_menu::percent(used))
                .font(k.ty.small)
                .color(if used >= crate::context::auto_at() { k.c.warning.icon } else { k.c.text_muted }),
        );
    let diff =
        beat.call.as_ref().and_then(|c| s.card_diffs.get(c)).filter(|_| matches!(beat.kind, StepKind::Change { .. }));
    Some(
        col()
            .key(keys::REPLAY)
            .w_full()
            .gap(8.0)
            .child(controls)
            .child(step)
            .children(diff.map(|d| col().w_full().child(inline_diff::view_lines(d, DIFF_LINES, k)))),
    )
}

/// Fork the session at the step on screen, or rewind it there (`cut.rs`).
fn cut_buttons(s: &KrampstaApp, r: &Replay, beat: &Beat, k: &Kit) -> [El; 2] {
    let (session, cut) = (r.session, beat.cut);
    let running = s.session(session).is_some_and(|x| x.status.is_running());
    let button = crate::components::timeline::cut_action;
    [
        button(&icons::BRANCH, cut.fork_label(), cut.fork_blocked(running))
            .on_press(move |s: &mut KrampstaApp| s.fork_at(session, cut))
            .build(k)
            .key(keys::REPLAY_FORK),
        button(&icons::UNDO, cut.rewind_label(), cut.rewind_blocked(running))
            .on_press(move |s: &mut KrampstaApp| s.rewind_at(session, cut))
            .build(k)
            .key(keys::REPLAY_REWIND),
    ]
}

fn speed(r: &Replay, k: &Kit) -> El {
    let labels: Vec<String> = SPEEDS.iter().map(|n| format!("{n}×")).collect();
    let picked = SPEEDS.iter().position(|n| *n == r.speed);
    SegmentedControl::new(&labels, picked)
        .label("Speed")
        .fit()
        .on_pick(|s: &mut KrampstaApp, i: usize, _: &mut Tx| {
            if let Some(n) = SPEEDS.get(i) {
                s.set_replay_speed(*n);
            }
        })
        .build(k)
        .key(keys::REPLAY_SPEED)
}
