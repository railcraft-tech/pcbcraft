use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The files of the sheets of a project, and the last change of them. `main` is
/// the file of the main sheet. Every file has its name from the folder of that
/// one, as the sheets name each other.
pub trait SheetStore {
    /// The lock file of an editor that has one of the sheets open.
    fn lock(&self, main: &Path, files: &[&str]) -> Option<PathBuf>;

    /// None when there is no such file.
    fn text(&self, main: &Path, file: &str) -> anyhow::Result<Option<String>>;

    /// Replaces a whole file at once. None deletes it.
    fn put(&self, main: &Path, file: &str, text: Option<&str>) -> anyhow::Result<()>;

    /// The last change that was saved, or that waits for a decision.
    fn load(&self, main: &Path) -> anyhow::Result<Option<SheetChange>>;
    fn store(&self, main: &Path, change: &SheetChange) -> anyhow::Result<()>;
    fn clear(&self, main: &Path) -> anyhow::Result<()>;

    /// The main sheet of the copy that a change can be looked at in, when there
    /// is one. See [`SchematicTrial::keep`](super::SchematicTrial::keep).
    fn kept(&self, main: &Path) -> Option<PathBuf>;
    fn drop_kept(&self, main: &Path) -> anyhow::Result<()>;
}

/// A change of a schematic as KiCad checked it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetChange {
    pub name: String,
    /// All sheets of the schematic, the main one first.
    pub sheets: Vec<SheetFile>,
    pub state: ChangeState,
}

/// How much of a change the project has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeState {
    /// Nothing of it. Someone has to decide.
    Waiting,
    /// Maybe a part of it, because writing the files began and did not end.
    Interrupted,
    Saved,
}

/// What a change does to one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetFile {
    pub file: String,
    /// The text that the change was made for. None for a new sheet.
    pub before: Option<String>,
    /// None when the sheet stays as it is.
    pub after: Option<String>,
}
