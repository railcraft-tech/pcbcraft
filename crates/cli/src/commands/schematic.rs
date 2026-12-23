//! The schematic of a project: its sheets, and pictures of them.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{Context, Result};
use pcbcraft_application::geometry::grid;
use pcbcraft_application::ports::{SchematicFiles, SchematicTrial};
use pcbcraft_application::schematic::{Basis, Libraries, View};
use pcbcraft_domain::overlay::Mark;
use pcbcraft_domain::schematic::Schematic;
use pcbcraft_kicad::project::{require_file, resolve_in};
use pcbcraft_kicad::saved::SavedFile;
use pcbcraft_kicad::KiCad;
use pcbcraft_render::svg_png;

use super::output::{Artifact, MediaType, EMITTED_IMAGE_SIDE};

/// A schematic as it was when it was opened.
pub struct Opened {
    /// The file of the main sheet.
    pub main: PathBuf,
    pub basis: Rc<Basis>,
    /// The main sheet, with the time when a sheet was saved last.
    pub saved: SavedFile,
}

/// Opens the schematic of the project in `cwd`, or the one of another file.
pub fn open(cwd: &Path, input: Option<&Path>) -> Result<Opened> {
    let project = resolve_in(cwd, input, None, None)?;
    let main = project
        .schematic
        .context("that is a board. Give the .kicad_pro or the .kicad_sch file")?;
    require_file(&main, "schematic")?;
    let folder = main.parent().unwrap_or(Path::new(".")).to_path_buf();
    let kicad = KiCad::from_env();
    // Which files there are is known after reading them. A sheet that was saved
    // in between is read again.
    let saved = saved(&main, &folder, &kicad.read(&main)?);
    let schematic = kicad.read(&main)?;
    let libraries = Libraries::new(Box::new(kicad.clone()), Box::new(kicad), folder);
    Ok(Opened {
        basis: Rc::new(Basis::new(schematic, Rc::new(libraries))),
        main,
        saved,
    })
}

fn saved(main: &Path, folder: &Path, schematic: &Schematic) -> SavedFile {
    let sheets = schematic.sheets.iter();
    let sheets = sheets.map(|sheet| SavedFile::of(&folder.join(&sheet.file)).saved);
    let last = sheets.max().flatten();
    SavedFile {
        saved: last,
        ..SavedFile::of(main)
    }
}

/// A part of a sheet as KiCad draws it, and the marks that go on top.
pub fn picture(
    trial: &dyn SchematicTrial,
    view: View,
    lines: Option<f64>,
) -> Result<(Artifact, Vec<Mark>)> {
    let svg = trial.svg(&view.page)?;
    let (png, frame) = svg_png(&svg, view.window, EMITTED_IMAGE_SIDE)?;
    let frame = frame.in_steps(view.zero);
    let mut marks = match lines {
        Some(step) => grid(&frame, step)?,
        None => Vec::new(),
    };
    marks.extend(view.marks);
    let artifact = Artifact {
        name: format!("{}.png", view.name),
        media: MediaType::Png,
        bytes: png.into(),
        frame: Some(frame),
    };
    Ok((artifact, marks))
}
