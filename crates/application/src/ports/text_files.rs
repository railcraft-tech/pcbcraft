use std::path::Path;

/// Files that belong to a test and that other programs wrote, such as the trace of
/// an analyser.
pub trait TextFiles {
    fn read(&self, path: &Path) -> anyhow::Result<String>;
}
