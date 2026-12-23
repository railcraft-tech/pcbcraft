use std::path::Path;

use pcbcraft_domain::schematic::LibSymbol;

/// A symbol that a search found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolEntry {
    /// `Library:Name`.
    pub id: String,
    pub description: String,
}

/// The symbols that KiCad can place in the schematic of a project.
pub trait SymbolLibrary {
    /// `id` is `Library:Name`. `project` is the folder of the project.
    fn symbol(&self, project: &Path, id: &str) -> anyhow::Result<LibSymbol>;

    /// The symbols with all of the words in their name, keywords, or
    /// description. The closest come first.
    fn search(&self, project: &Path, words: &str) -> anyhow::Result<Vec<SymbolEntry>>;
}
