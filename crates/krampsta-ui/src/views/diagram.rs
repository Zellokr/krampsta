//! The diagram viewer's dialog (`diagram.rs`): almost the whole window, the diagram laid out for
//! its width in a zoom-and-pan canvas, and a line saying how to move around it.

use rune::{Cx, El, col, text};
use rune_kit::markdown::MarkdownStyle;
use rune_kit::{Canvas, Dialog, Kit};

use crate::keys;
use crate::state::KrampstaApp;

/// Room left around the dialog, on each side.
const MARGIN: f32 = 24.0;
/// The canvas's height before its first layout is measured (the dialog's header and hint off a
/// window of the default height).
const FIRST_HEIGHT: f32 = 600.0;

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
            .fill(drawing.surface)
            .radius(k.radius.md),
        None => text("This diagram can't be drawn.").font(k.ty.small).color(k.c.text_faint),
    };
    let hint = text("Drag to move · Ctrl+wheel or pinch to zoom · + and − step · double-click or 0 fits")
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
