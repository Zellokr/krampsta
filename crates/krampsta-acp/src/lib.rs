//! Other programs' agents as Krampsta providers, through the Agent Client Protocol (ACP): Claude
//! Code, Gemini CLI or any program that speaks it, set up in `agents.json` ([`config`]).
//!
//! [`AcpEngine`] starts the agent as a subprocess once per Krampsta session and keeps it, so the
//! agent keeps its own context between messages; each run sends the new message as a prompt and
//! shows what the agent streams back ([`translate`]). The agent works with its own tools in the
//! session's project folder; its permission requests go through Krampsta's approval dialog
//! (yolo mode answers them). [`AcpAgents`] lists the agents for the pickers.

mod catalog;
pub mod config;
mod engine;
pub mod translate;

pub use catalog::{AcpAgents, MODEL, PREFIX, WithAgents};
pub use config::AgentConfig;
pub use engine::AcpEngine;
