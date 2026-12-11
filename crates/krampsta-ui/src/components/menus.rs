//! The context menus on session rows, workspaces and messages, and the delete confirmation. Each menu wraps
//! its trigger: right-clicking it (or the Menu key, or Shift+F10 while it has focus) opens it at
//! the press.

use std::path::Path;

use krampsta_core::{Message, MessageRole, Session};
use rune::{El, Tx, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, Kit, Menu, MenuEntry, MenuItem, Switch, context_menu};

use crate::components::icons;
use crate::keys;
use crate::looks::Tone;
use crate::menus::{Confirm, MenuTarget};
use crate::state::KrampstaApp;

/// `trigger` (a session's row) with its menu: copy the title, delete it.
pub fn session(s: &KrampstaApp, x: &Session, trigger: El, k: &Kit, layer: &mut Vec<El>) -> El {
    let id = x.id;
    let target = MenuTarget::Session(id);
    let trigger = trigger.on_secondary_press(move |s: &mut KrampstaApp, at, _: &mut Tx| s.open_menu(target, at));
    context_menu(keys::session_menu(id), trigger, s.menu_at(target))
        .item(
            MenuItem::new("Copy title")
                .icon(&icons::COPY)
                .on_select_tx(move |s: &mut KrampstaApp, tx: &mut Tx| s.copy_session_title(id, tx)),
        )
        .item(MenuItem::new("Rename").icon(&icons::PENCIL).on_select(move |s: &mut KrampstaApp| s.start_rename(id)))
        .separator()
        .item(
            MenuItem::new("Delete…")
                .icon(&icons::TRASH)
                .danger(true)
                // A run in progress has to stop first.
                .disabled(x.status.is_running())
                .on_select(move |s: &mut KrampstaApp| s.ask_delete(id)),
        )
        .on_close(|s: &mut KrampstaApp| s.close_menu())
        .build(k, layer)
}

/// `trigger` (an open workspace's row) with its menu: a new session there, close it.
pub fn workspace(s: &KrampstaApp, root: &Path, trigger: El, k: &Kit, layer: &mut Vec<El>) -> El {
    let target = MenuTarget::Workspace(keys::root_hash(root));
    let trigger = trigger.on_secondary_press(move |s: &mut KrampstaApp, at, _: &mut Tx| s.open_menu(target, at));
    let (new_root, close_root, rename_root) = (root.to_owned(), root.to_owned(), root.to_owned());
    let picked = s.picked_tone(root);
    let name = s.workspace_name(root);
    // The colours, each with its swatch; "Automatic" is the one the name picks.
    let mut colors =
        vec![MenuEntry::item(color_item("Automatic", Tone::of_name(&name), picked.is_none(), root, None, k))];
    colors.extend(
        Tone::ALL.into_iter().map(|t| MenuEntry::item(color_item(t.label(), t, picked == Some(t), root, Some(t), k))),
    );
    let menu = context_menu(keys::workspace_menu(root), trigger, s.menu_at(target))
        .item(MenuItem::new("New session").icon(&icons::PLUS).on_select(move |s: &mut KrampstaApp| {
            s.close_menu();
            s.new_session_in(&new_root);
        }))
        .item(
            MenuItem::new("Rename")
                .icon(&icons::PENCIL)
                .on_select(move |s: &mut KrampstaApp| s.start_workspace_rename(&rename_root)),
        )
        .item(
            MenuItem::new("Color")
                .lead(swatch(s.workspace_tone(root), k))
                .submenu(colors, s.menu.is_some_and(|m| m.target == target && m.sub))
                .on_submenu(move |s: &mut KrampstaApp, open| {
                    if let Some(m) = s.menu.as_mut().filter(|m| m.target == target) {
                        m.sub = open;
                    }
                }),
        )
        .separator();
    // A worktree Krampsta made can go, folder and branch.
    let menu = if KrampstaApp::is_worktree_folder(root) {
        let remove_root = root.to_owned();
        menu.item(
            MenuItem::new("Remove worktree…")
                .icon(&icons::TRASH)
                .danger(true)
                .disabled(s.workspace_busy(root).is_some() || s.worktree.removing.is_some())
                .on_select(move |s: &mut KrampstaApp| s.ask_remove_worktree(&remove_root)),
        )
    } else {
        menu
    };
    // What runs or waits there needs its folder: the item says what, under its label, rather than
    // only greying out.
    let busy = s.workspace_busy(root);
    let mut close = MenuItem::new("Close workspace").icon(&icons::XMARK).disabled(busy.is_some());
    if let Some(why) = busy {
        close = close.description(why);
    }
    menu.item(close.on_select(move |s: &mut KrampstaApp| {
        s.close_menu();
        s.close_workspace(&close_root);
    }))
    .on_close(|s: &mut KrampstaApp| s.close_menu())
    .build(k, layer)
}

/// `trigger` (a message of `x`) with its menu: copy its text and, on the user's own messages,
/// rewind to before it.
/// `trigger` (a message) with its menu's trigger only: the transcript builds its rows lazily, out
/// of reach of `layer`, so the open menu goes there from [`message_overlay`].
pub fn message(s: &KrampstaApp, x: &Session, m: &Message, trigger: El, k: &Kit) -> El {
    message_menu(s, x, m, trigger).build_trigger(k)
}

/// The open message menu of `x`, if one is, into `layer`. It opens at the press, so it needs no
/// trigger on screen.
pub fn message_overlay(s: &KrampstaApp, x: &Session, k: &Kit, layer: &mut Vec<El>) {
    let Some(MenuTarget::Message(id)) = s.menu.map(|m| m.target) else { return };
    if let Some(m) = x.messages.iter().find(|m| m.id == id) {
        message_menu(s, x, m, rune::el()).build_overlay(k, layer);
    }
}

fn message_menu(s: &KrampstaApp, x: &Session, m: &Message, trigger: El) -> Menu {
    let (id, session) = (m.id, x.id);
    let target = MenuTarget::Message(id);
    let trigger = trigger.on_secondary_press(move |s: &mut KrampstaApp, at, _: &mut Tx| s.open_menu(target, at));
    let mut menu = context_menu(keys::message_menu(id), trigger, s.menu_at(target)).item(
        MenuItem::new("Copy text")
            .icon(&icons::COPY)
            .disabled(m.content.is_empty())
            .on_select_tx(move |s: &mut KrampstaApp, tx: &mut Tx| s.copy_message(id, tx)),
    );
    if m.role == MessageRole::User {
        menu = menu
            .separator()
            .item(
                MenuItem::new("Fork from here")
                    .icon(&icons::BRANCH)
                    .on_select(move |s: &mut KrampstaApp| s.fork_session(session, Some(id), "")),
            )
            .item(
                MenuItem::new("Rewind to here…")
                    .icon(&icons::UNDO)
                    // A run in progress has to stop first.
                    .disabled(x.status.is_running())
                    .on_select(move |s: &mut KrampstaApp| s.ask_rewind(session, id)),
            );
    }
    menu.on_close(|s: &mut KrampstaApp| s.close_menu())
}

/// Asks before rewinding a session: what goes, and how many files go back.
pub fn rewind_dialog(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) {
    let Some(Confirm::Rewind { session, message }) = s.confirm else { return };
    let said = match s.rewind_files(session, message) {
        0 => "Krampsta wrote no files since, so none go back.".to_owned(),
        1 => "The file Krampsta wrote since goes back as it was.".to_owned(),
        n => format!("The {n} files Krampsta wrote since go back as they were."),
    };
    let prompt = s
        .session(session)
        .and_then(|x| x.messages.iter().find(|m| m.id == message))
        .and_then(|m| m.content.lines().map(str::trim).find(|l| !l.is_empty()))
        .unwrap_or_default();
    let prompt = match prompt.char_indices().nth(80) {
        Some((cut, _)) => format!("{}…", &prompt[..cut]),
        None => prompt.to_owned(),
    };
    let what = format!(
        "The message “{prompt}” and everything after it leave the conversation, and its text returns \
         to the composer. {said} Changes made by commands are not undone."
    );
    let go = |s: &mut KrampstaApp| s.confirm_rewind();
    let ok = ("Rewind", ButtonVariant::Contrast, keys::REWIND_CONFIRM, go as fn(&mut KrampstaApp));
    confirm_dialog(k, layer, (keys::REWIND, "Rewind to this message?", what), ok, keys::REWIND_CANCEL, None);
}

/// A confirmation: its key, title and text; the button that goes ahead (label, look, key,
/// action); and the cancel button's key. Closing it cancels.
pub(crate) fn confirm_dialog(
    k: &Kit,
    layer: &mut Vec<El>,
    (key, title, what): (&str, &str, String),
    (label, look, ok_key, ok): (&str, ButtonVariant, &str, fn(&mut KrampstaApp)),
    cancel_key: &str,
    extra: Option<El>,
) {
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .on_press(|s: &mut KrampstaApp| s.cancel_confirm())
        .build(k)
        .key(cancel_key);
    let go = Button::new(label).variant(look).control_size(ControlSize::Regular).on_press(ok).build(k).key(ok_key);
    let body = rune::col()
        .w_full()
        .gap(16.0)
        .px(16.0)
        .pb(18.0)
        .child(text(what).font(k.ty.ui).color(k.c.text_muted).wrap())
        .children(extra)
        .child(row().w_full().gap(8.0).justify_end().child(cancel).child(go));
    Dialog::new(key, title)
        .open(true)
        .fit()
        .width(400.0)
        .child(body)
        .on_close(|s: &mut KrampstaApp| s.cancel_confirm())
        .build(k, layer);
}

/// Asks before deleting a session. Mounted from the root view on any screen.
pub fn delete_dialog(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) {
    let Some(Confirm::Delete(id)) = s.confirm else { return };
    let Some(x) = s.session(id) else { return };
    let what = format!("“{}” and its messages will be gone. This can't be undone.", x.title);
    let go = |s: &mut KrampstaApp| s.confirm_delete();
    let ok = ("Delete", ButtonVariant::Danger, keys::DELETE_SESSION_CONFIRM, go as fn(&mut KrampstaApp));
    confirm_dialog(
        k,
        layer,
        (keys::DELETE_SESSION, "Delete this session?", what),
        ok,
        keys::DELETE_SESSION_CANCEL,
        None,
    );
}

/// Asks before removing a worktree: its folder goes, and its branch too if the switch says so.
pub fn remove_worktree_dialog(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) {
    let Some((root, branch)) = s.worktree_to_remove() else { return };
    let what = format!(
        "Deletes the folder {} and closes its workspace; its sessions stay in the list. Git refuses \
         while it holds changes that aren't committed.",
        crate::projects::display_path(&root)
    );
    let switch = Switch::new(branch)
        .label("Delete its branch too, if it is merged")
        .on_toggle(|s: &mut KrampstaApp| s.toggle_remove_branch())
        .build(k)
        .key(keys::REMOVE_WORKTREE_BRANCH);
    let go = |s: &mut KrampstaApp| s.confirm_remove_worktree();
    let ok = ("Remove", ButtonVariant::Danger, keys::REMOVE_WORKTREE_CONFIRM, go as fn(&mut KrampstaApp));
    let head = (keys::REMOVE_WORKTREE, "Remove this worktree?", what);
    confirm_dialog(k, layer, head, ok, keys::REMOVE_WORKTREE_CANCEL, Some(switch));
}

/// A colour in a workspace's "Color" submenu: its swatch, and a mark on the one picked.
fn color_item(label: &str, shown: Tone, on: bool, root: &Path, tone: Option<Tone>, k: &Kit) -> MenuItem {
    let root = root.to_owned();
    MenuItem::new(label)
        .lead(swatch(shown, k))
        .checked(on)
        .on_select(move |s: &mut KrampstaApp| s.set_workspace_tone(&root, tone))
}

/// A small square of `tone`, as the workspace's badge shows it.
fn swatch(tone: Tone, k: &Kit) -> El {
    let (fill, ink) = crate::views::sidebar::tone_colors(tone, k);
    rune::el().size(12.0, 12.0).radius(3.0).fill(fill).border(1.0, ink).a11y_hidden()
}
