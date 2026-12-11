//! The UI's state and the operations its handlers perform.
//!
//! Everything a view reads lives in [`KrampstaApp`]. Handlers call its methods; agent events
//! reach it through [`KrampstaApp::pump`], which `poll` runs when the agent host wakes the window.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use krampsta_agent::{
    AgentError, AgentHost, EngineCatalog, History, MockAgent, MockCatalog, MockConfig, Notifier, ProjectOpener,
    RunRequest, Selection, SessionStore, Toolbox,
};
use krampsta_core::{AgentEvent, IdGen, MessageId, RunId, Session, SessionError, SessionId, ToolCallId};
use rune::TextEdit;
use rune_kit::PaneState;
use rune_kit::diff::{DiffState, FileDiff};

use crate::accounts::{KeyField, SignIn};
use crate::approvals::Asking;
use crate::changes::Changes;
use crate::costs::{Price, PriceField};
use crate::fit::{AutoHidden, Pane};
use crate::menus::OpenMenu;
use crate::panes::Split;
use crate::picker::EngineChoice;
use crate::prefs::PrefsSync;
use crate::projects::ProjectInfo;
use crate::queue::RunEnd;
use crate::sample;
use crate::session_view::SessionView;
use crate::theme::ThemeChoice;
use rune_kit::shell::TabDragState;

/// Which full-window screen shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Chat,
    Settings,
}

#[derive(Debug, thiserror::Error)]
pub enum SendError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("could not start the agent: {0}")]
    Agent(#[from] AgentError),
    /// The chosen provider and model can't run (no model yet, missing key…).
    #[error("{0}")]
    Engine(String),
    /// The session works in a folder other than the one open (the tools are that one's).
    #[error("This session is from {0}. Open that workspace to continue it.")]
    OtherProject(String),
}

/// Where the text of a run comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// The composer: its image goes along, and it empties.
    Draft,
    /// The messages queued while the last run went on (`queue.rs`).
    Queue,
}

pub struct KrampstaApp {
    /// Newest first, as the sidebar lists them. Never empty.
    pub sessions: Vec<Session>,
    pub selected: SessionId,
    /// Sessions open in tabs, in order; the selected one is the active tab. Never empty.
    pub tabs: Vec<SessionId>,
    pub(crate) tab_drag: TabDragState,
    /// A second session shown beside the selected one, if the conversation is split.
    pub split: Option<Split>,
    /// What the window keeps per session: the unsent draft, the reply being paced out.
    pub(crate) views: HashMap<SessionId, SessionView>,
    /// What a session with nothing typed yet shows in its composer.
    pub(crate) blank_draft: TextEdit,
    /// A one-line message under the composer (why a send didn't go through).
    pub notice: Option<String>,
    /// Adding a skill from GitHub to the project on screen (`skills.rs`).
    pub add_skill: crate::skills::AddSkill,
    pub screen: Screen,
    pub theme: ThemeChoice,
    /// How wide the conversation is (Settings).
    pub chat_width: crate::theme::ChatWidth,
    /// The interface size, 1 as designed (`zoom.rs`).
    pub zoom: f32,
    /// When a session that needs the person makes a sound (`attention.rs`).
    pub sounds: crate::attention::Sounds,
    pub sidebar: PaneState,
    /// The right-hand changes panel.
    pub changes: PaneState,
    pub diff: DiffState,
    /// The changes the agent proposed, under review in the changes panel.
    pub review: Changes,
    /// Commands waiting for the user to allow them, the first one in the dialog.
    pub approvals: VecDeque<Asking>,
    /// Questions the agent asked the person (`ask_user`), the first one in the dialog.
    pub questions: crate::questions::Questions,
    /// The subscriptions' limits beside the model picker (`limits.rs`).
    pub limits: crate::limits::LimitsByProvider,
    /// The provider and model pickers.
    pub engine: EngineChoice,
    /// The account sign-in dialog.
    pub sign_in: SignIn,
    /// The API key field in settings.
    pub api_key: KeyField,
    /// The change each `edit_file` call proposed, as its card shows it.
    pub card_diffs: HashMap<ToolCallId, FileDiff>,
    /// Tool cards the user opened in the transcript.
    pub open_tools: HashSet<ToolCallId>,
    /// Commands announced while the changes panel held unapplied proposals.
    pub(crate) commands_with_pending_changes: HashSet<(RunId, ToolCallId)>,
    /// Messages whose reasoning the user opened.
    pub open_reasoning: HashSet<MessageId>,
    /// The context menu showing, if any.
    pub menu: Option<OpenMenu>,
    /// What the confirmation dialog asks about, if one shows.
    pub confirm: Option<crate::menus::Confirm>,
    pub(crate) catalog: Arc<dyn EngineCatalog>,
    pub(crate) agent: AgentHost,
    /// Where sessions are saved. None: nothing outlives the window (tests, headless scenes).
    pub(crate) store: Option<Arc<dyn SessionStore>>,
    /// The session to open on once the history lands (`resume.rs`).
    pub(crate) resume: crate::resume::Resume,
    /// What fills the middle: the conversation, the "Agents" view or the repository map.
    pub center: crate::center::Center,
    /// The repository map's tree of sizes (`repo_map.rs`).
    pub repo_map: crate::repo_map::RepoMap,
    /// The "Agents" view (`agents.rs`).
    pub agents: crate::agents::Agents,
    /// What the agents read and changed, for the "Files" tree (`agent_map.rs`).
    pub agent_map: crate::agent_map::AgentMap,
    /// The folder of the workspace on screen (`workspaces.rs`). None: no folder is open.
    pub project: Option<ProjectInfo>,
    /// The tools of the workspace on screen. None: its runs have no tools.
    pub(crate) tools: Option<Arc<dyn Toolbox>>,
    /// What a session with no folder runs with: the MCP servers' tools, whatever is on screen.
    pub(crate) loose_tools: Option<Arc<dyn Toolbox>>,
    /// The other open workspaces, their sessions still running (`workspaces.rs`).
    pub(crate) parked: Vec<crate::workspaces::Workspace>,
    /// The last request number handed out (`next_ask`).
    pub(crate) asks: u64,
    /// Projects whose sessions the user folded away in the sidebar (None: "No project").
    pub collapsed_groups: HashSet<Option<PathBuf>>,
    /// The names and colours picked for workspaces, by folder (`looks.rs`).
    pub looks: std::collections::BTreeMap<PathBuf, crate::looks::Look>,
    /// Tokens no session counts, such as a commit message's (`side_usage.rs`).
    pub side_usage: Vec<crate::side_usage::SideUsage>,
    /// A session picked whose folder is opening, to show once it has (`palette.rs`).
    pub(crate) session_waiting: Option<SessionId>,
    /// The folder being opened in the background, if one is.
    pub opening_project: Option<PathBuf>,
    /// Folders open when the app last closed, opening again off screen (`workspaces.rs`).
    pub(crate) reopening: HashSet<PathBuf>,
    /// The tabs and workspaces closed, newest last (`reopen.rs`).
    pub(crate) closed: Vec<crate::reopen::Closed>,
    /// What day it is, when fixed (scenes, tests); else the clock says (`stats.rs`).
    pub(crate) today: Option<krampsta_core::Day>,
    /// The shortcuts (`keymap.rs`), and whether the leader waits for its next key.
    pub keymap: crate::keymap::Keymap,
    pub(crate) leader_pending: bool,
    /// The new-worktree field and the worktree on its way (`branches.rs`).
    pub worktree: crate::branches::WorktreeForm,
    /// What each billed model costs, as the user set it (provider, model).
    pub prices: BTreeMap<(String, String), Price>,
    /// The price fields the settings show, prepared as they open.
    pub price_fields: Vec<PriceField>,
    /// What a price field edits once it no longer exists (see `price_text`).
    pub(crate) price_scratch: TextEdit,
    /// The settings saved last, to tell when they change.
    pub(crate) prefs: PrefsSync,
    /// Turns a folder into tools. None: folders can't be opened (tests, scenes).
    pub(crate) opener: Option<Arc<dyn ProjectOpener>>,
    /// What the right panel shows: the changes, or the project's files.
    pub inspector: crate::files::Inspector,
    /// What differs from the last commit, as the "Git" view shows it.
    pub repo: crate::git::RepoView,
    /// The project's files, as the "Files" view shows them.
    pub files: crate::files::ProjectTree,
    /// The Docs view: the project's documents and the one open (`docs.rs`).
    pub docs: crate::docs::Docs,
    /// The code block copied last (its message and place), whose button says "Copied".
    pub copied_code: Option<crate::components::code_copy::CodeBlock>,
    /// Calling the person back while the window is behind: whether it is, and who needs them.
    pub attention: crate::attention::Attention,
    /// The command palette (Ctrl+K).
    pub palette: crate::palette::Palette,
    /// A reply's diagram opened larger (`diagram.rs`).
    pub(crate) diagram: crate::diagram::Viewer,
    /// An image's two versions compared (`shot_compare.rs`).
    pub compare: Option<crate::shot_compare::Compare>,
    /// The sidebar's search: its query and the sessions it matches.
    pub search: crate::search::SessionSearch,
    /// The session whose name is being edited in the sidebar.
    pub renaming: crate::rename::Renaming,
    /// The MCP servers, as Settings shows them.
    pub servers: crate::servers::ServerList,
    /// The other machines, in the sidebar's "Machines" (`machines.rs`).
    pub machines: crate::machines::MachineList,
    /// The agent's browser, as the right panel shows it.
    pub browser: crate::browser::BrowserPanel,
    /// The user's shells, as the right panel shows them.
    pub terminal: crate::terminal::TerminalPanel,
    /// The repository's history, as the "Git" view shows it.
    pub history: crate::history::HistoryView,
    /// Reads pasted and saved images off the UI thread.
    pub(crate) images: crate::images::Images,
    pub(crate) ids: IdGen,
    pub(crate) window_width: Option<f32>,
    pub(crate) auto_hidden: AutoHidden,
    pub(crate) keep: Pane,
}

impl KrampstaApp {
    /// The tools of sessions with no folder (the MCP servers'), which stay theirs as folders
    /// open; while none is open, the screen's too. Call it before `with_project`.
    pub fn with_tools(mut self, tools: Arc<dyn Toolbox>) -> Self {
        self.loose_tools = Some(tools.clone());
        if self.project.is_none() {
            self.tools = Some(tools);
        }
        self
    }

    /// Replaces the sessions with the example ones, the first selected (stills and tests: the
    /// real app starts from the user's own history).
    pub fn with_sample_sessions(mut self) -> Self {
        self.sessions = sample::sessions(&self.ids);
        // The examples belong to the example project, when it shows.
        let root = self.project.as_ref().map(|p| p.root.clone());
        for x in &mut self.sessions {
            x.project.clone_from(&root);
        }
        if let Some(first) = self.sessions.first() {
            self.selected = first.id;
        }
        self.views.clear();
        self.tabs = vec![self.selected];
        self.focus_composer(self.selected);
        self
    }

    /// Saves sessions to `store` from now on: each one once it has a message, again as its
    /// runs make progress, and removes it when deleted. Session ids then come from the clock,
    /// so they never repeat a saved one; the sessions already here are renumbered.
    pub fn with_store(mut self, store: Arc<dyn SessionStore>) -> Self {
        self.ids = IdGen::from_clock();
        let mut views = std::mem::take(&mut self.views);
        for session in &mut self.sessions {
            let id = SessionId(self.ids.next());
            if self.selected == session.id {
                self.selected = id;
            }
            // Its draft, focus and tab follow it to the new id.
            if let Some(view) = views.remove(&session.id) {
                self.views.insert(id, view);
            }
            for tab in &mut self.tabs {
                if *tab == session.id {
                    *tab = id;
                }
            }
            session.id = id;
        }
        self.store = Some(store);
        self.resume.waiting = true;
        self
    }

    /// Starts reading the saved sessions in the background; they land in [`pump`](Self::pump)
    /// after `done` wakes the window. Without a store there is nothing to read.
    pub fn load_history(&self, done: Notifier) {
        if let Some(store) = &self.store {
            store.load(done);
        }
    }

    /// Lists the saved sessions below the ones already here (sessions made this launch are
    /// newer), keeping the selection. Files that couldn't be read are reported in the notice.
    fn land_history(&mut self, history: History) -> bool {
        let before = self.sessions.len();
        for session in history.sessions {
            if self.session(session.id).is_none() {
                self.read_images(&session);
                self.sessions.push(session);
            }
        }
        let mut changed = self.sessions.len() != before;
        self.sessions_changed();
        changed |= self.resume_last();
        if let Some(first) = history.failures.first() {
            for failure in &history.failures {
                eprintln!("krampsta: {failure}");
            }
            self.notice = Some(match history.failures.len() {
                1 => first.clone(),
                n => format!("{n} saved sessions couldn't be read; the first: {first}"),
            });
            changed = true;
        }
        changed
    }

    /// Queues the session for saving, if there is a store and it has something worth keeping.
    pub(crate) fn persist(&self, id: SessionId) {
        if let (Some(store), Some(session)) = (&self.store, self.session(id))
            && !session.messages.is_empty()
        {
            store.save(session.clone());
        }
    }

    /// A fresh app running what `catalog` offers, starting from its initial selection, on one
    /// new, empty session (the saved history lands below it once read).
    pub fn new(catalog: Arc<dyn EngineCatalog>) -> Self {
        let ids = IdGen::new();
        let sessions = vec![Session::new(SessionId(ids.next()))];
        let selected = sessions[0].id;
        let mut views = HashMap::new();
        let mut first = SessionView::default();
        first.draft.focused = true;
        views.insert(selected, first);
        let engine = EngineChoice::new(catalog.providers(), catalog.initial());
        // A stand-in until `rebuild_engine` below. With no usable selection sends are refused,
        // so it never runs.
        let agent = AgentHost::new(Arc::new(MockAgent::new(MockConfig::default())));
        let mut app = KrampstaApp {
            sessions,
            selected,
            tabs: vec![selected],
            tab_drag: TabDragState::default(),
            split: None,
            views,
            blank_draft: TextEdit::new(""),
            notice: None,
            add_skill: crate::skills::AddSkill::default(),
            screen: Screen::Chat,
            theme: ThemeChoice::Dark,
            chat_width: crate::theme::ChatWidth::Reading,
            zoom: 1.0,
            sounds: crate::attention::Sounds::Behind,
            sidebar: PaneState::new(264.0).range(200.0, 420.0),
            changes: PaneState::new(440.0).range(320.0, 760.0),
            diff: empty_diff(),
            review: Changes::default(),
            approvals: VecDeque::new(),
            questions: Default::default(),
            limits: Default::default(),
            engine,
            sign_in: SignIn::Closed,
            api_key: KeyField::default(),
            card_diffs: HashMap::new(),
            open_tools: HashSet::new(),
            commands_with_pending_changes: HashSet::new(),
            open_reasoning: HashSet::new(),
            menu: None,
            confirm: None,
            catalog,
            agent,
            store: None,
            resume: crate::resume::Resume::default(),
            agents: crate::agents::Agents::default(),
            agent_map: crate::agent_map::AgentMap::default(),
            center: crate::center::Center::default(),
            repo_map: crate::repo_map::RepoMap::default(),
            project: None,
            tools: None,
            loose_tools: None,
            parked: Vec::new(),
            asks: 0,
            collapsed_groups: HashSet::new(),
            looks: std::collections::BTreeMap::new(),
            side_usage: Vec::new(),
            session_waiting: None,
            opening_project: None,
            reopening: HashSet::new(),
            closed: Vec::new(),
            today: None,
            keymap: crate::keymap::Keymap::default(),
            leader_pending: false,
            worktree: crate::branches::WorktreeForm::default(),
            prices: BTreeMap::new(),
            price_fields: Vec::new(),
            price_scratch: TextEdit::new(""),
            prefs: PrefsSync::default(),
            opener: None,
            inspector: crate::files::Inspector::default(),
            files: crate::files::ProjectTree::default(),
            docs: crate::docs::Docs::default(),
            repo: crate::git::RepoView::default(),
            copied_code: None,
            attention: crate::attention::Attention::default(),
            palette: crate::palette::Palette::default(),
            diagram: crate::diagram::Viewer::default(),
            compare: None,
            search: crate::search::SessionSearch::default(),
            renaming: crate::rename::Renaming::default(),
            servers: crate::servers::ServerList::default(),
            machines: crate::machines::MachineList::default(),
            browser: crate::browser::BrowserPanel::default(),
            terminal: crate::terminal::TerminalPanel::default(),
            history: crate::history::HistoryView::default(),
            images: crate::images::Images::default(),
            ids,
            window_width: None,
            auto_hidden: AutoHidden::default(),
            keep: Pane::Sidebar,
        };
        app.keep_selection_usable();
        app.rebuild_engine();
        // Where it starts isn't a change to save.
        app.prefs = PrefsSync::starting_at(app.prefs_now());
        app
    }

    /// The default app: the mock agent at its normal pace. `AppSpec::init` needs a plain `fn`.
    pub fn with_mock() -> Self {
        Self::new(Arc::new(MockCatalog::new(MockConfig::default())))
    }

    /// Wakes the window when agent events arrive.
    pub fn set_notifier(&mut self, notify: Notifier) {
        self.set_images_notifier(notify.clone());
        self.set_servers_notifier(notify.clone());
        self.set_machines_notifier(notify.clone());
        self.set_browser_notifier(notify.clone());
        self.set_terminal_notifier(notify.clone());
        self.agent.set_notifier(notify);
    }

    pub fn engine_name(&self) -> &str {
        self.agent.engine_name()
    }

    pub fn session(&self, id: SessionId) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub(crate) fn session_mut(&mut self, id: SessionId) -> Option<&mut Session> {
        self.sessions.iter_mut().find(|s| s.id == id)
    }

    /// The selected session. Falls back to the first if the selection went stale.
    pub fn current(&self) -> Option<&Session> {
        self.session(self.selected).or_else(|| self.sessions.first())
    }

    /// Opens a closed tool card, closes an open one.
    pub fn toggle_tool(&mut self, id: &ToolCallId) {
        if !self.open_tools.remove(id) {
            self.open_tools.insert(id.clone());
        }
    }

    /// Opens a message's folded reasoning, or folds it again.
    pub fn toggle_reasoning(&mut self, id: MessageId) {
        if !self.open_reasoning.remove(&id) {
            self.open_reasoning.insert(id);
        }
    }

    /// Adds an empty session in the workspace on screen (none open: with no folder) at the top
    /// and selects it.
    pub fn new_session(&mut self) -> SessionId {
        let root = self.project.as_ref().map(|p| p.root.clone());
        self.add_session(root)
    }

    /// Adds an empty session tied to no folder, whatever is open: it talks with the model, with
    /// no tools. "New session" at the top of the sidebar, `Ctrl+N` and the palette make these;
    /// a workspace's "+" makes one in it.
    pub fn new_session_without_project(&mut self) -> SessionId {
        self.add_session(None)
    }

    fn add_session(&mut self, project: Option<std::path::PathBuf>) -> SessionId {
        // A new session matches no query: it shows, so the search goes.
        self.clear_search();
        let id = SessionId(self.ids.next());
        let mut session = Session::new(id);
        session.project = project;
        // The new session shows: its project's sessions unfold.
        self.collapsed_groups.remove(&session.project);
        self.sessions.insert(0, session);
        self.select(id);
        id
    }

    pub fn select(&mut self, id: SessionId) {
        // A rename left open keeps its name when another session is chosen (as a click elsewhere
        // would); a click on its own row, inside the field, leaves it open.
        if self.renaming.target.as_ref().is_some_and(|r| *r != crate::rename::Renamed::Session(id)) {
            self.commit_rename();
        }
        if self.session(id).is_some() {
            self.open_tab(id);
            self.swap_if_other(id);
            self.selected = id;
            self.agents.opened(id);
            self.screen = Screen::Chat;
            // Chosen from the sidebar or a tab: its conversation, not the "Agents" view.
            self.center = crate::center::Center::Conversation;
            // Its workspace comes on screen, so the panels show its folder.
            if let Some(root) = self.root_of(id) {
                self.show_workspace(&root);
            }
            // Say up front when it can't go on here, rather than on the next send.
            self.notice = self.foreign_project(id).map(|name| SendError::OtherProject(name).to_string());
            self.focus_composer(id);
            // Its context ring, worked out now rather than in the view.
            self.refresh_context();
            self.refresh_plans();
        }
    }

    /// The name of the project `id` works in, if that folder isn't open.
    pub(crate) fn foreign_project(&self, id: SessionId) -> Option<String> {
        let theirs = self.session(id)?.project.as_deref()?;
        (!self.is_open(theirs)).then(|| krampsta_agent::project_name(theirs))
    }

    /// Sends the composer's text to the agent in the selected session.
    pub fn send(&mut self) -> Result<RunId, SendError> {
        let id = self.current().map(|s| s.id).ok_or(SessionError::EmptyMessage)?;
        // Its folded pastes go after its text (`pastes.rs`).
        let text = self.draft_message(id);
        self.start_run(id, &text, Source::Draft)
    }

    /// Starts a run in `id` with `text`: the composer's (with its images, and the composer empties)
    /// or the queue's (`queue.rs`; the draft and the focus stay as they are).
    pub(crate) fn start_run(&mut self, id: SessionId, text: &str, source: Source) -> Result<RunId, SendError> {
        // `!cargo test` runs that command, with no model (`krampsta_agent::command`).
        let command = krampsta_agent::command::parse(text).is_some();
        if let Some(problem) = self.engine.problem.as_ref().filter(|_| !command) {
            return Err(SendError::Engine(problem.clone()));
        }
        let run = self.agent.next_run_id();
        if let Some(name) = self.foreign_project(id) {
            return Err(SendError::OtherProject(name));
        }
        let Selection { provider, model } = self.engine.selection.clone();
        let today = self.today();
        let images = match source {
            Source::Draft => self.check_attachments(id).map_err(SendError::Engine)?,
            Source::Queue => Vec::new(),
        };
        let session = self.session_mut(id).ok_or(SessionError::EmptyMessage)?;
        // Its first message: the model names it once the run starts (`titles.rs`).
        let first = session.title == krampsta_core::UNTITLED && !command;
        let message = session.submit_with_images(text, images, run)?;
        // Its tokens are counted against the model it runs with, for what it costs.
        if let Some(model) = model.as_ref().filter(|_| !command) {
            session.bill_to(&provider, model);
        }
        // And on the day it starts, for the usage by day.
        session.date_run(today);
        let request =
            RunRequest { session: id, run, history: session.messages.clone(), effort: self.engine.effort.clone() };
        if source == Source::Draft {
            self.sent_attachment(id, run, message, text.to_owned());
            let view = self.view_mut(id);
            view.draft = TextEdit::new("");
            view.pasted.clear();
            self.focus_composer(id);
        }
        self.copied_code = None;
        self.notice = None;
        // Its own workspace's tools, on screen or not.
        let tools = self.tools_for(self.root_of(id).as_deref());
        let started = if command { self.agent.start_command(request, tools) } else { self.agent.start(request, tools) };
        if let Err(e) = &started {
            if let Some(s) = self.session_mut(id) {
                s.apply(&AgentEvent::Failed { run, error: e.to_string() });
            }
            self.finish_image_send(id, run, true);
        } else if first {
            self.ask_title(id, text);
        }
        if started.is_ok() {
            self.agents.ran(id);
            // Its card may work in a folder the others don't.
            if self.agents_shown() {
                self.read_card_branches();
            }
        }
        self.persist(id);
        started.map_err(SendError::from)
    }

    /// `send` for a handler: problems become the composer's notice instead of an error. While
    /// the session runs, the text waits in its queue instead (`queue.rs`).
    pub fn submit(&mut self) {
        if let Some(id) = self.current().filter(|s| s.status.is_running()).map(|s| s.id) {
            self.queue_draft(id);
            return;
        }
        match self.send() {
            Ok(_) | Err(SendError::Session(SessionError::EmptyMessage)) => {}
            Err(e) => self.notice = Some(e.to_string()),
        }
    }

    /// Stops the selected session's run. Returns whether one was running.
    pub fn cancel(&mut self) -> bool {
        match self.current().and_then(Session::active_run) {
            Some(run) => self.agent.cancel(run),
            None => false,
        }
    }

    /// Applies every agent event that has arrived. True when anything visible changed.
    pub fn pump(&mut self) -> bool {
        let accounts = self.agent.drain_accounts();
        let lists = self.agent.drain_models();
        let writes = self.agent.drain_writes();
        let projects = self.agent.drain_projects();
        let file_lists = self.agent.drain_files();
        let repo_diffs = self.agent.drain_repo();
        let git = self.agent.drain_git();
        let titles = self.agent.drain_titles();
        let modules = self.agent.drain_modules();
        let docs = self.agent.drain_docs();
        let mut changed = self.land_accounts(accounts);
        changed |= self.land_titles(titles);
        changed |= self.land_projects(projects);
        changed |= self.land_files(file_lists);
        changed |= self.land_repo(repo_diffs);
        changed |= self.land_git(git);
        changed |= self.land_modules(modules);
        changed |= self.land_docs(docs);
        let skills = self.agent.drain_skills();
        changed |= self.land_skills(skills);
        changed |= self.land_models(lists);
        let limits = self.agent.drain_limits();
        changed |= self.land_limits(limits);
        let (writes_changed, mut panel_dirty) = self.land_writes_everywhere(writes);
        changed |= writes_changed;
        changed |= self.land_images();
        changed |= self.land_servers();
        changed |= self.land_machines();
        changed |= self.land_browser();
        changed |= self.land_terminal();
        // Runs that ended, for their queues, once every event has landed.
        let mut ended = Vec::new();
        for e in self.agent.drain() {
            match e.event {
                // A proposal outlives its run: the tools already build on it.
                AgentEvent::ChangeProposed { call, change, .. } => {
                    // Its card shows it (worked out once, here, never in the view).
                    self.card_diffs.insert(call, crate::changes::diff_of(&change));
                    // Into its own workspace's review, on screen or not.
                    let root = self.root_of(e.session);
                    let session = e.session;
                    let staged = self.in_workspace(root.as_deref(), |s| s.stage_proposal_from(session, change));
                    panel_dirty |= staged.unwrap_or(false);
                    changed = true;
                }
                AgentEvent::NotSummarized { why, trimmed, .. } => {
                    let notice = crate::session_view::NotSummarized { why, trimmed };
                    self.view_mut(e.session).not_summarized = Some(notice);
                    changed = true;
                }
                AgentEvent::ApprovalRequested { run, call, tool, what } => {
                    let copy = crate::approvals::runs_commands(&tool)
                        && self.session(e.session).is_some_and(|x| crate::approvals::runs_in_copy(x, &call));
                    self.ask_from(e.session, Asking { run, call, tool, what, copy });
                    changed = true;
                }
                AgentEvent::QuestionAsked { run, call, question, options } => {
                    let q = crate::questions::Questioning { run, call, question, options };
                    self.question_from(e.session, q);
                    changed = true;
                }
                event => {
                    if let AgentEvent::ToolCallStarted { run, call } = &event
                        && crate::approvals::runs_commands(&call.name)
                        && self.has_proposals(self.root_of(e.session).as_deref())
                    {
                        self.commands_with_pending_changes.insert((*run, call.id.clone()));
                    }
                    if event.is_terminal() {
                        self.forget_approvals(event.run());
                        self.forget_questions(event.run());
                        // A run spends from the plan: its limits are asked for again.
                        self.refresh_limits();
                    }
                    if matches!(event, AgentEvent::Started { .. }) {
                        self.view_mut(e.session).not_summarized = None;
                    }
                    if let AgentEvent::Steered { text, .. } = &event {
                        self.steered(e.session, text);
                    }
                    let applied = self.session_mut(e.session).is_some_and(|s| s.apply(&event));
                    changed |= applied;
                    if applied && event.is_terminal() {
                        let failed = matches!(event, AgentEvent::Failed { .. });
                        let given_back = self.finish_image_send(e.session, event.run(), failed);
                        let end = if matches!(event, AgentEvent::Completed { .. }) {
                            RunEnd::Completed
                        } else {
                            RunEnd::Stopped
                        };
                        ended.push((e.session, end, given_back));
                    }
                    // Saved at each step's end, not per word: a crash mid-run keeps the
                    // finished steps, and no frame writes.
                    let step_ended = matches!(event, AgentEvent::ToolCallFinished { .. } | AgentEvent::Steered { .. })
                        || event.is_terminal();
                    if applied && event.is_terminal() {
                        // Behind, the window calls the person back.
                        self.needs_attention(e.session);
                        self.agent_ended(e.session);
                        // What the run wrote may match the search now.
                        self.sessions_changed();
                    }
                    if applied && step_ended {
                        self.persist(e.session);
                    }
                }
            }
        }
        for (session, end, draft_first) in ended {
            changed |= self.release_queue(session, end, draft_first);
        }
        // Yolo sessions' proposals are written in every workspace, not only the one on screen.
        changed |= self.in_every_workspace(Self::write_auto) | self.land_restores();
        changed |= self.finish_apply_and_validate();
        if let Some(history) = self.store.as_ref().and_then(|s| s.take_history()) {
            changed |= self.land_history(history);
        }
        if let Some(failure) = self.store.as_ref().and_then(|s| s.drain_failures().pop()) {
            self.notice = Some(failure);
            changed = true;
        }
        if panel_dirty {
            self.refresh_diff();
        }
        // What each session changed, over its composer.
        changed |= self.refresh_touched();
        changed |= self.refresh_agent_map();
        // And how much of the context its conversation takes.
        changed |= self.refresh_context();
        // And the agent's plan over the conversation.
        changed |= self.refresh_plans();
        changed
    }
}

/// The changes panel before anything is proposed; long lines wrap in its narrow column.
fn empty_diff() -> DiffState {
    let mut diff = DiffState::new(Vec::new());
    diff.set_wrap(true);
    diff
}

#[cfg(test)]
mod tests {
    use super::*;
    use krampsta_core::{AgentStatus, MessageRole};
    use std::time::{Duration, Instant};

    fn app() -> KrampstaApp {
        KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
    }

    fn pump_until_idle(app: &mut KrampstaApp) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.current().is_some_and(|s| s.status.is_running()) {
            assert!(Instant::now() < deadline, "the run never finished");
            app.pump();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn starts_on_one_new_empty_session_with_no_examples() {
        let app = app();
        assert_eq!(app.sessions.len(), 1);
        assert!(app.sessions[0].messages.is_empty());
        assert_eq!(app.current().map(|s| s.id), Some(app.selected));

        let samples = app.with_sample_sessions();
        assert!(samples.sessions.len() > 1, "stills and tests ask for the examples");
        assert_eq!(samples.current().map(|s| s.id), Some(samples.selected), "the first is selected");
    }

    #[test]
    fn new_sessions_go_on_top_and_are_selected() {
        let mut app = app();
        let before = app.sessions.len();
        let id = app.new_session();
        assert_eq!(app.sessions.len(), before + 1);
        assert_eq!(app.sessions[0].id, id);
        assert_eq!(app.selected, id);
        assert_eq!(app.current().map(|s| s.messages.len()), Some(0));
    }

    #[test]
    fn selecting_an_unknown_session_keeps_the_selection() {
        let mut app = app();
        let selected = app.selected;
        app.select(SessionId(9_999));
        assert_eq!(app.selected, selected);
    }

    #[test]
    fn sending_runs_the_agent_and_its_reply_lands() {
        let mut app = app();
        app.new_session();
        app.set_draft("Refactor the parser");
        app.send().unwrap();
        assert!(app.draft().text.is_empty(), "the composer clears");
        assert_eq!(app.current().map(|s| s.status.clone()), Some(AgentStatus::Running));
        pump_until_idle(&mut app);
        let s = app.current().unwrap();
        assert_eq!(s.status, AgentStatus::Completed);
        assert_eq!(s.title, "Refactor the parser");
        assert_eq!(s.messages.len(), 2);
        assert_eq!(s.messages[1].role, MessageRole::Assistant);
        assert!(s.messages[1].content.contains("Refactor the parser"));
    }

    #[test]
    fn sessions_are_saved_once_they_have_a_message_and_again_when_the_run_ends() {
        let store = Arc::new(krampsta_agent::MemoryStore::new());
        let mut app = app().with_store(store.clone());
        assert!(app.sessions.iter().all(|s| s.id.0 > 1_600_000_000_000), "clock ids, not 1, 2…");
        assert_eq!(app.current().map(|s| s.id), Some(app.selected), "the selection follows the new ids");
        assert!(app.draft().focused, "and so does the composer's caret");

        let id = app.new_session();
        assert!(store.sessions().is_empty(), "an empty session isn't saved");
        app.set_draft("Refactor the parser");
        app.send().unwrap();
        assert_eq!(store.sessions()[0].status, AgentStatus::Running, "saved as soon as it was sent");
        pump_until_idle(&mut app);
        let saved = store.sessions();
        assert_eq!(saved.len(), 1);
        assert_eq!(Some(&saved[0]), app.session(id), "the finished run, reply included");

        app.ask_delete(id);
        app.confirm_delete();
        assert!(store.sessions().is_empty(), "deleting a session deletes what was saved");
    }

    /// A session an earlier launch saved: a question and its answer.
    fn saved_session(id: u64, title: &str) -> Session {
        let mut s = Session::with_title(SessionId(id), title);
        s.push_message(MessageRole::User, "Where is the parser?");
        s.push_message(MessageRole::Assistant, "In `src/parse.rs`.");
        s.status = AgentStatus::Completed;
        s
    }

    #[test]
    fn saved_sessions_land_below_the_open_ones_and_keep_the_selection() {
        let older = saved_session(1_700_000_000_000, "Older");
        let newer = saved_session(1_700_000_000_500, "Newer");
        let store = Arc::new(krampsta_agent::MemoryStore::with_sessions(vec![newer.clone(), older.clone()]));
        let mut app = app().with_store(store);
        // Typed in the launch session: it stays on screen (`resume.rs`).
        app.set_draft("Hi");
        let (open, selected) = (app.sessions.len(), app.selected);
        assert!(app.session(newer.id).is_none(), "nothing is read before load_history");

        app.load_history(Arc::new(|| {}));
        assert!(app.pump(), "landing the history is a visible change");
        assert_eq!(app.sessions.len(), open + 2);
        assert_eq!(app.sessions[open].id, newer.id, "newest saved first, after the open sessions");
        assert_eq!(app.sessions[open + 1].id, older.id);
        assert_eq!(app.selected, selected);
        assert!(!app.pump(), "handed over once");

        // A saved conversation goes on where it left off.
        app.select(newer.id);
        app.set_draft("And the lexer?");
        app.send().unwrap();
        pump_until_idle(&mut app);
        let s = app.session(newer.id).unwrap();
        assert_eq!(s.messages.len(), 4);
        let ids: HashSet<MessageId> = s.messages.iter().map(|m| m.id).collect();
        assert_eq!(ids.len(), 4, "new messages don't reuse saved ids");
    }

    #[test]
    fn unreadable_saved_sessions_are_reported_in_the_notice() {
        let mut app = app();
        assert!(app.land_history(History { sessions: Vec::new(), failures: vec!["ses9.json is damaged".into()] }));
        assert_eq!(app.notice.as_deref(), Some("ses9.json is damaged"));
        let failures = vec!["a".into(), "b".into()];
        app.land_history(History { sessions: Vec::new(), failures });
        assert_eq!(app.notice.as_deref(), Some("2 saved sessions couldn't be read; the first: a"));
    }

    #[test]
    fn blank_drafts_are_not_sent() {
        let mut app = app();
        app.set_draft("   ");
        assert!(matches!(app.send(), Err(SendError::Session(SessionError::EmptyMessage))));
        app.submit();
        assert_eq!(app.notice, None, "an empty send is silently ignored");
    }

    #[test]
    fn fail_command_shows_the_failed_state() {
        let mut app = app();
        app.set_draft("/fail now");
        app.send().unwrap();
        pump_until_idle(&mut app);
        assert!(matches!(app.current().map(|s| &s.status), Some(AgentStatus::Failed { .. })));
    }

    #[test]
    fn cancel_stops_a_slow_run() {
        let slow = MockConfig { think: Duration::from_secs(30), ..MockConfig::default() };
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(slow)));
        app.set_draft("take your time");
        app.send().unwrap();
        assert!(app.cancel());
        pump_until_idle(&mut app);
        assert_eq!(app.current().map(|s| s.status.clone()), Some(AgentStatus::Cancelled));
        assert!(!app.cancel(), "nothing left to cancel");
    }
}
