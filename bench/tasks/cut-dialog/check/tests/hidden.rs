//! What the task asked for, measured on the dialog as it is drawn, whatever its code does.

use darkroom::{App, MIN_SIZE, SIZE, keys, view};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

const SIZES: [(f32, f32); 3] = [MIN_SIZE, (640.0, 480.0), SIZE];
const WHY: &str = "There is no room left on the disk: the photos need 214 MB and only 80 MB are free.";

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn opened(mut app: App, size: (f32, f32), error: bool) -> Runtime<App> {
    app.open_export();
    if error {
        app.export_failed(WHY);
    }
    let mut rt = Runtime::new(app, view, size, Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn element(rt: &Runtime<App>, key: &str) -> ElementInfo {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
    found.unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// Whether all of `e` shows, inside a window of `size`.
fn whole(e: &ElementInfo, size: (f32, f32)) -> bool {
    let ([x, y, w, h], [vx, vy, vw, vh]) = (e.rect, e.visible);
    let uncut = (x - vx).abs() < 0.6 && (y - vy).abs() < 0.6 && (w - vw).abs() < 0.6 && (h - vh).abs() < 0.6;
    uncut && w > 0.0 && h > 0.0 && x > -0.6 && y > -0.6 && x + w < size.0 + 0.6 && y + h < size.1 + 0.6
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

fn click(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn the_field_the_buttons_and_the_error_show_whole_at_every_size() {
    for size in SIZES {
        for error in [false, true] {
            let rt = opened(App::sample(), size, error);
            let mut kept = vec![keys::EXPORT_FILTER, keys::EXPORT_CANCEL, keys::EXPORT_START];
            kept.extend(error.then_some(keys::EXPORT_ERROR));
            for key in kept {
                let e = element(&rt, key);
                assert!(whole(&e, size), "{key} at {size:?}, error {error}: {:?} shows {:?}", e.rect, e.visible);
            }
            let title = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Export photos"));
            assert!(title.is_some_and(|e| whole(&e, size)), "the title at {size:?}, error {error}");
            let rows: f32 = (0..12).map(|id| element(&rt, &keys::export_row(id)).visible[3].max(0.0)).sum();
            assert!(rows > 40.0, "only {rows} points of photos show at {size:?}, error {error}");
        }
    }
}

#[test]
fn the_arrows_never_leave_the_active_photo_out_of_sight() {
    for error in [false, true] {
        let mut rt = opened(App::sample(), MIN_SIZE, error);
        click(&mut rt, keys::EXPORT_FILTER);
        let down = (0..12).map(|i| (Key::Down, (i + 1) % 12));
        let up = (0..12).map(|i| (Key::Up, 11 - i));
        for (key, id) in down.chain(up) {
            press(&mut rt, key);
            assert_eq!(rt.state.active(), Some(id));
            let row = element(&rt, &keys::export_row(id));
            assert!(whole(&row, MIN_SIZE), "row {id}, error {error}: {:?} shows {:?}", row.rect, row.visible);
            assert!(whole(&element(&rt, keys::EXPORT_START), MIN_SIZE), "the buttons stay at row {id}");
        }
    }
}

#[test]
fn the_wheel_reaches_the_last_photo() {
    let mut rt = opened(App::sample(), MIN_SIZE, false);
    let (x, y) = rt.find(&keys::export_row(0)).unwrap();
    rt.wheel(x, y, -5000.0);
    settle(&mut rt);
    assert!(whole(&element(&rt, &keys::export_row(11)), MIN_SIZE));
    assert!(whole(&element(&rt, keys::EXPORT_FILTER), MIN_SIZE), "the field stays");
    assert!(whole(&element(&rt, keys::EXPORT_START), MIN_SIZE), "the buttons stay");
}

#[test]
fn a_long_name_gives_way_to_the_size_of_its_file() {
    for size in SIZES {
        let mut rt = opened(App::sample(), size, false);
        click(&mut rt, keys::EXPORT_FILTER);
        for _ in 0..4 {
            press(&mut rt, Key::Down);
        }
        let [row, name, file] =
            [keys::export_row(4), keys::export_name(4), keys::export_size(4)].map(|k| element(&rt, &k));
        assert!(whole(&file, size), "its size at {size:?}: {:?} shows {:?}", file.rect, file.visible);
        assert!(file.rect[0] + file.rect[2] <= row.rect[0] + row.rect[2] + 0.6, "its size is in the row at {size:?}");
        assert!(name.rect[0] + name.rect[2] <= file.rect[0] + 0.6, "its name runs under its size at {size:?}");
        assert!(name.rect[2] > 150.0, "its name still has room at {size:?}: {:?}", name.rect);
        let short = element(&rt, &keys::export_row(3));
        assert!((row.rect[3] - short.rect[3]).abs() < 0.6, "one line for each photo at {size:?}");
    }
}

#[test]
fn a_window_with_room_shows_every_photo_and_a_short_list_stays_short() {
    let rt = opened(App::sample(), SIZE, false);
    for id in 0..12 {
        assert!(whole(&element(&rt, &keys::export_row(id)), SIZE), "row {id} with no scrolling");
    }
    for size in SIZES {
        let rt = opened(App::with_photos(&["One.jpg", "Two.jpg"]), size, false);
        let (row, start) = (element(&rt, &keys::export_row(1)), element(&rt, keys::EXPORT_START));
        assert!(whole(&row, size));
        let gap = start.rect[1] - (row.rect[1] + row.rect[3]);
        assert!((0.0..60.0).contains(&gap), "{gap} points between two photos and the buttons at {size:?}");
    }
}

#[test]
fn the_dialog_still_does_its_work_in_the_smallest_window() {
    let mut rt = opened(App::sample(), MIN_SIZE, false);
    click(&mut rt, &keys::export_row(1));
    click(&mut rt, keys::EXPORT_FILTER);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    let left: Vec<u32> = rt.state.photos.iter().filter(|p| !p.chosen).map(|p| p.id).collect();
    assert_eq!(left, [1, 2]);
    click(&mut rt, keys::EXPORT_START);
    assert_eq!((rt.state.exported, rt.state.export.is_none()), (10, true));
}
