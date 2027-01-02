use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pcbcraft_domain::geometry::{BoardGeometry, ClearanceRules};
use pcbcraft_domain::panel::{Make, Panel};
use pcbcraft_domain::validate::Violation;

/// The boards that a panel is made of, and the files of the panel.
pub trait PanelFiles: Sync {
    /// The board with its zones filled anew, and what the DRC says about it. The
    /// file itself stays as it is.
    fn source(&self, board: &Path) -> anyhow::Result<PanelSource>;

    /// An error when a panel cannot be written there: the file is no panel of
    /// pcbcraft, or KiCad has it open.
    fn may_write(&self, output: &Path) -> anyhow::Result<()>;

    /// The files of a panel for this place, and what the DRC says about them.
    /// Nothing is written yet. A `Copy::board` of the panel is an index of
    /// `sources`.
    fn make(
        &self,
        sources: &[PanelSource],
        panel: &Panel,
        output: &Path,
    ) -> anyhow::Result<MadePanel>;

    fn write(&self, output: &Path, made: &MadePanel) -> anyhow::Result<WrittenPanel>;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WrittenPanel {
    /// The files that there are now.
    pub files: Vec<PathBuf>,
    /// Another panel was in this place.
    pub was_other: bool,
}

#[derive(Debug, Clone)]
pub struct PanelSource {
    pub board: PathBuf,
    /// The file as it is.
    pub file: String,
    /// The same with its zones filled. Only the adapter reads this.
    pub text: String,
    pub geometry: Arc<BoardGeometry>,
    pub rules: Option<Arc<ClearanceRules>>,
    pub make: Make,
    pub violations: Vec<Violation>,
    /// The ids of what is drawn on the layer of the outline.
    pub edges: HashSet<String>,
    /// The nets of pads, tracks, vias, and zones by their ids.
    pub nets: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct MadePanel {
    pub board: String,
    /// The settings and the rules are those of the first board.
    pub project: String,
    pub rules: Option<String>,
    /// About the whole panel, once with the rules of each board.
    pub violations: Vec<Vec<Violation>>,
    /// Where an id of the panel comes from. An id that is not here belongs to
    /// something that only the panel has.
    pub origins: HashMap<String, Origin>,
    /// What could not be taken over as it was.
    pub left_out: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// The thing with this id in the copy with this number.
    Copy { number: usize, id: String },
    /// The outline, which is drawn anew.
    Edge,
}
