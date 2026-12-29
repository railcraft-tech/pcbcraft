use std::path::Path;

use pcbcraft_domain::geometry::BoardGeometry;
use pcbcraft_domain::validate::Violation;

use super::{Edit, OpenBoard};

/// The file of a board, seen beside the same board in an editor.
///
/// What KiCad derives from the rest, the filled areas of zones and teardrops,
/// never counts as a difference. Neither does a corner that a polygon lists
/// twice.
pub trait SavedBoard: Sync {
    /// An editor holds the lock of the file.
    fn locked(&self, board: &Path) -> bool;

    /// The file itself as a board to work on, when no editor has it. What is
    /// not saved waits beside it for the next call.
    fn open(&self, board: &Path) -> anyhow::Result<Box<dyn OpenBoard>>;

    /// Like [`SavedBoard::open`], with another text that is not saved. An error
    /// when the file is not `old` any more.
    fn open_with(
        &self,
        board: &Path,
        old: &str,
        text: String,
    ) -> anyhow::Result<Box<dyn OpenBoard>>;

    /// How the file differs from the text of the board that is open.
    fn compare(&self, board: &Path, open: &str) -> anyhow::Result<SavedState>;

    /// What two texts of a board differ in, each named for a person once.
    fn differences(&self, one: &str, other: &str) -> anyhow::Result<Vec<String>>;

    /// What `edits` changed on an open board that they should not have, from
    /// its text before and after: other items, and what a moved footprint lost.
    fn side_effects(
        &self,
        before: &str,
        after: &str,
        edits: &[Edit],
    ) -> anyhow::Result<Vec<String>>;

    /// The id of an item in the text of a board, and those of everything in it.
    fn ids_within(&self, text: &str, id: &str) -> anyhow::Result<Vec<String>>;

    /// The shapes in the text of a board.
    fn geometry(&self, text: &str) -> anyhow::Result<BoardGeometry>;

    /// KiCad's DRC on the text of a board, under the rules in the files beside
    /// `board`. `refill` fills the zones first.
    fn drc(&self, board: &Path, text: &str, refill: bool) -> anyhow::Result<Vec<Violation>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedState {
    /// The editor has nothing that is not in the file.
    Same,
    /// What differs, as [`SavedBoard::differences`] names it.
    Unsaved(Vec<String>),
    /// KiCad converts an older file when it opens it, so the two cannot be
    /// compared until it is saved. Holds the format of the file.
    OlderFormat(String),
}
