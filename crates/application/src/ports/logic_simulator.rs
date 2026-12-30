use std::path::Path;
use std::time::Duration;

/// VHDL files, and how to run them.
#[derive(Debug, Clone, Default)]
pub struct LogicJob {
    /// Name and text, in the order in which one needs the other.
    pub files: Vec<(String, String)>,
    /// The entity to run.
    pub top: String,
    /// When to stop a test that does not end.
    pub time: String,
    /// More options of the simulator.
    pub options: Vec<String>,
}

/// What the simulator printed.
#[derive(Debug, Clone, Default)]
pub struct LogicLog {
    /// Without it the files have a mistake, and nothing ran.
    pub has_run: bool,
    pub text: String,
}

/// A run that went wild and had to be stopped, or that stopped before anything
/// happened. The simulator itself is in order.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct RunStopped(pub String);

/// Several runs can go on at once.
pub trait LogicSimulator: Sync {
    /// Files that the source reads or writes are relative to `dir`.
    fn run(&self, job: &LogicJob, dir: &Path, limit: Duration) -> anyhow::Result<LogicLog>;
}
