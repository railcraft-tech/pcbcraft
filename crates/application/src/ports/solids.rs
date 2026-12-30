use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use pcbcraft_domain::geometry::Outline;
use pcbcraft_domain::solid::Solid;

/// What parts, boards, and files with solids look like in space. STEP is far too
/// large a format to be read here, but KiCad knows it.
pub trait SolidSource {
    /// The 3D models of the board of a project, of the parts whose reference is
    /// `wanted`. A part has none when nobody gave it one, or when all are hidden.
    fn models(&self, project: &Path, wanted: &dyn Fn(&str) -> bool) -> Result<Vec<PartModels>>;

    /// All solids of a file that KiCad takes as a 3D model, such as a case. Their
    /// frame is that of the file with y turned down, as
    /// [`Pose::of_file`](pcbcraft_domain::solid::Pose::of_file) expects it.
    fn file(&self, path: &Path) -> Result<Arc<Solid>>;

    /// The bare board in the frame of the board.
    fn board(&self, plate: &BarePlate) -> Result<Arc<Solid>>;
}

pub struct PartModels {
    /// Its number among the footprints of the board, because several of them can
    /// have the same reference.
    pub footprint: usize,
    pub models: Vec<PartModel>,
}

pub struct PartModel {
    /// As the board names it.
    pub file: String,
    /// In the frame of the part.
    pub solid: Result<Arc<Solid>, ModelProblem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelProblem {
    NotFound,
    /// The file is there, but KiCad finds no solids in it.
    Unreadable,
}

/// What the bare board is cut from.
pub struct BarePlate<'a> {
    /// The outline, and the cutouts in it.
    pub edges: Vec<&'a Outline>,
    /// Circles and stadiums.
    pub holes: Vec<&'a Outline>,
    pub thickness_mm: f64,
}
