//! The way back: the footprints of a board as the files of a library.

use std::fs;
use std::path::Path;

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_application::ports::{Exported, FootprintExporter, PartFootprint, ProjectLibrary};
use pcbcraft_domain::footprint::Footprint;

use super::footprint::{laid, property, set_pad, set_property, with_ids, BOARD_ONLY, OWN};
use super::texts::with_texts_of_most;
use super::{at_home, footprints_of, format_of, without_fields};
use crate::closed_board;
use crate::fabrication::KiCad;
use crate::footprint_lib::{numbered_id, register_library};
use crate::form::{Edits, Form};
use crate::geometry::library_footprint;
use crate::layout::quoted;
use crate::libraries::{Libraries, Table, FOOTPRINT};

/// What a part has from its schematic and its board, besides [`OWN`].
const OF_PART: [&str; 2] = ["component_classes", "variant"];

/// The marks of a part and not of its footprint.
const MARKS_OF_PART: [&str; 2] = [BOARD_ONLY, "dnp"];

impl FootprintExporter for KiCad {
    fn on_board(&self, board: &Path) -> Result<Vec<PartFootprint>> {
        on_board(&closed_board::read(board)?)
    }

    fn library(&self, project: &Path, name: &str) -> Result<ProjectLibrary> {
        ensure!(is_name(name), "'{name}' is no name for a library");
        let known = Libraries::of(project, Table::Footprints)?;
        let known = known.place_of(name);
        let folder = match known {
            Some((folder, true)) => folder.to_path_buf(),
            Some((folder, false)) => bail!(
                "{name} is the library in {}, which is not one of the project. Take another name",
                folder.display()
            ),
            None => project.join(format!("{name}.pretty")),
        };
        Ok(ProjectLibrary {
            name: name.to_string(),
            folder,
            is_known: known.is_some(),
        })
    }

    fn drawn_in(&self, library: &ProjectLibrary, name: &str) -> Result<Option<Footprint>> {
        let file = library.folder.join(format!("{name}.{FOOTPRINT}"));
        if !file.exists() {
            return Ok(None);
        }
        let wrong = || format!("cannot read {}", file.display());
        let text = fs::read_to_string(&file).with_context(wrong)?;
        library_footprint(&text, name).with_context(wrong).map(Some)
    }

    fn save(&self, library: &ProjectLibrary, name: &str, parts: &[&PartFootprint]) -> Result<()> {
        let texts = parts.iter().filter_map(|part| match &part.own {
            Exported::Drawn { text, .. } => Some(text.clone()),
            Exported::Refused(_) => None,
        });
        let texts: Vec<String> = texts.collect();
        // The places in a part that was turned are rounded, so they take more
        // digits.
        let best = texts.iter().min_by_key(|text| text.len());
        let best = best.with_context(|| format!("no part has the footprint {name}"))?;
        let text = laid(&with_texts_of_most(best, &texts)?, 0);
        let file = library.folder.join(format!("{name}.{FOOTPRINT}"));
        fs::create_dir_all(&library.folder)
            .and_then(|()| fs::write(&file, text + "\n"))
            .with_context(|| format!("write {}", file.display()))
    }

    fn register(&self, project: &Path, library: &ProjectLibrary) -> Result<()> {
        register_library(
            &project.join(Table::Footprints.file()),
            &library.name,
            &format!("${{KIPRJMOD}}/{}.pretty", library.name),
            "Footprints of a board, exported by pcbcraft",
        )
    }
}

/// What can be the name of a file on every system, and of a library.
fn is_name(name: &str) -> bool {
    let is_wrong = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
    !name.is_empty() && !name.starts_with('.') && !name.contains(is_wrong)
}

fn on_board(text: &str) -> Result<Vec<PartFootprint>> {
    let format = format_of(text)?;
    let mut parts = Vec::new();
    for form in footprints_of(text)? {
        let id = form.string(text, 0).unwrap_or_default();
        let name = id.rsplit(':').next().unwrap_or_default().to_string();
        let mut reference = String::new();
        for child in form.children(text) {
            if child.head(text) == "property" {
                let (field, value) = property(text, child)?;
                if field == "Reference" {
                    reference = value;
                }
            }
        }
        let own = if is_name(&name) {
            at_home(text, form).and_then(|own| in_library(&own, &name, format))
        } else {
            Err(anyhow::anyhow!("a file cannot have this name"))
        };
        let own = match own {
            Ok(text) => Exported::Drawn {
                drawn: Box::new(library_footprint(&text, &name)?),
                text,
            },
            Err(why) => Exported::Refused(format!("{why:#}")),
        };
        parts.push(PartFootprint {
            reference,
            name,
            own,
        });
    }
    Ok(parts)
}

/// A part that lies as in a library, without what its board and its symbol gave
/// it. The ids count from one, so the same footprint is the same file.
fn in_library(part: &str, name: &str, format: f64) -> Result<String> {
    let mut count = 0;
    let text = &with_ids(&without_fields(part)?, || {
        count += 1;
        numbered_id(count)
    });
    let root = Form::first(text).context("the footprint has no content")?;
    let mut edits = Edits::default();
    let own = root.string_span(text, 0);
    let own = own.context("the footprint has no name")?;
    edits.replace_span(
        own,
        format!(
            "{} (version {format}) (generator \"pcbcraft\") (generator_version \"{}\")",
            quoted(name),
            env!("CARGO_PKG_VERSION")
        ),
    );
    for child in root.children(text) {
        match child.head(text) {
            head if OWN.contains(&head) || OF_PART.contains(&head) => edits.remove(text, child),
            "property" => match property(text, child)?.0.as_str() {
                "Reference" => set_property(text, child, "REF**", &mut edits),
                "Value" => set_property(text, child, name, &mut edits),
                _ => {}
            },
            "attr" => {
                let mut words = child.text(text).trim_matches(['(', ')']).to_string();
                for mark in MARKS_OF_PART {
                    words = words.replace(&format!(" {mark}"), "");
                }
                match words.as_str() {
                    "attr" => edits.remove(text, child),
                    words => edits.replace(child, format!("({words})")),
                }
            }
            "pad" => set_pad(text, child, None, &mut edits),
            "zone" => {
                for own in child.children(text) {
                    if ["net", "net_name", "filled_polygon"].contains(&own.head(text)) {
                        edits.remove(text, own);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(edits.made_in(text))
}
