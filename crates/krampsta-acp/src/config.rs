//! The agents the user set up, in `agents.json` in Krampsta's config folder:
//!
//! ```json
//! { "agents": {
//!     "claude": { "name": "Claude Code", "command": "npx", "args": ["-y", "@zed-industries/claude-code-acp"] },
//!     "gemini": { "name": "Gemini CLI", "command": "gemini", "args": ["--experimental-acp"] }
//! } }
//! ```
//!
//! Each is a program that speaks ACP over its stdio. It runs with Krampsta's environment plus
//! `env` (its own login or API key is its business), in the session's project folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// One agent: how to start it, and what the pickers call it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AgentConfig {
    /// What the pickers show; the entry's key when absent.
    #[serde(default)]
    pub name: Option<String>,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Default, Deserialize)]
struct File {
    #[serde(default)]
    agents: BTreeMap<String, AgentConfig>,
}

/// Where `agents.json` is.
pub fn path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("krampsta").join("agents.json"))
}

/// The agents in `path`, by id, in name order; none when the file doesn't exist. A file that
/// can't be read or parsed is an error a person can act on.
pub fn load(path: &Path) -> Result<Vec<(String, AgentConfig)>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("could not read {}: {e}", path.display())),
    };
    let file: File = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not valid ({e}); no ACP agents are listed", path.display()))?;
    for (id, agent) in &file.agents {
        if agent.command.trim().is_empty() {
            return Err(format!("{}: agent `{id}` has no command", path.display()));
        }
    }
    Ok(file.agents.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_load_by_id_and_a_missing_file_has_none() {
        let dir = std::env::temp_dir().join(format!("krampsta-acp-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("agents.json");
        assert_eq!(load(&path).unwrap(), []);
        std::fs::write(
            &path,
            r#"{"agents": {"gemini": {"command": "gemini", "args": ["--experimental-acp"]},
            "claude": {"name": "Claude Code", "command": "npx", "env": {"X": "1"}}}}"#,
        )
        .unwrap();
        let agents = load(&path).unwrap();
        assert_eq!(agents.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["claude", "gemini"]);
        assert_eq!(agents[0].1.name.as_deref(), Some("Claude Code"));
        assert_eq!(agents[1].1.args, ["--experimental-acp"]);

        std::fs::write(&path, r#"{"agents": {"x": {"command": " "}}}"#).unwrap();
        assert!(load(&path).unwrap_err().contains("has no command"));
        std::fs::write(&path, "not json").unwrap();
        assert!(load(&path).unwrap_err().contains("is not valid"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
