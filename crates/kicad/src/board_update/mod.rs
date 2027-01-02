//! Brings the text of a board in line with its schematic, as *Update PCB from
//! Schematic* does it in KiCad. What does not change stays letter by letter.

mod export;
mod footprint;
mod netlist;
mod pads;
mod placed;
#[cfg(test)]
mod tests;
mod texts;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use pcbcraft_application::ports::{BoardUpdater, Definition, FoundFootprint, UpdatedBoard};
use pcbcraft_domain::board_update::{
    rows, BoardUpdate, NewPart, PartUpdate, PlacedBoard, Wanted, WantedPart, STANDARD_FIELDS,
};
use pcbcraft_domain::footprint::{
    added_drawings, changed_settings, changes, set_by_hand, Settings,
};
use pcbcraft_domain::geometry::{opposite_layer, outline_window, Placement, Point, Source, Window};
use pcbcraft_domain::schematic::{Page, Schematic, TitleBlock};
use pcbcraft_domain::validate::Violation;
use pcbcraft_domain::variant::{Variant, Variation};
use uuid::Uuid;

use crate::board_text::{board_sexp, TRANSFORMS};
use crate::closed_board::{self, filled_as_in, items_by_id, COPPER};
use crate::draft::move_footprint;
use crate::fabrication::{KiCad, Zones};
use crate::form::{Edits, Form};
use crate::geometry::{library_footprint, parse_board};
use crate::layout::{laid_out, quoted};
use crate::libraries::{Libraries, Table};
use crate::net::parse_sexp;
use crate::netlist::Netlist;
use crate::schematic::read;
use crate::schematic_edit::trial::Copy;
use crate::schematic_edit::write;
use crate::scratch::ScratchDir;
use crate::title_block::written;
use crate::variants;
use footprint::{on_board, InPlace, Placing};
use pads::{settings_of, shown, with_settings};
use placed::{pad_numbers, place_of, placed_board};
use texts::{changed_by_hand, reset_texts, with_texts_of, with_texts_of_most};

/// One of these is in every board, and the list of variants stands behind them.
const BEFORE_VARIANTS: [&str; 4] = ["version", "layers", "setup", "property"];

/// The file of each page by its name, `/power/`. A sheet names the files below it
/// from its own folder, so what the netlist says of a file is not enough.
fn files_by_page(schematic: &Schematic) -> BTreeMap<String, String> {
    let file = |page: &Page| schematic.sheets[page.sheet].file.clone();
    let pages = schematic.pages.iter();
    pages.map(|page| (page.name.clone(), file(page))).collect()
}

impl BoardUpdater for KiCad {
    fn wanted(&self, schematic: &Path) -> Result<Wanted> {
        let list = Netlist::for_board(&self.cli, schematic)?;
        let mut parts = netlist::wanted_parts(&list);
        let folder = schematic.parent().unwrap_or(Path::new("."));
        let schematic = read(schematic)?;
        let files = files_by_page(&schematic);
        let fitted = schematic.fitted_parts();
        let variants = schematic.variants.clone();
        let mut sheets: BTreeMap<PathBuf, bool> = BTreeMap::new();
        for part in &mut parts {
            let file = files.get(&part.sheet).unwrap_or(&part.sheet_file);
            let file = folder.join(file);
            let says = sheets.entry(file).or_insert_with_key(|file| {
                let text = std::fs::read_to_string(file);
                text.is_ok_and(|text| text.contains("(in_pos_files "))
            });
            part.says_positions = *says;
            let fitted = fitted.get(part.reference.as_str());
            part.other_footprints = fitted.map_or_else(BTreeMap::new, |own| own.footprints.clone());
            for Variant { name, .. } in &variants {
                let own = fitted.and_then(|own| own.variants.get(name)).cloned();
                let own = own.unwrap_or_else(|| Variation::new(name));
                let has = |field: &str| {
                    field == "Value" || part.fields.iter().any(|(own, _)| own == field)
                };
                let own = own.on_footprint(has);
                part.variants.insert(name.clone(), own);
            }
        }
        let main = schematic.sheets.into_iter().next().unwrap_or_default();
        let title = TitleBlock {
            title: main.title,
            stamp: main.stamp,
        };
        Ok(Wanted {
            parts,
            variants,
            title,
        })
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
        let mut all = BTreeMap::new();
        for (id, own) in found {
            let copies = copies_of(text, id)?;
            let known = |own: &str| {
                let text = with_texts_of_most(own, &copies)?;
                anyhow::Ok(Definition {
                    original: own.to_string(),
                    ..definition(text)?
                })
            };
            let own = match (own, copies.first()) {
                (Ok(own), _) => FoundFootprint::Library(known(&own)?),
                (Err(_), Some(own)) => FoundFootprint::Board(known(&without_fields(own)?)?),
                (Err(why), None) => FoundFootprint::Missing(why),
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
    Ok(Definition {
        original: text.clone(),
        text,
        pads,
    })
}

/// The parts of a board.
fn footprints_of(text: &str) -> Result<Vec<Form>> {
    let root = Form::first(text).context("the board file has no content")?;
    let forms = root.children(text).into_iter();
    Ok(forms
        .filter(|form| form.head(text) == "footprint")
        .collect())
}

/// The parts of the board with this footprint, as they would be in a library.
/// One that only KiCad can turn is not among them.
fn copies_of(text: &str, id: &str) -> Result<Vec<String>> {
    let forms = footprints_of(text)?.into_iter();
    let forms = forms.filter(|form| form.string(text, 0).as_deref() == Some(id));
    Ok(forms.filter_map(|form| at_home(text, form).ok()).collect())
}

/// A part of the board as if it lay in a library: on the front and not turned.
fn at_home(board: &str, footprint: Form) -> Result<String> {
    let home = Placement {
        at: Point::new(0.0, 0.0),
        rotation: 0.0,
        back: false,
    };
    moved(board, footprint.text(board), home)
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

/// A part before it is made anew.
struct Before {
    /// It gets its own footprint again, or one that is drawn the same.
    is_same: bool,
    is_as_large: bool,
    /// The names of the texts that are not as its library has them.
    moved_texts: BTreeSet<String>,
    /// With the footprint that it had, all of them, and otherwise those that its
    /// library does not have.
    settings: Vec<Settings>,
    /// As far as its library is known.
    added_drawings: BTreeMap<String, usize>,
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
        let mut made_anew = Vec::new();
        for part in &update.parts {
            made_anew.extend(self.change(part, form(part.placed)?, &mut edits)?);
        }
        for extra in update.extra.iter().filter(|extra| extra.is_deleted) {
            edits.remove(self.text, form(extra.placed)?);
        }
        self.rename_copper(update, &mut edits);
        self.list_variants(&update.variants, &mut edits);
        if let Some(title) = &update.title {
            self.write_title(title, &mut edits)?;
        }
        let added_at = self.add(&update.add, &mut edits)?;
        Ok(UpdatedBoard {
            text: edits.made_in(self.text),
            added_at,
            made_anew,
        })
    }

    fn definition(&self, part: &WantedPart) -> Result<&str> {
        let found = self.footprints.get(&part.footprint);
        let found = found.and_then(FoundFootprint::definition);
        let found = found.with_context(|| format!("there is no footprint {}", part.footprint))?;
        Ok(&found.text)
    }

    /// What became of a part that was made anew, or nothing for one that only
    /// got other texts, marks, or nets.
    fn change(&self, part: &PartUpdate, form: Form, edits: &mut Edits) -> Result<Option<NewPart>> {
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
                variants: wanted.variants_on(&old.variants),
            };
            place.update(wanted, &part.differences, edits)?;
            return Ok(None);
        }
        let placing = Placing {
            id: &old.id,
            at: [x, y],
            is_transform: self.is_transform,
            is_locked: old.is_locked,
            is_board_only: old.is_board_only && wanted.placed_id.is_some(),
        };
        let wanted = &WantedPart {
            marks: wanted.marks_on(old.marks),
            variants: wanted.variants_on(&old.variants),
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
        let before = self.before(form, &old.footprint, wanted)?;
        let text = form.text(self.text);
        let is_kept = before.is_same && !part.resets_pads;
        let library = settings_of(self.definition(wanted)?)?;
        let changes = changed_settings(&before.settings, &library, is_kept);
        let new = with_settings(&new, &changes)?;
        let stays = |name: &str| {
            before.is_same || (before.is_as_large && before.moved_texts.contains(name))
        };
        let new = with_texts_of(&new, text, stays)?;
        let reset_texts = reset_texts(&new, text, &before.moved_texts)?;
        edits.replace(form, new);
        // They were counted on a part that lies in front.
        let lost = before.added_drawings.into_iter();
        let lost = lost.map(|(layer, count)| match is_back {
            true => (opposite_layer(&layer, &[]), count),
            false => (layer, count),
        });
        Ok(Some(NewPart {
            lost_drawings: lost.collect(),
            reference: wanted.reference.clone(),
            settings: changes.into_iter().map(|own| shown(own.setting)).collect(),
            reset_texts,
        }))
    }

    /// What a part was before it is made anew as `wanted` has it.
    fn before(&self, part: Form, footprint: &str, wanted: &WantedPart) -> Result<Before> {
        let text = part.text(self.text);
        let is_same = footprint == wanted.footprint;
        // One that only KiCad can turn cannot be compared, so nothing of it is
        // known to be usual.
        let Ok(home) = at_home(self.text, part) else {
            return Ok(Before {
                is_same,
                is_as_large: false,
                moved_texts: changed_by_hand(text, None)?,
                settings: settings_of(text)?,
                added_drawings: BTreeMap::new(),
            });
        };
        let drawn = library_footprint(&home, footprint)?;
        let new = library_footprint(self.definition(wanted)?, &wanted.footprint)?;
        // It can also look as another one, such as after it was taken into a
        // library.
        let is_same = is_same || changes(&drawn, &new).is_empty();
        let library = match self.footprints.get(footprint) {
            Some(FoundFootprint::Library(own)) => Some(&own.original),
            _ => None,
        };
        let settings = settings_of(&home)?;
        let added_drawings = match library {
            Some(library) => added_drawings(&drawn, &library_footprint(library, footprint)?),
            None => BTreeMap::new(),
        };
        Ok(Before {
            added_drawings,
            is_same,
            is_as_large: drawn.is_as_large_as(&new),
            moved_texts: changed_by_hand(&home, library.map(String::as_str))?,
            // One with another name is another footprint, also when it is drawn the same:
            // what its old library says was never set by hand.
            settings: match library.filter(|_| footprint != wanted.footprint) {
                Some(library) => set_by_hand(&settings, &settings_of(library)?),
                None => settings,
            },
        })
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

    /// Behind the size of the paper, as KiCad has it.
    fn write_title(&self, title: &TitleBlock, edits: &mut Edits) -> Result<()> {
        let new = written(&title.title, &title.stamp).unwrap_or_default();
        let new = laid_out(&new, 1);
        if let Some(old) = self.root.child(self.text, "title_block") {
            edits.replace(old, new);
            return Ok(());
        }
        let mut before = ["paper", "general", "version"].iter();
        let before = before.find_map(|name| self.root.child(self.text, name));
        let before = before.context("the board file does not say its version")?;
        edits.insert(before.end, format!("\n\t{new}"));
        Ok(())
    }

    /// Behind the setup and the texts of the board, as KiCad has them.
    fn list_variants(&self, new: &[Variant], edits: &mut Edits) {
        if new.is_empty() {
            return;
        }
        let mut all = self.placed.variants.clone();
        for own in new {
            match all.iter_mut().find(|old| old.name == own.name) {
                Some(old) => *old = own.clone(),
                None => all.push(own.clone()),
            }
        }
        let list = laid_out(&variants::board_list(&all), 1);
        if let Some(old) = self.root.child(self.text, "variants") {
            edits.replace(old, list);
            return;
        }
        let children = self.root.children(self.text);
        let mut before = children.iter().rev();
        let before = before.find(|own| BEFORE_VARIANTS.contains(&own.head(self.text)));
        if let Some(before) = before {
            edits.insert(before.end, format!("\n\t{list}"));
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
            is_board_only: false,
        };
        on_board(self.definition(part)?, part, &placing)
            .with_context(|| format!("make the footprint of {}", part.reference))
    }
}
