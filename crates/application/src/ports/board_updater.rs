use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pcbcraft_domain::board_update::{BoardUpdate, NewPart, PlacedBoard, Wanted, WantedPart};
use pcbcraft_domain::validate::Violation;

/// Brings the file of a board in line with its schematic.
pub trait BoardUpdater: Sync {
    /// What the schematic wants on its board.
    fn wanted(&self, schematic: &Path) -> anyhow::Result<Wanted>;

    fn text(&self, board: &Path) -> anyhow::Result<String>;

    /// What the text of a board has.
    fn placed(&self, text: &str) -> anyhow::Result<PlacedBoard>;

    /// The footprints with these ids. One that no library has is taken from a
    /// part of the board that has it already.
    fn footprints(
        &self,
        board: &Path,
        text: &str,
        ids: &BTreeSet<&str>,
    ) -> anyhow::Result<BTreeMap<String, FoundFootprint>>;

    /// The text of the board with an update in it. Every footprint that the
    /// update needs is among `footprints`, and those that it replaces, as far as
    /// they were found.
    fn updated(
        &self,
        text: &str,
        wanted: &[WantedPart],
        placed: &PlacedBoard,
        update: &BoardUpdate,
        footprints: &BTreeMap<String, FoundFootprint>,
    ) -> anyhow::Result<UpdatedBoard>;

    /// What KiCad's DRC says about a text in the place of the board, also about
    /// where it does not follow the schematic, and the text with its zones
    /// filled.
    fn check(
        &self,
        schematic: &Path,
        board: &Path,
        text: &str,
    ) -> anyhow::Result<(Vec<Violation>, String)>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoundFootprint {
    Library(Definition),
    /// A copy of one that is on the board.
    Board(Definition),
    /// Nobody has it, and why.
    Missing(String),
}

impl FoundFootprint {
    pub fn definition(&self) -> Option<&Definition> {
        match self {
            Self::Library(own) | Self::Board(own) => Some(own),
            Self::Missing(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    /// Only the adapter that made it reads this. Its texts look as on most parts
    /// of the board.
    pub text: String,
    /// The same as it was found, to tell what somebody changed on the board.
    pub original: String,
    /// The numbers of its pads.
    pub pads: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpdatedBoard {
    pub text: String,
    /// Where each new part is, in the order of the update.
    pub added_at: Vec<[f64; 2]>,
    /// The parts that got a footprint.
    pub made_anew: Vec<NewPart>,
}
