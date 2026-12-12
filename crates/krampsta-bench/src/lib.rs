//! Small programming tasks with a known right answer, for Krampsta's agent to solve with no
//! window: whether it did, and what it took. A change to Krampsta's tools or context is worth
//! keeping when these numbers say so, not because it compiles (`bench/README.md`).

pub mod metrics;
pub mod report;
pub mod run;
pub mod task;

/// Why a task couldn't be tried (not: why the agent failed it).
#[derive(Debug, thiserror::Error)]
pub enum BenchError {
    #[error("{path}: {reason}")]
    File { path: String, reason: String },
    #[error("the task's check couldn't run: {0}")]
    Check(String),
    #[error("the project couldn't be got ready: `{0}` failed or took too long")]
    Prepare(String),
    #[error("{0}")]
    Agent(String),
}

impl BenchError {
    pub(crate) fn file(path: &std::path::Path, reason: impl std::fmt::Display) -> Self {
        BenchError::File { path: path.display().to_string(), reason: reason.to_string() }
    }
}
