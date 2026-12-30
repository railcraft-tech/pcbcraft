use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_application::footprint;
use pcbcraft_kicad::project::{require_file, resolve_in};
use pcbcraft_kicad::saved::SavedFile;
use pcbcraft_kicad::KiCad;

use super::args::{FootprintCompareArgs, FootprintExportArgs};
use super::output::Outcome;

pub fn compare(cwd: &Path, args: &FootprintCompareArgs) -> Outcome {
    let result = (|| -> Result<Outcome> {
        let project = resolve_in(cwd, args.input.as_deref(), None, None)?;
        let kicad = KiCad::from_env();
        let found = footprint::compare(&kicad, &project.directory, &args.copy, &args.original)?;
        Outcome::json(found)
    })();
    Outcome::from_result(result)
}

pub fn export(cwd: &Path, args: &FootprintExportArgs) -> Outcome {
    let result = (|| -> Result<Outcome> {
        let project = resolve_in(cwd, args.input.as_deref(), None, args.board.as_deref())?;
        let board = project.board.context("the project has no board")?;
        require_file(&board, "board")?;
        let kicad = KiCad::from_env();
        let made = footprint::export(&kicad, &project.directory, &board, &args.library)?;
        Ok(Outcome::json(made)?.about([SavedFile::of(&board)]))
    })();
    Outcome::from_result(result)
}
