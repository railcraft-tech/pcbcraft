use std::path::{Path, PathBuf};

use anyhow::Result;
use pcbcraft_domain::footprint::Footprint;

/// Takes the footprints of a board into a library of its project.
pub trait FootprintExporter {
    /// The footprint of every part, as a library would have it.
    fn on_board(&self, board: &Path) -> Result<Vec<PartFootprint>>;

    /// The library with a name that a project has, or the one that it would get.
    /// A name that means another library is an error.
    fn library(&self, project: &Path, name: &str) -> Result<ProjectLibrary>;

    /// A footprint that is in the library already.
    fn drawn_in(&self, library: &ProjectLibrary, name: &str) -> Result<Option<Footprint>>;

    /// Writes one file for parts whose footprints are drawn the same. Their texts
    /// can still look different.
    fn save(&self, library: &ProjectLibrary, name: &str, parts: &[&PartFootprint]) -> Result<()>;

    /// Lets the project know its new library.
    fn register(&self, project: &Path, library: &ProjectLibrary) -> Result<()>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct PartFootprint {
    pub reference: String,
    /// Without its library.
    pub name: String,
    pub own: Exported,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Exported {
    Drawn {
        drawn: Box<Footprint>,
        /// The text of a file.
        text: String,
    },
    /// Why it cannot be in a library.
    Refused(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectLibrary {
    pub name: String,
    pub folder: PathBuf,
    /// The table of the project has it.
    pub is_known: bool,
}
