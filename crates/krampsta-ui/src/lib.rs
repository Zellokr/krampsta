//! Krampsta's desktop interface, built with Rune and rune-kit.
//!
//! - [`state`]: [`KrampstaApp`], the whole UI state, and the operations handlers call.
//! - [`app`]: the Rune wiring — [`spec`], the root view, `poll`, keys and headless scenes.
//! - [`views`]: screens and panes (sidebar, chat, changes, settings).
//! - [`picker`]: choosing the provider and model (state and handlers).
//! - [`menus`]: context menus on sessions and messages, and deleting a session.
//! - [`components`]: small reusable pieces (message bubbles, status pill, composer).
//! - [`theme`]: Krampsta's palette as a rune-kit `Kit`.
//!
//! Views are pure functions of [`KrampstaApp`]: no I/O, no blocking, no work beyond building
//! elements. Agent events arrive in `poll` (woken by the agent host's notifier).

pub mod accounts;
pub mod agent_map;
pub mod agents;
pub mod app;
pub mod approvals;
pub mod attach;
pub mod attention;
pub mod branches;
pub mod browser;
pub mod c4;
pub mod card_branch;
pub mod center;
pub mod changes;
pub mod comments;
pub mod commit;
pub mod components;
pub mod context;
pub mod costs;
pub mod cut;
pub mod diagram;
mod disk_watch;
pub mod docs;
pub mod drop;
pub mod files;
pub mod fit;
mod fold;
mod fork;
pub mod git;
pub mod git_actions;
pub mod graph;
pub mod history;
pub mod images;
pub mod keymap;
pub mod keys;
mod landing;
pub mod limits;
pub mod loaded_skills;
pub mod looks;
pub mod machines;
pub mod map_replay;
pub mod md_media;
pub mod mentions;
pub mod menus;
pub mod module_graph;
pub mod new_remote;
pub mod pace;
pub mod palette;
pub mod panes;
pub mod pastes;
pub mod picker;
pub mod plan_pill;
pub mod prefs;
pub mod projects;
pub mod questions;
pub mod queue;
pub mod recall;
pub mod remote;
pub mod remote_engine;
pub mod rename;
pub mod reopen;
pub mod repo_map;
mod resume;
pub mod rewind;
pub mod sample;
mod scenes;
pub mod search;
pub mod servers;
pub mod session_view;
pub mod shot_compare;
pub mod side_usage;
pub mod skills;
pub mod slash;
pub mod state;
pub mod stats;
pub mod tabs;
pub mod terminal;
pub mod theme;
mod titles;
pub mod touched;
pub mod views;
pub mod workspaces;
pub mod yolo;
pub mod zoom;

pub use app::chrome;
pub use app::spec;
pub use state::KrampstaApp;
pub use state::Screen;
pub use state::SendError;
pub use theme::ThemeChoice;
