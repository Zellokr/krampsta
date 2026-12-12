//! The dialog that starts a session on another machine (`new_remote.rs`): the path of a folder
//! there, the folders in it to go into, and "Start session".

use rune::{El, ScrollSpec, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, IconButton, IconButtonVariant, Kit, SidebarRow, TextInput};

use crate::components::icons;
use crate::keys;
use crate::new_remote::NewRemote;
use crate::state::KrampstaApp;

/// The list's height, whatever it holds: going into a folder never moves the dialog.
const LIST_H: f32 = 240.0;

pub fn dialog(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) {
    let Some(new) = &s.machines.starting else { return };
    let machine = s.machines.list.iter().find(|m| m.status.address == new.address);
    let name = machine.map_or(new.address.as_str(), |m| m.status.name());
    let field = TextInput::new(&new.path)
        .placeholder("~/code/app")
        .label("Its folder on that machine")
        .width(None)
        .on_edit(|s: &mut KrampstaApp| match &mut s.machines.starting {
            Some(new) => &mut new.path,
            // Closed while typing: the edit lands nowhere that shows.
            None => &mut s.machines.spare,
        })
        .on_submit(|s: &mut KrampstaApp, _: &mut Tx| s.submit_new_remote())
        .build(k)
        .key(keys::NEW_REMOTE_PATH);
    let parent = new.listed.as_ref().and_then(|l| l.parent.clone());
    let up = IconButton::new(&icons::ARROW_UP)
        .variant(IconButtonVariant::GhostMuted)
        .label("The folder it is in")
        .help("The folder it is in")
        .disabled(parent.is_none())
        .on_press(move |s: &mut KrampstaApp| {
            if let Some(parent) = &parent {
                s.browse_remote(parent);
            }
        })
        .build(k)
        .key(keys::NEW_REMOTE_UP);
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .on_press(|s: &mut KrampstaApp| s.close_new_remote())
        .build(k)
        .key(keys::NEW_REMOTE_CANCEL);
    let start = Button::new(if new.starting.is_some() { "Starting…" } else { "Start session" })
        .variant(ButtonVariant::Submit)
        .control_size(ControlSize::Regular)
        .disabled(new.starting.is_some())
        .on_press(|s: &mut KrampstaApp| s.start_new_remote())
        .build(k)
        .key(keys::NEW_REMOTE_START);
    let about = format!("The agent works in this folder of {name}. Press one to go into it, or type its path.");
    let error = new
        .error
        .as_ref()
        .map(|e| text(e.clone()).font(k.ty.small).color(k.c.danger.fg).wrap().w_full().key(keys::NEW_REMOTE_ERROR));
    let body = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .gap(12.0)
        .px(16.0)
        .pb(18.0)
        .child(row().w_full().gap(6.0).items_center().child(up).child(col().grow(1.0).min_w(0.0).child(field)))
        .child(folders(new, k))
        .child(text(about).font(k.ty.small).color(k.c.text_faint).wrap().w_full())
        .children(error)
        .child(row().w_full().gap(8.0).justify_end().child(cancel).child(start));
    Dialog::new(keys::NEW_REMOTE_DIALOG, format!("New session on {name}"))
        .open(true)
        .fit()
        .width(480.0)
        .child(body)
        .on_close(|s: &mut KrampstaApp| s.close_new_remote())
        .build(k, layer);
}

/// The folders of the one listed, or why there are none to show.
fn folders(new: &NewRemote, k: &Kit) -> El {
    let note = |what: String| text(what).font(k.ty.small).color(k.c.text_faint).px(8.0).py(6.0);
    let mut list = col().w_full().gap(1.0).padding(4.0);
    match &new.listed {
        None if new.reading.is_some() => list = list.child(note("Reading its folders…".into())),
        None => {}
        Some(l) if l.folders.is_empty() => list = list.child(note("No folders in it".into())),
        Some(l) => {
            list = list.children(l.folders.iter().map(|(name, path)| {
                let into = path.clone();
                SidebarRow::new(name.clone())
                    .icon(&icons::FOLDER)
                    .height(28.0)
                    .on_select(move |s: &mut KrampstaApp, _: &mut Tx| s.browse_remote(&into))
                    .build(k)
                    .key(keys::new_remote_folder(path))
            }));
            if l.more > 0 {
                list = list.child(note(format!("{} more: type the path of one of them", l.more)));
            }
        }
    }
    // Its own key by folder: each starts from the top.
    let at = new.listed.as_ref().map_or("", |l| l.path.as_str());
    let scroll = col()
        .key(keys::new_remote_list(at))
        .w_full()
        .h(LIST_H)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(list);
    col().w_full().shrink().min_h(0.0).radius(k.radius.md).border(1.0, k.c.border_weak).child(scroll)
}
