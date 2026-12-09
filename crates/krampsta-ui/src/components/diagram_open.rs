//! Each diagram of the agent's replies (through rune-kit's `Markdown::diagram_frame`): once its
//! message is written, a canvas in the column that drag, Shift+wheel, a sideways swipe and the
//! arrows move and Ctrl+wheel zooms, while a plain wheel keeps scrolling the transcript; above
//! it a strip with an Open button for the viewer (`diagram.rs`). A diagram still arriving shows
//! rune-kit's own card, which grows as it comes; a press on it opens the viewer.

use std::cell::RefCell;
use std::collections::HashMap;

use krampsta_core::{MessageId, SessionId};
use rune::{Cursor, El, KeyEvent, Tx, WheelEvent, col, row, text};
use rune_kit::markdown::{DiagramFrame, MarkdownStyle};
use rune_kit::zoom_pan::{CanvasBounds, ZoomPanGeom};
use rune_kit::{Button, ButtonVariant, Canvas, ControlSize, Kit, ZoomPan};

use crate::components::icons;
use crate::keys;
use crate::state::KrampstaApp;
use crate::views::diagram::{arrow, sideways};

/// Room between a diagram and its canvas's edges.
const PAD: f32 = 16.0;
/// The smallest scale a diagram fits at in the column: wider than that, it moves instead.
const MIN_SCALE: f32 = 0.75;
/// The tallest a canvas in the column gets; a taller diagram moves up and down in it.
const MAX_HEIGHT: f32 = 420.0;
/// The largest a diagram zooms to in the column.
const MAX_SCALE: f32 = 4.0;

/// A reply stretch's diagram canvases, built before its Markdown, by their place among the
/// stretch's fenced blocks, with their source to check the frame against.
pub type Inline = RefCell<HashMap<usize, (String, El)>>;

/// Where a diagram's view is kept: the stretch `part` of `message`, its fenced block `block`.
pub(crate) type DiagramId = (MessageId, usize, usize);

/// The canvases of the diagrams in `shown` (stretch `part` of `message`, written whole).
pub fn canvases(
    s: &KrampstaApp,
    session: SessionId,
    message: MessageId,
    part: usize,
    shown: &str,
    style: &MarkdownStyle,
) -> Inline {
    let width = s.text_width();
    let out = mermaid_blocks(shown)
        .into_iter()
        .filter_map(|(block, src)| {
            let el = canvas(s, session, (message, part, block), &src, style, width)?;
            Some((block, (src, el)))
        })
        .collect();
    RefCell::new(out)
}

fn canvas(
    s: &KrampstaApp,
    session: SessionId,
    id: DiagramId,
    src: &str,
    style: &MarkdownStyle,
    width: f32,
) -> Option<El> {
    // Laid out for the column (a flowchart may turn to fit it) but at full size: the canvas
    // scales it, and moves it when it is still too wide.
    let style = style.clone().diagram_min_scale(1.0);
    let drawing = rune_kit::mermaid::drawing(src, &style, width)?;
    let fresh;
    let zoom = match s.inline_diagram(session, id) {
        Some(zoom) => zoom,
        None => {
            fresh = ZoomPan::default();
            &fresh
        }
    };
    // As tall as the diagram fitted to the column, up to a cap.
    let [w, h] = drawing.size;
    let fit = ((width - 2.0 * PAD) / w.max(1.0)).clamp(MIN_SCALE, 1.0);
    let height = (h * fit + 2.0 * PAD).min(MAX_HEIGHT);
    let (message, part, block) = id;
    // What the canvas measures it with, so its view knows its size from the first gesture.
    let geom = ZoomPanGeom {
        content: [w.max(1.0), h.max(1.0)],
        viewport: [width, height],
        padding: PAD,
        min_scale: MIN_SCALE,
        max_scale: MAX_SCALE,
        grows: false,
        bounds: CanvasBounds::Bounded,
    };
    let el = Canvas::new(move |s: &mut KrampstaApp| s.inline_diagram_mut(session, id, geom), drawing.size, drawing.el)
        .key(keys::diagram_card(message, part, block))
        .label("Diagram")
        .padding(PAD)
        .min_scale(MIN_SCALE)
        .max_scale(MAX_SCALE)
        .build(zoom, [width, height])
        .h(height)
        // In place of the canvas's own: a plain wheel scrolls the transcript, so reading past a
        // diagram never gets stuck in it; sideways (Shift turns a mouse wheel) it moves the diagram.
        .on_wheel(move |s: &mut KrampstaApp, e: WheelEvent, tx: &mut Tx| {
            let mut e = sideways(e);
            let zooms = e.mods.ctrl || e.mods.cmd;
            if !zooms {
                if e.dx.abs() <= e.dy.abs() {
                    return false;
                }
                e.dy = 0.0;
            }
            s.inline_diagram_mut(session, id, geom).handle_wheel(e, tx)
        })
        .on_key_preview(move |s: &mut KrampstaApp, ev: &KeyEvent, tx: &mut Tx| match arrow(ev) {
            Some(delta) => {
                s.inline_diagram_mut(session, id, geom).pan_by(delta, tx);
                true
            }
            None => false,
        })
        .fill(drawing.surface)
        .border(0.5, drawing.surface_border)
        .radius(6.0);
    Some(el)
}

/// `card` (a diagram of stretch `part` of `message`) with its strip; its canvas from `inline`
/// in place of the card once the message is written.
pub fn frame(card: El, d: &DiagramFrame<'_>, message: MessageId, part: usize, inline: Option<&Inline>, k: &Kit) -> El {
    let kind = text("Mermaid").font(k.ty.small).color(k.c.text_faint);
    let strip = row().w_full().h(28.0).items_center().justify_between().child(kind);
    if d.open {
        return col().w_full().child(strip).child(card);
    }
    let source = d.source.to_owned();
    let button = Button::new("Open")
        .icon(&icons::MAXIMIZE)
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .on_press(move |s: &mut KrampstaApp| s.open_diagram(&source))
        .build(k)
        .key(keys::diagram_open(message, part, d.index))
        .label("Open the diagram larger");
    let canvas = inline.and_then(|inline| {
        let mut inline = inline.borrow_mut();
        let matches = inline.get(&d.index).is_some_and(|(src, _)| src.trim() == d.source.trim());
        if matches { inline.remove(&d.index).map(|(_, el)| el) } else { None }
    });
    let body = match canvas {
        Some(canvas) => canvas,
        // Still being written (or drawn differently than expected): a press opens the viewer.
        None => {
            let source = d.source.to_owned();
            col()
                .key(keys::diagram_card(message, part, d.index))
                .w_full()
                .cursor(Cursor::Pointer)
                .role("button")
                .label("Open the diagram larger")
                .on_press(move |s: &mut KrampstaApp| s.open_diagram(&source))
                .child(card)
        }
    };
    col().w_full().child(strip.child(button)).child(body)
}

/// The Mermaid fences of `text`, by their place among its fenced blocks (code ones included),
/// each with its lines, the fence's indent taken off.
pub(crate) fn mermaid_blocks(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut count = 0;
    // The open fence: its character, length, indent, and the diagram's lines if it is one.
    let mut open: Option<(char, usize, usize, Option<String>)> = None;
    for line in text.lines() {
        let body = line.trim_start();
        let indent = line.len() - body.len();
        let mark = body.chars().next().filter(|c| *c == '`' || *c == '~');
        let run = mark.map_or(0, |c| body.chars().take_while(|x| *x == c).count());
        match &mut open {
            Some((c, len, fence_indent, lines)) => {
                if mark == Some(*c) && run >= *len && body[run..].trim().is_empty() {
                    if let Some(src) = lines.take() {
                        out.push((count, src));
                    }
                    count += 1;
                    open = None;
                } else if let Some(src) = lines {
                    let cut = line.len() - line.trim_start().len();
                    src.push_str(&line[cut.min(*fence_indent)..]);
                    src.push('\n');
                }
            }
            None if run >= 3 && indent < 4 => {
                let info = body[run..].trim();
                let diagram = info.split_whitespace().next() == Some("mermaid");
                open = Some((mark.unwrap_or('`'), run, indent, diagram.then(String::new)));
            }
            None => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::mermaid_blocks;

    #[test]
    fn finds_mermaid_fences_by_their_place_among_fenced_blocks() {
        let text = "Intro\n\n```rust\nfn main() {}\n```\n\n```mermaid\ngraph LR\n  A --> B\n```\n\n- list\n  ```mermaid\n  graph TD\n    C --> D\n  ```\n";
        let blocks = mermaid_blocks(text);
        assert_eq!(blocks, vec![(1, "graph LR\n  A --> B\n".to_owned()), (2, "graph TD\n  C --> D\n".to_owned())]);
    }

    #[test]
    fn a_fence_shown_inside_another_is_not_a_diagram() {
        let text = "````markdown\n```mermaid\ngraph LR\n```\n````\n";
        assert!(mermaid_blocks(text).is_empty());
    }

    #[test]
    fn an_unclosed_fence_is_not_drawn_here() {
        assert!(mermaid_blocks("```mermaid\ngraph LR\n  A --> B\n").is_empty());
    }
}
