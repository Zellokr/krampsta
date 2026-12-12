#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The sidebar's "Machines", as a person uses it: absent until a machine is added, the palette's
//! "Add a machine…" (or the section's +) asks for an ssh address, a bad one stays to fix with the
//! reason, a good one is listed connecting, and its row's x forgets it.

use std::sync::Arc;

use krampsta_agent::{FixedMachines, MachineState, MachineStatus, Machines, RemoteSession};
use krampsta_core::AgentStatus;
use krampsta_ui::keymap::Command;
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Ime, Runtime};

fn runtime(machines: Vec<MachineStatus>) -> (Runtime<KrampstaApp>, Arc<FixedMachines>) {
    let source = Arc::new(FixedMachines::new(machines));
    let state = (krampsta_ui::spec().init)().with_machines(source.clone());
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    (rt, source)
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

fn type_address(rt: &mut Runtime<KrampstaApp>, text: &str) {
    click(rt, keys::MACHINE_ADDRESS);
    rt.ime(Ime::Commit(text.into()));
    settle(rt);
}

#[test]
fn a_machine_is_added_by_its_address_and_forgotten_from_its_row() {
    let (mut rt, source) = runtime(Vec::new());
    assert!(rt.find(keys::MACHINES).is_none(), "no section until a machine is added");

    rt.update(|s, tx| s.run_command(Command::AddMachine, tx));
    settle(&mut rt);
    assert!(rt.find(&format!("{}-dialog", keys::MACHINE_DIALOG)).is_some());
    type_address(&mut rt, "ana@build box");
    click(&mut rt, keys::MACHINE_CONFIRM);
    assert!(rt.find(keys::MACHINE_ERROR).is_some(), "a bad address says why");
    assert!(source.statuses().is_empty());

    // The field keeps what was typed: clear it and give a good one.
    rt.update(|s, _| s.machines.adding.as_mut().unwrap().address = rune::TextEdit::new(""));
    type_address(&mut rt, "ssh-box");
    click(&mut rt, keys::MACHINE_CONFIRM);
    assert!(rt.state.machines.adding.is_none(), "the dialog closes");
    assert_eq!(source.statuses()[0].address, "ssh-box");
    assert!(rt.find(&keys::machine("ssh-box")).is_some(), "listed, connecting");

    // Its x shows under the pointer.
    let (x, y) = rt.find(&keys::machine("ssh-box")).unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    // The row's own close button (rune-kit keys it `close`); the only machine, so the only one.
    click(&mut rt, "close");
    assert!(source.statuses().is_empty());
    assert!(rt.find(keys::MACHINES).is_none());
}

#[test]
fn a_machine_lists_its_sessions_until_it_is_folded() {
    let session = RemoteSession {
        id: 7,
        title: "Speed up the build".into(),
        folder: Some("/home/ana/api".into()),
        status: AgentStatus::Running,
        waiting: false,
    };
    let machine = MachineStatus {
        address: "ana@buildbox".into(),
        state: MachineState::Connected { name: "buildbox".into(), server: "0.1.0".into() },
        sessions: vec![session],
        ..MachineStatus::connecting("ana@buildbox")
    };
    let (mut rt, _) = runtime(vec![machine]);
    assert!(rt.find(&keys::remote_session("ana@buildbox", 7)).is_some());
    rt.update(|s, _| s.toggle_machine("ana@buildbox"));
    settle(&mut rt);
    assert!(rt.find(&keys::remote_session("ana@buildbox", 7)).is_none(), "folded");
}
