//! A message in the transcript: the user's on the right in a bubble, the agent's on the left
//! as Markdown with each tool call where it came in the text.

use krampsta_core::{Message, MessageId, MessageRole, Part, SessionId};
use rune::{El, ImageMenu, Tx, col, el, icon, row, text};
use rune_kit::markdown::MarkdownStyle;
use rune_kit::{Kit, Markdown, Spinner};

use crate::components::{code_copy, diagram_open, icons, reasoning, shimmer, summary, tool_card};
use crate::images::MessageImage;
use crate::keys;
use crate::state::KrampstaApp;
use crate::theme;

/// `streaming`: the message's run is still writing it. `by_user`: it holds a command the user
/// ran themselves (`!cargo test`), not the agent's reply.
pub fn view(s: &KrampstaApp, session: SessionId, m: &Message, streaming: bool, by_user: bool, k: &Kit) -> El {
    // Unkeyed: its row in the transcript carries the message's key (`views/chat.rs`).
    match m.role {
        MessageRole::User => user(s, session, m, k),
        MessageRole::Assistant => assistant(s, session, m, streaming, by_user, k),
        MessageRole::Summary => summary::view(m, s.open_reasoning.contains(&m.id), k),
        MessageRole::System | MessageRole::Tool => {
            text(m.content.clone()).font(k.ty.small).color(k.c.text_faint).wrap().selectable(true)
        }
    }
}

fn user(s: &KrampstaApp, session: SessionId, m: &Message, k: &Kit) -> El {
    // It shrinks to the column when that is narrower than its 600 pt: in a row nothing yields
    // unless it says so, and long lines would run off the left edge.
    let mut bubble = col()
        .max_w(600.0)
        .min_w(0.0)
        .shrink()
        .gap(8.0)
        .px(14.0)
        .py(10.0)
        .radius(k.radius.lg)
        .fill(k.c.layer_02)
        .border(1.0, k.c.border_weak);
    if !m.content.is_empty() {
        // A command the user runs (`!cargo test`) reads as one.
        let font = if krampsta_agent::command::parse(&m.content).is_some() { k.ty.mono } else { k.ty.body };
        // A long one shows its first lines until unfolded (`fold.rs`).
        let folded = crate::fold::fold(&m.content);
        let open = folded.is_some() && s.is_unfolded(session, m.id);
        let shown = match folded {
            Some(f) if !open => &m.content[..f.end],
            _ => m.content.as_str(),
        };
        bubble = bubble.child(text(shown.to_owned()).font(font).color(k.c.text_base).wrap().selectable(true));
        if let Some(f) = folded {
            bubble = bubble.child(fold_button(session, m.id, f, open, k));
        }
    }
    if !m.images.is_empty() {
        bubble = bubble.child(images(s, session, m, k));
    }
    row().role("group").label("You").w_full().justify_end().child(bubble)
}

/// A user message's images, decoded off the UI thread (`images.rs`); until then, a line says so.
/// Several go side by side, smaller, each under its number (`#2`), as the text names them.
fn images(s: &KrampstaApp, session: SessionId, m: &Message, k: &Kit) -> El {
    let numbered = m.images.len() > 1;
    // One shows at its thumbnail's size (320 × 240 at most); several, at most 200 pt across.
    let largest = if numbered { 200.0 } else { f32::INFINITY };
    let states = s.message_images(session, m.id);
    let shown = (0..m.images.len()).map(|i| {
        let name = if numbered { format!("Image #{}", i + 1) } else { "Attached image".to_owned() };
        let image = match states.get(i) {
            Some(MessageImage::Ready(pixels)) => {
                let (width, height) = pixels.size();
                let scale = (largest / width.max(height).max(1) as f32).min(1.0);
                el().key(keys::message_image(m.id, i))
                    .role("img")
                    .label(name)
                    .size(width as f32 * scale, height as f32 * scale)
                    .radius(k.radius.md)
                    .clip_rounded(k.radius.md)
                    .pixels(pixels)
            }
            Some(MessageImage::Unreadable) => {
                text(format!("{name} can't be shown.")).font(k.ty.small).color(k.c.text_faint)
            }
            Some(MessageImage::Loading) | None => {
                text(format!("Loading {}…", name.to_lowercase())).font(k.ty.small).color(k.c.text_faint)
            }
        };
        if numbered {
            col().gap(4.0).child(text(format!("#{}", i + 1)).font(k.ty.small).color(k.c.text_muted)).child(image)
        } else {
            image
        }
    });
    row().gap(8.0).wrap().children(shown)
}

/// Unfolds a long message ("22 more lines") or folds it again ("Show less").
fn fold_button(session: SessionId, id: MessageId, f: crate::fold::Fold, open: bool, k: &Kit) -> El {
    let label = if open { "Show less".to_owned() } else { f.label() };
    let mut button = row()
        .key(keys::message_fold(id))
        .role("button")
        .label(label.clone())
        .expanded(open)
        .focusable(true)
        .focus_ring(2.0, 0.0, k.c.border_focus)
        .h(24.0)
        .px(6.0)
        .ml(-6.0)
        .gap(4.0)
        .items_center()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .on_press(move |s: &mut KrampstaApp| s.toggle_fold(session, id))
        .child(text(label).font(k.ty.small).color(k.c.text_muted));
    if !open {
        button = button.child(icon(&icons::CHEVRON_DOWN, 12.0).color(k.c.icon_weaker));
    }
    row().child(button)
}

fn assistant(s: &KrampstaApp, session: SessionId, m: &Message, streaming: bool, by_user: bool, k: &Kit) -> El {
    // Every child here is keyed: the reasoning can arrive in a later round, ahead of the parts
    // already shown, and must not take over their state.
    let header = row()
        .key(keys::message_header(m.id))
        .gap(8.0)
        .items_center()
        .child(icon(&icons::KRAMPSTA, 16.0).color(theme::accent(k.dark)))
        .child(text(MessageRole::Assistant.label()).font(k.ty.ui_medium).color(k.c.text_base));
    // The user's own command: its card alone, without the agent's name over it.
    let mut out = if by_user {
        col().role("group").label("Your command").w_full().gap(10.0)
    } else {
        col().role("group").label("Krampsta").w_full().gap(10.0).child(header)
    };
    if !m.reasoning.is_empty() {
        out = out.child(reasoning::view(m, streaming, s.open_reasoning.contains(&m.id), k));
    }
    // While it streams, the text comes out at a steady pace (`pace.rs`), not as it arrives; a
    // card waits for the text written before it.
    let shown = s.shown_len(session, m.id, m.content.len());
    let parts = m.parts(shown);
    // So does the card of the call it is writing now.
    let writing = m.writing.as_ref().filter(|_| streaming && shown >= m.content.len());
    let writing = writing.map(|call| tool_card::writing(m.id, call, k));
    if !parts.iter().any(|p| matches!(p, Part::Text(_))) && streaming && m.reasoning.is_empty() {
        // Still waiting for words (with reasoning streaming, its "Thinking" header says so).
        // Cards come first, as they did before any text.
        out = out.children(parts.iter().enumerate().map(|(i, p)| part(s, session, m, p, i, false, k)));
        return out.child(writing.unwrap_or_else(|| working(k)));
    }
    let last = parts.len().saturating_sub(1);
    // Only the text that is still arriving streams: earlier stretches are whole.
    out.children(parts.iter().enumerate().map(|(i, p)| part(s, session, m, p, i, streaming && i == last, k)))
        .children(writing)
}

/// One stretch of the reply: its text as Markdown, or the cards of calls made together.
/// `index` tells its code blocks apart from the other stretches'.
fn part(s: &KrampstaApp, session: SessionId, m: &Message, p: &Part<'_>, index: usize, streaming: bool, k: &Kit) -> El {
    match p {
        Part::Calls(calls) => {
            let cards = calls.iter().map(|c| {
                let pending = m.run.is_some_and(|run| s.commands_with_pending_changes.contains(&(run, c.id.clone())));
                let change = s.card_diffs.get(&c.id);
                let open = s.open_tools.contains(&c.id);
                tool_card::view(c, m.result_for(c), m.live_output_for(c), open, pending, change, k)
            });
            col().key(keys::message_part(m.id, index)).w_full().gap(8.0).children(cards)
        }
        Part::Text(shown) => {
            // A diagram still arriving, too wide for the column, shrinks until it fits whole.
            let style = MarkdownStyle::from_kit(k).diagram_max_width(s.text_width()).diagram_min_scale(0.0);
            // Each word fades in as it comes out; a finished message mounts whole.
            // Once written whole, its diagrams are canvases to move around (`diagram_open.rs`).
            let inline = (!streaming && shown.contains("```mermaid"))
                .then(|| diagram_open::canvases(s, session, m.id, index, shown, &style, k));
            let mut body = Markdown::new((*shown).to_owned())
                .style(style)
                .streaming(streaming)
                .reveal(theme::WORD_FADE)
                .selectable(true)
                .on_link_tx(move |s: &mut KrampstaApp, url: &str, tx: &mut Tx| s.open_link(session, url, tx));
            // The project's images show inline (`md_media.rs`); a press opens the file.
            if let Some(images) = s.markdown_images(session) {
                body = body.images(images).image_frame(move |el, frame| {
                    let src = frame.src.to_owned();
                    // Right-click: Copy Image and Copy Image Address, as a browser offers.
                    el.image_menu(ImageMenu::new(frame.image).address(frame.src))
                        .role("button")
                        .label(frame.alt.to_owned())
                        .on_press(move |s: &mut KrampstaApp| s.open_project_file(session, &src))
                });
            }
            // A Copy button on each code block; only stretches that have one pay for the kit's copy.
            if shown.contains("```") {
                let (id, kit) = (m.id, std::rc::Rc::new(k.clone()));
                let copied = s.copied_code.filter(|c| c.message == id && c.part == index).map(|c| c.block);
                body = body.code_frame(move |card, c| code_copy::frame(card, c, id, index, copied, &kit));
            }
            // Each diagram with an Open button for the viewer, and its canvas once written.
            if shown.contains("```mermaid") {
                let (id, kit) = (m.id, std::rc::Rc::new(k.clone()));
                body =
                    body.diagram_frame(move |card, d| diagram_open::frame(card, d, id, index, inline.as_ref(), &kit));
            }
            // Its own key: the stretches before it never shift what it has revealed.
            col().key(keys::message_part(m.id, index)).w_full().child(body.build(k))
        }
    }
}

/// Waiting for the reply's first words. Not reasoning: that one is the "Thinking" block.
fn working(k: &Kit) -> El {
    row()
        .gap(8.0)
        .items_center()
        .child(Spinner::new().size(12.0).color(theme::accent(k.dark)).build(k))
        .child(shimmer::view(keys::WORKING, "Working…", k.ty.ui, k.c.text_faint, k.c.text_base))
}
