use std::path::Path;

/// What the CPL of a project is made from, each as the text of its file.
pub struct PlacementFiles {
    /// KiCad's list of parts with their numbers.
    pub bom: String,
    /// KiCad's position file.
    pub positions: String,
    /// The table of corrections that everybody uses.
    pub corrections: String,
    /// The corrections of the project.
    pub own_corrections: Option<String>,
}

pub trait PlacementSource {
    /// `own_corrections` is a file of the project, as `export cpl --local` takes it.
    fn placement_files(
        &self,
        project: &Path,
        own_corrections: Option<&Path>,
    ) -> anyhow::Result<PlacementFiles>;
}
