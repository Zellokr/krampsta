//! Each diagram of the agent's replies (through rune-kit's `Markdown::diagram_frame`): once its
//! message is written, a canvas in the column that drag, Shift+wheel, a sideways swipe and the
//! arrows move, and Ctrl+wheel, a pinch, + and − (keys or buttons) zoom, while a plain wheel
//! keeps scrolling the transcript; above it a strip with the zoom buttons and an Open button for
//! the viewer (`diagram.rs`). A diagram still arriving shows rune-kit's own card, which grows as
//! it comes; a press on it opens the viewer.

use std::cell::RefCell;
use std::collections::HashMap;

use krampsta_core::{MessageId, SessionId};
use rune::{Cursor, Drag, El, KeyEvent, MagnifyEvent, MagnifyHandler, Phase, Tx, WheelEvent, col, row, text};
use rune_kit::markdown::{DiagramFrame, MarkdownStyle};
use rune_kit::zoom_pan::{CanvasBounds, ZOOM_STEP, ZoomPanGeom, ZoomPanView};
use rune_kit::{Button, ButtonVariant, Canvas, ControlSize, IconButton, IconButtonVariant, Kit, ZoomPan};

use crate::components::icons;
use crate::keys;
use crate::state::KrampstaApp;
use crate::views::diagram::{arrow, sideways};

/// Room between a diagram and its canvas's edges.
const PAD: f32 = 16.0;
/// The smallest scale a diagram first shows at in the column: wider than that, it moves instead.
const FIRST_MIN_SCALE: f32 = 0.75;
/// The largest it zooms in to.
const MAX_SCALE: f32 = 4.0;
/// The tallest a canvas in the column gets; a taller diagram moves up and down in it.
const MAX_HEIGHT: f32 = 420.0;

/// A diagram's canvas and its zoom buttons.
pub struct Built {
    canvas: El,
    zoom: El,
}

/// A reply stretch's diagram canvases, built before its Markdown, by their place among the
/// stretch's fenced blocks, with their source to check the frame against.
pub type Inline = RefCell<HashMap<usize, (String, Built)>>;

/// Where a diagram's view is kept: the stretch `part` of `message`, its fenced block `block`.
pub(crate) type DiagramId = (MessageId, usize, usize);

/// What a diagram's view starts from: how its canvas measures it, and the scale it first shows
/// at, which its first gesture holds so it does not jump.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Start {
    pub(crate) geom: ZoomPanGeom,
    pub(crate) scale: f32,
}

/// The canvases of the diagrams in `shown` (stretch `part` of `message`, written whole).
pub fn canvases(
    s: &KrampstaApp,
    session: SessionId,
    message: MessageId,
    part: usize,
    shown: &str,
    style: &MarkdownStyle,
    k: &Kit,
) -> Inline {
    let width = s.text_width();
    let out = mermaid_blocks(shown)
        .into_iter()
        .filter_map(|(block, src)| {
            let built = canvas(s, session, (message, part, block), &src, style, width, k)?;
            Some((block, (src, built)))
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
    k: &Kit,
) -> Option<Built> {
    // Laid out for the column (a flowchart may turn to fit it) but at full size: the canvas
    // scales it, and moves it when it is still too wide.
    let style = style.clone().diagram_min_scale(1.0);
    let drawing = rune_kit::mermaid::drawing(src, &style, width)?;
    // As tall as the diagram fitted to the column, up to a cap.
    let [w, h] = drawing.size;
    let first = ((width - 2.0 * PAD) / w.max(1.0)).clamp(FIRST_MIN_SCALE, 1.0);
    let height = (h * first + 2.0 * PAD).min(MAX_HEIGHT);
    // It zooms out until it shows whole, and no further.
    let whole = ((width - 2.0 * PAD) / w.max(1.0)).min((height - 2.0 * PAD) / h.max(1.0)).min(first);
    let geom = ZoomPanGeom {
        content: [w.max(1.0), h.max(1.0)],
        viewport: [width, height],
        padding: PAD,
        min_scale: whole,
        max_scale: MAX_SCALE,
        grows: false,
        bounds: CanvasBounds::Bounded,
    };
    let start = Start { geom, scale: first };
    // Untouched, it fits no smaller than it first shows; once moved, it zooms out until it shows whole.
    let fresh;
    let (zoom, min) = match s.inline_diagram(session, id) {
        Some(zoom) => (zoom, whole),
        None => {
            fresh = ZoomPan::default();
            (&fresh, FIRST_MIN_SCALE)
        }
    };
    let (message, part, block) = id;
    let key = keys::diagram_card(message, part, block);
    let focus = key.clone();
    let canvas =
        Canvas::new(move |s: &mut KrampstaApp| s.inline_diagram_lens(session, id, start), drawing.size, drawing.el)
            .key(key.clone())
            .label("Diagram")
            .padding(PAD)
            .min_scale(min)
            .max_scale(MAX_SCALE)
            .build(zoom, [width, height])
            .h(height)
            .on_drag(move |s: &mut KrampstaApp, d: &mut Drag, tx: &mut Tx| {
                if d.phase == Phase::Down {
                    tx.focus(focus.clone(), false);
                }
                s.inline_diagram_mut(session, id, start, tx).handle_drag(d, tx);
            })
            // A plain wheel scrolls the transcript, so reading past a diagram never gets stuck in
            // it; sideways (Shift turns a mouse wheel) it moves the diagram, with Ctrl it zooms.
            .on_wheel(move |s: &mut KrampstaApp, e: WheelEvent, tx: &mut Tx| {
                let mut e = sideways(e);
                let zooms = e.mods.ctrl || e.mods.cmd;
                if !zooms {
                    if e.dx.abs() <= e.dy.abs() {
                        return false;
                    }
                    e.dy = 0.0;
                }
                s.inline_diagram_mut(session, id, start, tx).handle_wheel(e, tx)
            })
            .on_magnify_handler(MagnifyHandler::new(move |s: &mut KrampstaApp, e: MagnifyEvent, tx: &mut Tx| {
                s.inline_diagram_mut(session, id, start, tx).handle_magnify(e, tx)
            }))
            // The arrows move it; +, − and 0 zoom and fit it.
            .on_key_preview(move |s: &mut KrampstaApp, ev: &KeyEvent, tx: &mut Tx| {
                let zoom = s.inline_diagram_mut(session, id, start, tx);
                match arrow(ev) {
                    Some(delta) => {
                        zoom.pan_by(delta, tx);
                        true
                    }
                    None => zoom.handle_key(ev, tx),
                }
            })
            .fill(drawing.surface)
            .border(0.5, drawing.surface_border)
            .radius(6.0);
    let step = |icon, label: &'static str, factor: f32, key: String| {
        IconButton::new(icon)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .label(label)
            .help(label)
            .on_press_tx(move |s: &mut KrampstaApp, tx: &mut Tx| {
                s.inline_diagram_mut(session, id, start, tx).zoom_by(factor, tx)
            })
            .build(k)
            .key(key)
    };
    let zoom = row()
        .gap(2.0)
        .items_center()
        .child(step(&icons::MINUS, "Zoom out", 1.0 / ZOOM_STEP, keys::diagram_zoom_out(message, part, block)))
        .child(step(&icons::PLUS, "Zoom in", ZOOM_STEP, keys::diagram_zoom_in(message, part, block)));
    Some(Built { canvas, zoom })
}

/// A fresh view of a diagram measured as `start` says, held at its first scale.
pub(crate) fn first_view(start: Start, tx: Option<&mut Tx>) -> ZoomPan {
    let mut zoom = ZoomPan::default();
    zoom.measure(start.geom);
    if let Some(tx) = tx {
        zoom.set_view(ZoomPanView::Held { scale: start.scale, pan: [0.0, 0.0] }, tx);
    }
    zoom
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
    let built = inline.and_then(|inline| {
        let mut inline = inline.borrow_mut();
        let matches = inline.get(&d.index).is_some_and(|(src, _)| src.trim() == d.source.trim());
        if matches { inline.remove(&d.index).map(|(_, built)| built) } else { None }
    });
    let Some(Built { canvas, zoom }) = built else {
        // Still being written (or drawn differently than expected): a press opens the viewer.
        let source = d.source.to_owned();
        let card = col()
            .key(keys::diagram_card(message, part, d.index))
            .w_full()
            .cursor(Cursor::Pointer)
            .role("button")
            .label("Open the diagram larger")
            .on_press(move |s: &mut KrampstaApp| s.open_diagram(&source))
            .child(card);
        return col().w_full().child(strip.child(button)).child(card);
    };
    let tools = row().gap(4.0).items_center().child(zoom).child(button);
    col().w_full().child(strip.child(tools)).child(canvas)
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
