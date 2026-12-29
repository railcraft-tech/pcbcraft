//! Compares two footprints of the libraries, such as a copy in the project and
//! the one of KiCad that it was made from, and takes those of a board into a
//! library.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::footprint::{alike, changes, Footprint};
use serde_json::{json, Value};

use crate::ports::{Exported, FootprintExporter, FootprintLibrary, InLibrary, PartFootprint};

/// `project` is the folder of the project. `copy` and `original` are
/// `Library:Name`.
pub fn compare(
    library: &dyn FootprintLibrary,
    project: &Path,
    copy: &str,
    original: &str,
) -> Result<Value> {
    let own = drawn(library, project, copy)?;
    let wanted = drawn(library, project, original)?;
    let found = changes(&own, &wanted);
    let mut answer = json!({
        "same": found.is_empty(),
        "copy": copy,
        "original": original,
        "pads": found.pads,
        "looks": found.looks,
    });
    if let Some(way) = found.whole {
        answer["whole"] = way.into();
    }
    Ok(answer)
}

fn drawn(library: &dyn FootprintLibrary, project: &Path, id: &str) -> Result<Footprint> {
    match library.drawn(project, &[id])?.pop() {
        Some(InLibrary::Drawn(footprint)) => Ok(*footprint),
        Some(InLibrary::Missing(why)) => bail!("{id}: {why}"),
        Some(InLibrary::NotInstalled) | None => {
            // Names the libraries when it knows all of them.
            library.footprint(project, id)?;
            bail!("{id}: its library is not installed here")
        }
    }
}

/// Writes the footprints of a board into the library `name` of its project.
/// Nothing is written when the library has another footprint with such a name.
pub fn export(
    files: &dyn FootprintExporter,
    project: &Path,
    board: &Path,
    name: &str,
) -> Result<Value> {
    let library = files.library(project, name)?;
    let parts = files.on_board(board)?;
    ensure!(!parts.is_empty(), "the board has no footprints");
    let mut by_name: BTreeMap<&str, Vec<&PartFootprint>> = BTreeMap::new();
    for part in &parts {
        by_name.entry(&part.name).or_default().push(part);
    }
    let (mut chosen, mut taken, mut notes) = (Vec::new(), Vec::new(), Vec::new());
    for (own, parts) in by_name {
        let source = source(own, &parts, &mut notes);
        let Some((drawn, _)) = source.first() else {
            continue;
        };
        let there = files.drawn_in(&library, own)?;
        if there
            .as_ref()
            .is_some_and(|it| !changes(drawn, it).is_empty())
        {
            taken.push(own);
        }
        let parts: Vec<&PartFootprint> = source.iter().map(|(_, part)| *part).collect();
        chosen.push((own, there.is_none(), parts));
    }
    ensure!(
        taken.is_empty(),
        "the library {name} has other footprints with the same names: {}. Nothing was written. \
         Take another name for the library, or delete these footprints in it",
        taken.join(", ")
    );
    for (own, _, parts) in chosen.iter().filter(|(_, is_new, _)| *is_new) {
        files.save(&library, own, parts)?;
    }
    if !library.is_known {
        files.register(project, &library)?;
    }
    let footprints = chosen.iter().map(|(own, is_new, parts)| {
        json!({
            "footprint": format!("{name}:{own}"),
            "parts": references(parts),
            "written": is_new,
        })
    });
    Ok(json!({
        "library": name,
        "folder": library.folder.display().to_string(),
        "registered": !library.is_known,
        "footprints": footprints.collect::<Vec<_>>(),
        "notes": notes,
    }))
}

/// The parts whose footprint goes into the library: most of those with this name
/// have it drawn so. The others are in the notes.
fn source<'a>(
    name: &str,
    parts: &[&'a PartFootprint],
    notes: &mut Vec<String>,
) -> Vec<(&'a Footprint, &'a PartFootprint)> {
    let mut drawn = Vec::new();
    for part in parts {
        match &part.own {
            Exported::Drawn { drawn: own, .. } => drawn.push((&**own, *part)),
            Exported::Refused(why) => notes.push(format!("{}, {name}: {why}", part.reference)),
        }
    }
    let footprints: Vec<&Footprint> = drawn.iter().map(|(own, _)| *own).collect();
    let mut groups = alike(&footprints).into_iter();
    let most = groups.next().unwrap_or_default();
    for group in groups {
        let others: Vec<&PartFootprint> = group.iter().map(|index| drawn[*index].1).collect();
        notes.push(format!(
            "{name} is drawn in another way on {} than on {}. The library has that of {0}",
            drawn[most[0]].1.reference,
            references(&others).join(", ")
        ));
    }
    most.into_iter().map(|index| drawn[index]).collect()
}

fn references<'a>(parts: &[&'a PartFootprint]) -> Vec<&'a str> {
    let references = parts.iter().map(|part| part.reference.as_str());
    references.collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use pcbcraft_domain::footprint::Drawing;
    use pcbcraft_domain::schematic::LibFootprint;

    use super::*;
    use crate::ports::ProjectLibrary;

    struct Shelf;

    impl FootprintLibrary for Shelf {
        fn footprint(&self, _: &Path, id: &str) -> Result<Option<LibFootprint>> {
            match id {
                "Typo:X" => bail!("no footprint library 'Typo'"),
                _ => Ok(None),
            }
        }

        fn find(&self, _: &Path, _: &str) -> Result<Vec<String>> {
            Ok(Vec::new())
        }

        fn drawn(&self, _: &Path, ids: &[&str]) -> Result<Vec<InLibrary>> {
            let line = Drawing {
                kind: "line".into(),
                layer: "F.Fab".into(),
                points: Vec::new(),
                sizes: Vec::new(),
                is_filled: false,
                text: String::new(),
            };
            let one = |id: &&str| match *id {
                "own:Plain" => InLibrary::Drawn(Box::default()),
                "KiCad:Lined" => InLibrary::Drawn(Box::new(Footprint {
                    drawings: vec![line.clone()],
                    ..Footprint::default()
                })),
                "own:Gone" => InLibrary::Missing("no footprint 'Gone'".into()),
                _ => InLibrary::NotInstalled,
            };
            Ok(ids.iter().map(one).collect())
        }
    }

    fn compared(copy: &str, original: &str) -> Result<Value> {
        compare(&Shelf, Path::new("."), copy, original)
    }

    #[test]
    fn two_footprints_are_the_same_or_the_answer_says_what_is_not() {
        let same = compared("own:Plain", "own:Plain").unwrap();
        assert_eq!(same["same"], true);
        assert_eq!(same.get("whole"), None);
        let other = compared("own:Plain", "KiCad:Lined").unwrap();
        assert_eq!(other["same"], false);
        assert_eq!(other["pads"], json!([]));
        assert_eq!(
            other["looks"],
            json!(["F.Fab has other drawings: 1 only in the original"])
        );
    }

    #[test]
    fn a_footprint_that_is_not_there_is_an_error_with_the_reason() {
        let error = |original| format!("{:#}", compared("own:Plain", original).unwrap_err());
        assert_eq!(error("own:Gone"), "own:Gone: no footprint 'Gone'");
        assert_eq!(error("Typo:X"), "no footprint library 'Typo'");
        assert_eq!(error("Far:X"), "Far:X: its library is not installed here");
    }

    fn line(length: f64) -> Footprint {
        let line = Drawing {
            kind: "line".into(),
            layer: "F.Fab".into(),
            points: Vec::new(),
            sizes: vec![length],
            is_filled: false,
            text: String::new(),
        };
        Footprint {
            drawings: vec![line],
            ..Footprint::default()
        }
    }

    /// A board, and a library that has `Known`.
    struct Workshop {
        board: Vec<PartFootprint>,
        is_known: bool,
        /// What was written, and the folder when the library was registered.
        log: Mutex<Vec<String>>,
    }

    impl Workshop {
        fn new(parts: &[(&str, &str, f64)]) -> Self {
            let part = |(reference, name, length): &(&str, &str, f64)| PartFootprint {
                reference: reference.to_string(),
                name: name.to_string(),
                own: Exported::Drawn {
                    drawn: Box::new(line(*length)),
                    text: String::new(),
                },
            };
            Self {
                board: parts.iter().map(part).collect(),
                is_known: false,
                log: Mutex::default(),
            }
        }

        fn export(&self) -> Result<Value> {
            export(self, Path::new("/p"), Path::new("/p/a.kicad_pcb"), "own")
        }

        fn log(&self) -> String {
            self.log.lock().unwrap().join("; ")
        }
    }

    impl FootprintExporter for Workshop {
        fn on_board(&self, _: &Path) -> Result<Vec<PartFootprint>> {
            Ok(self.board.clone())
        }

        fn library(&self, project: &Path, name: &str) -> Result<ProjectLibrary> {
            Ok(ProjectLibrary {
                name: name.into(),
                folder: project.join("own.pretty"),
                is_known: self.is_known,
            })
        }

        fn drawn_in(&self, _: &ProjectLibrary, name: &str) -> Result<Option<Footprint>> {
            Ok((name == "Known").then(|| line(1.0)))
        }

        fn save(&self, _: &ProjectLibrary, name: &str, parts: &[&PartFootprint]) -> Result<()> {
            let parts = references(parts).join(" ");
            self.log.lock().unwrap().push(format!("{name}: {parts}"));
            Ok(())
        }

        fn register(&self, _: &Path, library: &ProjectLibrary) -> Result<()> {
            let folder: &PathBuf = &library.folder;
            self.log.lock().unwrap().push(folder.display().to_string());
            Ok(())
        }
    }

    #[test]
    fn each_footprint_of_a_board_is_written_once() {
        let mut own = Workshop::new(&[("R1", "R", 1.0), ("C1", "C", 1.0), ("R2", "R", 1.0)]);
        let answer = own.export().unwrap();
        assert_eq!(own.log(), "C: C1; R: R1 R2; /p/own.pretty");
        let one = |name: &str, parts: &[&str]| json!({"footprint": name, "parts": parts, "written": true});
        assert_eq!(
            answer,
            json!({
                "library": "own", "folder": "/p/own.pretty", "registered": true, "notes": [],
                "footprints": [one("own:C", &["C1"]), one("own:R", &["R1", "R2"])],
            })
        );
        own.is_known = true;
        assert_eq!(own.export().unwrap()["registered"], false);
    }

    #[test]
    fn what_most_parts_have_goes_into_the_library_and_the_rest_is_told() {
        let mut own = Workshop::new(&[("R1", "R", 2.0), ("R2", "R", 1.0), ("R3", "R", 1.0)]);
        own.board.push(PartFootprint {
            reference: "LOGO".into(),
            name: "Logo".into(),
            own: Exported::Refused("it has an image".into()),
        });
        let answer = own.export().unwrap();
        assert_eq!(own.log(), "R: R2 R3; /p/own.pretty");
        let notes = json!([
            "LOGO, Logo: it has an image",
            "R is drawn in another way on R2 than on R1. The library has that of R2",
        ]);
        assert_eq!(answer["notes"], notes);
    }

    #[test]
    fn a_footprint_that_the_library_has_is_never_overwritten() {
        let own = Workshop::new(&[("R1", "Known", 1.0), ("C1", "C", 1.0)]);
        let answer = own.export().unwrap();
        assert_eq!(own.log(), "C: C1; /p/own.pretty");
        assert_eq!(answer["footprints"][1]["written"], false, "{answer}");
        let own = Workshop::new(&[("R1", "Known", 2.0), ("C1", "C", 1.0)]);
        let refused = own.export().unwrap_err().to_string();
        assert!(refused.contains("same names: Known."), "{refused}");
        assert_eq!(own.log(), "");
    }
}
