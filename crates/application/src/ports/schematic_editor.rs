use std::path::Path;

/// KiCad's schematic editor, as far as it matters for the files of the sheets.
/// Before KiCad 11 nobody can tell it that they changed, so it has to be closed.
/// Since then it can stay open.
pub trait SchematicEditor {
    /// Whether it has the schematic open and takes over what the files say.
    fn is_live(&self) -> bool;

    /// Why the files must not be written now. `files` are all sheets, by their
    /// names from the folder of `main`.
    fn problem(&self, main: &Path, files: &[&str]) -> Option<String>;

    /// Reads the files again and shows one of the changed pages. An error means
    /// that the editor still has the schematic from before.
    fn reload(&self, changed: &[ChangedPage]) -> anyhow::Result<()>;
}

/// What is new or different on a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedPage {
    /// The ids of the sheets that lead to it, `/main/child`.
    pub path: String,
    /// The ids of the things.
    pub items: Vec<String>,
}
