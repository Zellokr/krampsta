//! While the leader waits for its next key, a card lists the keys and what they run (as Vim's
//! which-key does): above the composer, or under the settings' Back button. `keymap.rs` does
//! the rest.

use rune::{Align, El, ScrollSpec, Side, col, row, text};
use rune_kit::Kit;

use crate::keys;
use crate::state::{KrampstaApp, Screen};

/// How tall the key list may grow before it scrolls (the narrow window test size is 560 pt).
const LIST_MAX_H: f32 = 220.0;

pub fn hint(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) {
    if !s.leader_pending() {
        return;
    }
    let lines = s.keymap.leader_keys().map(|(chord, command)| {
        row()
            .gap(12.0)
            .items_center()
            .child(
                row()
                    .min_w(28.0)
                    .px(6.0)
                    .h(20.0)
                    .center()
                    .radius(k.radius.sm)
                    .fill(k.c.layer_02)
                    .border(1.0, k.c.border_weak)
                    .child(text(chord.to_string()).font(k.ty.small_medium).color(k.c.text_base)),
            )
            .child(text(command.label()).font(k.ty.small).color(k.c.text_muted))
    });
    let title = format!("{} … then a key  ·  Esc cancels", s.keymap.leader);
    let card = col()
        .key(keys::LEADER_HINT)
        .role("status")
        .label(format!("Leader key pressed: {title}"))
        .padding(12.0)
        .gap(6.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_base)
        .child(text(title).font(k.ty.small_medium).color(k.c.text_faint).mb(4.0))
        .child(
            col()
                .w_full()
                .max_h(LIST_MAX_H)
                .min_h(0.0)
                .shrink()
                .scroll(ScrollSpec { stick_bottom: false })
                .child(col().w_full().gap(2.0).children(lines)),
        );
    let card = k.elevate(card, &k.elevation.md);
    let card = match s.screen {
        Screen::Chat => card.anchored(keys::COMPOSER, Side::Top, Align::End, 12.0),
        Screen::Settings => card.anchored(keys::SETTINGS_BACK, Side::Bottom, Align::Start, 8.0),
    };
    layer.push(card);
}
