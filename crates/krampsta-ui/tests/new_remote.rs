#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Starting a session on another machine, as a person does it: the + of its row opens a dialog
//! on its folders; a press goes into one, the arrow comes out, a path can be typed; "Start
//! session" asks the machine, and what it starts opens in a tab.

use std::sync::Arc;

use krampsta_agent::{FixedMachines, MachineSaid, RemoteFolder, is_remote};
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};

const BOX: &str = "ana@buildbox";

fn runtime() -> (Runtime<KrampstaApp>, Arc<FixedMachines>) {
    let machines = Arc::new(FixedMachines::new(krampsta_ui::machines::sample_statuses()));
    let state = (krampsta_ui::spec().init)().with_machines(machines.clone());
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    (rt, machines)
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn press(rt: &mut Runtime<KrampstaApp>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

/// What buildbox answers now lands, as `poll` would land it.
fn answer(rt: &mut Runtime<KrampstaApp>, machines: &FixedMachines, what: MachineSaid) {
    machines.answer(BOX, what);
    rt.update(|s, _| {
        s.pump();
    });
    settle(rt);
}

/// `asked` listed as the folder `path`, holding `names`.
fn listed(asked: &str, path: &str, names: &[&str]) -> MachineSaid {
    let parent = path.rsplit_once('/').map(|(p, _)| p.to_owned()).filter(|p| !p.is_empty());
    let folders = names.iter().map(|n| ((*n).to_owned(), format!("{path}/{n}"))).collect();
    MachineSaid::Folders {
        path: asked.into(),
        listed: Ok(RemoteFolder { path: path.into(), parent, folders, more: 0 }),
    }
}

fn path(rt: &Runtime<KrampstaApp>) -> &str {
    &rt.state.machines.starting.as_ref().expect("the dialog is open").path.text
}

#[test]
fn a_folder_there_is_found_and_a_session_starts_in_it() {
    let (mut rt, machines) = runtime();
    assert!(rt.find(&keys::machine_new("ci")).is_none(), "only where it is connected");
    click(&mut rt, &keys::machine_new(BOX));
    // It starts at the folder of its newest session.
    let api = "/home/ana/code/api";
    assert_eq!(machines.take_folders_asked(), [(BOX.to_owned(), api.to_owned())]);
    answer(&mut rt, &machines, listed(api, api, &[]));

    // Out, and into another.
    click(&mut rt, keys::NEW_REMOTE_UP);
    assert_eq!(machines.take_folders_asked(), [(BOX.to_owned(), "/home/ana/code".to_owned())]);
    answer(&mut rt, &machines, listed("/home/ana/code", "/home/ana/code", &["api", "web"]));
    click(&mut rt, &keys::new_remote_folder("/home/ana/code/web"));
    assert_eq!(path(&rt), "/home/ana/code/web");
    // A listing left behind is dropped.
    answer(&mut rt, &machines, listed("/home/ana/code", "/elsewhere", &[]));
    assert_eq!(path(&rt), "/home/ana/code/web");

    click(&mut rt, keys::NEW_REMOTE_START);
    click(&mut rt, keys::NEW_REMOTE_START);
    let web = "/home/ana/code/web".to_owned();
    assert_eq!(machines.take_opens_asked(), [(BOX.to_owned(), web.clone())], "asked once");

    // It said no: the dialog says why, and can ask again.
    answer(&mut rt, &machines, MachineSaid::Opened { folder: web.clone(), session: Err("no room".into()) });
    assert!(rt.find(keys::NEW_REMOTE_ERROR).is_some());
    click(&mut rt, keys::NEW_REMOTE_START);
    answer(&mut rt, &machines, MachineSaid::Opened { folder: web, session: Ok(9) });
    assert!(rt.state.machines.starting.is_none(), "the dialog closes");
    let here = rt.state.selected;
    assert!(is_remote(here) && rt.state.tabs.contains(&here), "and the session is in a tab");
    assert_eq!(rt.state.remote.here(BOX, 9), Some(here));
}

#[test]
fn a_path_is_typed_and_a_folder_gone_falls_back_to_the_home() {
    let (mut rt, machines) = runtime();
    click(&mut rt, &keys::machine_new(BOX));
    let api = "/home/ana/code/api";
    answer(&mut rt, &machines, MachineSaid::Folders { path: api.into(), listed: Err("gone".into()) });
    assert!(rt.find(keys::NEW_REMOTE_ERROR).is_none());
    assert_eq!(machines.take_folders_asked().last().unwrap().1, "~");
    answer(&mut rt, &machines, listed("~", "/home/ana", &["code"]));
    assert_eq!(path(&rt), "/home/ana", "the home, whole");

    // Typed after it; Enter goes there first, and once there, starts.
    click(&mut rt, keys::NEW_REMOTE_PATH);
    let all = Mods { cmd: true, ..Mods::default() };
    press(&mut rt, Key::Command('a'), all);
    rt.ime(Ime::Commit("/srv/app".into()));
    settle(&mut rt);
    assert_eq!(path(&rt), "/srv/app");
    machines.take_folders_asked();
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(machines.take_folders_asked(), [(BOX.to_owned(), "/srv/app".to_owned())]);
    assert!(machines.take_opens_asked().is_empty());
    answer(&mut rt, &machines, listed("/srv/app", "/srv/app", &[]));
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(machines.take_opens_asked(), [(BOX.to_owned(), "/srv/app".to_owned())]);

    // Closed before it answers: no tab opens on its own.
    click(&mut rt, keys::NEW_REMOTE_CANCEL);
    answer(&mut rt, &machines, MachineSaid::Opened { folder: "/srv/app".into(), session: Ok(9) });
    assert!(!is_remote(rt.state.selected));
}
