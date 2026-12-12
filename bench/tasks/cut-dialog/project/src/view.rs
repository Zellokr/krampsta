//! The window: how many photos there are and the button that exports them.

use std::sync::OnceLock;

use rune::{Cx, El, col, text};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::state::App;
use crate::{export, keys};

fn kit(dark: bool) -> &'static Kit {
    static KITS: OnceLock<[Kit; 2]> = OnceLock::new();
    let [light, dark_kit] = KITS.get_or_init(|| [Kit::neutral(false), Kit::neutral(true)]);
    if dark { dark_kit } else { light }
}

pub fn view(s: &App, cx: &mut Cx<App>) -> El {
    let k = kit(cx.system_dark());
    let open = Button::new("Export…")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut App| s.open_export())
        .build(k)
        .key(keys::OPEN_EXPORT);
    let count = format!("{} photos, {} exported", s.photos.len(), s.exported);
    let window = col()
        .w_full()
        .h_full()
        .center()
        .gap(16.0)
        .fill(k.c.bg_base)
        .child(text(count).font(k.ty.ui).color(k.c.text_base))
        .child(open);
    let mut layer = Vec::new();
    export::dialog(s, k, &mut layer);
    rune_kit::root(window, layer)
}
