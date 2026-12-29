//! Compares two footprints of the libraries, such as a copy in the project and
//! the one of KiCad that it was made from.

use std::path::Path;

use anyhow::{bail, Result};
use pcbcraft_domain::footprint::{changes, Footprint};
use serde_json::{json, Value};

use crate::ports::{FootprintLibrary, InLibrary};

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

#[cfg(test)]
mod tests {
    use pcbcraft_domain::footprint::Drawing;
    use pcbcraft_domain::schematic::LibFootprint;

    use super::*;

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
}
