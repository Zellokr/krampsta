//! A message in the transcript: the user's on the right in a bubble, the agent's on the left
//! as Markdown with its tool calls above.

use krampsta_core::{Message, MessageRole, SessionId};
use rune::{El, ImageMenu, Tx, col, el, icon, row, text};
use rune_kit::markdown::MarkdownStyle;
use rune_kit::{Kit, Markdown, Spinner};

use crate::components::{code_copy, icons, reasoning, shimmer, summary, tool_card};
use crate::images::MessageImage;
use crate::keys;
use crate::state::KrampstaApp;
use crate::theme;

/// `streaming`: the message's run is still writing it.
pub fn view(s: &KrampstaApp, session: SessionId, m: &Message, streaming: bool, k: &Kit) -> El {
    let body = match m.role {
        MessageRole::User => user(s, session, m, k),
        MessageRole::Assistant => assistant(s, session, m, streaming, k),
        MessageRole::Summary => summary::view(m, s.open_reasoning.contains(&m.id), k),
        MessageRole::System | MessageRole::Tool => {
            text(m.content.clone()).font(k.ty.small).color(k.c.text_faint).wrap().selectable(true)
        }
    };
    body.key(keys::message(m.id))
}

fn user(s: &KrampstaApp, session: SessionId, m: &Message, k: &Kit) -> El {
    let mut bubble = col()
        .max_w(600.0)
        .min_w(0.0)
        .gap(8.0)
        .px(14.0)
        .py(10.0)
        .radius(k.radius.lg)
        .fill(k.c.layer_02)
        .border(1.0, k.c.border_weak);
    if !m.content.is_empty() {
        bubble = bubble.child(text(m.content.clone()).font(k.ty.body).color(k.c.text_base).wrap().selectable(true));
    }
    if m.image_png.is_some() {
        // Decoded off the UI thread (`images.rs`); until then, a line says so.
        let image = match s.message_image(session, m.id) {
            Some(MessageImage::Ready(pixels)) => {
                let (width, height) = pixels.size();
                el().key(keys::message_image(m.id))
                    .role("img")
                    .label("Attached image")
                    .size(width as f32, height as f32)
                    .radius(k.radius.md)
                    .clip_rounded(k.radius.md)
                    .pixels(pixels)
            }
            Some(MessageImage::Unreadable) => {
                text("The attached image can't be shown.").font(k.ty.small).color(k.c.text_faint)
            }
            Some(MessageImage::Loading) | None => text("Loading the image…").font(k.ty.small).color(k.c.text_faint),
        };
        bubble = bubble.child(image);
    }
    row().role("group").label("You").w_full().justify_end().child(bubble)
}

fn assistant(s: &KrampstaApp, session: SessionId, m: &Message, streaming: bool, k: &Kit) -> El {
    let header = row()
        .gap(8.0)
        .items_center()
        .child(icon(&icons::KRAMPSTA, 16.0).color(theme::accent(k.dark)))
        .child(text(MessageRole::Assistant.label()).font(k.ty.ui_medium).color(k.c.text_base));
    let mut out = col().role("group").label("Krampsta").w_full().gap(10.0).child(header);
    if !m.reasoning.is_empty() {
        out = out.child(reasoning::view(m, streaming, s.open_reasoning.contains(&m.id), k));
    }
    if !m.tool_calls.is_empty() {
        let cards = m.tool_calls.iter().map(|c| {
            let pending = m.run.is_some_and(|run| s.commands_with_pending_changes.contains(&(run, c.id.clone())));
            let change = s.card_diffs.get(&c.id);
            tool_card::view(c, m.result_for(c), m.live_output_for(c), s.open_tools.contains(&c.id), pending, change, k)
        });
        out = out.child(col().w_full().gap(8.0).children(cards));
    }
    // While it streams, the text comes out at a steady pace (`pace.rs`), not as it arrives.
    let shown = &m.content[..s.shown_len(session, m.id, m.content.len())];
    if shown.is_empty() {
        // With reasoning streaming, its "Thinking" header shows the model is at work instead.
        if streaming && m.reasoning.is_empty() {
            out = out.child(working(k));
        }
    } else {
        // Each word fades in as it comes out; a finished message mounts whole.
        let style = MarkdownStyle::from_kit(k).diagram_max_width(s.text_width());
        let mut body = Markdown::new(shown.to_owned())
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
        // A Copy button on each code block; only replies that have one pay for the kit's copy.
        if shown.contains("```") {
            let (id, kit) = (m.id, std::rc::Rc::new(k.clone()));
            let copied = s.copied_code.filter(|(message, _)| *message == id).map(|(_, index)| index);
            body = body.code_frame(move |card, c| code_copy::frame(card, c, id, copied, &kit));
        }
        out = out.child(body.build(k));
    }
    out
}

/// Waiting for the reply's first words. Not reasoning: that one is the "Thinking" block.
fn working(k: &Kit) -> El {
    row()
        .gap(8.0)
        .items_center()
        .child(Spinner::new().size(12.0).color(theme::accent(k.dark)).build(k))
        .child(shimmer::view(keys::WORKING, "Working…", k.ty.ui, k.c.text_faint, k.c.text_base))
}
