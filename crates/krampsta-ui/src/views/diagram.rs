//! The diagram viewer's dialog (`diagram.rs`): almost the whole window, the diagram laid out for
//! its width in a zoom-and-pan canvas, and a line saying how to move around it.

use rune::{Cx, El, Key, KeyEvent, Tx, WheelEvent, col, text};
use rune_kit::markdown::MarkdownStyle;
use rune_kit::{Canvas, Dialog, Kit};

use crate::keys;
use crate::state::KrampstaApp;

/// Room left around the dialog, on each side.
const MARGIN: f32 = 24.0;
/// The canvas's height before its first layout is measured (the dialog's header and hint off a
/// window of the default height).
const FIRST_HEIGHT: f32 = 600.0;
/// How far an arrow key moves the diagram, in points.
const ARROW_STEP: f32 = 80.0;

pub fn dialog(s: &KrampstaApp, cx: &mut Cx<KrampstaApp>, k: &Kit, layer: &mut Vec<El>) {
    let Some(source) = s.diagram_source() else { return };
    let width = s.window_width.unwrap_or(crate::app::SIZE.0) - 2.0 * MARGIN;
    // As wide as the dialog, so a wide flowchart draws as it reads best instead of turned to fit.
    let pane = cx.layout_size(keys::DIAGRAM_CANVAS).unwrap_or([width - 24.0, FIRST_HEIGHT]);
    let body = match rune_kit::mermaid::drawing(source, &MarkdownStyle::from_kit(k), pane[0].max(320.0)) {
        Some(drawing) => Canvas::new(|s: &mut KrampstaApp| &mut s.diagram.zoom, drawing.size, drawing.el)
            .key(keys::DIAGRAM_CANVAS)
            .label("Diagram")
            .padding(16.0)
            .min_scale(0.1)
            .max_scale(8.0)
            .build(&s.diagram.zoom, pane)
            // In place of the canvas's own: Shift turns a mouse wheel sideways, as in a browser.
            .on_wheel(|s: &mut KrampstaApp, e: WheelEvent, tx: &mut Tx| s.diagram.zoom.handle_wheel(sideways(e), tx))
            // Before the canvas's keys (+, − and 0): the arrows move the diagram.
            .on_key_preview(|s: &mut KrampstaApp, ev: &KeyEvent, tx: &mut Tx| match arrow(ev) {
                Some(delta) => {
                    s.diagram.zoom.pan_by(delta, tx);
                    true
                }
                None => false,
            })
            .fill(drawing.surface)
            .radius(k.radius.md),
        None => text("This diagram can't be drawn.").font(k.ty.small).color(k.c.text_faint),
    };
    let hint = text(
        "Drag, Shift+wheel or the arrows to move · Ctrl+wheel or pinch to zoom · + and − step · double-click or 0 fits",
    )
    .font(k.ty.small)
    .color(k.c.text_faint)
    .key(keys::DIAGRAM_HINT);
    let content = col().w_full().h_full().min_h(0.0).gap(8.0).px(12.0).pb(12.0).child(body).child(hint);
    Dialog::new(keys::DIAGRAM, "Diagram")
        .open(true)
        .width(width)
        // Clamped to the window less the margin: as tall as it can be.
        .height(10_000.0)
        .layer_margin(MARGIN)
        .click_outside(true)
        .child(content)
        .on_close(|s: &mut KrampstaApp| s.close_diagram())
        .build(k, layer);
}

/// A mouse wheel turned with Shift held moves sideways (Windows and Linux send it upright; macOS
/// turns it itself). Ctrl or ⌘ with it still zooms.
pub(crate) fn sideways(mut e: WheelEvent) -> WheelEvent {
    if e.mods.shift && !e.mods.ctrl && !e.mods.cmd && e.dx == 0.0 {
        (e.dx, e.dy) = (e.dy, 0.0);
    }
    e
}

/// How far an arrow key moves the diagram's view, if `ev` is a bare arrow.
pub(crate) fn arrow(ev: &KeyEvent) -> Option<[f32; 2]> {
    let m = ev.mods;
    if m.shift || m.ctrl || m.alt || m.cmd || m.logo {
        return None;
    }
    // As a wheel scrolls: Right shows what lies to the right, Down what lies below.
    match ev.key {
        Key::Left => Some([-ARROW_STEP, 0.0]),
        Key::Right => Some([ARROW_STEP, 0.0]),
        Key::Up => Some([0.0, -ARROW_STEP]),
        Key::Down => Some([0.0, ARROW_STEP]),
        _ => None,
    }
}
