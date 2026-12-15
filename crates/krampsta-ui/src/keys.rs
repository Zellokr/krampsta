//! Stable element keys, for tests, headless scripts and `--tree` inspection.
//!
//! rune-kit keys parts of its components with short names (`label`, `input`, `scroll`, …),
//! and keys share one namespace, so every Krampsta key carries a recognisable prefix.

pub const NEW_SESSION: &str = "krampsta-new-session";
/// The project folder row; pressing it opens the folder dialog.
pub const PROJECT: &str = "krampsta-project";
pub const SETTINGS: &str = "krampsta-settings";
pub const BRAND: &str = "krampsta-brand";
pub const TRANSCRIPT: &str = "krampsta-transcript";
pub const TRANSCRIPT_SCROLL: &str = "krampsta-transcript-scroll";
pub const EMPTY_STATE: &str = "krampsta-empty-state";
pub const COMPOSER: &str = "krampsta-composer";
/// The rewind confirmation and its buttons.
pub const REWIND: &str = "krampsta-rewind";
pub const REWIND_CONFIRM: &str = "krampsta-rewind-confirm";
pub const REWIND_CANCEL: &str = "krampsta-rewind-cancel";
/// The composer's yolo-mode switch.
pub const COMPOSER_YOLO: &str = "krampsta-composer-yolo";
pub const COMPOSER_HINT: &str = "krampsta-composer-hint";
/// The composer's +, which picks files to attach.
pub const COMPOSER_ATTACH: &str = "krampsta-composer-attach";
pub const SEND: &str = "krampsta-send";
pub const STOP: &str = "krampsta-stop";
pub const STATUS: &str = "krampsta-agent-status";
/// The session's token count in the toolbar.
pub const USAGE: &str = "krampsta-usage";
/// The usage lists in settings (`views/usage.rs`).
pub const USAGE_BY_DAY: &str = "krampsta-usage-by-day";
pub const USAGE_BY_PROJECT: &str = "krampsta-usage-by-project";
/// The card listing the keys after the leader (`views/leader.rs`).
pub const LEADER_HINT: &str = "krampsta-leader-hint";
pub const RUN_ERROR: &str = "krampsta-run-error";
/// The shimmering "working" lines: before the reply starts, and while it has no text yet.
pub const STARTING: &str = "krampsta-starting";
pub const WORKING: &str = "krampsta-working";
pub const CHANGES_TOGGLE: &str = "krampsta-changes-toggle";
pub const CHANGES: &str = "krampsta-changes";
pub const CHANGES_EMPTY: &str = "krampsta-changes-empty";
pub const SETTINGS_PAGE: &str = "krampsta-settings-page";
pub const SETTINGS_SCROLL: &str = "krampsta-settings-scroll";
pub const SETTINGS_BACK: &str = "krampsta-settings-back";
pub const SETTING_DARK: &str = "krampsta-setting-dark";
/// Settings › Conversation width (Reading / Full).
pub const SETTING_CHAT_WIDTH: &str = "krampsta-setting-chat-width";
pub const SETTING_SOUNDS: &str = "krampsta-setting-sounds";
pub const SETTING_CHANGES: &str = "krampsta-setting-changes";

pub fn session(id: krampsta_core::SessionId) -> String {
    format!("krampsta-session-{id}")
}

/// One session's conversation (its transcript and composer): keyed by session, so each one it
/// shows gets its own scroll, which opens on the latest messages.
pub fn conversation(id: krampsta_core::SessionId) -> String {
    format!("krampsta-conversation-{id}")
}

/// The round button over the transcript that, read far up, goes back to the latest messages.
pub const JUMP_TO_LATEST: &str = "krampsta-jump-to-latest";

pub fn message(id: krampsta_core::MessageId) -> String {
    format!("krampsta-message-{id}")
}

/// A tool card's header (the button that opens and closes it).
pub fn tool(id: &krampsta_core::ToolCallId) -> String {
    format!("krampsta-tool-{id}")
}

/// A running call's live output (a command's last lines).
/// The change a call proposed, shown in its card.
/// A user message's image `index` (from 0).
pub fn message_image(id: krampsta_core::MessageId, index: usize) -> String {
    format!("krampsta-message-image-{id}-{index}")
}

/// The draft's image `index` (from 0), and its remove button.
pub fn composer_image(index: usize) -> String {
    format!("krampsta-composer-image-{index}")
}

pub fn composer_image_remove(index: usize) -> String {
    format!("krampsta-composer-image-remove-{index}")
}

pub fn tool_diff(id: &krampsta_core::ToolCallId) -> String {
    format!("krampsta-tool-diff-{id}")
}

/// The card of the call a message's run is still writing.
pub fn tool_writing(id: krampsta_core::MessageId) -> String {
    format!("krampsta-tool-writing-{id}")
}

pub fn tool_live(id: &krampsta_core::ToolCallId) -> String {
    format!("krampsta-tool-live-{id}")
}

/// How a finished command's card says it ran: in the sandbox, without it, and with no output.
pub fn tool_ran(id: &krampsta_core::ToolCallId) -> String {
    format!("krampsta-tool-ran-{id}")
}

/// The messages queued above the composer while the agent runs; each one and its remove button,
/// by position.
pub const COMPOSER_QUEUE: &str = "krampsta-composer-queue";
pub fn queued(index: usize) -> String {
    format!("krampsta-composer-queued-{index}")
}
pub fn queued_remove(index: usize) -> String {
    format!("krampsta-composer-queued-remove-{index}")
}
/// The button that sends queued message `index` to the agent now (`queue.rs`).
pub fn queued_steer(index: usize) -> String {
    format!("krampsta-composer-queued-steer-{index}")
}
/// A message sent to the agent that it hasn't read yet, over the composer.
pub fn steering(index: usize) -> String {
    format!("krampsta-composer-steering-{index}")
}

/// The dialog that asks to allow a command (rune-kit keys its panel `<key>-dialog`), and its
/// buttons.
pub const APPROVAL: &str = "krampsta-approval";
pub const APPROVAL_COMMAND: &str = "krampsta-approval-command";
pub const APPROVAL_DENY: &str = "krampsta-approval-deny";
pub const APPROVAL_ONCE: &str = "krampsta-approval-once";
pub const APPROVAL_ALWAYS: &str = "krampsta-approval-always";
pub const APPROVAL_APPLY_AND_VALIDATE: &str = "krampsta-approval-apply-and-validate";
pub const QUESTION: &str = "krampsta-question";
pub const QUESTION_TEXT: &str = "krampsta-question-text";
pub const QUESTION_FIELD: &str = "krampsta-question-field";
pub const QUESTION_SKIP: &str = "krampsta-question-skip";
pub const QUESTION_SEND: &str = "krampsta-question-send";

/// The question dialog's `i`th option.
/// An `ask_user` call's card body: its question and answer.
pub fn question_card(call: &krampsta_core::ToolCallId) -> String {
    format!("krampsta-question-card-{call}")
}

pub fn question_option(i: usize) -> String {
    format!("krampsta-question-option-{i}")
}

/// Provider and model pickers. rune-kit keys a select's trigger `<key>-trigger` and its
/// options `option<i>` inside `<key>-content`.
pub const COMPOSER_PROVIDER: &str = "krampsta-composer-provider";
pub const COMPOSER_MODEL: &str = "krampsta-composer-model";
pub const SETTINGS_PROVIDER: &str = "krampsta-settings-provider";
pub const SETTINGS_MODEL: &str = "krampsta-settings-model";
pub const COMPOSER_EFFORT: &str = "krampsta-composer-effort";
pub const SETTINGS_EFFORT: &str = "krampsta-settings-effort";

/// The sign-in dialog and its parts.
pub const SIGN_IN: &str = "krampsta-sign-in";
pub const SIGN_IN_CODE: &str = "krampsta-sign-in-code";
pub const SIGN_IN_OPEN: &str = "krampsta-sign-in-open";
pub const SIGN_IN_RETRY: &str = "krampsta-sign-in-retry";

/// The sign-in (or sign-out) button of an account provider in settings.
pub fn account(provider: &str) -> String {
    format!("krampsta-account-{provider}")
}

/// A provider's API key field in settings, and its Save and Remove buttons.
pub fn api_key(provider: &str) -> String {
    format!("krampsta-api-key-{provider}")
}

pub fn api_key_save(provider: &str) -> String {
    format!("krampsta-api-key-save-{provider}")
}

pub fn api_key_remove(provider: &str) -> String {
    format!("krampsta-api-key-remove-{provider}")
}

/// The changes panel's actions: a whole file's (in its header), a block's (under it), and why a
/// write failed.
pub fn change_accept(file: usize) -> String {
    format!("krampsta-change-accept-{file}")
}

pub fn change_reject(file: usize) -> String {
    format!("krampsta-change-reject-{file}")
}

pub fn block_accept(file: usize, block: usize) -> String {
    format!("krampsta-block-accept-{file}-{block}")
}

pub fn block_reject(file: usize, block: usize) -> String {
    format!("krampsta-block-reject-{file}-{block}")
}

pub const CHANGES_ERROR: &str = "krampsta-changes-error";

/// A session row's context menu; rune-kit keys its items `<key>-item<i>`.
pub fn session_menu(id: krampsta_core::SessionId) -> String {
    format!("krampsta-session-menu-{id}")
}

/// A message's context menu.
pub fn message_menu(id: krampsta_core::MessageId) -> String {
    format!("krampsta-message-menu-{id}")
}

/// The dialog that confirms deleting a session (rune-kit keys its panel `<key>-dialog`), and its
/// buttons.
pub const DELETE_SESSION: &str = "krampsta-delete-session";
pub const DELETE_SESSION_CONFIRM: &str = "krampsta-delete-session-confirm";
pub const DELETE_SESSION_CANCEL: &str = "krampsta-delete-session-cancel";

/// A message's reasoning header (the button that opens and closes it).
/// The button that unfolds a long message of the user's (old.rs).
pub fn message_fold(id: krampsta_core::MessageId) -> String {
    format!("krampsta-message-fold-{id}")
}

pub fn reasoning(id: krampsta_core::MessageId) -> String {
    format!("krampsta-reasoning-{id}")
}

/// The steps of a plan the agent keeps (`update_plan`), in its call's card.
pub fn plan(call: &krampsta_core::ToolCallId) -> String {
    format!("krampsta-plan-{call}")
}

/// The steps of a `run_checks` card.
pub fn checks(call: &krampsta_core::ToolCallId) -> String {
    format!("krampsta-checks-{call}")
}

/// Where a `run_checks` card's steps came from (its plan, or detection).
pub fn checks_plan(call: &krampsta_core::ToolCallId) -> String {
    format!("krampsta-checks-plan-{call}")
}

/// Step `index` of a `run_checks` card, with its diagnostics.
pub fn check_step(call: &krampsta_core::ToolCallId, index: usize) -> String {
    format!("krampsta-checks-{call}-{index}")
}

/// The header of a summary of earlier messages, which opens it.
pub fn summary(id: krampsta_core::MessageId) -> String {
    format!("krampsta-summary-{id}")
}

/// A project's group of sessions in the sidebar (None: "No project"). Keyed by the folder's
/// whole path, so two projects with the same name never share a key.
pub fn project_group(root: Option<&std::path::Path>) -> String {
    match root {
        Some(root) => format!("krampsta-group-{:016x}", root_hash(root)),
        None => "krampsta-group-none".to_owned(),
    }
}

/// A folder's path as a number, stable for the run: keys and menus name a workspace by it.
pub fn root_hash(root: &std::path::Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    root.hash(&mut hasher);
    hasher.finish()
}

/// A project's row in the sidebar: a press puts its workspace on screen, opening it if needed.
pub fn workspace_row(root: Option<&std::path::Path>) -> String {
    format!("{}-row", project_group(root))
}

/// The chevron that folds a project's sessions away.
pub fn workspace_fold(root: Option<&std::path::Path>) -> String {
    format!("{}-fold", project_group(root))
}

/// The "+" on an open workspace's row: a new session there.
pub fn workspace_new(root: Option<&std::path::Path>) -> String {
    format!("{}-new", project_group(root))
}

/// An open workspace's context menu.
pub fn workspace_menu(root: &std::path::Path) -> String {
    format!("{}-menu", project_group(Some(root)))
}

/// The "Workspaces" heading over the projects in the sidebar.
pub const WORKSPACES: &str = "krampsta-workspaces";

/// A billed model's price field in settings; `side` is "input" or "output".
pub fn price(provider: &str, model: &str, side: &str) -> String {
    format!("krampsta-price-{provider}-{model}-{side}")
}

/// The strip of open sessions above the conversation.
pub const TABS: &str = "krampsta-tabs";

/// A session's id in the tab strip; rune-kit keys the tab itself `t-<this>`.
pub fn tab(id: krampsta_core::SessionId) -> String {
    format!("krampsta-tab-{}", id.0)
}

/// The session a tab id ([`tab`]) names.
pub fn tab_session(tab: &str) -> Option<krampsta_core::SessionId> {
    tab.strip_prefix("krampsta-tab-")?.parse().ok().map(krampsta_core::SessionId)
}

/// The two conversation panes side by side, and each pane (0 left, 1 right). The left (or only)
/// pane's parts keep their usual keys; a path reaches the right one's (`krampsta-pane-1/…`).
pub const PANES: &str = "krampsta-panes";
pub fn pane(index: usize) -> String {
    format!("krampsta-pane-{index}")
}
pub fn pane_header(index: usize) -> String {
    format!("krampsta-pane-{index}-header")
}
pub fn pane_close(index: usize) -> String {
    format!("krampsta-pane-{index}-close")
}
/// The toolbar button that opens or closes the split.
pub const SPLIT_TOGGLE: &str = "krampsta-split-toggle";

/// The MCP servers in Settings: one card each, its state, and the card shown when there are none.
pub const MCP_SERVERS_EMPTY: &str = "krampsta-mcp-servers-empty";

pub fn mcp_server(name: &str) -> String {
    format!("krampsta-mcp-server-{name}")
}

pub fn mcp_server_state(name: &str) -> String {
    format!("krampsta-mcp-server-state-{name}")
}

/// A server's switch, its Remove button and the second click that confirms it.
pub fn mcp_server_toggle(name: &str) -> String {
    format!("krampsta-mcp-server-toggle-{name}")
}

pub fn mcp_server_remove(name: &str) -> String {
    format!("krampsta-mcp-server-remove-{name}")
}

pub fn mcp_server_remove_confirm(name: &str) -> String {
    format!("krampsta-mcp-server-remove-confirm-{name}")
}

/// The "Add a server" button and the form it opens.
pub const MCP_ADD_OPEN: &str = "krampsta-mcp-add-open";
pub const MCP_ADD_FORM: &str = "krampsta-mcp-add-form";
pub const MCP_ADD_KIND: &str = "krampsta-mcp-add-kind";
pub const MCP_ADD_NAME: &str = "krampsta-mcp-add-name";
pub const MCP_ADD_TARGET: &str = "krampsta-mcp-add-target";
pub const MCP_ADD_EXTRA: &str = "krampsta-mcp-add-extra";
pub const MCP_ADD_SAVE: &str = "krampsta-mcp-add-save";
pub const MCP_ADD_ERROR: &str = "krampsta-mcp-add-error";

/// The right panel's switch between "Changes" and "Files", and the "Files" view.
pub const INSPECTOR_TABS: &str = "krampsta-inspector-tabs";
pub const FILES_TREE: &str = "krampsta-files-tree";
pub const FILES_FILTER: &str = "krampsta-files-filter";
pub const FILES_REFRESH: &str = "krampsta-files-refresh";
pub const FILES_EMPTY: &str = "krampsta-files-empty";

/// The "Git" view: the diff, its refresh button, the empty or failed state, the skipped files.
pub const GIT_DIFF: &str = "krampsta-git-diff";
pub const GIT_REFRESH: &str = "krampsta-git-refresh";
/// The switch between the uncommitted changes and the history.
pub const GIT_TABS: &str = "krampsta-git-tabs";

/// The "Git" view's history (`views/history.rs`): the list, a commit's row, an opened commit.
pub const HISTORY_LIST: &str = "krampsta-history-list";
pub const HISTORY_EMPTY: &str = "krampsta-history-empty";
pub const HISTORY_BACK: &str = "krampsta-history-back";
pub const HISTORY_DIFF: &str = "krampsta-history-diff";
/// The history's actions (`git_actions.rs`): the bar's, the opened commit's, the line they leave.
pub const HISTORY_FETCH: &str = "krampsta-history-fetch";
pub const HISTORY_PULL: &str = "krampsta-history-pull";
pub const HISTORY_PUSH: &str = "krampsta-history-push";
pub const HISTORY_CHECKOUT: &str = "krampsta-history-checkout";
pub const HISTORY_CHERRY_PICK: &str = "krampsta-history-cherry-pick";
pub const HISTORY_REVERT: &str = "krampsta-history-revert";
pub const HISTORY_SAID: &str = "krampsta-history-said";
/// The confirmation before a Git action.
pub const GIT_ACTION: &str = "krampsta-git-action";
pub const GIT_ACTION_CONFIRM: &str = "krampsta-git-action-confirm";
pub const GIT_ACTION_CANCEL: &str = "krampsta-git-action-cancel";

pub fn history_commit(index: usize) -> String {
    format!("krampsta-history-commit-{index}")
}
/// The branch bar over the Git view (`views/git.rs`, `branches.rs`).
pub const GIT_BRANCH: &str = "krampsta-git-branch";
/// Why the branches can't be read, in place of the picker, and "Retry".
pub const GIT_BRANCHES_FAILED: &str = "krampsta-git-branches-failed";
pub const GIT_BRANCHES_RETRY: &str = "krampsta-git-branches-retry";
pub const GIT_WORKTREE: &str = "krampsta-git-worktree";
pub const GIT_WORKTREE_NAME: &str = "krampsta-git-worktree-name";
pub const GIT_WORKTREE_CREATE: &str = "krampsta-git-worktree-create";
pub const GIT_EMPTY: &str = "krampsta-git-empty";
pub const GIT_SKIPPED: &str = "krampsta-git-skipped";

/// "Compare" beside an image that changed in the Git panel, by its place among the skipped files.
pub fn git_compare(index: usize) -> String {
    format!("krampsta-git-compare-{index}")
}

pub const COMPARE: &str = "krampsta-compare";
pub const COMPARE_AREA: &str = "krampsta-compare-area";
pub const COMPARE_SUMMARY: &str = "krampsta-compare-summary";
pub const COMPARE_MODE: &str = "krampsta-compare-mode";
pub const COMPARE_SPLIT: &str = "krampsta-compare-split";
pub const COMPARE_SLIDER_VIEW: &str = "krampsta-compare-slider-view";
pub const COMPARE_DIFFERENCES: &str = "krampsta-compare-differences";

/// The sidebar's session search, and the line it shows when nothing matches.
pub const SESSION_SEARCH: &str = "krampsta-session-search";
pub const SESSION_SEARCH_EMPTY: &str = "krampsta-session-search-empty";

/// The command palette: its dialog, field, rows and the line shown when nothing matches.
pub const PALETTE: &str = "krampsta-palette";
pub const PALETTE_INPUT: &str = "krampsta-palette-input";
pub const PALETTE_EMPTY: &str = "krampsta-palette-empty";
pub const PALETTE_LIST: &str = "krampsta-palette-list";

pub fn palette_item(index: usize) -> String {
    format!("krampsta-palette-item-{index}")
}

/// A code block's Copy button, in a message.
pub fn code_copy(block: crate::components::code_copy::CodeBlock) -> String {
    format!("krampsta-code-copy-{}-{}-{}", block.message, block.part, block.block)
}

/// A stretch of a reply's text, between its tool calls (`Message::parts`).
pub fn message_part(id: krampsta_core::MessageId, part: usize) -> String {
    format!("krampsta-message-{id}-part-{part}")
}

/// A reply's header (the agent's name over it).
pub fn message_header(id: krampsta_core::MessageId) -> String {
    format!("krampsta-message-{id}-header")
}

/// A reply's reasoning block: its header ([`reasoning`]) and, when open, the text.
pub fn reasoning_block(id: krampsta_core::MessageId) -> String {
    format!("krampsta-reasoning-{id}-block")
}

/// The diagram viewer: its dialog, the zoom-and-pan canvas and the line under it.
pub const DIAGRAM: &str = "krampsta-diagram";
pub const DIAGRAM_CANVAS: &str = "krampsta-diagram-canvas";
pub const DIAGRAM_HINT: &str = "krampsta-diagram-hint";

/// The button on a reply's diagram that opens it in the viewer: its message, the stretch of
/// text that holds it and its place among that stretch's fenced blocks.
pub fn diagram_open(message: krampsta_core::MessageId, part: usize, block: usize) -> String {
    format!("krampsta-diagram-open-{message}-{part}-{block}")
}

/// A reply's diagram itself, which a press opens in the viewer too.
pub fn diagram_card(message: krampsta_core::MessageId, part: usize, block: usize) -> String {
    format!("krampsta-diagram-card-{message}-{part}-{block}")
}

/// The zoom-in button of a reply's diagram.
pub fn diagram_zoom_in(message: krampsta_core::MessageId, part: usize, block: usize) -> String {
    format!("krampsta-diagram-zoom-in-{message}-{part}-{block}")
}

/// The zoom-out button of a reply's diagram.
pub fn diagram_zoom_out(message: krampsta_core::MessageId, part: usize, block: usize) -> String {
    format!("krampsta-diagram-zoom-out-{message}-{part}-{block}")
}

/// A long paste folded into a chip over the composer: pressing it unfolds it.
pub fn composer_paste(index: usize) -> String {
    format!("krampsta-composer-paste-{index}")
}

/// The × that drops a folded paste.
pub fn composer_paste_remove(index: usize) -> String {
    format!("krampsta-composer-paste-remove-{index}")
}

/// A session's whole composer (switches, field and hint): the `@` list hangs above it (`mentions.rs`).
pub fn composer_field(id: krampsta_core::SessionId) -> String {
    format!("krampsta-composer-field-{}", id.0)
}

/// The list of files an `@` in the composer offers, and its rows.
pub const MENTIONS: &str = "krampsta-mentions";
pub fn mention(index: usize) -> String {
    format!("krampsta-mention-{index}")
}

/// The commit box over the Git view's diff (`commit.rs`): the message, the button that has the
/// agent write it, Commit, and the line naming the commit just made.
pub const GIT_COMMIT_MESSAGE: &str = "krampsta-git-commit-message";
pub const GIT_COMMIT_WRITE: &str = "krampsta-git-commit-write";
pub const GIT_COMMIT: &str = "krampsta-git-commit";
pub const GIT_COMMIT_DONE: &str = "krampsta-git-commit-done";

/// The confirmation for removing a worktree, its switch for the branch, and its buttons.
pub const REMOVE_WORKTREE: &str = "krampsta-remove-worktree";
pub const REMOVE_WORKTREE_BRANCH: &str = "krampsta-remove-worktree-branch";
pub const REMOVE_WORKTREE_CONFIRM: &str = "krampsta-remove-worktree-confirm";
pub const REMOVE_WORKTREE_CANCEL: &str = "krampsta-remove-worktree-cancel";

/// The files the session changed, over its composer (`touched.rs`): the line that folds them and
/// each file's row.
pub const TOUCHED: &str = "krampsta-touched";
pub const TOUCHED_TOGGLE: &str = "krampsta-touched-toggle";
pub fn touched_file(index: usize) -> String {
    format!("krampsta-touched-{index}")
}

/// Comments on the changes under review (`comments.rs`): the bar that sends them, the box being
/// written with its buttons, and each saved one with its delete button.
pub const COMMENTS_BAR: &str = "krampsta-comments-bar";
pub const COMMENTS_SEND: &str = "krampsta-comments-send";
pub const COMMENT_DRAFT: &str = "krampsta-comment-draft";
pub const COMMENT_SAVE: &str = "krampsta-comment-save";
pub const COMMENT_CANCEL: &str = "krampsta-comment-cancel";
pub fn comment(index: usize) -> String {
    format!("krampsta-comment-{index}")
}
pub fn comment_delete(index: usize) -> String {
    format!("krampsta-comment-delete-{index}")
}

/// The ring beside the composer with how much of the context the conversation takes
/// (`context.rs`); pressing it sums the conversation up.
pub const CONTEXT: &str = "krampsta-context";
/// The menu the context chip opens, and its button that sums the conversation up now.
pub const CONTEXT_MENU: &str = "krampsta-context-menu";
pub const CONTEXT_COMPACT: &str = "krampsta-context-compact";
/// The plan's usage limits beside the model picker: one text per window (`limits.rs`).
pub const LIMITS: &str = "krampsta-limits";

/// The `/` list over the composer (`slash.rs`), and each of its rows.
pub const SLASH: &str = "krampsta-slash";
pub fn slash_item(index: usize) -> String {
    format!("krampsta-slash-{index}")
}

/// The agent's plan over the conversation (`plan_pill.rs`), and its steps when unfolded.
pub const PLAN_PILL: &str = "krampsta-plan-pill";
pub const PLAN_STEPS: &str = "krampsta-plan-steps";

/// The "Browser" view (`views/browser.rs`): its bar, the page, the empty state, what failed.
pub const BROWSER_BACK: &str = "krampsta-browser-back";
pub const BROWSER_FORWARD: &str = "krampsta-browser-forward";
pub const BROWSER_RELOAD: &str = "krampsta-browser-reload";
pub const BROWSER_ADDRESS: &str = "krampsta-browser-address";
pub const BROWSER_PAGE: &str = "krampsta-browser-page";
pub const BROWSER_EMPTY: &str = "krampsta-browser-empty";
pub const BROWSER_PROBLEM: &str = "krampsta-browser-problem";

/// The "Terminal" view (`views/terminal.rs`): its tabs, the screen, the empty state, what failed.
pub const TERMINAL_NEW: &str = "krampsta-terminal-new";
pub const TERMINAL_TABS: &str = "krampsta-terminal-tabs";
pub const TERMINAL_SCREEN: &str = "krampsta-terminal-screen";
pub const TERMINAL_EMPTY: &str = "krampsta-terminal-empty";
pub const TERMINAL_PROBLEM: &str = "krampsta-terminal-problem";

pub fn terminal_tab(index: usize) -> String {
    format!("krampsta-terminal-tab-{index}")
}

pub fn terminal_close(index: usize) -> String {
    format!("krampsta-terminal-close-{index}")
}

/// The "Agents" view (`views/agents.rs`): the toolbar button that shows it, its scroll, the grid
/// of cards and what shows when no agent ran; each card and its parts.
pub const AGENTS_TOGGLE: &str = "krampsta-agents-toggle";
pub const AGENTS_ROW: &str = "krampsta-agents-row";
pub const AGENTS_MAP: &str = "krampsta-agents-map";
pub const AGENTS: &str = "krampsta-agents";
pub const AGENTS_GRID: &str = "krampsta-agents-grid";
pub const AGENTS_EMPTY: &str = "krampsta-agents-empty";

pub fn agent_card(id: krampsta_core::SessionId) -> String {
    format!("krampsta-agent-{id}")
}

pub fn agent_doing(id: krampsta_core::SessionId) -> String {
    format!("krampsta-agent-doing-{id}")
}

/// The branch (or worktree) on an agent's card.
pub fn agent_branch(id: krampsta_core::SessionId) -> String {
    format!("krampsta-agent-branch-{id}")
}

pub fn agent_allow(id: krampsta_core::SessionId) -> String {
    format!("krampsta-agent-allow-{id}")
}

pub fn agent_deny(id: krampsta_core::SessionId) -> String {
    format!("krampsta-agent-deny-{id}")
}

pub fn agent_open(id: krampsta_core::SessionId) -> String {
    format!("krampsta-agent-open-{id}")
}

pub fn agent_stop(id: krampsta_core::SessionId) -> String {
    format!("krampsta-agent-stop-{id}")
}

/// A card's message field in the "Agents" view, and the line that says what it sent waits.
pub fn agent_field(id: krampsta_core::SessionId) -> String {
    format!("krampsta-agent-field-{id}")
}

pub fn agent_sent(id: krampsta_core::SessionId) -> String {
    format!("krampsta-agent-sent-{id}")
}

/// A card's list of the files its agent touched, and its last change, in the "Agents" view.
pub fn agent_files(id: krampsta_core::SessionId) -> String {
    format!("krampsta-agent-files-{id}")
}

pub fn agent_diff(id: krampsta_core::SessionId) -> String {
    format!("krampsta-agent-diff-{id}")
}

/// The chip with the skills a session's agent read (`components/skills_menu.rs`), over its
/// composer and on its card, its popover, and in it each skill's row with its buttons.
pub fn loaded_skills(id: krampsta_core::SessionId) -> String {
    format!("krampsta-loaded-skills-{id}")
}

pub fn loaded_skills_menu(id: krampsta_core::SessionId) -> String {
    format!("krampsta-loaded-skills-menu-{id}")
}

pub fn loaded_skill(index: usize) -> String {
    format!("krampsta-loaded-skill-{index}")
}

pub fn loaded_skill_guide(index: usize) -> String {
    format!("krampsta-loaded-skill-guide-{index}")
}

pub fn loaded_skill_again(index: usize) -> String {
    format!("krampsta-loaded-skill-again-{index}")
}

/// The timeline chip beside the composer (`components/timeline.rs`), its popover, its list and
/// each step in it.
pub const TIMELINE: &str = "krampsta-timeline";
pub const TIMELINE_MENU: &str = "krampsta-timeline-menu";
pub const TIMELINE_LIST: &str = "krampsta-timeline-list";

pub fn timeline_step(index: usize) -> String {
    format!("krampsta-timeline-step-{index}")
}

/// A step's buttons that fork the session there and rewind it (`cut.rs`).
pub fn timeline_fork(index: usize) -> String {
    format!("krampsta-timeline-fork-{index}")
}

pub fn timeline_rewind(index: usize) -> String {
    format!("krampsta-timeline-rewind-{index}")
}

/// The repository map in the middle (`views/repo_map.rs`), the area its rectangles fill, and
/// each file's or folder's rectangle by its path.
pub const REPO_MAP: &str = "krampsta-repo-map";
pub const REPO_MAP_AREA: &str = "krampsta-repo-map-area";
pub const REPO_MAP_TOGGLE: &str = "krampsta-repo-map-toggle";
pub const REPO_MAP_COLOR: &str = "krampsta-repo-map-color";
/// "Files" or "Modules" over the map.
pub const MAP_SHAPE: &str = "krampsta-map-shape";
/// The line under the map's title: how many files, or what the graph shows.
pub const REPO_MAP_INFO: &str = "krampsta-repo-map-info";
pub const MODULE_GRAPH: &str = "krampsta-module-graph";
pub const MODULE_GRAPH_NOTE: &str = "krampsta-module-graph-note";
pub const REPO_MAP_LEGEND: &str = "krampsta-repo-map-legend";
pub const REPO_MAP_PICKED: &str = "krampsta-repo-map-picked";
pub const REPO_MAP_MENTION: &str = "krampsta-repo-map-mention";
pub const REPO_MAP_REVEAL: &str = "krampsta-repo-map-reveal";

pub fn repo_map_block(path: &str) -> String {
    format!("krampsta-repo-map-{path}")
}

/// The picked file's button that goes to session `id`.
pub fn repo_map_session(id: krampsta_core::SessionId) -> String {
    format!("krampsta-repo-map-session-{id}")
}

/// A session replayed on the repository map (`views/map_replay.rs`): the header's button, the
/// bar, its controls and the step on screen.
pub const REPLAY_START: &str = "krampsta-replay-start";
pub const REPLAY: &str = "krampsta-replay";
pub const REPLAY_PLAY: &str = "krampsta-replay-play";
pub const REPLAY_SLIDER: &str = "krampsta-replay-slider";
pub const REPLAY_SPEED: &str = "krampsta-replay-speed";
pub const REPLAY_CLOSE: &str = "krampsta-replay-close";
pub const REPLAY_STEP: &str = "krampsta-replay-step";
pub const REPLAY_FROM_TIMELINE: &str = "krampsta-replay-from-timeline";
/// The bar's buttons that fork the replayed session at the step on screen and rewind it.
pub const REPLAY_FORK: &str = "krampsta-replay-fork";
pub const REPLAY_REWIND: &str = "krampsta-replay-rewind";

/// The bar of icons that stands in for the sidebar while it is folded away (`views/rail.rs`).
pub const RAIL: &str = "krampsta-rail";
pub const RAIL_NEW: &str = "krampsta-rail-new";
pub const RAIL_AGENTS: &str = "krampsta-rail-agents";
pub const RAIL_SEARCH: &str = "krampsta-rail-search";
pub const RAIL_SETTINGS: &str = "krampsta-rail-settings";

/// An open workspace's badge on the rail: a press puts it on screen.
pub fn rail_workspace(root: &std::path::Path) -> String {
    format!("krampsta-rail-workspace-{}", root_hash(root))
}

/// The Skills view (`views/skills.rs`): the skills the selected session's agent read, and the
/// button and dialog that add one to the project.
pub const SKILLS: &str = "krampsta-skills";
pub const SKILLS_EMPTY: &str = "krampsta-skills-empty";
pub const SKILLS_COUNT: &str = "krampsta-skills-count";
pub const SKILLS_ADD: &str = "krampsta-skills-add";
pub const SKILL_DIALOG: &str = "krampsta-skill-dialog";
pub const SKILL_URL: &str = "krampsta-skill-url";
pub const SKILL_FETCH: &str = "krampsta-skill-fetch";
pub const SKILL_INSTALL: &str = "krampsta-skill-install";
pub const SKILL_CANCEL: &str = "krampsta-skill-cancel";
pub const SKILL_ERROR: &str = "krampsta-skill-error";
pub const SKILL_TEXT: &str = "krampsta-skill-text";
pub const SKILL_SCROLL: &str = "krampsta-skill-scroll";

/// A guide shown in the Skills view (`views/skills.rs`): its text, its title and the arrow back.
pub const GUIDE_TITLE: &str = "krampsta-guide-title";
pub const GUIDE_BODY: &str = "krampsta-guide-body";
pub const GUIDE_BACK: &str = "krampsta-guide-back";

/// Guide `path` shown for `session`, so each one keeps its own scroll.
pub fn guide_of(session: krampsta_core::SessionId, path: &str) -> String {
    format!("krampsta-guide-{session}-{path}")
}

/// The list of the Skills view for `session`, so each session keeps its own scroll.
pub fn skills_of(session: krampsta_core::SessionId) -> String {
    format!("krampsta-skills-{session}")
}

/// A skill's row in the Skills view, and its buttons (as [`loaded_skill`] in the menu).
pub fn skill_row(index: usize) -> String {
    format!("krampsta-skill-row-{index}")
}

pub fn skill_guide(index: usize) -> String {
    format!("krampsta-skill-guide-{index}")
}

pub fn skill_again(index: usize) -> String {
    format!("krampsta-skill-again-{index}")
}

/// A file's tab in the review of a skill being added.
pub fn skill_file(index: usize) -> String {
    format!("krampsta-skill-file-{index}")
}

/// The text of file `index` under review: each its own scroll, so another starts at its top.
pub fn skill_file_view(index: usize) -> String {
    format!("krampsta-skill-file-view-{index}")
}

/// The sidebar's "Machines" (`views/machines.rs`), and the dialog that adds one.
pub const MACHINES: &str = "krampsta-machines";
pub const MACHINE_ADD: &str = "krampsta-machine-add";
pub const MACHINE_DIALOG: &str = "krampsta-machine-dialog";
pub const MACHINE_ADDRESS: &str = "krampsta-machine-address";
pub const MACHINE_CONFIRM: &str = "krampsta-machine-confirm";
pub const MACHINE_CANCEL: &str = "krampsta-machine-cancel";
pub const MACHINE_ERROR: &str = "krampsta-machine-error";

/// A machine's row in the sidebar, by its address; its `close` forgets it.
pub fn machine(address: &str) -> String {
    format!("krampsta-machine-{address}")
}

/// Starts a session on a machine, from its row in the sidebar, by the machine's address.
pub fn machine_new(address: &str) -> String {
    format!("krampsta-machine-new-{address}")
}

/// The dialog that starts a session on another machine (`views/new_remote.rs`).
pub const NEW_REMOTE_DIALOG: &str = "krampsta-new-remote-dialog";
pub const NEW_REMOTE_PATH: &str = "krampsta-new-remote-path";
pub const NEW_REMOTE_UP: &str = "krampsta-new-remote-up";
pub const NEW_REMOTE_START: &str = "krampsta-new-remote-start";
pub const NEW_REMOTE_CANCEL: &str = "krampsta-new-remote-cancel";
pub const NEW_REMOTE_ERROR: &str = "krampsta-new-remote-error";

/// The list of the folders in `path`.
pub fn new_remote_list(path: &str) -> String {
    format!("krampsta-new-remote-list-{path}")
}

/// The folder `path` of that list.
pub fn new_remote_folder(path: &str) -> String {
    format!("krampsta-new-remote-folder-{path}")
}

/// A session of a machine, by the machine's address and the session's id there.
pub fn remote_session(address: &str, id: u64) -> String {
    format!("krampsta-remote-session-{address}-{id}")
}

/// Over the composer of another machine's session: where it runs and its proposed changes.
pub const REMOTE_STRIP: &str = "krampsta-remote-strip";

/// Writes the change to `path` on the session's machine.
pub fn remote_accept(path: &str) -> String {
    format!("krampsta-remote-accept-{path}")
}

/// Rejects the change to `path` on the session's machine.
pub fn remote_reject(path: &str) -> String {
    format!("krampsta-remote-reject-{path}")
}
