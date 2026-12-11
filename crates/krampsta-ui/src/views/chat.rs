//! A conversation pane: one session's transcript and the composer under it.

use std::borrow::Cow;

use krampsta_core::{AgentStatus, MessageId, MessageRole, Session, SessionId};
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, ScrollBar, ScrollBarStyle};

use crate::components::alert::{Alert, Tone};
use crate::components::empty::Empty;
use crate::components::{composer, icons, menus, message, shimmer};
use crate::keys;
use crate::state::KrampstaApp;
use crate::theme;

pub fn view(s: &KrampstaApp, id: SessionId, k: &Kit, layer: &mut Vec<El>) -> El {
    let (content, running) = match s.session(id) {
        Some(session) if !session.messages.is_empty() => {
            (transcript(s, session, k, layer), session.status.is_running())
        }
        Some(session) => (empty_state(s.chat_width.column(), k), session.status.is_running()),
        None => (empty_state(s.chat_width.column(), k), false),
    };
    let plan = crate::plan_pill::view(s, id, k);
    let scroll = col()
        .key(keys::TRANSCRIPT_SCROLL)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .scroll_edge_fade(12.0)
        // More than a screen above the latest messages: the button that goes back down shows.
        .on_far_from_bottom_if(200.0, None, move |s: &mut KrampstaApp, far| {
            let view = s.view_mut(id);
            let changed = view.far_up != far;
            view.far_up = far;
            changed
        })
        // Room above the first message for the plan pill, when there is one.
        .child(
            col().w_full().items_center().px(28.0).pt(if plan.is_some() { 52.0 } else { 24.0 }).pb(16.0).child(content),
        )
        // The bar over its right edge, as the system shows them: always with a mouse on Windows.
        // A step stronger than the kit's, which hardly shows on the dark background.
        .scroll_bar_styled(ScrollBarStyle::from_kit(k).thumb(k.c.border_strong).thumb_hover(k.c.text_faint));
    // The scroll, with the plan floating over its top edge and the button over its bottom one
    // while it is far up.
    let mut area = col().w_full().grow(1.0).min_h(0.0).child(scroll);
    if let Some(plan) = plan {
        area = area.child(plan);
    }
    if s.views.get(&id).is_some_and(|v| v.far_up) {
        area = area.child(jump_to_latest(id, k));
    }
    let composer =
        col().w_full().items_center().px(28.0).pt(8.0).pb(18.0).child(composer::view(s, id, running, k, layer));
    col().key(keys::conversation(id)).w_full().h_full().min_h(0.0).child(area).child(composer)
}

/// A round button centred over the transcript's bottom edge: back to the latest messages.
fn jump_to_latest(id: SessionId, k: &Kit) -> El {
    // By path: split, each pane has a transcript keyed the same. The scroll bar wraps it in an
    // area keyed after it.
    let scroll = format!("{}/{s}-scroll-area/{s}", keys::conversation(id), s = keys::TRANSCRIPT_SCROLL);
    let button = IconButton::new(&icons::ARROW_DOWN)
        .variant(IconButtonVariant::Neutral)
        .control_size(ControlSize::ExtraLarge)
        .label("Go to the latest messages")
        .help("Go to the latest messages")
        .on_press_tx(move |_: &mut KrampstaApp, tx: &mut Tx| tx.scroll_to_bottom(scroll.clone()))
        .build(k)
        .key(keys::JUMP_TO_LATEST)
        .radius(999.0);
    row().pin(Some(0.0), None, Some(0.0), Some(12.0)).justify_center().child(k.elevate(button, &k.elevation.md))
}

fn transcript(s: &KrampstaApp, session: &Session, k: &Kit, layer: &mut Vec<El>) -> El {
    let running = session.status.is_running();
    let (id, dark) = (session.id, k.dark);
    // Virtual: only the messages near the screen are built and laid out, so a session of
    // thousands costs a commit what one of a few dozen does. A row is keyed by its message
    // (what the timeline and the tests reach it by, built or not), its height measured once
    // built and estimated until then. Messages are only added at the end, but for a rewind.
    // A growth stack: a message that grows (streaming) eases to its new height instead of
    // jumping, and the view pinned to the bottom follows it. The word-fade edge draws the text as
    // it comes out, unclipped, each word fading in: the feather edges clip the row at its eased
    // height, which hid each new line until the height caught up (text came out a line at a time).
    let messages = col()
        .key(keys::TRANSCRIPT)
        .role("log")
        .label("Conversation")
        .w_full()
        .gap(24.0)
        .growth(GrowthSpec { spring: rune::GROWTH, edge: rune::edge::WORD_FADE })
        .virtual_rows_append_only()
        .virtual_rows(
            session.messages.len(),
            ROW_ESTIMATE,
            move |s: &KrampstaApp, i| {
                s.session(id).and_then(|x| x.messages.get(i)).map_or(Cow::Borrowed(""), |m| keys::message(m.id).into())
            },
            move |s: &KrampstaApp, i| message_row(s, id, i, theme::kit(dark)),
        );
    menus::message_overlay(s, session, k, layer);
    let mut list = col().w_full().max_w(s.chat_width.column()).gap(24.0).child(messages);
    // Running, but the assistant hasn't started its message yet: show that it's working.
    if running && streaming(s, session).is_none() {
        list = list.child(waiting(k));
    }
    match &session.status {
        AgentStatus::Failed { error } => list = list.child(run_error(error, k)),
        AgentStatus::Cancelled => {
            list = list.child(text("Run cancelled.").font(k.ty.small).color(k.c.text_faint).key(keys::RUN_ERROR))
        }
        _ => {}
    }
    list
}

/// What a message is estimated to measure until it is built: a short prompt or reply.
const ROW_ESTIMATE: f32 = 120.0;

/// Message `i` of session `id`, with its menu: one row of the transcript.
fn message_row(s: &KrampstaApp, id: SessionId, i: usize, k: &Kit) -> El {
    let Some((x, m)) = s.session(id).and_then(|x| Some((x, x.messages.get(i)?))) else { return rune::el() };
    let streaming = streaming(s, x) == Some(m.id);
    // A reply to a `!command` is that command's output, not the agent's.
    let asked = x.messages[..i].iter().rev().find(|p| p.role == MessageRole::User);
    let by_user =
        m.role == MessageRole::Assistant && asked.is_some_and(|p| krampsta_agent::command::parse(&p.content).is_some());
    let view = message::view(s, id, m, streaming, by_user, k);
    let row = col().w_full().child(menus::message(s, x, m, view, k));
    if streaming { row.streaming(true) } else { row.arrives_whole() }
}

/// The message streaming in `x`: the last, while its run writes it and after, until the pace
/// has shown all of it.
fn streaming(s: &KrampstaApp, x: &Session) -> Option<MessageId> {
    let running = x.status.is_running();
    x.messages
        .last()
        .filter(|m| {
            m.role == MessageRole::Assistant && ((running && m.run == x.active_run()) || s.is_pacing(x.id, m.id))
        })
        .map(|m| m.id)
}

fn waiting(k: &Kit) -> El {
    row()
        .gap(8.0)
        .items_center()
        .child(rune_kit::Spinner::new().size(12.0).color(theme::accent(k.dark)).build(k))
        .child(shimmer::view(keys::STARTING, "Starting…", k.ty.ui, k.c.text_faint, k.c.text_base))
}

fn run_error(error: &str, k: &Kit) -> El {
    Alert::new(Tone::Danger, "The run failed").description(error).build(k).key(keys::RUN_ERROR)
}

fn empty_state(width: f32, k: &Kit) -> El {
    let empty = Empty::new(&icons::KRAMPSTA, "What are we building today?")
        .large()
        .mark_color(theme::accent(k.dark))
        .description("Ask Krampsta to explore the repository, explain code or plan a change.")
        .build(k);
    col().key(keys::EMPTY_STATE).w_full().max_w(width).pt(120.0).child(empty)
}
