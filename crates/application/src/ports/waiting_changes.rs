use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{Copper, Original};

/// Remembers, from one call to the next, the change that is open in KiCad and
/// neither saved nor taken back. There is at most one for each board.
pub trait WaitingChanges {
    fn load(&self, board: &Path) -> anyhow::Result<Option<WaitingChange>>;
    fn store(&self, board: &Path, change: &WaitingChange) -> anyhow::Result<()>;
    fn clear(&self, board: &Path) -> anyhow::Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingChange {
    pub name: String,
    /// The tracks and vias it added.
    pub copper: Vec<Copper>,
    /// The tracks, vias, texts, and lines it took away.
    pub removed: Vec<Original>,
    pub moved: Vec<Moved>,
    /// The zones, texts, and lines it added.
    #[serde(default, alias = "zones")]
    pub added: Vec<Added>,
    /// The text of the open board that KiCad's DRC was asked about. Missing
    /// when it did not come to that.
    pub checked: Option<String>,
}

impl WaitingChange {
    /// A file with another text, of which the single changes are not known.
    pub fn of_file(name: &str, text: &str) -> Self {
        Self {
            name: name.into(),
            copper: Vec::new(),
            removed: Vec::new(),
            moved: Vec::new(),
            added: Vec::new(),
            checked: Some(text.into()),
        }
    }

    pub fn is_of_file(&self) -> bool {
        self.copper.is_empty()
            && self.removed.is_empty()
            && self.moved.is_empty()
            && self.added.is_empty()
    }
}

/// Something other than copper that a change added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    pub id: String,
    /// `zone of GND`, for a person.
    #[serde(alias = "net")]
    pub name: String,
    /// As it was last seen. Missing when the answer to the change was lost.
    pub after: Option<Original>,
}

/// A footprint, or a text of the board, before and after the change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub reference: String,
    pub before: Original,
    /// Missing when the answer to the change was lost.
    pub after: Option<Original>,
}
