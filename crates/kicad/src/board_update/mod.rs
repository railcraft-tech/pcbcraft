//! Brings the text of a board in line with its schematic, as *Update PCB from
//! Schematic* does it in KiCad. What does not change stays letter by letter.

mod footprint;
mod netlist;
mod placed;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use pcbcraft_application::ports::{BoardUpdater, Definition, FoundFootprint, UpdatedBoard};
use pcbcraft_domain::board_update::{
    rows, BoardUpdate, PartUpdate, PlacedBoard, WantedPart, STANDARD_FIELDS,
};
use pcbcraft_domain::geometry::{outline_window, Placement, Point, Source, Window};
use pcbcraft_domain::validate::Violation;
use uuid::Uuid;

use crate::board_text::{board_sexp, TRANSFORMS};
use crate::closed_board::{self, filled_as_in, items_by_id, COPPER};
use crate::draft::move_footprint;
use crate::fabrication::{KiCad, Zones};
use crate::form::{Edits, Form};
use crate::geometry::parse_board;
use crate::layout::quoted;
use crate::libraries::{Libraries, Table};
use crate::net::{children, parse_sexp};
use crate::schematic::read;
use crate::schematic_edit::trial::Copy;
use crate::schematic_edit::write;
use crate::scratch::ScratchDir;
use footprint::{on_board, with_texts_of, InPlace, Placing};
use placed::{pad_numbers, place_of, placed_board};

/// The file of each page by its name, `/power/`. A sheet names the files below it
/// from its own folder, so what the netlist says of a file is not enough.
fn files_by_page(schematic: &Path) -> Result<BTreeMap<String, String>> {
    let own = read(schematic)?;
    let pages = own.pages.iter();
    let files = pages.map(|page| (page.name.clone(), own.sheets[page.sheet].file.clone()));
    Ok(files.collect())
}

impl BoardUpdater for KiCad {
    fn wanted(&self, schematic: &Path) -> Result<Vec<WantedPart>> {
        let folder = ScratchDir::new("netlist");
        let output = folder.join("board.net");
        let words = ["sch", "export", "netlist", "--output"].map(String::from);
        let files = [&output, schematic].map(|path| path.display().to_string());
        self.cli.run(&[&words[..], &files[..]].concat())?;
        let mut parts = netlist::wanted_parts(&std::fs::read_to_string(&output)?)?;
        let folder = schematic.parent().unwrap_or(Path::new("."));
        let files = files_by_page(schematic)?;
        let mut sheets: BTreeMap<PathBuf, bool> = BTreeMap::new();
        for part in &mut parts {
            let file = files.get(&part.sheet).unwrap_or(&part.sheet_file);
            let file = folder.join(file);
            let says = sheets.entry(file).or_insert_with_key(|file| {
                let text = std::fs::read_to_string(file);
                text.is_ok_and(|text| text.contains("(in_pos_files "))
            });
            part.says_positions = *says;
        }
        Ok(parts)
    }

    fn text(&self, board: &Path) -> Result<String> {
        closed_board::read(board)
    }

    fn placed(&self, text: &str) -> Result<PlacedBoard> {
        placed_board(text)
    }

    fn footprints(
        &self,
        board: &Path,
        text: &str,
        ids: &BTreeSet<&str>,
    ) -> Result<BTreeMap<String, FoundFootprint>> {
        let folder = board.parent().unwrap_or(Path::new("."));
        let libraries = Libraries::of(folder, Table::Footprints)?;
        let format = format_of(text)?;
        let mut found: BTreeMap<&str, Result<String, String>> = BTreeMap::new();
        for id in ids {
            let own = match libraries.footprint_text(id) {
                Ok(Some((_, own))) => Ok(own),
                Ok(None) => Err(format!("the library of {id} is not installed here")),
                Err(err) => Err(format!("{err:#}")),
            };
            found.insert(id, own);
        }
        self.upgrade(&mut found, format)?;
        let parts = board_sexp(text)?;
        let mut all = BTreeMap::new();
        for (id, own) in found {
            let own = match own {
                Ok(own) => FoundFootprint::Library(definition(own)?),
                Err(why) => match copy_from(text, &parts, id)? {
                    Some(own) => FoundFootprint::Board(definition(own)?),
                    None => FoundFootprint::Missing(why),
                },
            };
            all.insert(id.to_string(), own);
        }
        Ok(all)
    }

    fn updated(
        &self,
        text: &str,
        wanted: &[WantedPart],
        placed: &PlacedBoard,
        update: &BoardUpdate,
        footprints: &BTreeMap<String, FoundFootprint>,
    ) -> Result<UpdatedBoard> {
        let editor = Editor {
            text,
            root: Form::first(text).context("the board file has no content")?,
            wanted,
            placed,
            footprints,
            is_transform: format_of(text)? >= TRANSFORMS,
        };
        editor.updated(update)
    }

    fn check(
        &self,
        schematic: &Path,
        board: &Path,
        text: &str,
    ) -> Result<(Vec<Violation>, String)> {
        let sheets = read(schematic)?;
        let files = write(schematic, &sheets, &sheets)?;
        let copy = Copy::of(schematic, &sheets, files, &self.cli)?;
        let trial = copy.main.with_extension("kicad_pcb");
        std::fs::write(&trial, text)?;
        let rules = board.with_extension("kicad_dru");
        if rules.is_file() {
            std::fs::copy(&rules, trial.with_extension("kicad_dru"))
                .with_context(|| format!("copy {}", rules.display()))?;
        }
        let kicad = KiCad {
            cli: copy.cli.clone(),
        };
        let found = kicad.run_drc(&trial, Zones::RefillAndSave, true)?;
        let filled = std::fs::read_to_string(&trial)?;
        Ok((found, filled_as_in(text, &filled)?))
    }

    fn replace(&self, board: &Path, old: &str, new: &str) -> Result<PathBuf> {
        closed_board::replace(board, old, new)
    }
}

impl KiCad {
    /// Brings footprints of an older format to that of the board.
    fn upgrade(
        &self,
        found: &mut BTreeMap<&str, Result<String, String>>,
        format: f64,
    ) -> Result<()> {
        let is_old = |own: &String| format_of(own).unwrap_or(0.0) < format;
        let old: Vec<&str> = found
            .iter()
            .filter(|(_, own)| own.as_ref().is_ok_and(is_old))
            .map(|(id, _)| *id)
            .collect();
        if !old.is_empty() {
            let folder = ScratchDir::new("footprints");
            let [from, to] = ["old.pretty", "new.pretty"].map(|name| folder.join(name));
            std::fs::create_dir(&from)?;
            let file = |index: usize| format!("footprint-{index}.kicad_mod");
            for (index, id) in old.iter().enumerate() {
                if let Some(Ok(own)) = found.get(id) {
                    std::fs::write(from.join(file(index)), own)?;
                }
            }
            let words = ["fp", "upgrade", "--force", "--output"].map(String::from);
            let files = [&to, &from].map(|path| path.display().to_string());
            self.cli.run(&[&words[..], &files[..]].concat())?;
            for (index, id) in old.into_iter().enumerate() {
                let own = std::fs::read_to_string(to.join(file(index)));
                let own = own.with_context(|| format!("kicad-cli did not convert {id}"))?;
                found.insert(id, Ok(own));
            }
        }
        for (id, own) in found.iter_mut() {
            let Ok(text) = own else {
                continue;
            };
            let newer = format_of(text)?;
            if newer > format {
                *own = Err(format!(
                    "{id} has the format {newer}, and the board the older {format}. Save the \
                     board once in KiCad, or run `kicad-cli pcb upgrade` on it"
                ));
            }
        }
        Ok(())
    }
}

/// The date of the format of a file. Very old ones say none.
fn format_of(text: &str) -> Result<f64> {
    let root = Form::first(text).context("the file has no content")?;
    let version = root.child(text, "version");
    let version = version.and_then(|own| own.numbers(text).first().copied());
    Ok(version.unwrap_or(0.0))
}

fn definition(text: String) -> Result<Definition> {
    let item = parse_sexp(&text)?;
    let pads = pad_numbers(&item).collect();
    Ok(Definition { text, pads })
}

/// A part of the board with this footprint, as it would be in a library.
fn copy_from(text: &str, board: &crate::net::SExpr, id: &str) -> Result<Option<String>> {
    let parts = children(board).iter();
    let mut parts = parts.filter(|item| crate::net::head(item) == Some("footprint"));
    let Some(part) = parts.find(|item| crate::net::atom_at(item, 1) == Some(id)) else {
        return Ok(None);
    };
    let Some(form) = crate::sexp_util::item_id(part) else {
        return Ok(None);
    };
    let items = items_by_id(text)?;
    let Some(form) = items.get(form) else {
        return Ok(None);
    };
    let home = Placement {
        at: Point::new(0.0, 0.0),
        rotation: 0.0,
        back: false,
    };
    // One that only KiCad can turn is no source.
    let moved = moved(text, form.text(text), home).ok();
    moved.map(|own| without_fields(&own)).transpose()
}

/// A footprint without what the symbol of its part says.
fn without_fields(text: &str) -> Result<String> {
    let root = Form::first(text).context("the footprint has no content")?;
    let mut edits = Edits::default();
    for child in root.children(text) {
        if child.head(text) != "property" {
            continue;
        }
        match footprint::property(text, child)?.0.as_str() {
            "Reference" | "Value" => {}
            name if STANDARD_FIELDS.contains(&name) => {
                footprint::set_property(text, child, "", &mut edits);
            }
            _ => edits.remove(text, child),
        }
    }
    Ok(edits.made_in(text))
}

/// A small board with the layers of a large one and a single part.
fn alone(board: &str, footprint: &str) -> Result<String> {
    let root = Form::first(board).context("the board file has no content")?;
    let own = |name| root.child(board, name).map_or("", |form| form.text(board));
    Ok(format!(
        "(kicad_pcb {} {}\n\t{footprint}\n)",
        own("version"),
        own("layers")
    ))
}

/// A footprint of a board at another place.
fn moved(board: &str, footprint: &str, to: Placement) -> Result<String> {
    let text = alone(board, footprint)?;
    let root = Form::first(&text).context("the footprint has no content")?;
    let form = root.child(&text, "footprint");
    let form = form.context("this is no footprint")?;
    let mut edits = Edits::default();
    move_footprint(&text, root, form, to, &mut edits)?;
    let text = edits.made_in(&text);
    let form = Form::first(&text).and_then(|root| root.child(&text, "footprint"));
    let form = form.context("this is no footprint")?;
    Ok(form.text(&text).to_string())
}

/// The space that the things of a board take.
fn window(text: &str) -> Result<Option<Window>> {
    let board = parse_board(text)?;
    let shapes = board.shapes.iter();
    let shapes = shapes.filter(|shape| !matches!(shape.source, Source::Keepout | Source::Zone));
    Ok(shapes
        .map(|shape| outline_window(&shape.occupied))
        .reduce(|one, other| Window {
            x_min: one.x_min.min(other.x_min),
            x_max: one.x_max.max(other.x_max),
            y_min: one.y_min.min(other.y_min),
            y_max: one.y_max.max(other.y_max),
        }))
}

/// A board on its way to the new state.
struct Editor<'a> {
    text: &'a str,
    root: Form,
    wanted: &'a [WantedPart],
    placed: &'a PlacedBoard,
    footprints: &'a BTreeMap<String, FoundFootprint>,
    is_transform: bool,
}

impl Editor<'_> {
    fn updated(&self, update: &BoardUpdate) -> Result<UpdatedBoard> {
        let mut edits = Edits::default();
        let items = items_by_id(self.text)?;
        let form = |index: usize| {
            let part = &self.placed.parts[index];
            let form = items.get(&part.id).copied();
            form.with_context(|| format!("the footprint of {} has no id", part.reference))
        };
        let gone = update.left.iter().filter(|left| left.is_deleted);
        let gone = gone.flat_map(|left| &self.placed.copper[&left.net].free);
        for form in gone.filter_map(|id| items.get(id)) {
            edits.remove(self.text, *form);
        }
        for part in &update.parts {
            self.change(part, form(part.placed)?, &mut edits)?;
        }
        for extra in update.extra.iter().filter(|extra| extra.is_deleted) {
            edits.remove(self.text, form(extra.placed)?);
        }
        self.rename_copper(update, &mut edits);
        let added_at = self.add(&update.add, &mut edits)?;
        Ok(UpdatedBoard {
            text: edits.made_in(self.text),
            added_at,
        })
    }

    fn definition(&self, part: &WantedPart) -> Result<&str> {
        let found = self.footprints.get(&part.footprint);
        let found = found.and_then(FoundFootprint::definition);
        let found = found.with_context(|| format!("there is no footprint {}", part.footprint))?;
        Ok(&found.text)
    }

    fn change(&self, part: &PartUpdate, form: Form, edits: &mut Edits) -> Result<()> {
        let (old, wanted) = (&self.placed.parts[part.placed], &self.wanted[part.wanted]);
        let item = parse_sexp(form.text(self.text))?;
        let ([x, y], angle, is_back) = if self.is_transform {
            let board = board_sexp(&alone(self.text, form.text(self.text))?)?;
            let own = crate::sexp_util::child(&board, "footprint");
            place_of(own.context("this is no footprint")?)
        } else {
            place_of(&item)
        };
        if !part.is_exchanged {
            let place = InPlace {
                text: self.text,
                form,
                angle,
                is_back,
            };
            return place.update(wanted, &part.differences, edits);
        }
        let placing = Placing {
            id: &old.id,
            at: [x, y],
            is_transform: self.is_transform,
            is_locked: old.is_locked,
        };
        let wanted = &WantedPart {
            marks: wanted.marks_on(old.marks),
            ..wanted.clone()
        };
        let new = on_board(self.definition(wanted)?, wanted, &placing)?;
        let to = Placement {
            at: Point::new(x, y),
            rotation: angle,
            back: is_back,
        };
        let new = moved(self.text, &new, to)
            .with_context(|| format!("put a new footprint in the place of {}", old.reference))?;
        let is_same = old.footprint == wanted.footprint;
        let new = with_texts_of(&new, form.text(self.text), is_same)?;
        edits.replace(form, new);
        Ok(())
    }

    fn rename_copper(&self, update: &BoardUpdate, edits: &mut Edits) {
        if update.nets.is_empty() {
            return;
        }
        for form in self.root.children(self.text) {
            let head = form.head(self.text);
            if head != "zone" && !COPPER.contains(&head) {
                continue;
            }
            let Some(net) = form.child(self.text, "net") else {
                continue;
            };
            let name = net.string(self.text, 0);
            let mut moves = update.nets.iter();
            if let Some(own) = moves.find(|own| Some(&own.from) == name.as_ref()) {
                edits.replace(net, format!("(net {})", quoted(&own.to)));
            }
        }
    }

    /// New parts stand behind the other footprints in the file.
    fn add(&self, parts: &[usize], edits: &mut Edits) -> Result<Vec<[f64; 2]>> {
        if parts.is_empty() {
            return Ok(Vec::new());
        }
        let mut spaces: BTreeMap<&str, Window> = BTreeMap::new();
        for index in parts {
            let part = &self.wanted[*index];
            if !spaces.contains_key(part.footprint.as_str()) {
                let text = self.part(part, [0.0, 0.0])?;
                let space = window(&alone(self.text, &text)?)?;
                let space = space.unwrap_or(Window::square(0.0, 0.0, 1.0));
                spaces.insert(&part.footprint, space);
            }
        }
        let sized: Vec<(&str, Window)> = parts
            .iter()
            .map(|index| {
                let part = &self.wanted[*index];
                (part.sheet.as_str(), spaces[part.footprint.as_str()])
            })
            .collect();
        let places = rows(window(self.text)?, &sized);
        ensure!(places.len() == parts.len(), "a new part has no place");
        let forms = self.root.children(self.text);
        let last = forms.iter().rev();
        let last = last
            .clone()
            .find(|form| form.head(self.text) == "footprint");
        let end = last
            .or(forms.last())
            .map_or(self.root.end - 1, |form| form.end);
        let mut added_at = Vec::new();
        for (index, place) in parts.iter().zip(places) {
            let at = [place.x, place.y];
            edits.insert(end, format!("\n\t{}", self.part(&self.wanted[*index], at)?));
            added_at.push(at);
        }
        Ok(added_at)
    }

    fn part(&self, part: &WantedPart, at: [f64; 2]) -> Result<String> {
        let id = Uuid::new_v4().to_string();
        let placing = Placing {
            id: &id,
            at,
            is_transform: self.is_transform,
            is_locked: false,
        };
        on_board(self.definition(part)?, part, &placing)
            .with_context(|| format!("make the footprint of {}", part.reference))
    }
}
