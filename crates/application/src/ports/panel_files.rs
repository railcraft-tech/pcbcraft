use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pcbcraft_domain::geometry::{BoardGeometry, ClearanceRules};
use pcbcraft_domain::panel::Panel;
use pcbcraft_domain::validate::Violation;

/// The board that a panel is made of, and the files of the panel.
pub trait PanelFiles: Sync {
    /// The board with its zones filled anew, and what the DRC says about it. The
    /// file itself stays as it is.
    fn source(&self, board: &Path) -> anyhow::Result<PanelSource>;

    /// An error when a panel cannot be written there: the file is no panel of
    /// pcbcraft, or KiCad has it open.
    fn may_write(&self, output: &Path) -> anyhow::Result<()>;

    /// The files of a panel for this place, and what the DRC says about them.
    /// Nothing is written yet.
    fn make(&self, source: &PanelSource, panel: &Panel, output: &Path)
        -> anyhow::Result<MadePanel>;

    /// Writes them, and says which files there are now.
    fn write(&self, output: &Path, made: &MadePanel) -> anyhow::Result<Vec<PathBuf>>;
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
    pub thickness_mm: Option<f64>,
    pub violations: Vec<Violation>,
    /// The ids of what is drawn on the layer of the outline.
    pub edges: HashSet<String>,
    /// The nets of pads, tracks, vias, and zones by their ids.
    pub nets: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct MadePanel {
    pub board: String,
    pub project: String,
    pub rules: Option<String>,
    pub violations: Vec<Violation>,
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
