//! The sidebar folded into a bar of icons, along the window's leading edge while the sidebar is
//! closed: the brand, a new session, the agents, the search (which opens the sidebar on it), a
//! badge per open workspace and the settings. Each names itself in its tooltip.

use rune::{El, col, el, icon, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit};

use crate::components::icons;
use crate::keys;
use crate::state::{KrampstaApp, Screen};
use crate::views::sidebar::{initials, tone_colors};

/// The bar's width, in points.
pub const WIDTH: f32 = 48.0;

const NEW_HELP: &str = if cfg!(target_os = "macos") { "New session (⌘N)" } else { "New session (Ctrl+N)" };
const AGENTS_HELP: &str = if cfg!(target_os = "macos") { "Agents (⇧⌘A)" } else { "Agents (Ctrl+Shift+A)" };
const SEARCH_HELP: &str =
    if cfg!(target_os = "macos") { "Search sessions (⇧⌘F)" } else { "Search sessions (Ctrl+Shift+F)" };

/// The bar, `top` points below the window's top (the title bar's band, where it has one).
pub fn view(s: &KrampstaApp, top: f32, k: &Kit) -> El {
    let new = button(&icons::PLUS, NEW_HELP, false)
        .on_press(|s: &mut KrampstaApp| {
            s.new_session_without_project();
        })
        .build(k)
        .key(keys::RAIL_NEW);
    let search = button(k.glyph.search, SEARCH_HELP, false)
        .on_press(|s: &mut KrampstaApp| {
            s.sidebar.set_open(true);
            s.focus_search();
        })
        .build(k)
        .key(keys::RAIL_SEARCH);
    let settings = button(&icons::GEAR, "Settings", s.screen == Screen::Settings)
        .on_press(|s: &mut KrampstaApp| s.open_settings())
        .build(k)
        .key(keys::RAIL_SETTINGS);
    let workspaces = s.groups().into_iter().filter(|g| g.open).filter_map(|g| {
        let root = g.root?.to_path_buf();
        Some(workspace(s, &g.name, &root, g.shown, k))
    });
    col()
        .key(keys::RAIL)
        .role("navigation")
        .label("Sidebar, folded")
        .w(WIDTH)
        .fill(k.c.bg_deep)
        .h_full()
        .min_h(0.0)
        .items_center()
        .pt(brand_top(top))
        .pb(12.0)
        .gap(6.0)
        .child(icon(&icons::KRAMPSTA_APP, 26.0).a11y_hidden().mb(8.0))
        .child(new)
        .child(agents(s, k))
        .child(search)
        .child(el().w(20.0).h(1.0).fill(k.c.border_weak).my(4.0))
        .children(workspaces)
        .child(el().grow(1.0))
        .child(settings)
}

fn button(glyph: &'static rune::Icon, help: &str, selected: bool) -> IconButton {
    IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Large)
        .expanded(selected)
        .label(help.split(" (").next().unwrap_or(help).to_owned())
        .help(help.to_owned())
}

/// "Agents", with a dot while one works or waits for the person, as its sidebar row says.
fn agents(s: &KrampstaApp, k: &Kit) -> El {
    let shown = s.agent_sessions();
    let waiting = shown.iter().any(|x| s.asking_in(x).is_some());
    let working = shown.iter().any(|x| x.status.is_running());
    let button = button(&icons::AGENTS, AGENTS_HELP, s.screen == Screen::Chat && s.agents_shown())
        .on_press(|s: &mut KrampstaApp| s.show_agents())
        .build(k)
        .key(keys::RAIL_AGENTS);
    let dot = match (waiting, working) {
        (true, _) => Some(k.c.warning.icon),
        (false, true) => Some(k.c.success.icon),
        _ => None,
    };
    let mut out = row().child(button);
    if let Some(color) = dot {
        out =
            out.child(el().size(7.0, 7.0).radius(3.5).fill(color).pin(None, Some(3.0), Some(3.0), None).a11y_hidden());
    }
    out
}

/// An open workspace: its badge, a press puts it on screen; the one on screen is raised.
fn workspace(s: &KrampstaApp, name: &str, root: &std::path::Path, shown: bool, k: &Kit) -> El {
    let (fill, ink) = tone_colors(s.workspace_tone(root), k);
    let badge = row()
        .size(22.0, 22.0)
        .radius(6.0)
        .center()
        .fill(fill)
        .child(text(initials(name)).font(k.ty.text_xsmall_medium).color(ink));
    let folder = root.to_path_buf();
    row()
        .key(keys::rail_workspace(root))
        .role("button")
        .label(name.to_owned())
        .help(name.to_owned())
        .size(32.0, 32.0)
        .radius(8.0)
        .center()
        .fill(if shown { k.c.surface_raised_hover } else { rune::Color::TRANSPARENT })
        .hover_fill(k.c.surface_raised_hover)
        .on_press(move |s: &mut KrampstaApp| s.open_project(folder.clone()))
        .child(badge)
}

/// Where the brand starts: level with the toolbar, in the middle of the title bar's band (`top`
/// tall, the panel 8 points in), or under the band on macOS, whose window buttons sit in it.
fn brand_top(top: f32) -> f32 {
    const BRAND: f32 = 26.0;
    if cfg!(target_os = "macos") { top + 8.0 } else { (top / 2.0 + 4.0 - BRAND / 2.0).max(12.0) }
}
