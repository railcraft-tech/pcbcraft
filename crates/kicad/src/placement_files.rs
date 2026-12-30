//! KiCad's lists for the assembly, and the corrections of their angles.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use pcbcraft_application::ports::{Fabrication, PlacementFiles, PlacementSource, RotationDb};

use crate::fabrication::KiCad;
use crate::panel::ensure_schematic;
use crate::project::resolve_in;
use crate::rotation_db::CachedRotationDb;
use crate::scratch::ScratchDir;

impl PlacementSource for KiCad {
    fn placement_files(
        &self,
        project: &Path,
        variant: Option<&str>,
        own_corrections: Option<&Path>,
    ) -> Result<PlacementFiles> {
        let folder = project.parent().unwrap_or(Path::new("."));
        let unused_corrections = match own_corrections {
            Some(_) => None,
            None => corrections_beside(project),
        };
        let own_corrections = own_corrections.map(|path| {
            fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))
        });
        let own_corrections = own_corrections.transpose()?;
        let files = resolve_in(folder, Some(project), None, None)?;
        let schematic = files.schematic.context("no schematic")?;
        ensure_schematic(&schematic)?;
        let board = files.board.context("no board")?;
        let scratch = ScratchDir::new("placement");
        let (bom, positions) = (scratch.join("bom.csv"), scratch.join("pos.csv"));
        self.export_bom(&schematic, variant, &bom)?;
        self.export_pos(&board, variant, &positions)?;
        let corrections = CachedRotationDb {
            cache_dir: None,
            explicit: None,
        };
        Ok(PlacementFiles {
            bom: fs::read_to_string(&bom)?,
            positions: fs::read_to_string(&positions)?,
            corrections: corrections.load(false)?,
            own_corrections,
            unused_corrections,
        })
    }
}

/// The `corrections.yaml` in the folder of a project, or of another file.
pub fn corrections_beside(file: &Path) -> Option<PathBuf> {
    let beside = file.with_file_name("corrections.yaml");
    beside.is_file().then_some(beside)
}
