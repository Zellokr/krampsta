//! Krampsta — Native AI Coding Agent.
//!
//! The executable only wires things together: it builds the provider catalog from the
//! environment (see `krampsta_providers::Catalog`) and hands it to the UI, where the user picks
//! the provider and model. If the environment is invalid, Krampsta runs the simulated agent alone.
//!
//! `cargo run -p krampsta-app [-- <folder>]` opens the window, with `<folder>` (or the current
//! one) as the project. Debug builds (or `--features tooling`) also run
//! headless: `-- --snap krampsta.png --size 1200x800 --scale 1`, `-- --tree krampsta-tree.json`,
//! `-- --list-scenes`.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::Path;
use std::sync::Arc;

use krampsta_agent::{EngineCatalog, MockCatalog, MockConfig, OpenedProject, ProjectOpener, SessionStore, Toolbox};
use krampsta_mcp::{McpServers, ToolSet};
use krampsta_tools::WorkspaceOpener;
use krampsta_ui::KrampstaApp;
use krampsta_ui::attention::WindowSlot;
use krampsta_ui::keymap::Keymap;
use krampsta_ui::prefs::Prefs;

mod chime;
mod notify;

/// Opens a folder as the project, its tools joined by the MCP servers'.
struct Opener {
    mcp: Arc<McpServers>,
    /// The agent's browser, if its runtime could start (the browser itself starts on first use).
    browser: Option<Arc<krampsta_browser::Browser>>,
}

impl Opener {
    /// `local` (the project's tools, or the rules alone) with the MCP servers' and the browser's.
    fn tools(&self, local: Arc<dyn Toolbox>) -> Arc<dyn Toolbox> {
        let tools = ToolSet::new(Some(local), self.mcp.clone());
        Arc::new(match &self.browser {
            Some(browser) => tools.with_extra(browser.clone()),
            None => tools,
        })
    }

    fn wrap(&self, project: OpenedProject) -> OpenedProject {
        OpenedProject { root: project.root, tools: self.tools(project.tools) }
    }
}

impl ProjectOpener for Opener {
    fn open(&self, root: &Path) -> Result<OpenedProject, String> {
        WorkspaceOpener.open(root).map(|project| self.wrap(project))
    }
}

/// The MCP servers in `mcp.json`, connecting in the background, and why they couldn't be, if
/// so (Krampsta then runs without them and says so).
fn mcp() -> (Option<Arc<McpServers>>, Option<String>) {
    let file = krampsta_mcp::config::default_file();
    let (configs, problem) = match file.as_deref().map(krampsta_mcp::config::load) {
        Some(Ok(configs)) => (configs, None),
        Some(Err(e)) => (Vec::new(), Some(e.to_string())),
        None => (Vec::new(), None),
    };
    // Their tools join the runs that start after they are ready; Settings shows where each is.
    match McpServers::start(configs, file) {
        Ok(servers) => (Some(servers), problem),
        Err(e) => (None, Some(format!("the MCP servers can't start: {e}"))),
    }
}

fn catalog() -> Arc<dyn EngineCatalog> {
    match krampsta_providers::Catalog::from_env() {
        Ok(catalog) => Arc::new(catalog),
        Err(e) => {
            // The pickers then offer only "Simulated", so the fallback is visible in the window.
            eprintln!("krampsta: {e}; using the simulated agent instead");
            Arc::new(MockCatalog::new(MockConfig::default()))
        }
    }
}

/// The project at start: the folder `krampsta <folder>` names, else the one open when Krampsta
/// last closed (if it still opens), else the one it was started in. Err: why there is none
/// (the agent then runs without tools until the user opens a folder).
fn project(last: Option<&Path>) -> Result<OpenedProject, String> {
    if let Some(named) = rune::extra_args().iter().find(|a| !a.starts_with('-')) {
        return krampsta_tools::Workspace::open_project(Path::new(named));
    }
    if let Some(last) = last {
        match krampsta_tools::Workspace::open_project(last) {
            Ok(project) => return Ok(project),
            Err(why) => eprintln!("krampsta: the last project can't be opened again ({why})"),
        }
    }
    let here = std::env::current_dir().map_err(|e| format!("the current folder can't be read: {e}"))?;
    krampsta_tools::Workspace::open_project(&here)
}

/// The saved settings, read before the first frame so the window opens as it was left. Err:
/// why they couldn't be read (the app then starts from the defaults and says so).
fn prefs(file: Option<&Path>) -> Result<Prefs, String> {
    let Some(file) = file else { return Ok(Prefs::default()) };
    match krampsta_store::load_settings(file) {
        Ok(Some(value)) => Prefs::from_json(value),
        Ok(None) => Ok(Prefs::default()),
        Err(e) => Err(e.to_string()),
    }
}

/// The shortcuts: the defaults, changed by `keymap.json` beside `settings.json` when there is
/// one. The second value says what in it couldn't be used, and why.
fn keymap(settings: Option<&Path>) -> (Keymap, Option<String>) {
    let Some(file) = settings.and_then(Path::parent).map(|dir| dir.join("keymap.json")) else {
        return (Keymap::default(), None);
    };
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Keymap::default(), None),
        Err(e) => return (Keymap::default(), Some(format!("{} can't be read: {e}", file.display()))),
    };
    match Keymap::from_json(&text) {
        Ok((keymap, problems)) if problems.is_empty() => (keymap, None),
        Ok((keymap, problems)) => (keymap, Some(format!("keymap.json: {}", problems.join("; ")))),
        Err(why) => (Keymap::default(), Some(why)),
    }
}

/// Where sessions and settings are saved.
fn store(settings: Option<&Path>) -> Option<Arc<dyn SessionStore>> {
    let Some(dir) = krampsta_store::default_dir() else {
        eprintln!("krampsta: no data folder on this system; sessions won't be saved");
        return None;
    };
    match krampsta_store::FileStore::open(dir) {
        Ok(store) => {
            let store = match settings {
                Some(file) => store.with_settings_file(file),
                None => store,
            };
            Some(Arc::new(store))
        }
        Err(e) => {
            eprintln!("krampsta: {e}; sessions won't be saved");
            None
        }
    }
}

fn main() {
    if !rune::is_headless() {
        notify::register();
    }
    // The title bar's icon too, not only Explorer's and the taskbar's: each window loads the
    // exe's own icon resource (`krampsta.rc`, id 1) at the size it shows.
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    rune::prewarm_gpu();
    // The window, once Rune makes it: the app flashes its taskbar button through it when a
    // session needs the person while it is behind.
    let window = WindowSlot::default();
    let made = window.clone();
    rune::App::new(krampsta_ui::spec())
        .chrome(krampsta_ui::chrome())
        // The leader key (`keymap.rs`), before any control: the key after it never types.
        .on_key_capture(krampsta_ui::keymap::on_key_capture)
        .on_window(move |w: &rune::WindowHandle| *made.borrow_mut() = Some(w.clone()))
        .init(move || {
            let mut app = KrampstaApp::new(catalog())
                .with_attention(Box::new(notify::SystemAttention { window, chime: chime::Chime::default() }));
            if rune::is_headless() {
                // Stills show the same folder and defaults on every machine, and neither read nor
                // add to this one's history, settings or MCP servers; the simulated agent needs no
                // tools.
                return app.with_opener(Arc::new(WorkspaceOpener)).with_sample_project().with_sample_sessions();
            }
            let (mcp, mcp_problem) = mcp();
            if let Some(servers) = &mcp {
                app = app.with_servers(servers.clone());
            }
            let browser = krampsta_browser::Browser::new()
                .inspect_err(|why| eprintln!("krampsta: {why}; the agent runs without its browser"))
                .ok();
            if let Some(browser) = &browser {
                // The right panel's "Browser" view shows what it shows.
                app = app.with_browser(browser.clone());
            }
            // The sidebar's "Machines": the other machines reached by ssh, from machines.json.
            let machines_file =
                krampsta_store::default_settings_file().and_then(|f| f.parent().map(|d| d.join("machines.json")));
            match krampsta_remote::machines::RemoteMachines::open(
                machines_file,
                Arc::new(krampsta_remote::machines::Ssh),
            ) {
                Ok(machines) => app = app.with_machines(Arc::new(machines)),
                Err(why) => {
                    eprintln!("krampsta: {why}");
                    app.notice = Some(why);
                }
            }
            // The right panel's "Terminal" view: the user's own shells.
            app = app.with_terminals(krampsta_terminal::Shells::new());
            let opener = mcp.map(|mcp| Arc::new(Opener { mcp, browser }));
            app = match &opener {
                Some(opener) => app.with_opener(opener.clone()),
                None => app.with_opener(Arc::new(WorkspaceOpener)),
            };
            let settings = krampsta_store::default_settings_file();
            let (prefs, problem) = match prefs(settings.as_deref()) {
                Ok(prefs) => (prefs, None),
                Err(why) => (Prefs::default(), Some(why)),
            };
            if let Some(opener) = &opener {
                // Sessions with no folder still have the MCP servers' tools, under the same rules.
                let rules = Arc::new(krampsta_tools::Permissions::open());
                app = app.with_tools(opener.tools(rules));
            }
            match (project(prefs.project.as_deref()), &opener) {
                (Ok(project), Some(opener)) => app = app.with_project(opener.wrap(project)),
                (Ok(project), None) => app = app.with_project(project),
                (Err(why), _) => {
                    eprintln!("krampsta: {why}; the agent runs without the project's tools until a folder is opened");
                    app.notice = Some(why);
                }
            }
            if let Some(why) = mcp_problem {
                eprintln!("krampsta: {why}");
                app.notice = Some(why);
            }
            if let Some(store) = store(settings.as_deref()) {
                app = app.with_store(store);
            }
            // `KRAMPSTA_PROVIDER` picks the provider over the one used last.
            let engine = std::env::var_os("KRAMPSTA_PROVIDER").is_none();
            app = app.with_prefs(prefs, engine);
            let (keys, keys_problem) = keymap(settings.as_deref());
            app = app.with_keymap(keys);
            for why in [problem, keys_problem].into_iter().flatten() {
                eprintln!("krampsta: {why}");
                app.notice = Some(why);
            }
            app
        })
        .run();
}
