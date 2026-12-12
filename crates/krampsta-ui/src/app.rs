//! Rune wiring: the app spec, the root view, `poll`, keyboard shortcuts and headless scenes.

use krampsta_agent::command::Confinement;
use krampsta_agent::{
    Account, DeviceCode, Effort, EffortLevel, KeySource, MockCatalog, Provider, ProviderKind, Selection,
};
use krampsta_core::{AgentEvent, AgentStatus, MessageRole, RunId, ToolCall, ToolCallId, ToolResult, Usage};
use rune::{AppSpec, Chrome, Cx, El, Key, KeyEvent, PointerPress, TextEdit, Tx, Waker, row};
use rune_kit::shell::{self, SidebarToggle, SplitView, Toolbar};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit};

use crate::accounts::SignIn;
use crate::components::{icons, menus, sign_in, status};
use crate::keys;
use crate::menus::MenuTarget;
use crate::picker::{Models, Picker};
use crate::state::{KrampstaApp, Screen};
use crate::theme::{self, ThemeChoice};
use crate::views::{inspector, settings, sidebar};

pub const TITLE: &str = "Krampsta";
pub const SIZE: (f32, f32) = (1200.0, 800.0);
pub const MIN_SIZE: (f32, f32) = (760.0, 520.0);

/// The app as Rune runs it. `init` builds the default (mock) app; `krampsta-app` replaces it
/// with `App::init` to choose the engine.
pub fn spec() -> AppSpec<KrampstaApp> {
    AppSpec {
        min_size: Some(MIN_SIZE),
        scenes: SCENES,
        fonts: theme::FONTS,
        families: theme::FAMILIES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(TITLE, SIZE, KrampstaApp::with_mock, view)
    }
}

/// Window chrome: content under a transparent title bar on macOS (the toolbar draws it), with
/// the traffic lights centred on the toolbar. Other platforms keep their native frame.
pub fn chrome() -> Chrome {
    Chrome { full_size_content: true, traffic_lights: Some((16.0, 25.0)), drag_regions: true }
}

fn setup(s: &mut KrampstaApp, waker: Waker) {
    // The saved sessions are read off the UI thread and land in `poll`: the first frame never
    // waits on the disk.
    s.load_history(waker.clone());
    s.set_image_cache(waker.clone());
    s.set_notifier(waker);
    // The selected provider's models load in the background while the window opens.
    s.ensure_models();
}

/// Runs before every frame and whenever the agent host wakes the window.
pub fn poll(s: &mut KrampstaApp, clock: f64, tx: &mut Tx) -> bool {
    let landed = s.pump() | s.expire_stop(clock);
    // The selected plan's limits, asked for when unknown or old (cheap when they aren't).
    s.ensure_limits();
    // Settings that changed are saved once they settle (nothing visible changes).
    s.sync_prefs(clock, tx);
    // Then one frame's worth of the streaming reply (asks for the next frame while any waits).
    // And a session replayed on the map, a step at a time.
    s.step_pace(clock, tx) | s.step_replay(clock, tx) | landed
}

pub fn on_key(s: &mut KrampstaApp, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape && s.sign_in != SignIn::Closed {
        s.close_sign_in();
        return true;
    }
    if ev.key == Key::Escape && s.picker_open() {
        s.close_picker();
        return true;
    }
    if ev.key == Key::Escape && s.palette.open {
        s.close_palette();
        return true;
    }
    if ev.key == Key::Escape && s.diagram_source().is_some() {
        s.close_diagram();
        return true;
    }
    if ev.key == Key::Escape && s.compare.is_some() {
        s.close_compare();
        return true;
    }
    // The shortcuts in `keymap.json` (`keymap.rs`).
    if s.run_shortcut(ev, tx) {
        return true;
    }
    if ev.key == Key::Escape && s.screen == Screen::Settings {
        s.screen = Screen::Chat;
        return true;
    }
    false
}

pub fn view(s: &KrampstaApp, cx: &mut Cx<KrampstaApp>) -> El {
    // The interface size (`zoom.rs`): asked for on every run, or the view is unzoomed.
    cx.zoom(s.zoom);
    let k = theme::kit(s.theme.is_dark(cx.system_dark()));
    // Open listboxes (the pickers) mount above everything else.
    let mut layer = Vec::new();
    let screen = match s.screen {
        Screen::Settings => settings::view(s, cx, k, &mut layer),
        Screen::Chat => workspace(s, cx, k, &mut layer),
    };
    sign_in::dialog(s, k, &mut layer);
    menus::delete_dialog(s, k, &mut layer);
    menus::rewind_dialog(s, k, &mut layer);
    menus::remove_worktree_dialog(s, k, &mut layer);
    crate::git_actions::git_dialog(s, k, &mut layer);
    crate::approvals::dialog(s, k, &mut layer);
    crate::questions::dialog(s, k, &mut layer);
    crate::views::skills::dialog(s, k, &mut layer);
    crate::views::machines::dialog(s, k, &mut layer);
    crate::views::new_remote::dialog(s, k, &mut layer);
    crate::views::palette::dialog(s, k, &mut layer);
    crate::views::diagram::dialog(s, cx, k, &mut layer);
    crate::views::shot_compare::dialog(s, cx, k, &mut layer);
    crate::views::leader::hint(s, k, &mut layer);
    // The root's rect is the window: refit the side panes whenever its width changes.
    let base = rune::el()
        .key("krampsta-root")
        .w_full()
        .h_full()
        .on_layout(|s: &mut KrampstaApp, r: [f32; 4]| s.fit_width(r[2]))
        .child(screen);
    // On the root itself (Rune sends window focus there): coming back to the window ends a call
    // back (the flashing taskbar button).
    rune_kit::root(base, layer).on_window_focus(|s: &mut KrampstaApp, focused, _: &mut Tx| s.window_focus(focused))
}

fn workspace(s: &KrampstaApp, cx: &mut Cx<KrampstaApp>, k: &Kit, layer: &mut Vec<El>) -> El {
    let session = s.current();
    let status = session.map(|x| x.status.clone()).unwrap_or_default();
    let open = s.changes.is_open();
    let toggle = IconButton::new(&shell::INSPECTOR)
        .variant(IconButtonVariant::GhostMuted)
        .expanded(open)
        .label(if open { "Hide changes" } else { "Show changes" })
        .help(if cfg!(target_os = "macos") { "Changes (⌘J)" } else { "Changes (Ctrl+J)" })
        .on_press(|s: &mut KrampstaApp| s.toggle_changes())
        .build(k)
        .key(keys::CHANGES_TOGGLE);
    let split = s.split.is_some();
    let split_toggle = IconButton::new(&icons::SPLIT)
        .variant(IconButtonVariant::GhostMuted)
        .expanded(split)
        .label(if split { "Close the split" } else { "Split the conversation" })
        .help(if cfg!(target_os = "macos") { "Side by side (⌘\\)" } else { "Side by side (Ctrl+\\)" })
        .on_press(|s: &mut KrampstaApp| s.toggle_split())
        .build(k)
        .key(keys::SPLIT_TOGGLE);
    let agents_open = s.agents_shown();
    let agents_toggle = IconButton::new(&icons::AGENTS)
        .variant(IconButtonVariant::GhostMuted)
        .expanded(agents_open)
        .label(if agents_open { "Back to the conversation" } else { "Show every agent at work" })
        .help(match (agents_open, cfg!(target_os = "macos")) {
            (true, _) => "Back to the conversation",
            (false, true) => "Agents (⇧⌘A)",
            (false, false) => "Agents (Ctrl+Shift+A)",
        })
        .on_press(|s: &mut KrampstaApp| s.toggle_agents())
        .build(k)
        .key(keys::AGENTS_TOGGLE);
    let map_open = s.center == crate::center::Center::Map;
    let map_toggle = IconButton::new(&icons::REPO_MAP)
        .variant(IconButtonVariant::GhostMuted)
        .expanded(map_open)
        .label(if map_open { "Back to the conversation" } else { "Show the repository map" })
        .help(match (map_open, cfg!(target_os = "macos")) {
            (true, _) => "Back to the conversation",
            (false, true) => "Repository map (⇧⌘M)",
            (false, false) => "Repository map (Ctrl+Shift+M)",
        })
        .on_press(|s: &mut KrampstaApp| s.toggle_repo_map())
        .build(k)
        .key(keys::REPO_MAP_TOGGLE);
    // The open sessions' tabs fill the leading side (the active one names the session) and
    // scroll when they don't fit, so they never run under the pill.
    let toolbar =
        Toolbar::new().leading(row().shrink().min_w(0.0).child(crate::tabs::strip(s, cx, k, layer))).trailing(
            row()
                .gap(8.0)
                .items_center()
                .child(status::pill(&status, k))
                .child(agents_toggle)
                .child(map_toggle)
                .child(split_toggle)
                .child(toggle),
        );
    // The "Agents" view stands in for the conversation; the side panes stay.
    let center = match s.center {
        crate::center::Center::Conversation => crate::panes::view(s, k, layer),
        crate::center::Center::Agents => crate::views::agents::view(s, k, layer),
        crate::center::Center::Map => crate::views::repo_map::view(s, k),
    };
    let split = SplitView::new(center)
        .sidebar(&s.sidebar, |s: &mut KrampstaApp| &mut s.sidebar, sidebar::view(s, k, layer))
        .inspector(&s.changes, |s: &mut KrampstaApp| &mut s.changes, inspector::view(s, k, layer))
        .toolbar(toolbar)
        .titlebar_inset(cx.titlebar_inset())
        .frame_inset(8.0)
        .toolbar_in_panel()
        .sidebar_padding(14.0, 10.0)
        .sidebar_toggle(SidebarToggle::new().size(ControlSize::Large).past_lights(16.0).edge(18.0).gap(4.0).in_header())
        .reduced_motion(cx.is_reduced_motion())
        .build(k);
    // Folded away, the sidebar leaves a bar of its icons along the leading edge.
    if s.sidebar.is_open() {
        return split;
    }
    row()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(crate::views::rail::view(s, cx.titlebar_inset(), k))
        .child(split.grow(1.0).min_w(0.0))
}

// ---------------------------------------------------------------------------------------------
// Headless scenes (`--scene NAME`, `--list-scenes`): each stages a state without running the
// agent, so snapshots are deterministic.

type Scene = (&'static str, fn(&mut KrampstaApp));

const SCENES: &[Scene] = &[
    ("light", |s| s.theme = ThemeChoice::Light),
    ("empty", |s| {
        s.new_session();
    }),
    ("draft", |s| {
        s.new_session();
        s.set_draft("Explain how sessions and runs fit together");
    }),
    ("running", scene_running),
    ("tools", scene_tools),
    ("thinking", |s| {
        let run = staged(s, "Why does the retry loop give up early?");
        apply(s, &[AgentEvent::ReasoningDelta { run, text: "**Reading the retry loop**\n\nThe".into() }]);
    }),
    ("reasoning", scene_reasoning),
    ("summary", crate::scenes::summary),
    ("not-summarized", crate::scenes::not_summarized),
    ("git-errors", crate::scenes::git_errors),
    ("plan", crate::scenes::plan),
    ("tool-writing", crate::scenes::tool_writing),
    ("question", crate::scenes::question),
    ("question-answered", crate::scenes::question_answered),
    ("long", crate::scenes::long),
    ("diagram", crate::scenes::diagram),
    ("interleaved", crate::scenes::interleaved),
    ("user-command", crate::scenes::user_command),
    ("pasted", crate::scenes::pasted),
    ("attached-file", crate::scenes::attached_file),
    ("leader", |s| {
        // Ctrl+Space pressed: the keys that can follow, over the composer.
        s.leader_pending = true;
    }),
    ("queued", crate::scenes::queued),
    ("stop-armed", crate::scenes::stop_armed),
    ("rewind", crate::scenes::rewind),
    ("folded", crate::scenes::folded),
    ("zoomed", |s| {
        scene_completed(s);
        s.zoom = 1.3;
    }),
    ("wide", |s| {
        scene_completed(s);
        s.chat_width = crate::theme::ChatWidth::Full;
        // Without the changes panel, in a wide window (snapshots.sh), so the column has room.
        if s.changes.is_open() {
            s.toggle_changes();
        }
    }),
    ("reply-image", crate::scenes::reply_image),
    ("mermaid", crate::scenes::mermaid),
    // Yolo mode on: the switch on and the warning under the field.
    ("yolo", |s| {
        scene_completed(s);
        s.sessions.iter_mut().take(1).for_each(|x| x.yolo = true);
    }),
    ("completed", scene_completed),
    ("failed", scene_failed),
    ("cancelled", |s| {
        let run = staged(s, "Rewrite the build script");
        apply(s, &[AgentEvent::Cancelled { run }]);
    }),
    ("settings", |s| {
        stage_accounts(s, false);
        s.open_settings();
    }),
    // A key typed into the masked field, ready to save.
    ("api-key", |s| {
        stage_accounts(s, false);
        s.open_settings();
        *s.api_key.draft_mut("openai") = TextEdit::new("sk-proj-0123456789").secure();
    }),
    ("api-key-saved", |s| {
        stage_saved_key(s);
        s.open_settings();
    }),
    ("signed-in", |s| {
        stage_accounts(s, true);
        s.open_settings();
    }),
    ("sign-in", |s| {
        stage_accounts(s, false);
        s.open_settings();
        let code = DeviceCode { url: "https://github.com/login/device".into(), code: "ABCD-1234".into() };
        s.sign_in = SignIn::Code { provider: "copilot".into(), code };
    }),
    ("sign-in-failed", |s| {
        stage_accounts(s, false);
        s.open_settings();
        let error = "The code expired before it was entered. Ask for a new one and enter it within 15 minutes.";
        s.sign_in = SignIn::Failed { provider: "chatgpt".into(), error: error.into() };
    }),
    ("changes-hidden", |s| s.toggle_changes()),
    // Right-clicked: the first session's row, the agent's reply, then deleting that session.
    ("session-menu", |s| {
        let id = s.sessions[0].id;
        s.open_menu(MenuTarget::Session(id), PointerPress { x: 150.0, y: 255.0 });
    }),
    ("message-menu", |s| {
        scene_completed(s);
        let reply = s.current().and_then(|x| x.messages.last()).map(|m| m.id);
        if let Some(id) = reply {
            s.open_menu(MenuTarget::Message(id), PointerPress { x: 420.0, y: 245.0 });
        }
    }),
    ("message-menu-user", crate::scenes::user_message_menu),
    ("delete-session", |s| {
        let id = s.sessions[0].id;
        s.ask_delete(id);
    }),
    // Nothing proposed yet: the changes panel's empty state beside a new session.
    ("changes-empty", |s| {
        s.new_session();
    }),
    // The agent proposed edits to two files and a new one: each file and each block can be
    // accepted or rejected.
    ("changes", stage_changes),
    ("checks", crate::scenes::checks),
    ("command", |s| {
        scene_command(s);
    }),
    ("approval", scene_approval),
    ("approval-long", scene_approval_long),
    ("approval-apply", scene_approval_apply),
    // A tool from an MCP server asks too, worded for a call rather than a command.
    ("approval-mcp", scene_approval_mcp),
    // Reading a file of secrets asks first, like a command.
    ("approval-secret", |s| {
        let run = staged(s, "Why does the app say the API key is missing?");
        let call = ToolCall {
            id: ToolCallId("scene-approval-secret".into()),
            name: "read_file".into(),
            arguments: r#"{"path": ".env"}"#.into(),
        };
        apply(s, &[AgentEvent::ToolCallStarted { run, call: call.clone() }]);
        let what = "read `.env`
It may hold secrets (API keys, passwords): what it says would go to the model.";
        s.ask(crate::approvals::Asking { copy: false, run, call: call.id, tool: call.name, what: what.into() });
    }),
    ("approval-applying", scene_approval_applying),
    ("approval-copy", scene_approval_copy),
    ("approval-checks", crate::scenes::approval_checks),
    ("streaming", scene_streaming),
    ("change-failed", |s| {
        stage_changes(s);
        s.review.error = Some(
            "`src/net/backoff.rs` changed on disk after Krampsta proposed this edit, so it was not \
             written; reject it and ask again"
                .into(),
        );
    }),
    ("sidebar-hidden", |s| s.sidebar.toggle()),
    // Folded into its bar of icons, with three workspaces (one on screen) and an agent at work.
    ("rail", |s| {
        scene_projects(s);
        scene_running(s);
        let id = s.selected;
        s.agents.ran(id);
        s.sidebar.set_open(false);
    }),
    // Signed in and on a real provider: the list shows its groups, the simulated agent hidden.
    ("provider-picker", |s| {
        s.new_session();
        stage_accounts(s, true);
        stage_local(s, Models::Ready(vec!["qwen3:4b".into()]));
        s.engine.selection.model = Some("qwen3:4b".into());
        s.engine.open = Some(Picker::ComposerProvider);
    }),
    // ChatGPT takes a reasoning effort: its picker joins the others with the model's levels,
    // opened on "Extra high".
    ("effort-picker", |s| {
        s.new_session();
        stage_accounts(s, true);
        s.engine.selection = Selection { provider: "chatgpt".into(), model: Some("gpt-6.2-sol".into()) };
        s.engine.models.insert("chatgpt".into(), Models::Ready(vec!["gpt-6.2-sol".into()]));
        s.engine.efforts = scene_efforts();
        s.engine.effort = Some(Effort::new("xhigh"));
        s.engine.open = Some(Picker::ComposerEffort);
    }),
    // ChatGPT's plan limits beside the pickers: the 5-hour window easy, the weekly one warning.
    ("limits", |s| {
        s.new_session();
        stage_accounts(s, true);
        s.engine.selection = Selection { provider: "chatgpt".into(), model: Some("gpt-6.2-sol".into()) };
        s.engine.models.insert("chatgpt".into(), Models::Ready(vec!["gpt-6.2-sol".into()]));
        s.engine.efforts = scene_efforts();
        crate::scenes::limits(s);
    }),
    ("model-picker", |s| {
        stage_providers(s);
        stage_local(s, Models::Ready(vec!["gemma3:12b".into(), "llama3.2:3b".into(), "qwen3:4b".into()]));
        s.engine.selection.model = Some("qwen3:4b".into());
        s.engine.open = Some(Picker::ComposerModel);
    }),
    ("model-error", |s| {
        stage_providers(s);
        stage_local(
            s,
            Models::Failed("could not reach http://localhost:11434/v1/models: error sending request".into()),
        );
        s.engine.problem = Some("Choose a model for Ollama.".into());
        s.engine.open = Some(Picker::ComposerModel);
    }),
    ("projects", scene_projects),
    // rune renamed and coloured from its menu; krampsta's menu open on "Color".
    // A worktree open as its own workspace, and the question before removing it.
    ("remove-worktree", |s| {
        scene_projects(s);
        let folder: std::path::PathBuf = "/Users/you/code/krampsta.worktrees/feature-login".into();
        let info = crate::projects::ProjectInfo { root: folder.clone(), name: "feature-login".into() };
        s.parked.push(crate::workspaces::Workspace { project: Some(info), ..Default::default() });
        s.ask_remove_worktree(&folder);
    }),
    ("workspace-look", |s| {
        scene_projects(s);
        let rune = std::path::Path::new("/Users/you/code/rune");
        s.set_workspace_name(rune, "rune · scroll fixes");
        s.set_workspace_tone(rune, Some(crate::looks::Tone::Red));
        let root = crate::sample::project().root;
        s.open_menu(MenuTarget::Workspace(keys::root_hash(&root)), PointerPress { x: 150.0, y: 224.0 });
        if let Some(menu) = s.menu.as_mut() {
            menu.sub = true;
        }
    }),
    ("edit", scene_edit),
    // A message that carries a screenshot, and another attached to the draft.
    ("image", crate::images::scene),
    // Two sessions side by side: a finished conversation (active) and the welcome beside it.
    ("agents", crate::agents::scene),
    // The shortcut to the next waiting agent pressed twice: past the one asking for permission,
    // on the one whose turn it is to be answered.
    ("agents-jump", |s| {
        crate::agents::scene(s);
        for _ in 0..2 {
            s.agents.jumped = s.next_waiting();
        }
    }),
    ("agents-empty", |s| s.center = crate::center::Center::Agents),
    ("agents-map", crate::agent_map::scene),
    ("repo-map", crate::repo_map::scene),
    ("module-graph", crate::module_graph::scene),
    ("module-graph-no-path", crate::module_graph::scene_no_path),
    ("repo-map-activity", crate::repo_map::scene_activity),
    ("map-replay", crate::map_replay::scene),
    // The session's steps over the composer: its prompt, the calls, one failed.
    ("timeline", |s| {
        scene_tools(s);
        let id = s.selected;
        s.view_mut(id).timeline_open = true;
    }),
    ("split", |s| {
        scene_completed(s);
        s.toggle_split();
    }),
    // A first launch: no history yet, so one new, empty session and no examples.
    ("fresh", |s| {
        s.sessions.clear();
        s.new_session();
    }),
    ("cost", scene_cost),
    ("prices", scene_prices),
    ("usage", scene_usage),
    // Settings with an MCP server in each state: connected with its tools, connecting, failed, off.
    // The right panel's "Files" view: the project's tree, filtered by nothing, with proposed files marked.
    // A session's row turned into a field, being renamed.
    ("rename", crate::rename::scene),
    // The sidebar searching: only the sessions that mention the word show.
    ("search", crate::search::scene),
    // The command palette (Ctrl+K), a letter typed.
    ("palette", crate::palette::scene),
    // A reply's code block just copied: its button says so.
    ("code-copied", |s| {
        scene_completed(s);
        let reply = s
            .sessions
            .first()
            .and_then(|x| x.messages.iter().rev().find(|m| m.role == krampsta_core::MessageRole::Assistant));
        // Its first block, in the stretch of text that holds it (after the tool card).
        s.copied_code = reply.and_then(|m| {
            let parts = m.parts(m.content.len());
            let part = parts.iter().position(|p| matches!(p, krampsta_core::Part::Text(t) if t.contains("```")))?;
            Some(crate::components::code_copy::CodeBlock { message: m.id, part, block: 0 })
        });
    }),
    ("files", crate::files::scene),
    ("docs", crate::docs::scene),
    ("docs-open", crate::docs::scene_open),
    ("browser", crate::browser::scene),
    ("browser-empty", crate::browser::scene_empty),
    ("terminal", crate::terminal::scene),
    ("history", crate::history::scene),
    ("history-commit", crate::history::commit_scene),
    ("history-push", crate::git_actions::scene),
    ("mention", crate::mentions::scene),
    ("touched", crate::touched::scene),
    ("context", crate::context::scene),
    ("context-menu", crate::context::menu_scene),
    ("slash", crate::slash::scene),
    ("loaded-skills", crate::loaded_skills::scene),
    ("agent-skills", crate::loaded_skills::scene_card),
    ("skills", crate::skills::scene),
    ("skill-url", crate::skills::scene_url),
    ("skill-review", crate::skills::scene_review),
    ("machines", crate::machines::scene),
    ("machine-add", crate::machines::scene_add),
    ("machine-new-session", crate::new_remote::scene),
    ("remote-session", crate::machines::scene_session),
    ("remote-provider-picker", crate::machines::scene_session_picker),
    ("sessions", crate::palette::sessions_scene),
    ("plan-pill", crate::plan_pill::scene),
    ("steer", crate::scenes::steer),
    ("review-comments", crate::comments::scene),
    // The "Git" view: the example changes, written and not committed yet, and a binary file.
    ("git", crate::git::scene),
    ("git-branches-failed", crate::git::scene_branches_failed),
    ("shot-compare", crate::shot_compare::scene),
    ("shot-compare-differences", crate::shot_compare::scene_differences),
    ("worktree", crate::git::worktree_scene),
    ("commit", crate::commit::scene),
    ("mcp-servers", |s| {
        // Settings shows the providers too: the stills assign them, never the machine's own.
        stage_accounts(s, false);
        crate::servers::scene(s);
    }),
    // The form that adds a server, filled in, and a server waiting for the click that removes it.
    ("mcp-add", |s| {
        stage_accounts(s, false);
        crate::servers::scene_add(s);
    }),
    // No folder open: the row invites opening one.
    ("no-project", |s| {
        s.project = None;
        for x in &mut s.sessions {
            x.project = None;
        }
        s.opening_project = None;
    }),
    ("opening-project", |s| {
        s.project = Some(crate::sample::project());
        s.opening_project = Some("/Users/you/code/rune".into());
    }),
];

pub(crate) const SCENE_RUN: RunId = RunId(10_000);

/// A new session whose run has just started.
pub(crate) fn staged(s: &mut KrampstaApp, prompt: &str) -> RunId {
    s.new_session();
    if let Some(x) = s.sessions.first_mut() {
        // The scene's prompt is never blank and the session is new, so this can't fail.
        if x.submit(prompt, SCENE_RUN).is_ok() {
            x.apply(&AgentEvent::Started { run: SCENE_RUN });
        }
    }
    SCENE_RUN
}

pub(crate) fn apply(s: &mut KrampstaApp, events: &[AgentEvent]) {
    if let Some(x) = s.sessions.first_mut() {
        for e in events {
            x.apply(e);
        }
    }
}

fn tool(run: RunId) -> (AgentEvent, AgentEvent) {
    let id = ToolCallId("scene-call".into());
    let call = ToolCall { id: id.clone(), name: "list_files".into(), arguments: r#"{"path": "."}"#.into() };
    let result = ToolResult { call_id: id, output: "Cargo.toml\ncrates/".into(), is_error: false, image: None };
    (AgentEvent::ToolCallStarted { run, call }, AgentEvent::ToolCallFinished { run, result })
}

/// An `edit_file` call whose proposed change shows in its card, and in the changes panel.
fn scene_edit(s: &mut KrampstaApp) {
    let run = staged(s, "Add jitter to the retry backoff");
    let id = ToolCallId("scene-edit".into());
    let arguments = r#"{"path": "src/net/backoff.rs"}"#.into();
    let call = ToolCall { id: id.clone(), name: "edit_file".into(), arguments };
    let output = "Proposed a change to src/net/backoff.rs for review.".into();
    let result = ToolResult { call_id: id.clone(), output, is_error: false, image: None };
    let reply = "Each wait now spreads by ±20%, so clients that failed together retry apart.";
    apply(
        s,
        &[
            AgentEvent::ToolCallStarted { run, call },
            AgentEvent::ToolCallFinished { run, result },
            AgentEvent::TextDelta { run, text: reply.into() },
            AgentEvent::Completed { run },
        ],
    );
    if let Some(change) = crate::sample::changes().into_iter().next() {
        // What `pump` does with the call's `ChangeProposed`.
        s.card_diffs.insert(id, crate::changes::diff_of(&change));
        s.propose(change);
    }
}

fn scene_running(s: &mut KrampstaApp) {
    let run = staged(s, "Find where the configuration is loaded");
    let (started, _) = tool(run);
    apply(s, &[started, AgentEvent::TextDelta { run, text: "Looking through the workspace for".into() }]);
    // The text so far shows, as it would once paced out.
    s.catch_up();
}

/// One tool card of each kind while the run goes on: done and opened, failed, still running.
fn scene_tools(s: &mut KrampstaApp) {
    let run = staged(s, "Fix the failing checkout test");
    let call = |id: &str, name: &str, arguments: &str| ToolCall {
        id: ToolCallId(id.into()),
        name: name.into(),
        arguments: arguments.into(),
    };
    let result = |id: &str, output: &str, is_error: bool| ToolResult {
        call_id: ToolCallId(id.into()),
        output: output.into(),
        is_error,
        image: None,
    };
    let read = call("scene-read", "read_file", r#"{"path": "src/checkout.rs"}"#);
    // A silent command in the sandbox, and one that failed where the system couldn't confine it.
    let add = call("scene-add", "run_command", r#"{"command": "git add src/checkout.rs"}"#);
    let bash = call("scene-bash", "run_command", r#"{"command": "cargo test checkout"}"#);
    let search = call("scene-search", "search", r#"{"pattern": "fn total", "path": "src"}"#);
    let source = "pub fn total(items: &[Item]) -> u32 {\n    items.iter().map(|i| i.price).sum()\n}";
    let ending = krampsta_agent::command::ending;
    let silent = format!("\n\n{}", ending("exit code 0", Confinement::Full));
    let failed = format!("error: no `cargo` found in PATH\n\n{}", ending("exit code 127", Confinement::Unavailable));
    apply(
        s,
        &[
            AgentEvent::ToolCallStarted { run, call: read.clone() },
            AgentEvent::ToolCallFinished { run, result: result("scene-read", source, false) },
            AgentEvent::ToolCallStarted { run, call: add },
            AgentEvent::ToolCallFinished { run, result: result("scene-add", &silent, false) },
            AgentEvent::ToolCallStarted { run, call: bash },
            AgentEvent::ToolCallFinished { run, result: result("scene-bash", &failed, true) },
            AgentEvent::ToolCallStarted { run, call: search },
        ],
    );
    s.open_tools.insert(read.id);
}

/// A finished reply with its reasoning opened: a two-part summary, as OpenAI's models send it.
fn scene_reasoning(s: &mut KrampstaApp) {
    let run = staged(s, "Why does the retry loop give up early?");
    let thought = "**Reading the retry loop**\n\nThe loop stops when `attempt` reaches `max_attempts`, \
                   but `attempt` starts at 1, so it makes one try fewer than configured.\n\n\
                   **Checking the tests**\n\nNo test covers the last attempt, which is why it slipped through.";
    let reply = "It gives up one try early: `attempt` starts at **1**, so `attempt < max_attempts` stops \
                 a step too soon. Start it at 0, or compare with `<=`.";
    apply(
        s,
        &[
            AgentEvent::ReasoningDelta { run, text: thought.into() },
            AgentEvent::TextDelta { run, text: reply.into() },
            AgentEvent::Completed { run },
        ],
    );
    if let Some(id) = s.current().and_then(|x| x.messages.last()).map(|m| m.id) {
        s.open_reasoning.insert(id);
    }
}

/// Efforts as ChatGPT's catalog announces them for a model, with what each is for.
fn scene_efforts() -> Vec<EffortLevel> {
    [
        ("low", "Fast responses with lighter reasoning"),
        ("medium", "Balances speed and reasoning depth"),
        ("high", "Greater reasoning depth for complex problems"),
        ("xhigh", "Extra deep reasoning for the hardest problems"),
    ]
    .map(|(id, about)| EffortLevel { effort: Effort::new(id), description: Some(about.to_owned()) })
    .into()
}

/// Sessions from three projects: the open one first, another with two sessions, and a third
/// folded away.
fn scene_projects(s: &mut KrampstaApp) {
    let open = crate::sample::project();
    s.project = Some(open.clone());
    for x in &mut s.sessions {
        x.project = Some(open.root.clone());
    }
    let other = |s: &mut KrampstaApp, root: &str, title: &str, reply: &str| {
        let id = s.new_session();
        if let Some(x) = s.sessions.iter_mut().find(|x| x.id == id) {
            x.project = Some(root.into());
            x.title = title.into();
            x.push_message(MessageRole::User, title);
            x.push_message(MessageRole::Assistant, reply);
            x.status = AgentStatus::Completed;
        }
    };
    other(s, "/Users/you/code/rune", "Fade the scroll bar at rest", "The bar now fades after 800 ms.");
    other(s, "/Users/you/code/rugents", "Bump the theme crate", "Updated to the new revision.");
    other(s, "/Users/you/code/rune", "Why does the tab strip jitter?", "Its width rounds every frame.");
    // rune is open too, off screen, its agent at work.
    let rune = crate::projects::ProjectInfo { root: "/Users/you/code/rune".into(), name: "rune".into() };
    s.parked.push(crate::workspaces::Workspace { project: Some(rune), ..Default::default() });
    if let Some(x) = s.sessions.iter_mut().find(|x| x.title.starts_with("Why does")) {
        x.status = AgentStatus::Running;
    }
    s.collapsed_groups = std::iter::once(Some("/Users/you/code/rugents".into())).collect();
    // The first sample stays selected, as at launch.
    if let Some(first) = s.sessions.iter().find(|x| x.project.as_deref() == Some(open.root.as_path())).map(|x| x.id) {
        s.selected = first;
        s.focus_composer(first);
    }
    s.notice = None;
}

pub(crate) fn scene_completed(s: &mut KrampstaApp) {
    let run = staged(s, "Find where the configuration is loaded");
    let (started, finished) = tool(run);
    let reply = "Configuration is loaded in `crates/krampsta-app/src/main.rs`, which builds the engine \
                 and hands it to the UI:\n\n```rust\nlet engine = Arc::new(MockAgent::new(MockConfig::default()));\n\
                 rune::App::new(krampsta_ui::spec()).init(|| KrampstaApp::new(engine)).run();\n```\n\n\
                 Swap the engine there to use a real provider.";
    // Counted as a provider reports it, so the toolbar shows the session's tokens.
    let usage = AgentEvent::Usage { run, usage: Usage::new(12_480, 342) };
    apply(
        s,
        &[started, finished, AgentEvent::TextDelta { run, text: reply.into() }, usage, AgentEvent::Completed { run }],
    );
}

/// `completed`, run with a priced OpenAI model: the toolbar shows what it cost.
fn scene_cost(s: &mut KrampstaApp) {
    stage_saved_key(s);
    s.engine.selection = Selection { provider: "openai".into(), model: Some("gpt-5.1".into()) };
    s.engine.problem = None;
    s.engine.models.insert("openai".into(), Models::Ready(vec!["gpt-5.1".into(), "gpt-5.1-mini".into()]));
    s.prices.insert(("openai".into(), "gpt-5.1".into()), crate::costs::Price { input: 1.25, output: 10.0 });
    let run = staged(s, "Find where the configuration is loaded");
    if let Some(x) = s.sessions.iter_mut().find(|x| x.active_run() == Some(run)) {
        x.bill_to("openai", "gpt-5.1");
    }
    let reply = "It's loaded in `crates/krampsta-app/src/main.rs`, before the first frame.";
    let usage = AgentEvent::Usage { run, usage: Usage::new(182_480, 6_342) };
    apply(s, &[AgentEvent::TextDelta { run, text: reply.into() }, usage, AgentEvent::Completed { run }]);
}

/// Settings with two billed models: one priced, one not yet.
fn scene_prices(s: &mut KrampstaApp) {
    stage_saved_key(s);
    s.engine.selection = Selection { provider: "openai".into(), model: Some("gpt-5.1-mini".into()) };
    s.engine.problem = None;
    s.engine.models.insert("openai".into(), Models::Ready(vec!["gpt-5.1".into(), "gpt-5.1-mini".into()]));
    s.prices.insert(("openai".into(), "gpt-5.1".into()), crate::costs::Price { input: 1.25, output: 10.0 });
    s.open_settings();
}

/// Settings after a week of work in two projects and a session with no folder: the usage by
/// day and by project, with a priced model, one with no price yet and an account (free here).
fn scene_usage(s: &mut KrampstaApp) {
    use krampsta_core::{Day, Session, SessionId};
    stage_saved_key(s);
    s.engine.selection = Selection { provider: "openai".into(), model: Some("gpt-5.1".into()) };
    s.engine.problem = None;
    s.engine.models.insert("openai".into(), Models::Ready(vec!["gpt-5.1".into(), "gpt-5.1-mini".into()]));
    s.prices.insert(("openai".into(), "gpt-5.1".into()), crate::costs::Price { input: 1.25, output: 10.0 });
    let today = Day::from_ymd(2026, 12, 9);
    s.set_today(Some(today));
    // (days back, project, model, tokens in, tokens out)
    let runs = [
        (0, Some("krampsta"), Some("gpt-5.1"), 412_300, 18_240),
        (0, Some("rune"), Some("gpt-5.1-mini"), 96_120, 4_310),
        (1, Some("krampsta"), Some("gpt-5.1"), 288_900, 12_005),
        (1, None, None, 14_200, 1_880),
        (2, Some("rune"), Some("gpt-5.1"), 151_400, 7_920),
        (4, Some("krampsta"), Some("gpt-5.1"), 530_750, 26_400),
        (5, Some("krampsta"), None, 62_000, 3_100),
        (6, Some("rune"), Some("gpt-5.1"), 75_300, 2_950),
        (40, Some("krampsta"), Some("gpt-5.1"), 1_200_000, 48_000),
    ];
    let base = s.sessions.iter().map(|x| x.id.0).max().unwrap_or(0) + 1;
    for (i, (back, project, model, input, output)) in (0u64..).zip(runs) {
        let mut x = Session::with_title(SessionId(base + i), "Earlier work");
        x.project = project.map(|p| std::path::PathBuf::from(format!("/code/{p}")));
        let run = RunId(base + i);
        if x.submit("Keep going", run).is_ok() {
            if let Some(m) = model {
                x.bill_to("openai", m);
            }
            x.date_run(today.plus(-back));
            x.apply(&AgentEvent::Usage { run, usage: Usage::new(input, output) });
            x.apply(&AgentEvent::Completed { run });
        }
        s.sessions.push(x);
    }
    s.open_settings();
}

fn scene_failed(s: &mut KrampstaApp) {
    let run = staged(s, "/fail deploy to production");
    apply(
        s,
        &[AgentEvent::Failed { run, error: "provider error: simulated failure (you asked for it with /fail)".into() }],
    );
}

/// The providers of an environment without keys and signed in to no account, whatever the
/// real environment and keychain hold, so the snapshot is the same on every machine.
fn stage_providers(s: &mut KrampstaApp) {
    s.new_session();
    stage_accounts(s, false);
}

/// [`stage_providers`]'s list, with the ChatGPT and Copilot accounts signed in or not.
fn stage_accounts(s: &mut KrampstaApp, signed_in: bool) {
    let provider = |id: &str, label: &str, missing: Option<&str>, kind: ProviderKind| Provider {
        id: id.into(),
        label: label.into(),
        default_model: None,
        missing: missing.map(str::to_owned),
        kind,
        reasoning_effort: false,
        images: false,
        api_key: None,
    };
    let local = |id: &str, label: &str| provider(id, label, None, ProviderKind::Local);
    let account = |id: &str, label: &str, user: &str| {
        let state = if signed_in { Account::SignedIn { user: user.into() } } else { Account::SignedOut };
        let missing = (!signed_in).then_some("needs signing in (Settings › Accounts)");
        // As in the real catalog, ChatGPT runs take a reasoning effort.
        Provider { reasoning_effort: id == "chatgpt", ..provider(id, label, missing, ProviderKind::Account(state)) }
    };
    s.engine.providers = vec![
        Provider {
            api_key: Some(KeySource::Missing),
            ..provider("openai", "OpenAI", Some(OPENAI_KEY_HINT), ProviderKind::Cloud)
        },
        Provider {
            api_key: Some(KeySource::Environment("ANTHROPIC_API_KEY".into())),
            reasoning_effort: true,
            images: true,
            ..provider("anthropic", "Anthropic", None, ProviderKind::Cloud)
        },
        account("chatgpt", "ChatGPT", "me@example.com"),
        account("copilot", "GitHub Copilot", "octocat"),
        local("llamacpp", "llama.cpp"),
        local("ollama", "Ollama"),
        local("lmstudio", "LM Studio"),
        MockCatalog::provider(),
    ];
}

/// What the real catalog says while OpenAI has no key.
const OPENAI_KEY_HINT: &str = "needs an API key (Settings › API keys, or OPENAI_API_KEY)";

/// [`stage_accounts`]'s list with an OpenAI key saved in the app.
fn stage_saved_key(s: &mut KrampstaApp) {
    stage_accounts(s, false);
    if let Some(openai) = s.engine.providers.iter_mut().find(|p| p.id == "openai") {
        openai.api_key = Some(KeySource::Saved);
        openai.missing = None;
    }
}

/// Ollama selected, its model list in `models`.
fn stage_local(s: &mut KrampstaApp, models: Models) {
    s.engine.selection = Selection { provider: "ollama".into(), model: None };
    s.engine.models.insert("ollama".into(), models);
}

/// A new session beside the sample proposals, as the agent's edits arrive.
fn stage_changes(s: &mut KrampstaApp) {
    s.new_session();
    for change in crate::sample::changes() {
        s.propose(change);
    }
}

/// A command running, its last lines showing as they come.
fn scene_command(s: &mut KrampstaApp) -> ToolCall {
    let run = staged(s, "Run the tests");
    let call = ToolCall {
        id: ToolCallId("scene-command".into()),
        name: "run_command".into(),
        arguments: r#"{"command": "cargo test --workspace"}"#.into(),
    };
    let output = "   Compiling krampsta-core v0.1.0\n   Compiling krampsta-agent v0.1.0\n   Compiling krampsta-tools v0.1.0\n\
                  \x20   Finished `test` profile in 14.2s\n     Running unittests src/lib.rs\n\nrunning 25 tests\n\
                  test policy::tests::rules_allow_plain_commands_and_ask_about_the_rest ... ok\n";
    apply(
        s,
        &[
            AgentEvent::ToolCallStarted { run, call: call.clone() },
            AgentEvent::ToolOutputDelta { run, call: call.id.clone(), text: output.into() },
        ],
    );
    call
}

/// A command waiting for the user: the dialog over the call's card.
fn scene_approval(s: &mut KrampstaApp) {
    let run = staged(s, "Clean the build and run the tests");
    let call = ToolCall {
        id: ToolCallId("scene-approval".into()),
        name: "run_command".into(),
        arguments: r#"{"command": "cargo clean && cargo test --workspace"}"#.into(),
    };
    apply(s, &[AgentEvent::ToolCallStarted { run, call: call.clone() }]);
    s.ask(crate::approvals::Asking {
        copy: false,
        run,
        call: call.id,
        tool: call.name,
        what: "cargo clean && cargo test --workspace".into(),
    });
}

fn scene_approval_mcp(s: &mut KrampstaApp) {
    let run = staged(s, "Open an issue for the flaky retry test");
    let arguments = r#"{"repo": "you/krampsta", "title": "Retry test fails one run in twenty"}"#;
    let call = ToolCall {
        id: ToolCallId("scene-approval-mcp".into()),
        name: "mcp__github__create_issue".into(),
        arguments: arguments.into(),
    };
    apply(s, &[AgentEvent::ToolCallStarted { run, call: call.clone() }]);
    // As `ToolSet::check` words it: the tool, its server and the arguments, pretty.
    let what = "create_issue on the MCP server `github`
{
  \"repo\": \"you/krampsta\",
  \"title\": \"Retry test fails one run in twenty\"
}";
    s.ask(crate::approvals::Asking { copy: false, run, call: call.id, tool: call.name, what: what.into() });
}

fn scene_approval_apply(s: &mut KrampstaApp) {
    scene_approval(s);
    s.propose(krampsta_core::FileChange {
        path: "README.md".into(),
        before: Some("# Example project\n".into()),
        after: "# Example project\n\nRun `cargo test` to validate changes.\n".into(),
    });
}

/// A command that checks the proposed changes in a temporary copy (`pending: true`): the dialog
/// says where it runs, and has nothing to apply first.
fn scene_approval_copy(s: &mut KrampstaApp) {
    let run = staged(s, "Check the README change before I apply it");
    let call = ToolCall {
        id: ToolCallId("scene-approval-copy".into()),
        name: "run_command".into(),
        arguments: r#"{"command": "cargo test --workspace", "pending": true}"#.into(),
    };
    apply(s, &[AgentEvent::ToolCallStarted { run, call: call.clone() }]);
    s.propose(krampsta_core::FileChange {
        path: "README.md".into(),
        before: Some("# Example project\n".into()),
        after: "# Example project\n\nRun `cargo test` to validate changes.\n".into(),
    });
    let session = s.selected;
    let copy = s.session(session).is_some_and(|x| crate::approvals::runs_in_copy(x, &call.id));
    let what = "cargo test --workspace (pending edits)".into();
    s.ask(crate::approvals::Asking { copy, run, call: call.id, tool: call.name, what });
}

fn scene_approval_applying(s: &mut KrampstaApp) {
    scene_approval_apply(s);
    s.stage_applying_scene();
}

/// A reply that has just arrived in one burst, not yet shown: the pacer lets it out over the
/// next frames (`--frames`/`--strip` show how it comes out).
fn scene_streaming(s: &mut KrampstaApp) {
    let run = staged(s, "Explain how a run streams into the transcript");
    let reply = "A run streams its reply as events. The engine emits text deltas through its context, \
                 the host sends them down a channel and wakes the window, and `poll` folds them into the \
                 session. The view then shows the reply at a steady pace instead of in the bursts the \
                 provider sends, a whole word at a time, each fading in as it comes out.";
    apply(s, &[AgentEvent::TextDelta { run, text: reply.into() }]);
}

/// A command that is a whole script: it scrolls inside the dialog, the buttons stay on screen.
fn scene_approval_long(s: &mut KrampstaApp) {
    let run = staged(s, "Rename the helper everywhere");
    let what: String =
        (1..=80).map(|n| format!("edit('src/file{n}.rs', lambda s: s.replace('old_name', 'new_name'))\n")).collect();
    let call = ToolCall {
        id: ToolCallId("scene-approval-long".into()),
        name: "run_command".into(),
        arguments: serde_json::json!({ "command": what }).to_string(),
    };
    apply(s, &[AgentEvent::ToolCallStarted { run, call: call.clone() }]);
    s.ask(crate::approvals::Asking { copy: false, run, call: call.id, tool: call.name, what });
}
