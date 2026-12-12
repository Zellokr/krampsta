//! The other machines as the window keeps them: the list the sidebar's "Machines" shows (from
//! the [`Machines`] the app hands over), each machine's sessions grouped by the folder they work
//! in, which machines are folded, and the dialog that adds one. The list is read again only when
//! its version moves (in `pump`, woken by the machines), and grouped then, never per frame. The
//! sidebar part is drawn by `views/machines.rs`.

use std::collections::HashSet;
use std::sync::Arc;

use krampsta_agent::{MachineState, MachineStatus, Machines, Notifier, RemoteSession};
use rune::TextEdit;

use crate::state::KrampstaApp;

/// The machines, as last read, and what the window does with them.
#[derive(Default)]
pub struct MachineList {
    pub(crate) source: Option<Arc<dyn Machines>>,
    /// Every machine, its sessions grouped by folder.
    pub list: Vec<Machine>,
    seen: u64,
    /// The machines whose sessions are hidden, by address.
    pub folded: HashSet<String>,
    /// The dialog that adds one; `None`: closed.
    pub adding: Option<AddMachine>,
    /// The dialog that starts a session on one; `None`: closed.
    pub starting: Option<crate::new_remote::NewRemote>,
    /// Where an edit lands if the dialog closed under it (it never shows).
    pub(crate) spare: TextEdit,
}

/// A machine, ready to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub status: MachineStatus,
    /// Its sessions by the folder they work in (its name, the last part of the path), in the
    /// order the machine lists them; sessions with no folder last, under `None`.
    pub folders: Vec<(Option<String>, Vec<RemoteSession>)>,
}

impl Machine {
    fn from_status(status: MachineStatus) -> Self {
        let mut folders: Vec<(Option<String>, Vec<RemoteSession>)> = Vec::new();
        for session in &status.sessions {
            let name = session.folder.as_deref().map(folder_name);
            match folders.iter_mut().find(|(n, _)| *n == name) {
                Some((_, sessions)) => sessions.push(session.clone()),
                None => folders.push((name, vec![session.clone()])),
            }
        }
        // The sessions with no folder go last.
        folders.sort_by_key(|(name, _)| name.is_none());
        Machine { status, folders }
    }

    /// How many of its sessions work now.
    pub fn working(&self) -> usize {
        self.status.sessions.iter().filter(|s| s.status.is_running()).count()
    }

    /// Whether one of its sessions waits on the person.
    pub fn waiting(&self) -> bool {
        self.status.sessions.iter().any(|s| s.waiting)
    }
}

/// The last part of `path`, as either system writes it.
fn folder_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed.rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or(trimmed).to_owned()
}

/// The dialog that adds a machine.
#[derive(Debug, Default)]
pub struct AddMachine {
    pub address: TextEdit,
    /// Why the last "Add" didn't go through.
    pub error: Option<String>,
}

impl KrampstaApp {
    /// Lists `machines` in the sidebar, and keeps them up to date.
    pub fn with_machines(mut self, machines: Arc<dyn Machines>) -> Self {
        self.show_machines(machines);
        self
    }

    /// `with_machines` for a scene, which has the app by reference.
    pub(crate) fn show_machines(&mut self, machines: Arc<dyn Machines>) {
        self.machines.list = machines.statuses().into_iter().map(Machine::from_status).collect();
        self.machines.seen = machines.version();
        self.machines.source = Some(machines);
        self.land_engines_listed();
    }

    pub(crate) fn set_machines_notifier(&self, notify: Notifier) {
        if let Some(source) = &self.machines.source {
            source.set_notifier(notify);
        }
    }

    /// Reads the machines again if anything changed. True if so.
    pub(crate) fn land_machines(&mut self) -> bool {
        let Some(source) = &self.machines.source else { return false };
        let version = source.version();
        if version == self.machines.seen {
            return false;
        }
        let fresh: Vec<Machine> = source.statuses().into_iter().map(Machine::from_status).collect();
        self.machines.seen = version;
        if fresh == self.machines.list {
            return false;
        }
        self.machines.list = fresh;
        self.land_engines_listed();
        true
    }

    /// Hands the machines just listed to their pickers (`remote_engine.rs`).
    fn land_engines_listed(&mut self) {
        let statuses: Vec<MachineStatus> = self.machines.list.iter().map(|m| m.status.clone()).collect();
        self.land_machine_engines(&statuses);
    }

    /// Opens the dialog that adds a machine.
    pub fn open_add_machine(&mut self) {
        let mut adding = AddMachine::default();
        adding.address.focused = true;
        self.machines.adding = Some(adding);
    }

    pub fn close_add_machine(&mut self) {
        self.machines.adding = None;
    }

    /// Adds the machine the dialog names. If it can't be added, the dialog says why.
    pub fn add_machine(&mut self) {
        let Some(adding) = &mut self.machines.adding else { return };
        let Some(source) = &self.machines.source else {
            adding.error = Some("Machines can't be added in this build.".into());
            return;
        };
        let address = adding.address.text.trim().to_owned();
        if address.is_empty() {
            adding.error = Some("Give its ssh address, such as ana@buildbox.".into());
            return;
        }
        match source.add(&address) {
            Ok(()) => {
                self.machines.adding = None;
                self.land_machines();
            }
            Err(why) => adding.error = Some(why),
        }
    }

    /// Forgets the machine at `address`; its sessions go on there.
    pub fn remove_machine(&mut self, address: &str) {
        let Some(source) = &self.machines.source else { return };
        match source.remove(address) {
            Ok(()) => {
                self.machines.folded.remove(address);
                self.land_machines();
            }
            Err(why) => self.notice = Some(why),
        }
    }

    pub fn toggle_machine(&mut self, address: &str) {
        if !self.machines.folded.remove(address) {
            self.machines.folded.insert(address.to_owned());
        }
    }
}

/// What buildbox can run in the scenes: Anthropic with its key there, and its Ollama.
fn sample_providers() -> Vec<krampsta_agent::Provider> {
    use krampsta_agent::ProviderKind;
    let provider = |id: &str, label: &str, kind, reasoning_effort| krampsta_agent::Provider {
        id: id.into(),
        label: label.into(),
        default_model: None,
        missing: None,
        kind,
        reasoning_effort,
        images: false,
        api_key: None,
    };
    vec![
        provider("anthropic", "Anthropic", ProviderKind::Cloud, true),
        provider("ollama", "Ollama", ProviderKind::Local, false),
    ]
}

/// Anthropic's models on buildbox, as it listed them.
fn sample_models() -> std::collections::HashMap<String, Result<Vec<krampsta_agent::RemoteModel>, String>> {
    use krampsta_agent::{Effort, EffortLevel, RemoteModel};
    let efforts = ["low", "medium", "high"].map(|e| EffortLevel { effort: Effort::new(e), description: None }).to_vec();
    let model = |name: &str| RemoteModel { name: name.into(), efforts: efforts.clone() };
    [("anthropic".to_owned(), Ok(vec![model("claude-opus-5-5"), model("claude-sonnet-5-5")]))].into()
}

/// What a scene shows: a machine at work, one that can't be reached, one connecting.
pub fn sample_statuses() -> Vec<MachineStatus> {
    use krampsta_core::AgentStatus;
    let session = |id, title: &str, folder: &str, status, waiting| RemoteSession {
        id,
        title: title.into(),
        folder: Some(folder.into()),
        status,
        waiting,
    };
    vec![
        MachineStatus {
            address: "ana@buildbox".into(),
            state: MachineState::Connected { name: "buildbox".into(), server: "0.1.0".into() },
            sessions: vec![
                session(1, "Speed up the release build", "/home/ana/code/api", AgentStatus::Running, false),
                session(2, "Migrate the billing tables", "/home/ana/code/api", AgentStatus::Running, true),
                session(3, "Flaky login test", "/home/ana/code/web", AgentStatus::Completed, false),
            ],
            providers: sample_providers(),
            models: sample_models(),
        },
        MachineStatus {
            address: "gpu-box:2222".into(),
            state: MachineState::Unreachable("ssh: connect to host gpu-box port 2222: Connection timed out".into()),
            sessions: vec![session(4, "Train the ranking model", "/srv/ranker", AgentStatus::Running, false)],
            ..MachineStatus::connecting("gpu-box:2222")
        },
        MachineStatus::connecting("ci"),
    ]
}

/// The `machines` scene: three machines in the sidebar, one at work, one unreachable, one connecting.
pub(crate) fn scene(s: &mut KrampstaApp) {
    s.show_machines(Arc::new(krampsta_agent::FixedMachines::new(sample_statuses())));
}

/// The `remote-session` scene: a session of `buildbox` open in a tab, at work, with a change it
/// proposed there waiting over its composer.
pub(crate) fn scene_session(s: &mut KrampstaApp) {
    use krampsta_agent::{REMOTE_IDS, RemoteUpdate, RemoteWhat};
    use krampsta_core::{AgentEvent, FileChange, RunId, Session, ToolCallId};
    let machines = Arc::new(krampsta_agent::FixedMachines::new(sample_statuses()));
    s.show_machines(machines.clone());
    let title = "Migrate the billing tables";
    s.open_remote("ana@buildbox", 2, title);
    let here = s.selected;
    let run = RunId(REMOTE_IDS + (1 << 40) + 3);
    let mut session = Session::with_title(here, title);
    let asked = "Move the billing tables to the new schema; keep the old columns until the backfill ends.";
    if session.submit(asked, run).is_err() {
        return;
    }
    let said = "I'll add a migration that creates `billing.invoices` and copies the rows in batches, \
                so the old table keeps serving reads until the backfill is done.";
    for event in [AgentEvent::Started { run }, AgentEvent::TextDelta { run, text: said.into() }] {
        session.apply(&event);
    }
    let change = FileChange {
        path: "migrations/0042_billing_schema.sql".into(),
        before: None,
        after: "CREATE SCHEMA billing;\nCREATE TABLE billing.invoices (LIKE public.invoices);\n".into(),
    };
    let pending = vec![AgentEvent::ChangeProposed { run, call: ToolCallId("call_7".into()), change }];
    let what = RemoteWhat::Snapshot { session: Box::new(session), pending };
    machines.push(RemoteUpdate { session: here, what });
    let mut landing = crate::landing::Landing::default();
    s.land_remote(&mut landing);
}

/// The `remote-provider-picker` scene: `remote-session` with its provider picker open on what
/// buildbox runs, not what this machine does.
pub(crate) fn scene_session_picker(s: &mut KrampstaApp) {
    scene_session(s);
    if let Some(choice) = s.remote.engines.choices.get_mut("ana@buildbox") {
        choice.open = Some(crate::picker::Picker::ComposerProvider);
    }
}

/// The `machine-add` scene: the dialog that adds one, with an address that was refused.
pub(crate) fn scene_add(s: &mut KrampstaApp) {
    scene(s);
    s.open_add_machine();
    if let Some(adding) = &mut s.machines.adding {
        adding.address = TextEdit::new("ana@build box");
        adding.address.focused = true;
        adding.error = Some(
            "`ana@build box` isn't a machine's address: give one such as ana@buildbox, buildbox:2222 or an alias of ~/.ssh/config"
                .into(),
        );
    }
}

#[cfg(test)]
mod tests {
    use krampsta_agent::{FixedMachines, MockCatalog, MockConfig};

    use super::*;

    fn app() -> KrampstaApp {
        KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
            .with_machines(Arc::new(FixedMachines::new(sample_statuses())))
    }

    #[test]
    fn sessions_are_grouped_by_their_folder_as_the_machine_lists_them() {
        let app = app();
        let buildbox = &app.machines.list[0];
        let folders: Vec<_> = buildbox.folders.iter().map(|(n, s)| (n.clone(), s.len())).collect();
        assert_eq!(folders, [(Some("api".into()), 2), (Some("web".into()), 1)]);
        assert_eq!(buildbox.working(), 2);
        assert!(buildbox.waiting());
        assert_eq!(folder_name(r"C:\Users\ana\code\app\"), "app");
    }

    #[test]
    fn a_machine_is_added_from_the_dialog_and_a_bad_address_stays_to_fix() {
        let mut app = app();
        app.open_add_machine();
        app.add_machine();
        assert!(app.machines.adding.as_ref().unwrap().error.as_deref().unwrap().contains("ssh address"));
        app.machines.adding.as_mut().unwrap().address = TextEdit::new("ana@buildbox");
        app.add_machine();
        assert!(app.machines.adding.as_ref().unwrap().error.as_deref().unwrap().contains("already added"));
        app.machines.adding.as_mut().unwrap().address = TextEdit::new("lab");
        app.add_machine();
        assert!(app.machines.adding.is_none());
        assert_eq!(app.machines.list.last().unwrap().status.address, "lab");

        app.toggle_machine("lab");
        app.remove_machine("lab");
        assert!(!app.machines.list.iter().any(|m| m.status.address == "lab"));
        assert!(app.machines.folded.is_empty());
    }
}
