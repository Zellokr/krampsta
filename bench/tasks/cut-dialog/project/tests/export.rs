use darkroom::{App, SIZE, keys, view};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn opened(app: App) -> Runtime<App> {
    let mut rt = Runtime::new(app, view, SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    click(&mut rt, keys::OPEN_EXPORT);
    rt
}

#[test]
fn the_chosen_photos_are_exported() {
    let mut rt = opened(App::sample());
    click(&mut rt, &keys::export_row(2));
    click(&mut rt, keys::EXPORT_START);
    assert_eq!((rt.state.exported, rt.state.export.is_none()), (11, true));
}

#[test]
fn the_arrows_go_through_the_photos_and_enter_leaves_one_out() {
    let mut rt = opened(App::sample());
    click(&mut rt, keys::EXPORT_FILTER);
    for key in [Key::Down, Key::Down, Key::Enter] {
        rt.key(KeyEvent { key, mods: Mods::default() });
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.active(), Some(2));
    assert!(!rt.state.photos[2].chosen);
}
