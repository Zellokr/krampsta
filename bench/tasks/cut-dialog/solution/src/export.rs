//! The export dialog: a field to find a photo, the photos to choose from, and the buttons.

use rune::{El, Key, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit, TextInput};

use crate::keys;
use crate::state::{App, Photo};

pub fn dialog(s: &App, k: &Kit, layer: &mut Vec<El>) {
    let Some(export) = &s.export else { return };
    let filter = TextInput::new(&export.filter)
        .placeholder("Find a photo")
        .label("Find a photo")
        .width(None)
        .on_edit(|s: &mut App| match &mut s.export {
            Some(export) => &mut export.filter,
            None => &mut s.spare,
        })
        .on_change(|s: &mut App, _: &mut Tx| {
            if let Some(export) = &mut s.export {
                export.active = 0;
            }
        })
        .on_key(|s: &mut App, ev, tx: &mut Tx| match ev.key {
            Key::Up => {
                s.move_active(-1);
                show_active(s, tx);
                true
            }
            Key::Down => {
                s.move_active(1);
                show_active(s, tx);
                true
            }
            Key::Enter => {
                if let Some(id) = s.active() {
                    s.toggle(id);
                }
                true
            }
            _ => false,
        })
        .build(k)
        .key(keys::EXPORT_FILTER);
    let photos = s.matching();
    let rows = photos.iter().enumerate().map(|(i, photo)| line(photo, i == export.active, k));
    let error = export
        .error
        .as_ref()
        .map(|why| text(why.clone()).font(k.ty.small).color(k.c.danger.fg).wrap().w_full().key(keys::EXPORT_ERROR));
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Neutral)
        .on_press(|s: &mut App| s.close_export())
        .build(k)
        .key(keys::EXPORT_CANCEL);
    let start = Button::new("Export")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut App| s.start_export())
        .build(k)
        .key(keys::EXPORT_START);
    // The photos scroll when the window is too short for all of them; the rest stays put.
    let list = col().w_full().gap(2.0).shrink().min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).children(rows);
    let body = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .gap(12.0)
        .px(16.0)
        .pb(16.0)
        .child(filter)
        .child(list)
        .children(error)
        .child(row().w_full().gap(8.0).justify_end().child(cancel).child(start));
    Dialog::new(keys::EXPORT, "Export photos")
        .open(true)
        .fit()
        .width(520.0)
        .child(body)
        .on_close(|s: &mut App| s.close_export())
        .build(k, layer);
}

/// A photo: whether it goes, its name and the size of its file.
fn line(photo: &Photo, active: bool, k: &Kit) -> El {
    let id = photo.id;
    let mark = el().size(10.0, 10.0).radius(5.0).border(1.0, k.c.icon_muted);
    let mark = if photo.chosen { mark.fill(k.c.icon_base) } else { mark };
    let size = format!("{:.1} MB", f64::from(photo.kilobytes) / 1000.0);
    let line = row()
        .key(keys::export_row(id))
        .role("option")
        .label(photo.name.clone())
        .w_full()
        .px(10.0)
        .py(7.0)
        .gap(10.0)
        .items_center()
        .radius(k.radius.sm)
        .on_press(move |s: &mut App| s.toggle(id))
        .child(mark)
        .child(
            text(photo.name.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .key(keys::export_name(id)),
        )
        .child(text(size).font(k.ty.small).color(k.c.text_muted).key(keys::export_size(id)));
    if active { line.fill(k.c.layer_02) } else { line }
}

/// The list follows the active row: the arrows come from the field, which is outside it.
fn show_active(s: &App, tx: &mut Tx) {
    if let Some(id) = s.active() {
        tx.scroll_into_view(keys::export_row(id));
    }
}
