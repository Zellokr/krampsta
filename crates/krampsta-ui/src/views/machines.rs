//! "Machines" in the sidebar, under the workspaces: each machine Krampsta reaches (`machines.rs`)
//! with how its connection is, and, unless folded, its sessions by the folder they work in, as
//! the workspaces show theirs. Absent while no machine is added (the palette's "Add a
//! machine…" adds the first). The dialog that adds one is here too.

use rune::{El, Tx, col, el, row, text};
use rune_kit::shell::RowStatus;
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, IconButton, IconButtonVariant, Kit, SidebarRow, TextInput};

use krampsta_agent::{MachineState, RemoteSession};

use crate::components::icons;
use crate::keys;
use crate::machines::Machine;
use crate::state::KrampstaApp;

/// The fold chevron's width, as the workspaces'.
const FOLD: f32 = 20.0;
/// Where the indent guide runs, as the workspaces'.
const GUIDE: f32 = FOLD + 8.0 + 8.0;

/// The section, or nothing while no machine is added.
pub fn section(s: &KrampstaApp, k: &Kit) -> Option<El> {
    if s.machines.list.is_empty() {
        return None;
    }
    let add = IconButton::new(&icons::PLUS)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Add a machine")
        .help("Add a machine, reached by ssh")
        .on_press(|s: &mut KrampstaApp| s.open_add_machine())
        .build(k)
        .key(keys::MACHINE_ADD);
    let heading = row()
        .role("heading")
        .label("Machines")
        .w_full()
        .h(28.0)
        .pt(8.0)
        .px(8.0)
        .items_center()
        .child(text("Machines").font(k.ty.text_xsmall_medium).color(k.c.text_muted).grow(1.0).min_w(0.0))
        .child(add);
    Some(
        col()
            .key(keys::MACHINES)
            .role("group")
            .label("Machines")
            .w_full()
            .gap(2.0)
            .child(heading)
            .children(s.machines.list.iter().map(|m| machine(s, m, k))),
    )
}

/// A machine's row and, unless folded, its sessions by folder.
fn machine(s: &KrampstaApp, m: &Machine, k: &Kit) -> El {
    let address = m.status.address.clone();
    let folded = s.machines.folded.contains(&address);
    let toggle = address.clone();
    let fold = IconButton::new(if folded { &icons::CHEVRON_RIGHT } else { &icons::CHEVRON_DOWN })
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(if folded {
            format!("Show {}'s sessions", m.status.name())
        } else {
            format!("Hide {}'s sessions", m.status.name())
        })
        .on_press(move |s: &mut KrampstaApp| s.toggle_machine(&toggle))
        .build(k)
        .w(FOLD);
    let forget = address.clone();
    let mut heading = SidebarRow::new(m.status.name().to_owned())
        .icon(&icons::MACHINE)
        .detail(state_line(m))
        // The status gives way to an x under the pointer: forgetting it (its sessions go on there).
        .on_close(move |s: &mut KrampstaApp, _: &mut Tx| s.remove_machine(&forget));

    if let Some(status) = status(m, k) {
        heading = heading.status(status);
    }
    if matches!(m.status.state, MachineState::Connected { .. }) {
        let there = address.clone();
        let new = IconButton::new(&icons::PLUS)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label(format!("New session on {}", m.status.name()))
            .help(format!("New session on {}", m.status.name()))
            .on_press(move |s: &mut KrampstaApp| s.open_new_remote(&there))
            .build(k)
            .key(keys::machine_new(&address));
        heading = heading.trailing(new);
    }
    let heading = heading.build(k).key(keys::machine(&address)).grow(1.0).min_w(0.0);
    let mut block = col()
        .role("group")
        .label(m.status.name().to_owned())
        .w_full()
        .gap(2.0)
        .child(row().w_full().items_center().child(fold).child(heading));
    if let Some(why) = m.status.state.problem() {
        let problem = text(why.to_owned()).font(k.ty.small).color(k.c.text_faint).wrap().w_full();
        block = block.child(col().w_full().pl(GUIDE).pr(8.0).pb(2.0).child(problem));
    }
    if !folded {
        let rows: Vec<El> = if m.folders.is_empty() {
            let none = if matches!(m.status.state, MachineState::Connected { .. }) { "No sessions" } else { "" };
            if none.is_empty() {
                Vec::new()
            } else {
                vec![text(none).font(k.ty.small).color(k.c.text_faint).px(12.0).py(5.0)]
            }
        } else {
            m.folders
                .iter()
                .map(|(folder, sessions)| folder_block(s, &address, folder.as_deref(), sessions, k))
                .collect()
        };
        if !rows.is_empty() {
            let guide = col().w_full().gap(2.0).border_sides([0.0, 0.0, 0.0, 1.0], k.c.border_weak).children(rows);
            block = block.child(col().w_full().pl(GUIDE).child(guide));
        }
    }
    block
}

/// How the connection is, in a few words.
fn state_line(m: &Machine) -> String {
    match &m.status.state {
        MachineState::Connecting => "Connecting…".into(),
        MachineState::Connected { .. } => match m.working() {
            0 => "Connected".into(),
            n => format!("{n} working"),
        },
        MachineState::Unreachable(_) => "Unreachable".into(),
        MachineState::Refused(_) => "Refused".into(),
    }
}

/// Its dot: amber when a session there waits on the person, a spinner while one works or it
/// connects, red when it can't be reached.
fn status(m: &Machine, k: &Kit) -> Option<RowStatus> {
    match &m.status.state {
        MachineState::Connecting => Some(RowStatus::Busy),
        MachineState::Unreachable(_) | MachineState::Refused(_) => {
            Some(RowStatus::Other(el().size(7.0, 7.0).radius(3.5).fill(k.c.danger.icon)))
        }
        MachineState::Connected { .. } if m.waiting() => Some(RowStatus::Attention),
        MachineState::Connected { .. } if m.working() > 0 => Some(RowStatus::Busy),
        MachineState::Connected { .. } => None,
    }
}

/// A folder of the machine and its sessions.
fn folder_block(s: &KrampstaApp, address: &str, folder: Option<&str>, sessions: &[RemoteSession], k: &Kit) -> El {
    let name = folder.unwrap_or("No folder");
    let heading = row()
        .w_full()
        .px(8.0)
        .pt(4.0)
        .pb(2.0)
        .gap(6.0)
        .items_center()
        .child(rune::icon(&icons::FOLDER, 12.0).color(k.c.text_faint))
        .child(text(name.to_owned()).font(k.ty.small_medium).color(k.c.text_muted).shrink().truncate());
    col().w_full().gap(2.0).child(heading).children(sessions.iter().map(|x| session_row(s, address, x, k)))
}

/// A session there: pressed, it opens in a tab, followed (`remote.rs`).
fn session_row(s: &KrampstaApp, address: &str, x: &RemoteSession, k: &Kit) -> El {
    let here = s.remote.here(address, x.id);
    let selected = here.is_some_and(|h| s.screen == crate::state::Screen::Chat && s.selected == h);
    let (machine, there, title) = (address.to_owned(), x.id, x.title.clone());
    let mut row_ = SidebarRow::new(x.title.clone())
        .height(28.0)
        .selected(selected)
        .on_select(move |s: &mut KrampstaApp, _: &mut Tx| s.open_remote(&machine, there, &title));
    if x.waiting {
        row_ = row_.status(RowStatus::Attention);
    } else if x.status.is_running() {
        row_ = row_.status(RowStatus::Busy);
    } else if matches!(x.status, krampsta_core::AgentStatus::Failed { .. }) {
        row_ = row_.status(RowStatus::Other(el().size(7.0, 7.0).radius(3.5).fill(k.c.danger.icon)));
    }
    row_.build(k).key(keys::remote_session(address, x.id)).pl(8.0)
}

/// The dialog that adds a machine, when open.
pub fn dialog(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) {
    let Some(adding) = &s.machines.adding else { return };
    let field = TextInput::new(&adding.address)
        .placeholder("ana@buildbox")
        .label("Its ssh address")
        .width(None)
        .on_edit(|s: &mut KrampstaApp| match &mut s.machines.adding {
            Some(adding) => &mut adding.address,
            // Closed while typing: the edit lands nowhere that shows.
            None => &mut s.machines.spare,
        })
        .on_submit(|s: &mut KrampstaApp, _: &mut Tx| s.add_machine())
        .build(k)
        .key(keys::MACHINE_ADDRESS);
    let about = "As ssh reaches it: user@host, host:port, or an alias of your ~/.ssh/config. Krampsta runs \
                 krampsta-server there, which must be installed, and lists the sessions it keeps.";
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .on_press(|s: &mut KrampstaApp| s.close_add_machine())
        .build(k)
        .key(keys::MACHINE_CANCEL);
    let add = Button::new("Add")
        .variant(ButtonVariant::Submit)
        .control_size(ControlSize::Regular)
        .on_press(|s: &mut KrampstaApp| s.add_machine())
        .build(k)
        .key(keys::MACHINE_CONFIRM);
    let error = adding
        .error
        .as_ref()
        .map(|e| text(e.clone()).font(k.ty.small).color(k.c.danger.fg).wrap().w_full().key(keys::MACHINE_ERROR));
    let body = col()
        .w_full()
        .gap(12.0)
        .px(16.0)
        .pb(18.0)
        .child(field)
        .child(text(about).font(k.ty.small).color(k.c.text_faint).wrap().w_full())
        .children(error)
        .child(row().w_full().gap(8.0).justify_end().child(cancel).child(add));
    Dialog::new(keys::MACHINE_DIALOG, "Add a machine")
        .open(true)
        .fit()
        .width(460.0)
        .child(body)
        .on_close(|s: &mut KrampstaApp| s.close_add_machine())
        .build(k, layer);
}

/// Over the composer of another machine's session: where it runs, and the changes its agent
/// proposed there, each to write or reject there (`remote.rs`). Nothing for this machine's.
pub fn remote_strip(s: &KrampstaApp, session: krampsta_core::SessionId, k: &Kit) -> Option<El> {
    let address = s.machine_of(session)?;
    let name = s.machines.list.iter().find(|m| m.status.address == address).map_or(address, |m| m.status.name());
    let place = row()
        .w_full()
        .px(8.0)
        .gap(6.0)
        .items_center()
        .child(rune::icon(&icons::MACHINE, 12.0).color(k.c.text_faint))
        .child(text(format!("Runs on {name}")).font(k.ty.small_medium).color(k.c.text_muted))
        .child(text("· its changes are written there").font(k.ty.small).color(k.c.text_faint).truncate().shrink());
    let mut strip = col().key(keys::REMOTE_STRIP).w_full().gap(2.0).child(place);
    if let Some(changes) = s.remote_changes(session) {
        strip = strip.children(changes.files.iter().map(|c| {
            let writing = changes.writing.contains(&c.path);
            let (folder, file) = c.path.rsplit_once('/').map_or(("", c.path.as_str()), |(d, n)| (d, n));
            let (accept_path, reject_path) = (c.path.clone(), c.path.clone());
            let accept = Button::new(if writing { "Writing…" } else { "Accept" })
                .variant(ButtonVariant::Submit)
                .control_size(ControlSize::Small)
                .disabled(writing)
                .on_press(move |s: &mut KrampstaApp| s.accept_remote(session, &accept_path))
                .build(k)
                .key(keys::remote_accept(&c.path));
            let reject = Button::new("Reject")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .disabled(writing)
                .on_press(move |s: &mut KrampstaApp| s.reject_remote(session, &reject_path))
                .build(k)
                .key(keys::remote_reject(&c.path));
            let what = if c.before.is_none() { "new file" } else { "edited" };
            row()
                .w_full()
                .pl(26.0)
                .pr(4.0)
                .py(2.0)
                .gap(8.0)
                .items_center()
                .child(text(file.to_owned()).font(k.ty.small_medium).color(k.c.text_base))
                .child(text(folder.to_owned()).font(k.ty.small).color(k.c.text_faint).truncate().shrink().min_w(0.0))
                .child(text(what).font(k.ty.small).color(k.c.warning.icon))
                .child(el().grow(1.0))
                .child(reject)
                .child(accept)
        }));
    }
    Some(strip)
}
