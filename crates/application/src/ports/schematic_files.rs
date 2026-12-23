use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pcbcraft_domain::schematic::Schematic;
use pcbcraft_domain::validate::Violation;

use super::SheetFile;

/// The sheets of a project. `main` is the file of the main one.
pub trait SchematicFiles: Sync {
    fn read(&self, main: &Path) -> anyhow::Result<Schematic>;

    /// Whether changes to it can be written. The error says what to do first.
    fn can_change(&self, main: &Path, schematic: &Schematic) -> anyhow::Result<()>;

    /// A copy of the project with `new` in it, for KiCad to look at. The files
    /// of the project stay as they are, and have to be what `old` was read from.
    /// What is new has KiCad's ids.
    fn trial(
        &self,
        main: &Path,
        old: &Schematic,
        new: &Schematic,
    ) -> anyhow::Result<Box<dyn SchematicTrial>>;
}

/// A schematic that KiCad can look at before it is saved.
pub trait SchematicTrial: Send + Sync {
    /// What KiCad connects.
    fn nets(&self) -> anyhow::Result<Vec<TrialNet>>;

    fn erc(&self) -> anyhow::Result<Vec<ErcFinding>>;

    /// KiCad's drawing of a page as SVG, by its name, `/Power/`.
    fn svg(&self, page: &str) -> anyhow::Result<String>;

    /// All sheets of it, the main one first, with what is to be written.
    fn sheets(&self) -> &[SheetFile];

    /// Leaves the copy beside the project for a person to open in KiCad, and
    /// returns its main sheet.
    fn keep(&self) -> anyhow::Result<PathBuf>;
}

/// Something that KiCad's ERC says about a page.
#[derive(Debug, Clone, PartialEq)]
pub struct ErcFinding {
    /// The name of the page, `/Power/`.
    pub sheet: String,
    pub violation: Violation,
}

/// A net in KiCad's netlist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrialNet {
    pub name: String,
    /// Pins of parts: the reference and the number.
    pub pins: BTreeSet<(String, String)>,
}
