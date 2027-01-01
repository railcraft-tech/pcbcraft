//! The files of a project that has nothing in it yet, as KiCad 10 makes them.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use pcbcraft_domain::project::Project;
use serde_json::{json, Value};

use crate::layout::{laid_out, quoted};
use crate::project::resolve_in;
use crate::schematic_edit::empty_schematic;

const EXTENSION: &str = ".kicad_pro";

/// The rules, their severities, and the net class that KiCad gives to a new project.
/// KiCad knows them without a file, but every command that reads or raises a rule
/// looks for it here. What only the editors ask for is left to KiCad.
const SETTINGS: &str = include_str!("new_project.json");

/// Two copper layers and the other layers that KiCad gives to a new board.
const BOARD: &str = r#"(general (thickness 1.6) (legacy_teardrops no)) (paper "A4")
(layers (0 "F.Cu" signal) (2 "B.Cu" signal)
(9 "F.Adhes" user "F.Adhesive") (11 "B.Adhes" user "B.Adhesive")
(13 "F.Paste" user) (15 "B.Paste" user)
(5 "F.SilkS" user "F.Silkscreen") (7 "B.SilkS" user "B.Silkscreen")
(1 "F.Mask" user) (3 "B.Mask" user)
(17 "Dwgs.User" user "User.Drawings") (19 "Cmts.User" user "User.Comments")
(21 "Eco1.User" user "User.Eco1") (23 "Eco2.User" user "User.Eco2")
(25 "Edge.Cuts" user) (27 "Margin" user)
(31 "F.CrtYd" user "F.Courtyard") (29 "B.CrtYd" user "B.Courtyard")
(35 "F.Fab" user) (33 "B.Fab" user)
(39 "User.1" user) (41 "User.2" user) (43 "User.3" user) (45 "User.4" user))
(setup (pad_to_mask_clearance 0) (allow_soldermask_bridges_in_footprints no))
(embedded_fonts no)"#;

/// Makes the project, the schematic, and the board. `name` is that of the project,
/// or a path from `base` that ends in it. When one of the files is there already,
/// nothing is written.
pub fn create(base: &Path, name: &Path) -> Result<Project> {
    let pro = project_file(base, name)?;
    let project = resolve_in(base, Some(&pro), None, None)?;
    let file = pro.file_name().unwrap_or_default().to_string_lossy();
    // The project comes last: with it the others are found.
    let files = [
        (&project.schematic, empty_schematic()?),
        (&project.board, empty_board()),
        (&project.pro, empty_settings(&file)?),
    ];
    let files: Vec<(&PathBuf, String)> = files
        .into_iter()
        .filter_map(|(path, text)| Some((path.as_ref()?, text)))
        .collect();
    for (path, _) in &files {
        ensure!(!path.exists(), "{} is there already", path.display());
    }
    fs::create_dir_all(&project.directory)
        .with_context(|| format!("cannot make the folder {}", project.directory.display()))?;
    for (path, text) in &files {
        let written = File::create_new(path).and_then(|mut file| file.write_all(text.as_bytes()));
        written.with_context(|| format!("cannot write {}", path.display()))?;
    }
    Ok(project)
}

/// A name can have a dot in it, so the ending is added and replaces nothing.
fn project_file(base: &Path, name: &Path) -> Result<PathBuf> {
    let own = name.file_name().and_then(|own| own.to_str());
    let own = own.map(|own| own.strip_suffix(EXTENSION).unwrap_or(own));
    let own = own.filter(|own| !own.is_empty());
    let own = own.with_context(|| format!("\"{}\" is no name of a project", name.display()))?;
    Ok(base.join(name).with_file_name(format!("{own}{EXTENSION}")))
}

fn empty_board() -> String {
    let version = quoted(env!("CARGO_PKG_VERSION"));
    let text = format!(
        "(kicad_pcb (version 20260206) (generator \"pcbcraft\") (generator_version {version}) {BOARD})"
    );
    laid_out(&text, 0) + "\n"
}

fn empty_settings(file: &str) -> Result<String> {
    let mut settings: Value = serde_json::from_str(SETTINGS).context("the settings")?;
    settings["meta"]["filename"] = json!(file);
    Ok(format!("{settings:#}\n"))
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::net_class::NetClass;

    use super::*;
    use crate::board_setup::read_copper;
    use crate::geometry::read_clearance_rules;
    use crate::net_classes::upsert_text;
    use crate::scratch::ScratchDir;

    #[test]
    fn a_new_project_has_three_files_with_its_name() {
        let dir = ScratchDir::new("new-project");
        for (name, stem) in [
            ("lamp", "lamp"),
            ("boards/amp.v2", "boards/amp.v2"),
            ("relay.kicad_pro", "relay"),
        ] {
            let project = create(&dir, Path::new(name)).unwrap();
            let files = [project.schematic, project.board, project.pro];
            let endings = ["kicad_sch", "kicad_pcb", "kicad_pro"];
            for (file, ending) in files.into_iter().zip(endings) {
                let file = file.unwrap();
                assert_eq!(file, dir.join(format!("{stem}.{ending}")));
                assert!(file.is_file(), "{}", file.display());
            }
        }
        for name in ["", "..", ".kicad_pro"] {
            let why = create(&dir, Path::new(name)).unwrap_err().to_string();
            assert!(why.contains("is no name of a project"), "{why}");
        }
    }

    /// None of them may ask for a project that KiCad has saved once.
    #[test]
    fn every_reader_finds_what_it_needs_in_a_new_project() {
        let dir = ScratchDir::new("new-project-read");
        let project = create(&dir, Path::new("lamp")).unwrap();
        let text = |path: Option<PathBuf>| fs::read_to_string(path.unwrap()).unwrap();
        let settings = text(project.pro);
        assert!(settings.contains(r#""filename": "lamp.kicad_pro""#));
        let rules = read_clearance_rules(&settings).unwrap();
        assert_eq!(rules.for_net(Some("GND")), 0.2);
        let mut classes = settings.clone();
        let power = NetClass::named("Power");
        upsert_text(&mut classes, &power).unwrap();
        assert!(classes.contains(r#""name": "Power""#));
        assert_eq!(read_copper(&text(project.board)).unwrap().layers, 2);
    }

    #[test]
    fn a_file_that_is_there_stays_and_nothing_comes_beside_it() {
        let dir = ScratchDir::new("new-project-there");
        let board = dir.join("lamp.kicad_pcb");
        fs::write(&board, "(kicad_pcb)").unwrap();
        let why = create(&dir, Path::new("lamp")).unwrap_err().to_string();
        assert!(why.contains("lamp.kicad_pcb is there already"), "{why}");
        assert_eq!(fs::read_to_string(&board).unwrap(), "(kicad_pcb)");
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 1);
    }
}
