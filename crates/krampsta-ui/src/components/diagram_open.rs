//! An Open button on each diagram of the agent's replies (through rune-kit's
//! `Markdown::diagram_frame`), in a strip above it as code blocks have theirs: the viewer
//! (`diagram.rs`) shows it larger, to pan and zoom; a press on the diagram itself opens it too.
//! A diagram still arriving gets neither.

use krampsta_core::MessageId;
use rune::{Cursor, El, col, row, text};
use rune_kit::markdown::DiagramFrame;
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::components::icons;
use crate::keys;
use crate::state::KrampstaApp;

/// `card` (a diagram of stretch `part` of `message`) with its strip.
pub fn frame(card: El, d: &DiagramFrame<'_>, message: MessageId, part: usize, k: &Kit) -> El {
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
        .label("Open the diagram larger, to move around and zoom");
    // A press anywhere on the diagram opens it too: dragging on it is what people try first.
    let source = d.source.to_owned();
    let card = col()
        .key(keys::diagram_card(message, part, d.index))
        .w_full()
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Open the diagram larger")
        .on_press(move |s: &mut KrampstaApp| s.open_diagram(&source))
        .child(card);
    col().w_full().child(strip.child(button)).child(card)
}
