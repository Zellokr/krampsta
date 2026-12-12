//! Starting a session on another machine: the dialog a machine's "+" opens (drawn by
//! `views/new_remote.rs`), where a folder of that machine is found or typed. The machine lists
//! its folders and starts the session ([`Machines::folders`](krampsta_agent::Machines::folders),
//! [`Machines::open`](krampsta_agent::Machines::open)); the session then opens in a tab.

use krampsta_agent::{MachineAnswer, MachineSaid, RemoteFolder};
use krampsta_core::UNTITLED;
use rune::TextEdit;

use crate::state::KrampstaApp;

/// The account's home folder, on any machine.
const HOME: &str = "~";

/// The dialog, while it is open.
#[derive(Debug, Default)]
pub struct NewRemote {
    /// The machine, by its address.
    pub address: String,
    /// The folder the session will work in, as typed or as the one last gone into.
    pub path: TextEdit,
    /// The folder whose folders are listed; `None` until the first comes.
    pub listed: Option<RemoteFolder>,
    /// The path whose listing is on its way.
    pub reading: Option<String>,
    /// The folder a session was asked for in, until the machine answers.
    pub starting: Option<String>,
    /// Why the last thing asked didn't go through.
    pub error: Option<String>,
}

impl NewRemote {
    fn typed(&self) -> String {
        self.path.text.trim().to_owned()
    }

    fn show(&mut self, path: &str) {
        let focused = self.path.focused;
        self.path = TextEdit::new(path);
        self.path.focused = focused;
    }
}

impl KrampstaApp {
    /// Opens the dialog for the machine at `address`, on the folder of its newest session, or
    /// its home.
    pub fn open_new_remote(&mut self, address: &str) {
        let machine = self.machines.list.iter().find(|m| m.status.address == address);
        let last = machine.and_then(|m| m.status.sessions.iter().find_map(|s| s.folder.clone()));
        let mut new = NewRemote { address: address.to_owned(), ..NewRemote::default() };
        new.path.focused = true;
        self.machines.starting = Some(new);
        self.browse_remote(last.as_deref().unwrap_or(HOME));
    }

    pub fn close_new_remote(&mut self) {
        self.machines.starting = None;
    }

    /// Shows the folders in `path` of the dialog's machine.
    pub fn browse_remote(&mut self, path: &str) {
        let (Some(new), Some(source)) = (&mut self.machines.starting, &self.machines.source) else { return };
        new.show(path);
        match source.folders(&new.address, path) {
            Ok(()) => {
                new.reading = Some(path.to_owned());
                new.error = None;
            }
            Err(why) => new.error = Some(why),
        }
    }

    /// Enter in the path: goes to the folder typed, or starts the session if it is there already.
    pub fn submit_new_remote(&mut self) {
        let Some(new) = &self.machines.starting else { return };
        let typed = new.typed();
        if typed.is_empty() || new.listed.as_ref().is_some_and(|l| l.path == typed) {
            self.start_new_remote();
        } else {
            self.browse_remote(&typed);
        }
    }

    /// Asks the machine for a session in the path's folder; the machine says if it isn't one.
    pub fn start_new_remote(&mut self) {
        let (Some(new), Some(source)) = (&mut self.machines.starting, &self.machines.source) else { return };
        if new.starting.is_some() {
            return;
        }
        let folder = new.typed();
        if folder.is_empty() {
            new.error = Some("Give a folder of that machine, such as ~/code/app.".into());
            return;
        }
        match source.open(&new.address, &folder) {
            Ok(()) => {
                new.starting = Some(folder);
                new.error = None;
            }
            Err(why) => new.error = Some(why),
        }
    }

    /// Takes in what the machines answered. An answer to a dialog closed or gone on to another
    /// folder is dropped (a session started stays in its machine's list). True if any came.
    pub(crate) fn land_machine_answers(&mut self) -> bool {
        let Some(source) = &self.machines.source else { return false };
        let answers = source.answers();
        let changed = !answers.is_empty();
        for MachineAnswer { address, what } in answers {
            let Some(new) = self.machines.starting.as_mut().filter(|n| n.address == address) else { continue };
            match what {
                MachineSaid::Folders { path, listed } if new.reading.as_ref() == Some(&path) => {
                    new.reading = None;
                    match listed {
                        Ok(folder) => {
                            // Unless something else was typed meanwhile: `~` becomes the whole path.
                            if new.typed() == path {
                                new.show(&folder.path);
                            }
                            new.listed = Some(folder);
                        }
                        // The last session's folder is gone: start from the home instead.
                        Err(_) if new.listed.is_none() && path != HOME && new.typed() == path => {
                            self.browse_remote(HOME);
                        }
                        Err(why) => new.error = Some(why),
                    }
                }
                MachineSaid::Opened { folder, session } if new.starting.as_ref() == Some(&folder) => match session {
                    Ok(there) => {
                        self.machines.starting = None;
                        self.machines.folded.remove(&address);
                        self.open_remote(&address, there, UNTITLED);
                    }
                    Err(why) => {
                        new.starting = None;
                        new.error = Some(why);
                    }
                },
                _ => {}
            }
        }
        changed
    }
}

/// The `machine-new-session` scene: buildbox's folders, to start a session in one.
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::machines::scene(s);
    s.open_new_remote("ana@buildbox");
    let path = "/home/ana/code";
    let folder = |name: &str| (name.to_owned(), format!("{path}/{name}"));
    if let Some(new) = &mut s.machines.starting {
        new.show(path);
        new.reading = None;
        new.listed = Some(RemoteFolder {
            path: path.into(),
            parent: Some("/home/ana".into()),
            folders: [
                "a-folder-whose-name-is-far-too-long-for-the-width-that-this-dialog-gives-to-its-list",
                "api",
                "billing-backfill",
                "deploy",
                "docs",
                "experiments",
                "infra",
                "mobile",
                "ranker",
                "web",
            ]
            .map(folder)
            .to_vec(),
            more: 0,
        });
    }
}
