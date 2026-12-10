//! The right panel's "Browser" view: a bar (back, forward, reload, the address) over the page as
//! the agent's browser shows it, live, fitted to the panel. Before any page opens, a note says
//! what the view is for. State and pictures come from `browser.rs`.

use krampsta_agent::{BrowserAction, PointerPhase};
use rune::{Drag, El, Phase, SurfaceFit, Tx, WheelEvent, col, el, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit, TextInput};

use crate::components::empty::Empty;
use crate::components::icons;
use crate::keys;
use crate::state::KrampstaApp;

/// What the header says: the page's title, or that it loads.
pub fn title(s: &KrampstaApp, k: &Kit) -> Option<El> {
    let state = &s.browser.state;
    let shown = if state.loading {
        "Loading…"
    } else if state.title.is_empty() {
        return None;
    } else {
        state.title.as_str()
    };
    Some(text(shown).font(k.ty.small).color(k.c.text_muted).shrink().truncate())
}

pub fn body(s: &KrampstaApp, k: &Kit) -> El {
    let panel = &s.browser;
    let button = |icon, label: &str, key: &str, action: BrowserAction| {
        IconButton::new(icon)
            .variant(IconButtonVariant::GhostMuted)
            .label(label)
            .help(label)
            .on_press(move |s: &mut KrampstaApp| s.browser_act(action.clone()))
            .build(k)
            .key(key)
    };
    let address = TextInput::new(&panel.address)
        .placeholder("localhost:3000 or a web address")
        .label("Address")
        .leading_icon(&icons::GLOBE)
        .width(None)
        .on_edit(|s: &mut KrampstaApp| &mut s.browser.address)
        .on_submit(|s: &mut KrampstaApp, _: &mut Tx| s.browse_to_address())
        .build(k)
        .key(keys::BROWSER_ADDRESS);
    let bar = row()
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(2.0)
        .items_center()
        .child(button(&icons::ARROW_LEFT, "Back", keys::BROWSER_BACK, BrowserAction::Back))
        .child(button(&icons::ARROW_RIGHT, "Forward", keys::BROWSER_FORWARD, BrowserAction::Forward))
        .child(button(&icons::REFRESH, "Reload", keys::BROWSER_RELOAD, BrowserAction::Reload))
        .child(row().grow(1.0).min_w(0.0).pl(6.0).child(address));
    let problem = panel.state.problem.as_ref().map(|why| {
        row()
            .key(keys::BROWSER_PROBLEM)
            .w_full()
            .px(12.0)
            .pb(8.0)
            .child(text(why).font(k.ty.small).color(k.c.danger.fg).shrink().wrap())
    });
    let page = match &panel.state.frame {
        Some(frame) => {
            let name = if panel.state.title.is_empty() { "The page" } else { panel.state.title.as_str() };
            col().w_full().grow(1.0).min_h(0.0).px(12.0).pb(12.0).items_center().child(
                el().key(keys::BROWSER_PAGE)
                    .role("img")
                    .label(name)
                    .aspect_fit(frame.width as f32 / frame.height.max(1) as f32)
                    .pixels_fit(&panel.pixels, SurfaceFit::Fit)
                    .radius(k.radius.md)
                    .clip_rounded(k.radius.md)
                    .border(1.0, k.c.border_weak)
                    // The page takes the mouse, the wheel and, once clicked, the keyboard.
                    .focusable(true)
                    .on_layout(|s: &mut KrampstaApp, rect| s.browser.shown = [rect[2], rect[3]])
                    .on_drag(|s: &mut KrampstaApp, d: &mut Drag, _: &mut Tx| {
                        let phase = match d.phase {
                            Phase::Down => PointerPhase::Down,
                            Phase::Move => PointerPhase::Move,
                            Phase::Up => PointerPhase::Up,
                        };
                        s.browser_pointer(phase, [d.x, d.y], [d.w, d.h], d.clicks);
                    })
                    .on_wheel(|s: &mut KrampstaApp, ev: WheelEvent, _: &mut Tx| {
                        s.browser_wheel([ev.x, ev.y], ev.dx, ev.dy)
                    })
                    .on_key(|s: &mut KrampstaApp, ev, tx: &mut Tx| s.browser_key(ev, tx)),
            )
        }
        None => {
            let note = if panel.state.running {
                "The page shows here while this view is open."
            } else {
                "Pages the agent opens show here, live. Type an address above to open one yourself."
            };
            let empty = Empty::new(&icons::GLOBE, "The agent's browser").description(note).build(k);
            col().key(keys::BROWSER_EMPTY).w_full().grow(1.0).min_h(0.0).px(24.0).justify_center().child(empty)
        }
    };
    col().w_full().grow(1.0).min_h(0.0).child(bar).children(problem).child(page)
}
