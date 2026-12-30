//! Libraries of footprints: folders with a file for each footprint.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use pcbcraft_application::ports::{FootprintLibrary, InLibrary};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::schematic::LibFootprint;
use pcbcraft_domain::search::Wanted;

use super::{Libraries, Library, Table};
use crate::form::Form;
use crate::geometry::library_footprint;
use crate::net::{atom_at, children, head, parse_sexp};
use crate::sexp_util::child_atom;
use crate::KiCad;

pub(crate) const EXTENSION: &str = "kicad_mod";

/// The description and the keywords are at the start of a file.
const START: u64 = 4096;

impl FootprintLibrary for KiCad {
    fn footprint(&self, project: &Path, id: &str) -> Result<Option<LibFootprint>> {
        Libraries::of(project, Table::Footprints)?.footprint(id)
    }

    fn find(&self, project: &Path, words: &str) -> Result<Vec<String>> {
        Libraries::of(project, Table::Footprints)?.footprints(words)
    }

    fn drawn(&self, project: &Path, ids: &[&str]) -> Result<Vec<InLibrary>> {
        let libraries = Libraries::of(project, Table::Footprints)?;
        ids.iter().map(|id| libraries.drawn(id)).collect()
    }
}

impl Libraries {
    /// None when the library is not installed here, so nobody can tell.
    fn footprint(&self, id: &str) -> Result<Option<LibFootprint>> {
        let Some((file, text)) = self.footprint_text(id)? else {
            return Ok(None);
        };
        let footprint = lib_footprint(&text, id);
        let footprint = footprint.with_context(|| format!("cannot read {}", file.display()))?;
        Ok(Some(footprint))
    }

    /// The file of a footprint and what is in it.
    pub fn footprint_text(&self, id: &str) -> Result<Option<(PathBuf, String)>> {
        let (library, name) = self.find(id)?;
        let Some(library) = library else {
            if self.is_complete {
                bail!(self.unknown(id));
            }
            return Ok(None);
        };
        if !library.path.is_dir() {
            return Ok(None);
        }
        let names = library.footprints();
        if !names.iter().any(|own| own == name) {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            bail!(unknown("footprint", name, &names));
        }
        let file = library.path.join(format!("{name}.{EXTENSION}"));
        let text = fs::read_to_string(&file);
        let text = text.with_context(|| format!("cannot read {}", file.display()))?;
        Ok(Some((file, text)))
    }

    fn drawn(&self, id: &str) -> Result<InLibrary> {
        // The table of KiCad can be there without the libraries it came with.
        match self.find(id)? {
            (Some(library), _) if library.path.is_dir() => {}
            (Some(library), _) if library.is_of_project => {
                let folder = library.path.display();
                let why =
                    format!("the project has no folder {folder}, where its library should be");
                return Ok(InLibrary::Missing(why));
            }
            _ => return Ok(InLibrary::NotInstalled),
        }
        let (file, text) = match self.footprint_text(id) {
            Ok(Some(found)) => found,
            Ok(None) => return Ok(InLibrary::NotInstalled),
            Err(missing) => return Ok(InLibrary::Missing(format!("{missing:#}"))),
        };
        let footprint = library_footprint(&text, id);
        let footprint = footprint.with_context(|| format!("cannot read {}", file.display()))?;
        Ok(InLibrary::Drawn(Box::new(footprint)))
    }

    /// The footprints with all of the words in their name. When there is none,
    /// also those with the words in what is said about them. The closest come
    /// first.
    fn footprints(&self, words: &str) -> Result<Vec<String>> {
        let wanted = Wanted::of(words);
        for with_text in [false, true] {
            let found = self.search(|library| library.find(&wanted, with_text))?;
            if !found.is_empty() {
                return Ok(found.into_iter().map(|(id, ())| id).collect());
            }
        }
        Ok(Vec::new())
    }
}

impl Library {
    /// The names of its footprints. They are those of the files.
    fn footprints(&self) -> Vec<String> {
        let files = self.files(EXTENSION).unwrap_or_default().into_iter();
        let names = files.filter_map(|file| Some(file.file_stem()?.to_str()?.to_string()));
        names.collect()
    }

    fn find(&self, wanted: &Wanted, with_text: bool) -> Vec<(usize, String, ())> {
        let found = self.footprints().into_iter().filter_map(|name| {
            let about = if with_text {
                about(&self.path.join(format!("{name}.{EXTENSION}")))
            } else {
                String::new()
            };
            let id = format!("{}:{name}", self.name);
            Some((wanted.distance(&id, &about)?, id, ()))
        });
        found.collect()
    }
}

/// What a file says about its footprint.
fn about(file: &Path) -> String {
    let mut start = Vec::new();
    if let Ok(file) = File::open(file) {
        // Without them only the name counts.
        let _ = file.take(START).read_to_end(&mut start);
    }
    let start = String::from_utf8_lossy(&start);
    let texts = ["(descr ", "(tags "].into_iter().filter_map(|form| {
        let form = Form::at(&start, start.find(form)?)?;
        form.string(&start, 0)
    });
    texts.collect::<Vec<_>>().join(" ")
}

fn lib_footprint(text: &str, id: &str) -> Result<LibFootprint> {
    let expr = parse_sexp(text)?;
    let pads = children(&expr)
        .iter()
        .filter(|item| head(item) == Some("pad"));
    let numbers = pads.filter_map(|pad| atom_at(pad, 1));
    Ok(LibFootprint {
        id: id.to_string(),
        description: child_atom(&expr, "descr").unwrap_or_default().to_string(),
        pads: numbers
            .filter(|number| !number.is_empty())
            .map(str::to_string)
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::ScratchDir;

    /// A project with two libraries of its own, and one that is not there.
    fn project() -> ScratchDir {
        let folder = ScratchDir::new("footprints");
        let files = [
            ("SOT.pretty/SOT-23.kicad_mod", "small transistor", "1 2 3"),
            (
                "SOT.pretty/SOT-23-5.kicad_mod",
                "small regulator",
                "1 2 3 4 5",
            ),
            (
                "own.pretty/Relay.kicad_mod",
                "Omron, 5 (coil) V",
                "A1 A2 11 11",
            ),
        ];
        for (file, about, pads) in files {
            let pads = pads
                .split(' ')
                .map(|pad| format!("(pad \"{pad}\" smd rect)"));
            let text = format!(
                "(footprint \"x\" (version 20260206) (descr \"{about}\") (tags \"tag {about}\") {}\n  (pad \"\" np_thru_hole circle))",
                pads.collect::<String>()
            );
            let file = folder.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        let row = |name: &str| {
            format!("(lib (name \"{name}\")(type \"KiCad\")(uri \"${{KIPRJMOD}}/{name}.pretty\")(options \"\")(descr \"\"))")
        };
        let table = ["SOT", "own", "gone"].map(row).concat();
        let table = format!("(fp_lib_table (version 7) {table})");
        fs::write(folder.join(Table::Footprints.file()), table).unwrap();
        folder
    }

    fn libraries(folder: &Path, settings: Option<&Path>) -> Libraries {
        Libraries::with(folder, settings, Table::Footprints).unwrap()
    }

    #[test]
    fn a_footprint_has_its_description_and_the_numbers_of_its_pads() {
        let folder = project();
        let footprint = libraries(&folder, None).footprint("own:Relay");
        let footprint = footprint.unwrap().unwrap();
        assert_eq!(footprint.id, "own:Relay");
        assert_eq!(footprint.description, "Omron, 5 (coil) V");
        let pads: Vec<&str> = footprint.pads.iter().map(String::as_str).collect();
        assert_eq!(pads, ["11", "A1", "A2"]);
    }

    #[test]
    fn what_is_not_installed_is_no_mistake() {
        let folder = project();
        let own = libraries(&folder, None);
        let error = |own: &Libraries, id| format!("{:#}", own.footprint(id).unwrap_err());
        assert_eq!(
            error(&own, "SOT:SOT-23-6"),
            "no footprint 'SOT-23-6'; did you mean 'SOT-23-5'?"
        );
        assert!(error(&own, "0603").contains("Library:Name"));
        // Its folder is missing, and the table for all projects is.
        assert_eq!(own.footprint("gone:X").unwrap(), None);
        assert_eq!(own.footprint("Resistor_SMD:R_0603").unwrap(), None);
        // With that table there is no other library.
        let all = libraries(&folder, Some(&folder));
        assert!(error(&all, "Relay:X").starts_with("no footprint library 'Relay'; known: 'SOT'"));
    }

    #[test]
    fn a_drawn_footprint_is_there_or_the_reason_why_not() {
        let folder = project();
        // With the table for all projects, as a test server has it, no other
        // library is known. It is still only not installed.
        for settings in [None, Some(&*folder)] {
            let own = libraries(&folder, settings);
            let InLibrary::Drawn(relay) = own.drawn("own:Relay").unwrap() else {
                panic!("not drawn");
            };
            assert_eq!(relay.pads.len(), 5);
            let other = own.drawn("Resistor_SMD:R_0603").unwrap();
            assert_eq!(other, InLibrary::NotInstalled);
            // One of the project is not something to install.
            let InLibrary::Missing(why) = own.drawn("gone:X").unwrap() else {
                panic!("not missing");
            };
            assert!(why.starts_with("the project has no folder ") && why.contains("gone.pretty"));
            let missing = "no footprint 'SOT-23-6'; did you mean 'SOT-23-5'?";
            assert_eq!(
                own.drawn("SOT:SOT-23-6").unwrap(),
                InLibrary::Missing(missing.into())
            );
        }
    }

    #[test]
    fn a_search_looks_at_the_names_first() {
        let folder = project();
        let own = libraries(&folder, None);
        let found = |words| own.footprints(words).unwrap();
        assert_eq!(found("sot23"), ["SOT:SOT-23", "SOT:SOT-23-5"]);
        assert_eq!(found("sot-23-5"), ["SOT:SOT-23-5", "SOT:SOT-23"]);
        // No name has it.
        assert_eq!(found("small"), ["SOT:SOT-23", "SOT:SOT-23-5"]);
        assert_eq!(found("omron coil"), ["own:Relay"]);
        assert!(found("nothing").is_empty());
        let nowhere = ScratchDir::new("nowhere");
        let error = libraries(&nowhere, None).footprints("sot").unwrap_err();
        assert!(error.to_string().contains("not installed"), "{error}");
    }
}
