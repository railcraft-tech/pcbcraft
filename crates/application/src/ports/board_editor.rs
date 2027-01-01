use std::path::{Path, PathBuf};

use pcbcraft_domain::geometry::{NewPrint, Point, Pour, Restyle};
use serde::{Deserialize, Serialize};

/// Boards that are open in a running KiCad.
pub trait BoardEditor {
    /// Every KiCad that listens for this user, also one that does not answer.
    fn running(&self) -> Vec<FoundKicad>;

    /// A board to work on. `board` has its links resolved, like the paths of
    /// [`FoundKicad::documents`].
    fn open(&self, board: &Path) -> anyhow::Result<Box<dyn OpenBoard>>;
}

/// A board that is open in KiCad, with the edits that are not saved. The file of
/// a board that nobody has open can stand in for one, see
/// [`SavedBoard::open`](super::SavedBoard::open).
pub trait OpenBoard {
    /// Whether KiCad has it. Otherwise it is the file itself, and what a person
    /// would do in KiCad cannot be asked for.
    fn is_in_kicad(&self) -> bool {
        true
    }

    /// The board as it was before `save`, for one that has no undo.
    fn backup(&self) -> Option<PathBuf> {
        None
    }

    /// An error says why texts and lines cannot change there.
    fn can_print(&mut self) -> anyhow::Result<()> {
        Ok(())
    }

    /// The `kicad-cli` that belongs to this KiCad, when it is on this computer.
    fn cli(&mut self) -> Option<PathBuf>;

    /// The whole board in the format of its file.
    fn text(&mut self) -> anyhow::Result<String>;

    /// The names of all nets, as the board file writes them.
    fn nets(&mut self) -> anyhow::Result<Vec<String>>;

    /// Every straight track and every through via.
    fn copper(&mut self) -> anyhow::Result<Vec<Copper>>;

    fn parts(&mut self) -> anyhow::Result<Vec<Part>>;

    /// The items with these ids as they are now. Ids that are not on the board
    /// are left out.
    fn originals(&mut self, ids: &[String]) -> anyhow::Result<Vec<Original>>;

    /// The ids of those that are not on the board as they were.
    fn altered(&mut self, originals: &[Original]) -> anyhow::Result<Vec<String>>;

    /// Make every edit, as one undo step called `name`, or none of them.
    fn change(&mut self, name: &str, edits: &[Edit]) -> anyhow::Result<()>;

    /// Undo the last step, whoever made it.
    fn undo(&mut self) -> anyhow::Result<()>;

    /// Fill every zone, and return when that is done.
    fn refill_zones(&mut self) -> anyhow::Result<()>;

    /// Save the board. KiCad does not say when that fails, so compare the file
    /// afterwards.
    fn save(&mut self) -> anyhow::Result<()>;
}

#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    Add {
        copper: Copper,
        /// A via that keeps its net whatever it touches. KiCad calls it a free
        /// via, and makes those that a person places apart from tracks so.
        free: bool,
    },
    /// Add a zone with this id, not filled yet. Its outline has only straight
    /// sides, and no holes.
    AddZone {
        id: String,
        zone: Box<Pour>,
    },
    /// Print a text, or one straight line, with this id.
    AddPrint {
        id: String,
        print: Box<NewPrint>,
    },
    /// Change the text with this id, before anything moves.
    Restyle {
        id: String,
        look: Restyle,
    },
    /// Delete the item with this id.
    Delete(String),
    Move(Motion),
    /// Put a moved or deleted item back as it was.
    Restore(Original),
}

impl Edit {
    pub fn id(&self) -> &str {
        match self {
            Self::Add { copper, .. } => &copper.id,
            Self::AddZone { id, .. } | Self::AddPrint { id, .. } | Self::Restyle { id, .. } => id,
            Self::Delete(id) => id,
            Self::Move(motion) => &motion.id,
            Self::Restore(original) => &original.id,
        }
    }
}

/// A footprint goes to another place, with everything in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Motion {
    pub id: String,
    pub at: [i64; 2],
    /// The angle KiCad shows afterwards, in degrees.
    pub rotation: f64,
    /// It goes to the other face of the board.
    pub flip: bool,
}

/// A footprint on an open board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub id: String,
    pub reference: String,
    pub locked: bool,
    /// On the back face.
    pub back: bool,
}

/// An item as the editor had it, to compare and to put back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Original {
    pub id: String,
    /// Only the adapter that made it reads this.
    pub data: String,
}

/// One track or via. The lengths are KiCad's nanometres, so what was sent and
/// what KiCad has can be compared exactly.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Copper {
    /// KiCad's id of it. New copper brings its own, so that it can be found
    /// again even when KiCad's answer gets lost.
    pub id: String,
    pub net: String,
    pub form: Form,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Form {
    Track {
        layer: String,
        width: i64,
        ends: [[i64; 2]; 2],
    },
    /// From the front to the back.
    Via {
        at: [i64; 2],
        diameter: i64,
        drill: i64,
    },
}

impl Form {
    /// From millimetres.
    pub fn track(layer: &str, width: f64, ends: [Point; 2]) -> Self {
        Self::Track {
            layer: layer.into(),
            width: nanometres(width),
            ends: ends.map(point_in_nanometres),
        }
    }

    /// From millimetres.
    pub fn via(at: Point, diameter: f64, drill: f64) -> Self {
        Self::Via {
            at: point_in_nanometres(at),
            diameter: nanometres(diameter),
            drill: nanometres(drill),
        }
    }

    /// A via has its centre twice.
    pub fn ends(&self) -> [[i64; 2]; 2] {
        match self {
            Self::Track { ends, .. } => *ends,
            Self::Via { at, .. } => [*at; 2],
        }
    }

    /// Whether it is a track without a length.
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Track { ends: [from, to], .. } if from == to)
    }

    /// The same for both directions of a track, to compare two of them.
    pub fn either_way(mut self) -> Self {
        if let Self::Track { ends, .. } = &mut self {
            ends.sort_unstable();
        }
        self
    }
}

pub(crate) fn point_in_nanometres(at: Point) -> [i64; 2] {
    [at.x, at.y].map(nanometres)
}

fn nanometres(mm: f64) -> i64 {
    (mm * 1e6).round() as i64
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundKicad {
    pub socket: PathBuf,
    /// As KiCad prints it, for example `10.0.8`. Empty when it did not answer.
    pub version: String,
    pub documents: Vec<OpenDocument>,
    /// Why it did not answer.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenDocument {
    pub kind: DocumentKind,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentKind {
    Board,
    Schematic,
}
