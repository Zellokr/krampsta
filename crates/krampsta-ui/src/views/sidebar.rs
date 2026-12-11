//! The left sidebar: brand, new session, search, then the workspaces (each project with its
//! sessions under it) and settings.
//!
//! Every project is a row (its badge, name, what its agents are doing and how many sessions it
//! has) with its sessions on an indent guide. An open workspace's row carries a "+" for a new
//! session there and a menu; the one on screen is raised. A project that isn't open lists its
//! sessions all the same, and a press on its row opens its folder.

use std::path::Path;

use krampsta_agent::project_name;
use krampsta_core::{AgentStatus, Session};
use rune::{El, Key, Tx, col, el, icon, row, text};
use rune_kit::shell::RowStatus;
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, Sidebar, SidebarRow, TextInput};

use crate::components::{icons, menus};
use crate::keys;
use crate::looks::Tone;
use crate::projects::Group;
use crate::state::{KrampstaApp, Screen};
use crate::theme;

const NEW_SHORTCUT: &str = if cfg!(target_os = "macos") { "⌘N" } else { "Ctrl+N" };
const OPEN_SHORTCUT: &str = if cfg!(target_os = "macos") { "⌘O" } else { "Ctrl+O" };
const AGENTS_SHORTCUT: &str = if cfg!(target_os = "macos") { "⇧⌘A" } else { "Ctrl+Shift+A" };

/// The fold chevron's width.
const FOLD: f32 = 20.0;

/// Where the indent guide runs: under the middle of the project's badge (the chevron, the row's
/// inset and half the badge), so its sessions start under the project's name and read as its.
const GUIDE: f32 = FOLD + 8.0 + 8.0;

pub fn view(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) -> El {
    let new = SidebarRow::new("New session")
        .icon(&icons::PLUS)
        .detail(NEW_SHORTCUT)
        .height(32.0)
        .on_select(|s: &mut KrampstaApp, _: &mut Tx| {
            s.new_session_without_project();
        })
        .build(k)
        .key(keys::NEW_SESSION);
    let agents = agents_row(s, k);
    let settings = SidebarRow::new("Settings")
        .icon(&icons::GEAR)
        .height(32.0)
        .selected(s.screen == Screen::Settings)
        .on_select(|s: &mut KrampstaApp, _: &mut Tx| s.open_settings())
        .build(k)
        .key(keys::SETTINGS);
    let search = TextInput::new(&s.search.query)
        .placeholder("Search sessions")
        .label("Search sessions")
        .leading_icon(k.glyph.search)
        .clear_button()
        .width(None)
        .on_edit(|s: &mut KrampstaApp| &mut s.search.query)
        .on_change(|s: &mut KrampstaApp, _: &mut Tx| s.refresh_search())
        .on_key(|s: &mut KrampstaApp, ev, _: &mut Tx| {
            if ev.key == Key::Escape && !s.search.query.text.is_empty() {
                s.clear_search();
                return true;
            }
            false
        })
        .build(k)
        .key(keys::SESSION_SEARCH);
    let mut sidebar = Sidebar::new()
        .label("Sessions")
        .inset(0.0)
        .header_gap(4.0)
        .header_padding(0.0, 12.0)
        .row_gap(2.0)
        .header(brand(k))
        .header(new)
        .header(agents)
        .header(search)
        .footer(settings);
    // Sessions tied to no folder sit above the workspaces, loose, with no heading of their own.
    let (loose, groups): (Vec<_>, Vec<_>) = s.groups().into_iter().partition(|g| g.root.is_none());
    for g in loose {
        sidebar = sidebar.child(loose_sessions(s, g, k, layer));
    }
    sidebar = sidebar.child(heading(k));
    if s.search_count() == Some(0) {
        let none = text("No sessions match").font(k.ty.small).color(k.c.text_faint).px(8.0).py(6.0);
        sidebar = sidebar.child(none.key(keys::SESSION_SEARCH_EMPTY));
    }
    if let Some(path) = &s.opening_project {
        sidebar = sidebar.child(opening(path, k));
    }
    let sidebar = groups.into_iter().fold(sidebar, |sb, g| sb.child(workspace(s, g, k, layer)));
    match crate::views::machines::section(s, k) {
        Some(machines) => sidebar.child(machines),
        None => sidebar,
    }
    .build(k)
}

/// "Agents": the view of every agent at work (`views/agents.rs`), with how many work now and
/// whether one waits for the person.
fn agents_row(s: &KrampstaApp, k: &Kit) -> El {
    let shown = s.agent_sessions();
    let working = shown.iter().filter(|x| x.status.is_running()).count();
    let mut agents = SidebarRow::new("Agents")
        .icon(&icons::AGENTS)
        .detail(AGENTS_SHORTCUT)
        .height(32.0)
        .selected(s.screen == Screen::Chat && s.agents_shown())
        .on_select(|s: &mut KrampstaApp, _: &mut Tx| s.show_agents());
    if working > 0 {
        agents = agents.badge(working.to_string());
    }
    if shown.iter().any(|x| s.asking_in(x).is_some()) {
        agents = agents.status(RowStatus::Attention);
    } else if working > 0 {
        agents = agents.status(RowStatus::Busy);
    }
    agents.build(k).key(keys::AGENTS_ROW)
}

/// The sessions tied to no folder, one row each.
fn loose_sessions(s: &KrampstaApp, g: Group<'_>, k: &Kit, layer: &mut Vec<El>) -> El {
    col()
        .key(keys::project_group(None))
        .role("group")
        .label("Sessions with no folder")
        .w_full()
        .gap(2.0)
        .children(g.sessions.iter().map(|x| session_row(s, x, k, layer)))
}

/// "Workspaces", with the button that opens another folder.
fn heading(k: &Kit) -> El {
    let open = IconButton::new(&icons::FOLDER)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Open a folder")
        .help(format!("Open a folder ({OPEN_SHORTCUT})"))
        .on_press_tx(|s: &mut KrampstaApp, tx: &mut Tx| s.choose_project(tx))
        .build(k)
        .key(keys::PROJECT);
    row()
        .key(keys::WORKSPACES)
        .role("heading")
        .label("Workspaces")
        .w_full()
        .h(28.0)
        .pt(4.0)
        .px(8.0)
        .items_center()
        .child(text("Workspaces").font(k.ty.text_xsmall_medium).color(k.c.text_muted).grow(1.0).min_w(0.0))
        .child(open)
}

/// A folder still opening: its name, and that it is on its way.
fn opening(path: &Path, k: &Kit) -> El {
    SidebarRow::new(project_name(path))
        .avatar(badge(&project_name(path), Tone::of_name(&project_name(path)), k))
        .detail("Opening…")
        .status(RowStatus::Busy)
        .build(k)
        .key(keys::workspace_row(Some(path)))
        .pl(FOLD)
}

/// A project's row and, unless folded, its sessions on an indent guide.
fn workspace(s: &KrampstaApp, g: Group<'_>, k: &Kit, layer: &mut Vec<El>) -> El {
    let root = g.root.map(Path::to_path_buf);
    // While searching, every group shows its matches.
    let folded = s.is_group_collapsed(g.root) && !s.search.is_active();
    let fold_root = root.clone();
    let fold = IconButton::new(if folded { &icons::CHEVRON_RIGHT } else { &icons::CHEVRON_DOWN })
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(if folded { format!("Show {}'s sessions", g.name) } else { format!("Hide {}'s sessions", g.name) })
        .on_press(move |s: &mut KrampstaApp| s.toggle_group(fold_root.clone()))
        .build(k)
        .key(keys::workspace_fold(g.root))
        .w(FOLD);

    let mut heading = SidebarRow::new(g.name.clone()).badge(g.sessions.len().to_string()).selected(g.shown);
    heading = match g.root {
        Some(root) => heading.avatar(badge(&g.name, s.workspace_tone(root), k)),
        None => heading.icon(&icons::SESSION),
    };
    if let Some(status) = group_status(s, &g) {
        heading = heading.status(status);
    }
    if let Some(edit) = g.root.and_then(|r| s.renaming_workspace(r)) {
        heading = heading.renaming(
            edit,
            |s: &mut KrampstaApp| &mut s.renaming.edit,
            |s: &mut KrampstaApp, _: &mut Tx| s.commit_rename(),
            |s: &mut KrampstaApp, _: &mut Tx| s.cancel_rename(),
        );
    }
    if let Some(folder) = root.clone() {
        heading = heading.on_select(move |s: &mut KrampstaApp, _: &mut Tx| s.open_project(folder.clone()));
    }
    if let Some(folder) = root.clone().filter(|_| g.open) {
        heading = heading.on_double_click(move |s: &mut KrampstaApp, _: &mut Tx| s.start_workspace_rename(&folder));
    }
    if let Some(folder) = root.clone().filter(|_| g.open) {
        let add = IconButton::new(&icons::PLUS)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label(format!("New session in {}", g.name))
            .help(format!("New session in {}", g.name))
            .on_press(move |s: &mut KrampstaApp| s.new_session_in(&folder))
            .build(k)
            .key(keys::workspace_new(g.root));
        heading = heading.trailing(add);
    }
    let mut heading = heading.build(k).key(keys::workspace_row(g.root));
    if let Some(folder) = root.as_deref().filter(|_| g.open) {
        heading = menus::workspace(s, folder, heading, k, layer);
    }
    let heading = heading.grow(1.0).min_w(0.0);
    let mut block = col()
        .key(keys::project_group(g.root))
        .role("group")
        .label(g.name.clone())
        .w_full()
        .gap(2.0)
        .child(row().w_full().items_center().child(fold).child(heading));
    if !folded {
        let rows: Vec<El> = if g.sessions.is_empty() {
            vec![text("No sessions").font(k.ty.small).color(k.c.text_faint).px(12.0).py(5.0)]
        } else {
            g.sessions.iter().map(|x| session_row(s, x, k, layer)).collect()
        };
        // The guide runs under the badge, as a file tree's under its folder.
        let guide = col().w_full().gap(2.0).border_sides([0.0, 0.0, 0.0, 1.0], k.c.border_weak).children(rows);
        block = block.child(col().w_full().pl(GUIDE).child(guide));
    }
    block
}

/// A project's badge: its initials on `tone` (picked in its menu, or by its name; `looks.rs`).
pub(crate) fn badge(name: &str, tone: Tone, k: &Kit) -> El {
    let (fill, ink) = tone_colors(tone, k);
    row()
        .size(16.0, 16.0)
        .radius(4.0)
        .center()
        .fill(fill)
        .a11y_hidden()
        .child(text(initials(name)).font(k.ty.text_xsmall_medium).color(ink))
}

/// Up to two letters: a word's first, or the first of its first two parts (`krampsta-ui`: "KU").
pub(crate) fn initials(name: &str) -> String {
    name.split(|c: char| !c.is_alphanumeric())
        .filter_map(|part| part.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

/// What a project's agents are doing: one waiting for the person first, then one working.
fn group_status(s: &KrampstaApp, g: &Group<'_>) -> Option<RowStatus> {
    if g.sessions.iter().any(|x| asking(s, x)) {
        Some(RowStatus::Attention)
    } else if g.sessions.iter().any(|x| x.status.is_running()) {
        Some(RowStatus::Busy)
    } else {
        None
    }
}

/// Whether `x`'s run waits for the person to allow something.
fn asking(s: &KrampstaApp, x: &Session) -> bool {
    x.active_run().is_some_and(|run| s.approvals.iter().any(|a| a.run == run))
}

fn session_row(s: &KrampstaApp, x: &Session, k: &Kit, layer: &mut Vec<El>) -> El {
    let id = x.id;
    let selected = s.screen == Screen::Chat && s.center == crate::center::Center::Conversation && s.selected == id;
    let mut row_ = SidebarRow::new(x.title.clone())
        .selected(selected)
        .on_select(move |s: &mut KrampstaApp, _: &mut Tx| s.select(id))
        .on_double_click(move |s: &mut KrampstaApp, _: &mut Tx| s.start_rename(id));
    if let Some(edit) = s.renaming_field(id) {
        row_ = row_.renaming(
            edit,
            |s: &mut KrampstaApp| &mut s.renaming.edit,
            |s: &mut KrampstaApp, _: &mut Tx| s.commit_rename(),
            |s: &mut KrampstaApp, _: &mut Tx| s.cancel_rename(),
        );
    }
    if asking(s, x) {
        row_ = row_.status(RowStatus::Attention);
    } else {
        match x.status {
            AgentStatus::Running => row_ = row_.status(RowStatus::Busy),
            AgentStatus::Failed { .. } => {
                row_ = row_.status(RowStatus::Other(el().size(7.0, 7.0).radius(3.5).fill(k.c.danger.icon)));
            }
            _ => {}
        }
    }
    let built = menus::session(s, x, row_.build(k).key(keys::session(id)), k, layer).grow(1.0).min_w(0.0);
    // The session on screen carries the accent mark on the guide.
    let mark =
        el().size(2.0, 16.0).radius(1.0).fill(if selected { theme::accent(k.dark) } else { rune::Color::TRANSPARENT });
    row().w_full().items_center().gap(4.0).child(mark.a11y_hidden()).child(built)
}

fn brand(k: &Kit) -> El {
    // The app icon as the taskbar and the title bar show it, in its own colours.
    let mark = icon(&icons::KRAMPSTA_APP, 26.0);
    row().key(keys::BRAND).role("banner").label("Krampsta").h(44.0).px(6.0).gap(10.0).items_center().child(mark).child(
        col()
            .gap(1.0)
            .min_w(0.0)
            .child(text("Krampsta").font(k.ty.ui_medium).color(k.c.text_base))
            .child(text("Native AI Coding Agent").font(k.ty.small).color(k.c.text_faint).truncate()),
    )
}

/// A tone's fill and ink, from the theme's tones so they read in light and dark.
pub(crate) fn tone_colors(tone: Tone, k: &Kit) -> (rune::Color, rune::Color) {
    match tone {
        Tone::Blue => (k.c.info.bg, k.c.info.fg),
        Tone::Green => (k.c.success.bg, k.c.success.fg),
        Tone::Yellow => (k.c.warning.bg, k.c.warning.fg),
        Tone::Red => (k.c.danger.bg, k.c.danger.fg),
        Tone::Gray => (k.c.layer_03, k.c.text_base),
    }
}

#[cfg(test)]
mod tests {
    use super::initials;

    #[test]
    fn initials_take_a_letter_from_each_of_the_first_two_parts() {
        assert_eq!(initials("pomodoro"), "P");
        assert_eq!(initials("krampsta-ui"), "KU");
        assert_eq!(initials("my cool app"), "MC");
        assert_eq!(initials("ñandú"), "Ñ");
    }
}
