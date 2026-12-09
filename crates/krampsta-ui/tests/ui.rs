#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Interaction tests: the real Krampsta view in Rune's headless `Runtime`, driven by pointer and
//! keyboard input the way a person would, with the mock agent running for real.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use krampsta_agent::{Effort, MemoryStore, MockCatalog, MockConfig, OpenedProject, ProjectOpener};
use krampsta_core::{AgentStatus, MessageRole, Session, SessionId};
use krampsta_ui::picker::Picker;
use krampsta_ui::prefs::Prefs;
use krampsta_ui::{KrampstaApp, Screen, ThemeChoice, app, keys};
use rune::runtime::ElementInfo;
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};

const SIZE: (f32, f32) = (1200.0, 800.0);

fn runtime_with(config: MockConfig, size: (f32, f32)) -> Runtime<KrampstaApp> {
    let state = KrampstaApp::new(Arc::new(MockCatalog::new(config))).with_sample_sessions();
    let mut rt = Runtime::new(state, app::view, size, Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn runtime() -> Runtime<KrampstaApp> {
    runtime_with(MockConfig::instant(), SIZE)
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn element(rt: &Runtime<KrampstaApp>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn has(rt: &Runtime<KrampstaApp>, key: &str) -> bool {
    element(rt, key).is_some()
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn type_text(rt: &mut Runtime<KrampstaApp>, text: &str) {
    rt.ime(Ime::Commit(text.into()));
    rt.frame(1.0 / 60.0);
}

fn press(rt: &mut Runtime<KrampstaApp>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

/// Runs `poll` (what the agent host's waker triggers in the app) until the run ends.
fn pump_until_finished(rt: &mut Runtime<KrampstaApp>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.state.current().is_some_and(|s| s.status.is_running()) {
        assert!(Instant::now() < deadline, "the agent never finished");
        rt.update_if(|s, _| s.pump());
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    settle(rt);
}

/// Runs `poll` until `done` holds: for work that lands from another thread (images).
fn pump_until(rt: &mut Runtime<KrampstaApp>, what: &str, done: impl Fn(&Runtime<KrampstaApp>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(rt) {
        assert!(Instant::now() < deadline, "{what} never happened");
        rt.update_if(|s, _| s.pump());
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A small PNG, as a screenshot pasted from the clipboard would be.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::from_pixel(width, height, image::Rgba([200, 40, 160, 255]))
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn status_label(rt: &Runtime<KrampstaApp>) -> String {
    element(rt, keys::STATUS).and_then(|e| e.label).unwrap_or_default()
}

fn inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

#[test]
fn the_window_has_sidebar_chat_composer_and_changes() {
    let rt = runtime();
    for key in [
        keys::BRAND,
        keys::NEW_SESSION,
        keys::SETTINGS,
        keys::TRANSCRIPT,
        keys::COMPOSER,
        keys::SEND,
        keys::STATUS,
        keys::CHANGES,
        keys::CHANGES_TOGGLE,
    ] {
        assert!(has(&rt, key), "missing {key}");
    }
    for s in &rt.state.sessions {
        assert!(has(&rt, &keys::session(s.id)), "sidebar row for {}", s.title);
    }
    assert_eq!(status_label(&rt), "Agent idle");
}

#[test]
fn new_session_adds_a_selected_row_with_an_empty_conversation() {
    let mut rt = runtime();
    let before = rt.state.sessions.len();
    click(&mut rt, keys::NEW_SESSION);
    assert_eq!(rt.state.sessions.len(), before + 1);
    let id = rt.state.selected;
    assert_eq!(rt.state.sessions[0].id, id);
    let row = element(&rt, &keys::session(id)).expect("the new row");
    assert!(row.item_selected, "the new session is the selected row");
    assert!(has(&rt, keys::EMPTY_STATE));
}

#[test]
fn saved_sessions_show_up_in_the_sidebar_and_open_with_their_messages() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    let mut saved = Session::with_title(SessionId(1_700_000_000_000), "Saved yesterday");
    let message = saved.push_message(MessageRole::User, "Where is the parser?");
    saved.messages.last_mut().unwrap().image_png = Some(STANDARD.encode(png(40, 30)).into());
    saved.push_message(MessageRole::Assistant, "In `src/parse.rs`.");
    let store = Arc::new(MemoryStore::with_sessions(vec![saved.clone()]));
    let state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_store(store);
    let mut rt = Runtime::new(state, app::view, SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    assert!(!has(&rt, &keys::session(saved.id)), "the first frames don't wait for the history");

    // What `setup` does with the window's waker, then the `poll` it triggers.
    rt.update_if(|s, _| {
        s.load_history(Arc::new(|| {}));
        s.pump()
    });
    settle(&mut rt);
    click(&mut rt, &keys::session(saved.id));
    assert_eq!(rt.state.selected, saved.id);
    assert!(
        rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("Where is the parser?"))),
        "the saved conversation shows"
    );
    // Its image is read off the UI thread and shows once that lands.
    let image = keys::message_image(message);
    pump_until(&mut rt, "the saved image showing", |rt| has(rt, &image));
}

#[test]
fn changed_settings_are_saved_once_they_settle() {
    let store = Arc::new(MemoryStore::new());
    let state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_store(store.clone());
    let mut rt = Runtime::new(state, app::view, SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    let sync = |rt: &mut Runtime<KrampstaApp>, clock: f64| {
        rt.update_if(|s, tx| {
            s.sync_prefs(clock, tx);
            false
        });
    };
    sync(&mut rt, 1.0);
    assert_eq!(store.settings(), None, "nothing changed, nothing saved");

    rt.update(|s, _| {
        s.theme = ThemeChoice::Light;
        s.sidebar.set_width(320.0);
    });
    sync(&mut rt, 2.0);
    // Still moving: the pane dragged on restarts the wait.
    rt.update(|s, _| s.sidebar.set_width(330.0));
    sync(&mut rt, 2.3);
    sync(&mut rt, 2.6);
    assert_eq!(store.settings(), None, "not until it has stood still for half a second");
    sync(&mut rt, 2.85);
    let saved = Prefs::from_json(store.settings().expect("saved once settled")).unwrap();
    assert_eq!(saved.theme, Some(ThemeChoice::Light));
    assert_eq!(saved.sidebar_width, Some(330.0), "the width it ended at");

    // A later launch opens as this one was left.
    let again = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_prefs(saved, true);
    assert_eq!(again.theme, ThemeChoice::Light);
    assert_eq!(again.sidebar.width(), 330.0);
}

#[test]
fn a_price_typed_in_settings_shows_the_sessions_cost_in_the_toolbar() {
    let mut state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
    // A session that used a model billed by key ("openai", a Cloud provider).
    state.engine.providers.push(krampsta_agent::Provider {
        id: "openai".into(),
        label: "OpenAI".into(),
        default_model: None,
        missing: None,
        kind: krampsta_agent::ProviderKind::Cloud,
        reasoning_effort: false,
        images: false,
        api_key: None,
    });
    let id = state.new_session();
    let session = state.sessions.iter_mut().find(|x| x.id == id).unwrap();
    session.submit("hi", krampsta_core::RunId(900)).unwrap();
    session.bill_to("openai", "gpt-x");
    let usage = krampsta_core::Usage { input: 1_000_000, output: 100_000 };
    session.apply(&krampsta_core::AgentEvent::Usage { run: krampsta_core::RunId(900), usage });
    session.apply(&krampsta_core::AgentEvent::Completed { run: krampsta_core::RunId(900) });
    let mut rt = Runtime::new(state, app::view, SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    let usage_text = |rt: &Runtime<KrampstaApp>| element(rt, keys::USAGE).and_then(|e| e.text).unwrap_or_default();
    assert_eq!(usage_text(&rt), "1M in · 100k out", "no price yet: tokens only");

    click(&mut rt, keys::SETTINGS);
    click(&mut rt, &keys::price("openai", "gpt-x", "input"));
    type_text(&mut rt, "2");
    click(&mut rt, &keys::price("openai", "gpt-x", "output"));
    type_text(&mut rt, "$8");
    assert_eq!(rt.state.price("openai", "gpt-x"), Some(krampsta_ui::costs::Price { input: 2.0, output: 8.0 }));

    click(&mut rt, keys::SETTINGS_BACK);
    assert_eq!(usage_text(&rt), "1M in · 100k out · $2.80", "1M in at $2 + 0.1M out at $8");
}

/// No tools: these tests only need a folder to become the project.
struct NoTools;

impl krampsta_agent::Toolbox for NoTools {
    fn specs(&self) -> Arc<[krampsta_agent::ToolSpec]> {
        Arc::from(Vec::new())
    }
    fn run(&self, _: &str, _: &str, _: &krampsta_agent::Call<'_>) -> Result<krampsta_agent::ToolOutput, String> {
        Err("no tools".into())
    }
}

struct Opens;

impl ProjectOpener for Opens {
    fn open(&self, root: &Path) -> Result<OpenedProject, String> {
        Ok(OpenedProject { root: root.to_owned(), tools: Arc::new(NoTools) })
    }
}

#[test]
fn sessions_sit_under_their_project_which_folds_and_opens_from_its_heading() {
    let mut state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
        .with_project(OpenedProject { root: PathBuf::from("/code/first"), tools: Arc::new(NoTools) })
        .with_opener(Arc::new(Opens));
    let rune = PathBuf::from("/code/rune");
    let theirs = state.new_session();
    let session = state.sessions.iter_mut().find(|x| x.id == theirs).unwrap();
    session.project = Some(rune.clone());
    session.title = "Rune work".into();
    let mut rt = Runtime::new(state, app::view, SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    let group = element(&rt, &keys::project_group(Some(&rune))).expect("rune's group");
    let row = element(&rt, &keys::session(theirs)).expect("its session's row");
    assert!(inside(row.rect, group.rect), "the session sits inside its project's group");
    assert!(has(&rt, &keys::project_group(Some(Path::new("/code/first")))), "the open project's group");

    // The chevron folds the group's sessions away, and again brings them back.
    click(&mut rt, &keys::workspace_fold(Some(&rune)));
    settle(&mut rt);
    assert!(!has(&rt, &keys::session(theirs)), "folded away");
    click(&mut rt, &keys::workspace_fold(Some(&rune)));
    settle(&mut rt);
    assert!(has(&rt, &keys::session(theirs)), "shown again");

    // Only an open workspace offers a new session in it.
    assert!(has(&rt, &keys::workspace_new(Some(Path::new("/code/first")))), "the open one has a +");
    assert!(!has(&rt, &keys::workspace_new(Some(&rune))), "one not open has none");

    // A press on a closed project's row opens its folder.
    click(&mut rt, &keys::workspace_row(Some(&rune)));
    assert_eq!(rt.state.opening_project.as_deref(), Some(rune.as_path()));
}

#[test]
fn an_open_workspace_starts_sessions_and_closes_from_its_row() {
    let state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
        .with_project(OpenedProject { root: PathBuf::from("/code/first"), tools: Arc::new(NoTools) })
        .with_opener(Arc::new(Opens));
    let mut rt = Runtime::new(state, app::view, SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    let first = Path::new("/code/first");
    let before = rt.state.sessions.len();
    click(&mut rt, &keys::workspace_new(Some(first)));
    settle(&mut rt);
    assert_eq!(rt.state.sessions.len(), before + 1, "a new session");
    let id = rt.state.selected;
    assert!(element(&rt, &keys::session(id)).is_some_and(|row| {
        element(&rt, &keys::project_group(Some(first))).is_some_and(|g| inside(row.rect, g.rect))
    }));

    // "New session" at the top makes one tied to no folder, under "No project".
    click(&mut rt, keys::NEW_SESSION);
    settle(&mut rt);
    let loose = rt.state.selected;
    assert_ne!(loose, id);
    assert_eq!(rt.state.session(loose).and_then(|s| s.project.clone()), None);
    assert!(
        element(&rt, &keys::session(loose))
            .is_some_and(|row| { element(&rt, &keys::project_group(None)).is_some_and(|g| inside(row.rect, g.rect)) })
    );

    rt.update(|s, _| s.close_workspace(first));
    settle(&mut rt);
    assert!(rt.state.project.is_none(), "closed");
    assert!(!rt.state.is_open(first));
}

#[test]
fn clicking_a_session_selects_it() {
    let mut rt = runtime();
    let other = rt.state.sessions[1].id;
    click(&mut rt, &keys::session(other));
    assert_eq!(rt.state.selected, other);
    let title = rt.state.session(other).map(|s| s.title.clone()).unwrap_or_default();
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(title.as_str())), "the toolbar shows {title}");
}

#[test]
fn typing_and_pressing_enter_runs_the_agent_and_shows_the_reply() {
    let mut rt = runtime();
    click(&mut rt, keys::NEW_SESSION);
    click(&mut rt, keys::COMPOSER);
    type_text(&mut rt, "Summarise the workspace");
    assert_eq!(rt.state.draft().text, "Summarise the workspace", "the composer accepts text");

    press(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt);
    let session = rt.state.current().cloned().expect("a session");
    assert_eq!(session.status, AgentStatus::Running);
    assert!(rt.state.draft().text.is_empty(), "the composer clears after sending");
    let user = &session.messages[0];
    assert!(has(&rt, &keys::message(user.id)), "the user's message is in the transcript");
    assert_eq!(status_label(&rt), "Agent running");
    assert!(has(&rt, keys::STOP), "send turns into stop while running");
    assert!(!has(&rt, keys::USAGE), "no token count before the provider reports one");

    pump_until_finished(&mut rt);
    let session = rt.state.current().cloned().expect("a session");
    assert_eq!(session.status, AgentStatus::Completed);
    assert_eq!(status_label(&rt), "Agent completed");
    let usage = element(&rt, keys::USAGE).and_then(|e| e.label).expect("the token count shows once reported");
    assert_eq!(usage, format!("Tokens used: {} input, {} output", session.usage.input, session.usage.output));
    let reply = session.messages.last().expect("a reply");
    assert!(has(&rt, &keys::message(reply.id)), "the reply is in the transcript");
    assert!(has(&rt, keys::SEND), "stop turns back into send");
}

#[test]
fn a_tool_card_opens_and_closes_on_click() {
    // Keep the card in the viewport after expansion; this test exercises toggling, not scrolling.
    let mut rt = runtime_with(MockConfig::instant(), (SIZE.0, 1200.0));
    click(&mut rt, keys::COMPOSER);
    type_text(&mut rt, "List the files");
    press(&mut rt, Key::Enter, Mods::default());
    pump_until_finished(&mut rt);
    let session = rt.state.current().cloned().expect("a session");
    let call = session.messages.iter().flat_map(|m| &m.tool_calls).next().expect("the mock calls a tool").clone();
    let header = keys::tool(&call.id);
    let shows_output = |rt: &Runtime<KrampstaApp>| rt.elements().iter().any(|e| e.text.as_deref() == Some("Output"));
    assert!(has(&rt, &header));
    assert!(!shows_output(&rt), "cards start closed");

    click(&mut rt, &header);
    assert!(rt.state.open_tools.contains(&call.id));
    assert!(shows_output(&rt), "an open card shows the tool's output");
    click(&mut rt, &header);
    assert!(!rt.state.open_tools.contains(&call.id));
    assert!(!shows_output(&rt));
}

#[test]
fn the_reasoning_opens_and_closes_on_click() {
    let mut rt = runtime();
    click(&mut rt, keys::COMPOSER);
    type_text(&mut rt, "Think about it");
    press(&mut rt, Key::Enter, Mods::default());
    pump_until_finished(&mut rt);
    let reply = rt.state.current().and_then(|x| x.messages.last()).cloned().expect("a reply");
    assert!(!reply.reasoning.is_empty(), "the mock thinks first");
    let header = keys::reasoning(reply.id);
    let shows_thought = |rt: &Runtime<KrampstaApp>| {
        rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("look at the files first")))
    };
    assert!(!shows_thought(&rt), "reasoning starts folded");

    click(&mut rt, &header);
    assert!(rt.state.open_reasoning.contains(&reply.id));
    assert!(shows_thought(&rt), "an open block shows the reasoning");
    click(&mut rt, &header);
    assert!(!shows_thought(&rt));
}

fn right_click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

#[test]
fn a_session_is_deleted_from_its_context_menu_after_confirming() {
    let mut rt = runtime();
    let (first, second) = (rt.state.sessions[0].id, rt.state.sessions[1].id);
    let menu = keys::session_menu(first);
    right_click(&mut rt, &keys::session(first));
    assert!(has(&rt, &format!("{menu}-menu")), "right-click opens the row's menu");

    // Items: Copy title, Rename, a separator, Delete….
    click(&mut rt, &format!("{menu}-item3"));
    assert!(!has(&rt, &format!("{menu}-menu")), "choosing closes the menu");
    let dialog = format!("{}-dialog", keys::DELETE_SESSION);
    assert!(has(&rt, &dialog), "deleting asks first");

    click(&mut rt, keys::DELETE_SESSION_CANCEL);
    assert!(rt.state.session(first).is_some(), "cancel keeps it");

    right_click(&mut rt, &keys::session(first));
    click(&mut rt, &format!("{menu}-item3"));
    click(&mut rt, keys::DELETE_SESSION_CONFIRM);
    assert!(rt.state.session(first).is_none());
    assert!(!has(&rt, &keys::session(first)));
    assert_eq!(rt.state.selected, second, "the next session is selected");
}

#[test]
fn a_pasted_image_attaches_to_the_draft_and_goes_with_the_message() {
    let mut rt = runtime();
    rt.update(|s, _| {
        s.new_session();
    });
    settle(&mut rt);
    click(&mut rt, keys::COMPOSER);
    let image = rune::ClipboardImage::from_png(png(400, 300)).unwrap();
    let clipboard = rune::clipboard::memory();
    clipboard.set_content(rune::ClipboardContent::new("").with_image(image));
    rt.use_clipboard(&clipboard);
    rt.update(|_, tx| tx.request_paste());
    pump_until(&mut rt, "the attachment showing", |rt| has(rt, keys::COMPOSER_IMAGE));
    let preview = element(&rt, keys::COMPOSER_IMAGE).unwrap().rect;
    assert!(preview[2] <= 96.5 && preview[3] <= 96.5, "the preview is small: {preview:?}");
    assert_eq!(rt.state.draft().text, "", "an image-only paste types nothing");

    // Removing it and pasting again, then sending with no text: the image is the message.
    click(&mut rt, keys::COMPOSER_IMAGE_REMOVE);
    assert!(!has(&rt, keys::COMPOSER_IMAGE));
    rt.update(|_, tx| tx.request_paste());
    pump_until(&mut rt, "the attachment showing again", |rt| has(rt, keys::COMPOSER_IMAGE));
    click(&mut rt, keys::SEND);
    let sent = rt.state.current().unwrap().messages.first().unwrap();
    assert!(sent.image_png.is_some(), "the message carries the image");
    assert!(has(&rt, &keys::message_image(sent.id)), "and the transcript shows it at once");
    assert!(!has(&rt, keys::COMPOSER_IMAGE), "the draft is empty again");
    pump_until_finished(&mut rt);
}

#[test]
fn the_send_button_sends_too() {
    let mut rt = runtime();
    click(&mut rt, keys::COMPOSER);
    type_text(&mut rt, "via the button");
    click(&mut rt, keys::SEND);
    pump_until_finished(&mut rt);
    assert_eq!(rt.state.current().map(|s| s.status.clone()), Some(AgentStatus::Completed));
}

#[test]
fn a_failed_run_shows_its_error() {
    let mut rt = runtime();
    click(&mut rt, keys::COMPOSER);
    type_text(&mut rt, "/fail on purpose");
    press(&mut rt, Key::Enter, Mods::default());
    pump_until_finished(&mut rt);
    assert_eq!(status_label(&rt), "Agent failed");
    assert!(has(&rt, keys::RUN_ERROR));
}

#[test]
fn stop_cancels_a_running_agent() {
    let slow = MockConfig { think: Duration::from_secs(30), ..MockConfig::default() };
    let mut rt = runtime_with(slow, SIZE);
    click(&mut rt, keys::COMPOSER);
    type_text(&mut rt, "slowly");
    press(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt);
    click(&mut rt, keys::STOP);
    pump_until_finished(&mut rt);
    assert_eq!(status_label(&rt), "Agent cancelled");
}

#[test]
fn the_changes_panel_hides_and_shows() {
    let mut rt = runtime();
    assert!(rt.state.changes.is_open());
    click(&mut rt, keys::CHANGES_TOGGLE);
    assert!(!rt.state.changes.is_open());
    assert!(
        !has(&rt, keys::CHANGES) || element(&rt, keys::CHANGES).is_some_and(|e| e.rect[2] < 1.0 || e.opacity < 0.01)
    );
    click(&mut rt, keys::CHANGES_TOGGLE);
    assert!(rt.state.changes.is_open());
    assert!(element(&rt, keys::CHANGES).is_some_and(|e| e.rect[2] > 200.0));
}

#[test]
fn settings_open_from_the_sidebar_and_close_with_back() {
    let mut rt = runtime();
    click(&mut rt, keys::SETTINGS);
    assert_eq!(rt.state.screen, Screen::Settings);
    assert!(has(&rt, keys::SETTINGS_PAGE));
    click(&mut rt, keys::SETTINGS_BACK);
    assert_eq!(rt.state.screen, Screen::Chat);
    assert!(has(&rt, keys::COMPOSER));
}

#[test]
fn sessions_open_in_tabs_that_switch_and_close() {
    let mut rt = runtime();
    let (first, second) = (rt.state.sessions[0].id, rt.state.sessions[1].id);
    let tab = |id| format!("t-{}", keys::tab(id));
    assert!(has(&rt, &tab(first)) && !has(&rt, &tab(second)), "only the selected session has a tab");

    click(&mut rt, &keys::session(second));
    assert!(has(&rt, &tab(second)), "picking it in the sidebar opens its tab");
    assert_eq!(rt.state.selected, second);

    click(&mut rt, &tab(first));
    assert_eq!(rt.state.selected, first, "a tab switches to its session");
    assert!(has(&rt, &tab(second)), "and the other stays open");

    let close = KeyEvent { key: Key::Command('w'), mods: Mods { cmd: true, ..Mods::default() } };
    rt.update(|s, tx| {
        app::on_key(s, &close, tx);
    });
    settle(&mut rt);
    assert!(!has(&rt, &tab(first)), "Ctrl+W closes the active tab");
    assert_eq!(rt.state.selected, second, "its neighbour shows");
    assert!(has(&rt, &keys::session(first)), "the session stays in the sidebar");
}

#[test]
fn a_split_shows_two_sessions_and_each_composer_sends_to_its_own() {
    let mut rt = runtime();
    let (first, second) = (rt.state.sessions[0].id, rt.state.sessions[1].id);
    click(&mut rt, keys::SPLIT_TOGGLE);
    assert_eq!(rt.state.panes(), [(first, true), (second, false)]);
    assert!(has(&rt, keys::PANES) && has(&rt, &keys::pane(1)));

    // The right pane's composer: the one further right.
    let composers: Vec<ElementInfo> =
        rt.elements().into_iter().filter(|e| e.key.as_deref() == Some(keys::COMPOSER) && !e.exiting).collect();
    assert_eq!(composers.len(), 2, "a composer per pane");
    let right = composers.iter().max_by(|a, b| a.rect[0].total_cmp(&b.rect[0])).unwrap().rect;
    let (x, y) = (right[0] + right[2] / 2.0, right[1] + right[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    type_text(&mut rt, "From the right");
    assert_eq!(rt.state.selected, second, "typing makes the right pane active");
    assert_eq!(rt.state.draft_of(first).text, "", "the left pane's draft is untouched");
    press(&mut rt, Key::Enter, Mods::default());
    pump_until_finished(&mut rt);
    let sent = rt.state.session(second).unwrap();
    assert!(sent.messages.iter().any(|m| m.content == "From the right"), "it went to the right pane's session");
    assert_eq!(rt.state.panes(), [(first, false), (second, true)], "the panes kept their places");

    // Pressing the left pane's background makes it active again.
    let left = element(&rt, &keys::pane_header(0)).unwrap().rect;
    rt.pointer_down(left[0] + 40.0, left[1] + 120.0);
    rt.pointer_up(left[0] + 40.0, left[1] + 120.0);
    settle(&mut rt);
    assert_eq!(rt.state.selected, first);

    click(&mut rt, &keys::pane_close(0));
    assert_eq!(rt.state.split, None, "its x closes the split");
}

/// An engine that edits one file and says so.
struct Edits;

impl krampsta_agent::AgentEngine for Edits {
    fn name(&self) -> &str {
        "edits"
    }
    fn run(
        self: Arc<Self>,
        _: krampsta_agent::RunRequest,
        ctx: krampsta_agent::RunContext,
    ) -> krampsta_agent::BoxFuture<'static, Result<(), krampsta_agent::AgentError>> {
        Box::pin(async move {
            let id = krampsta_core::ToolCallId("edit-1".into());
            let call = krampsta_core::ToolCall { id, name: "edit_file".into(), arguments: "{}".into() };
            ctx.run_tool(call).await?;
            ctx.text("Done.");
            Ok(())
        })
    }
}

struct EditsCatalog;

impl krampsta_agent::EngineCatalog for EditsCatalog {
    fn providers(&self) -> Vec<krampsta_agent::Provider> {
        MockCatalog::default().providers()
    }
    fn initial(&self) -> krampsta_agent::Selection {
        MockCatalog::default().initial()
    }
    fn engine(&self, _: &str, _: &str) -> Result<Arc<dyn krampsta_agent::AgentEngine>, krampsta_agent::AgentError> {
        Ok(Arc::new(Edits))
    }
    fn models(&self, p: &str) -> krampsta_agent::BoxFuture<'static, Result<Vec<String>, krampsta_agent::AgentError>> {
        MockCatalog::default().models(p)
    }
}

/// `edit_file` proposes "two" in place of "one" in notes.txt.
struct ProposesChange;

impl krampsta_agent::Toolbox for ProposesChange {
    fn specs(&self) -> Arc<[krampsta_agent::ToolSpec]> {
        Arc::from(Vec::new())
    }
    fn run(&self, _: &str, _: &str, _: &krampsta_agent::Call<'_>) -> Result<krampsta_agent::ToolOutput, String> {
        let change =
            krampsta_core::FileChange { path: "notes.txt".into(), before: Some("one\n".into()), after: "two\n".into() };
        Ok(krampsta_agent::ToolOutput {
            text: "Proposed a change to notes.txt.".into(),
            change: Some(change),
            image: None,
        })
    }
}

#[test]
fn an_edit_shows_its_change_in_its_tool_card() {
    let state = KrampstaApp::new(Arc::new(EditsCatalog)).with_tools(Arc::new(ProposesChange));
    let mut rt = Runtime::new(state, app::view, SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    click(&mut rt, keys::COMPOSER);
    type_text(&mut rt, "change the note");
    press(&mut rt, Key::Enter, Mods::default());
    pump_until_finished(&mut rt);

    let call = krampsta_core::ToolCallId("edit-1".into());
    assert!(has(&rt, &keys::tool_diff(&call)), "the card shows the change it proposed");
    let shown: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    for expected in ["notes.txt", "+1", "-1", "one", "two"] {
        assert!(shown.iter().any(|t| t == expected), "the card shows {expected:?}: {shown:?}");
    }
    assert_eq!(rt.state.review.proposals().len(), 1, "and the changes panel has it to review");
}

#[test]
fn keyboard_shortcut_creates_a_session() {
    let mut rt = runtime();
    let before = rt.state.sessions.len();
    // `AppSpec::on_key` belongs to the app shell, which a bare `Runtime` doesn't include, so
    // the handler is called here as the shell calls it for a key no control took.
    let ev = KeyEvent { key: Key::Command('n'), mods: Mods { cmd: true, ..Mods::default() } };
    let mut handled = false;
    rt.update(|s, tx| handled = app::on_key(s, &ev, tx));
    settle(&mut rt);
    assert!(handled);
    assert_eq!(rt.state.sessions.len(), before + 1);
    assert!(has(&rt, keys::EMPTY_STATE));
}

/// Every important element stays inside the window and the toolbar's title never runs under
/// the status pill, from the minimum size up to a large display.
#[test]
fn the_layout_holds_at_different_sizes() {
    for size in [app::MIN_SIZE, (1000.0, 700.0), SIZE, (1680.0, 1050.0)] {
        let mut rt = runtime_with(MockConfig::instant(), size);
        rt.update(|s, _| {
            if let Some(x) = s.sessions.first_mut() {
                x.title = "A deliberately long session title that has to truncate in the toolbar".into();
            }
        });
        settle(&mut rt);
        let window = [0.0, 0.0, size.0, size.1];
        for key in [keys::COMPOSER, keys::STATUS, keys::TRANSCRIPT] {
            let e = element(&rt, key).unwrap_or_else(|| panic!("{key} at {size:?}"));
            assert!(inside(e.rect, window), "{key} {:?} leaves the {size:?} window", e.rect);
        }
        let composer = element(&rt, keys::COMPOSER).map(|e| e.rect).unwrap_or_default();
        assert!(composer[2] >= 280.0, "composer usable at {size:?}: {composer:?}");
        let pill = element(&rt, keys::STATUS).map(|e| e.rect).unwrap_or_default();
        let title = rt
            .elements()
            .into_iter()
            .find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("A deliberately long")) && e.rect[1] < 60.0)
            .map(|e| e.visible)
            .unwrap_or_default();
        assert!(!overlaps(title, pill), "title {title:?} overlaps the pill {pill:?} at {size:?}");
    }
}

#[test]
fn the_model_picker_opens_from_the_composer_and_choosing_closes_it() {
    let mut rt = runtime();
    let trigger = format!("{}-trigger", keys::COMPOSER_MODEL);
    let listbox = format!("{}-content", keys::COMPOSER_MODEL);
    assert!(has(&rt, &trigger), "the model picker sits under the composer");
    assert!(!has(&rt, &listbox));

    click(&mut rt, &trigger);
    assert_eq!(rt.state.engine.open, Some(Picker::ComposerModel));
    let list = element(&rt, &listbox).expect("the listbox opens");
    assert!(inside(list.rect, [0.0, 0.0, SIZE.0, SIZE.1]), "the listbox stays in the window: {:?}", list.rect);
    let option = element(&rt, "option0").expect("the model is listed");
    assert!(option.visible[2] > 0.0 && option.visible[3] > 0.0, "the option is on screen");

    click(&mut rt, "option0");
    assert_eq!(rt.state.engine.open, None, "choosing closes the list");
    assert_eq!(rt.state.engine.selection.model.as_deref(), Some("simulated"));
}

#[test]
fn the_effort_picker_shows_only_for_providers_that_take_one() {
    let mut rt = runtime();
    let trigger = format!("{}-trigger", keys::COMPOSER_EFFORT);
    assert!(!has(&rt, &trigger), "the simulated agent takes no effort");

    for p in &mut rt.state.engine.providers {
        p.reasoning_effort = true;
    }
    rt.invalidate();
    settle(&mut rt);
    assert!(has(&rt, &trigger), "a provider that takes one gets the picker");
    click(&mut rt, &trigger);
    assert_eq!(rt.state.engine.open, Some(Picker::ComposerEffort));
    // Options: Auto, Low, Medium, High.
    click(&mut rt, "option3");
    assert_eq!(rt.state.engine.open, None);
    assert_eq!(rt.state.engine.effort, Some(Effort::new("high")), "new runs ask for it");
}

#[test]
fn escape_closes_an_open_picker_before_leaving_settings() {
    let mut rt = runtime();
    rt.update(|s, _| s.screen = Screen::Settings);
    settle(&mut rt);
    click(&mut rt, &format!("{}-trigger", keys::SETTINGS_PROVIDER));
    assert_eq!(rt.state.engine.open, Some(Picker::SettingsProvider));
    rt.update_if(|s, tx| app::on_key(s, &KeyEvent { key: Key::Escape, mods: Mods::default() }, tx));
    settle(&mut rt);
    assert_eq!(rt.state.engine.open, None);
    assert_eq!(rt.state.screen, Screen::Settings, "the first Escape only closes the list");
}

#[test]
fn the_changes_panel_rejects_a_block_and_a_whole_file_from_their_buttons() {
    let mut rt = runtime();
    let before: String = (1..=20).map(|n| format!("{n}\n")).collect();
    let after = before.replacen("\n2\n", "\ntwo\n", 1).replacen("\n19\n", "\nnineteen\n", 1);
    let edit = krampsta_core::FileChange {
        path: "a.txt".into(),
        before: Some(before.as_str().into()),
        after: after.as_str().into(),
    };
    let created = krampsta_core::FileChange { path: "b.txt".into(), before: None, after: "new\n".into() };
    // As the agent's proposals land through `pump`: the view rebuilds.
    rt.update(|s, _| {
        s.propose(edit);
        s.propose(created);
    });
    settle(&mut rt);
    assert!(!has(&rt, keys::CHANGES_EMPTY));
    assert!(has(&rt, &keys::block_reject(0, 1)), "a file with two blocks offers each its own actions");
    assert!(!has(&rt, &keys::block_reject(1, 0)), "a file with one block is handled from its header");

    click(&mut rt, &keys::block_reject(0, 1));
    settle(&mut rt);
    let left = &rt.state.review.proposals()[0];
    assert_eq!(&*left.after, before.replacen("\n2\n", "\ntwo\n", 1), "the second block is gone");

    click(&mut rt, &keys::change_reject(1));
    settle(&mut rt);
    click(&mut rt, &keys::change_reject(0));
    settle(&mut rt);
    assert!(rt.state.review.proposals().is_empty());
    assert!(has(&rt, keys::CHANGES_EMPTY), "back to the empty state");
}

#[test]
fn a_very_long_command_scrolls_and_its_buttons_stay_on_screen() {
    let mut rt = runtime();
    // A whole script, as an agent editing files through a shell sends one.
    let script: String =
        (1..=120).map(|n| format!("edit('src/file{n}.rs', lambda s: s.replace('a', 'b'))\n")).collect();
    rt.update(|s, _| {
        s.approvals.push_back(krampsta_ui::approvals::Asking {
            run: krampsta_core::RunId(1),
            call: krampsta_core::ToolCallId("long".into()),
            tool: "run_command".into(),
            what: script,
        });
    });
    settle(&mut rt);
    let window = [0.0, 0.0, SIZE.0, SIZE.1];
    for key in [keys::APPROVAL_DENY, keys::APPROVAL_ALWAYS, keys::APPROVAL_ONCE] {
        let button = element(&rt, key).unwrap_or_else(|| panic!("no {key}"));
        assert!(inside(button.rect, window), "{key} is off screen: {:?}", button.rect);
    }
    let block = element(&rt, keys::APPROVAL_COMMAND).expect("the command block");
    assert!(block.rect[3] <= 241.0, "the block is bounded and scrolls: {:?}", block.rect);

    click(&mut rt, keys::APPROVAL_ONCE);
    assert!(rt.state.approvals.is_empty(), "the button answered");
}

#[test]
fn a_comment_on_proposed_lines_goes_back_to_the_agent_with_them() {
    use rune_kit::diff::{LineRange, LineRef, Side};

    let state = KrampstaApp::new(Arc::new(EditsCatalog)).with_tools(Arc::new(ProposesChange));
    let mut rt = Runtime::new(state, app::view, SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    click(&mut rt, keys::COMPOSER);
    type_text(&mut rt, "change the note");
    press(&mut rt, Key::Enter, Mods::default());
    pump_until_finished(&mut rt);

    // The "+" by the new line 1.
    rt.update(|s, _| s.start_comment(LineRange::line(0, LineRef::new(Side::New, 1))));
    settle(&mut rt);
    click(&mut rt, keys::COMMENT_DRAFT);
    type_text(&mut rt, "Keep the old wording.");
    click(&mut rt, keys::COMMENT_SAVE);
    assert!(has(&rt, &keys::comment(0)), "the comment stays under its line");
    assert!(!has(&rt, keys::COMMENT_DRAFT), "and its box closes");

    click(&mut rt, keys::COMMENTS_SEND);
    pump_until_finished(&mut rt);
    let sent = rt.state.current().unwrap().messages.iter().rev().find(|m| m.role == krampsta_core::MessageRole::User);
    let sent = &sent.unwrap().content;
    assert!(sent.contains("notes.txt, line 1:\n```\ntwo\n```\nKeep the old wording."), "{sent}");
    assert!(!has(&rt, keys::COMMENTS_BAR), "sent comments leave the panel");
}
