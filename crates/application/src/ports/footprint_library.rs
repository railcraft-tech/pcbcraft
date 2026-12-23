use std::path::Path;

use pcbcraft_domain::schematic::LibFootprint;

/// The footprints that the parts of a project can have.
pub trait FootprintLibrary {
    /// `id` is `Library:Name`. `project` is the folder of the project. None when
    /// nobody can tell, because the library is not installed here.
    fn footprint(&self, project: &Path, id: &str) -> anyhow::Result<Option<LibFootprint>>;

    /// The ids of those with all of the words in their name, or when there is
    /// none, in what is said about them. The closest come first.
    fn find(&self, project: &Path, words: &str) -> anyhow::Result<Vec<String>>;
}
