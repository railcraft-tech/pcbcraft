//! Writes a changed schematic as files of KiCad 10 or 11.

mod items;
#[cfg(test)]
mod kicad_tests;
mod sheet;
mod store;
#[cfg(test)]
mod tests;
pub(crate) mod trial;

use std::cell::OnceCell;
use std::path::Path;
use std::sync::Arc;

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_application::ports::SheetFile;
use pcbcraft_domain::schematic::{
    paper_size, Difference, Identified, LibSymbol, Schematic, Sheet, Symbol,
};
use uuid::Uuid;

use crate::form::Form;
use crate::layout::laid_out;
use crate::libraries::{renamed, Libraries, Table};
use crate::net::{parse_sexp, project_name};
use crate::schematic::lib_symbol;
pub(crate) use sheet::KICAD_10;
use sheet::{Around, SheetText};

/// The file of a schematic with nothing on it. KiCad 11 reads the format of KiCad
/// 10 too.
pub(crate) fn empty_schematic() -> Result<String> {
    let sheet = Sheet {
        id: Uuid::new_v4().to_string(),
        paper: paper_size("A4", false).context("there is no such paper")?,
        ..Sheet::default()
    };
    Ok(SheetText::empty(&sheet, KICAD_10)?.text)
}

/// The definition of a symbol as a sheet keeps it.
pub(super) struct Definition(String);

impl Definition {
    /// Its text under another name, for a place in `depth` other forms.
    fn called(&self, id: &str, depth: usize) -> String {
        let name = id.split_once(':').map_or(id, |(_, name)| name);
        laid_out(&renamed(&self.0, name, id), depth)
    }

    fn flag(&self, name: &str) -> Option<&str> {
        let form = Form::first(&self.0)?.child(&self.0, name)?;
        Some(form.text(&self.0))
    }

    /// Whether it has `(name yes)`.
    fn says(&self, name: &str) -> bool {
        self.flag(name).is_some_and(|flag| flag.contains("yes"))
    }
}

/// All sheets of a changed schematic, with a new text for those that differ.
/// `main` is the file of the main sheet as `old` was read from it. New things
/// have KiCad's ids already.
pub(crate) fn write(main: &Path, old: &Schematic, new: &Schematic) -> Result<Vec<SheetFile>> {
    let folder = main.parent().unwrap_or(Path::new("."));
    let mut files = Vec::new();
    for sheet in &old.sheets {
        let path = folder.join(&sheet.file);
        let text = std::fs::read_to_string(&path);
        let text = text.with_context(|| format!("cannot read the sheet {}", path.display()))?;
        files.push(SheetText::new(text)?);
    }
    let writer = Writer {
        project: project_name(main),
        folder,
        old,
        new,
        files,
        libraries: OnceCell::new(),
    };
    let sheets = new.sheets.iter().enumerate().map(|(index, sheet)| {
        let is_other = old.sheets.get(index) != Some(sheet);
        let after = is_other.then(|| writer.sheet(index, sheet)).transpose();
        Ok(SheetFile {
            file: sheet.file.clone(),
            before: writer.files.get(index).map(|file| file.text.clone()),
            after: after.with_context(|| format!("cannot write {}", sheet.file))?,
        })
    });
    sheets.collect()
}

/// Whether two readings are the same schematic. The order on a sheet and the names
/// of its copies of library symbols do not count.
fn same(wanted: &Schematic, found: &Schematic) -> Result<()> {
    let pages = |schematic: &Schematic| -> Vec<_> {
        let pages = schematic.pages.iter();
        let pages = pages.map(|page| {
            let above = page.parent.as_ref();
            let above = above.map(|(above, id)| (schematic.pages[*above].path.clone(), id.clone()));
            let file = schematic.sheets[page.sheet].file.clone();
            (
                page.path.clone(),
                page.name.clone(),
                page.number.clone(),
                above,
                file,
            )
        });
        let mut pages: Vec<_> = pages.collect();
        pages.sort();
        pages
    };
    ensure!(pages(wanted) == pages(found), "the pages are different");
    for sheet in &wanted.sheets {
        let mut others = found.sheets.iter();
        let other = others.find(|other| other.file == sheet.file);
        let other = other.with_context(|| format!("{} is missing", sheet.file))?;
        same_sheet(&plain(sheet), &plain(other)).with_context(|| sheet.file.clone())?;
    }
    Ok(())
}

/// A sheet without what [`same`] does not compare.
fn plain(sheet: &Sheet) -> Sheet {
    let mut sheet = sheet.clone();
    for symbol in &mut sheet.symbols {
        symbol.lib = Arc::new(LibSymbol {
            id: String::new(),
            ..(*symbol.lib).clone()
        });
        symbol.uses.sort_by(|one, other| one.path.cmp(&other.path));
    }
    for group in &mut sheet.groups {
        group.members.sort();
    }
    sheet
}

fn same_sheet(wanted: &Sheet, found: &Sheet) -> Result<()> {
    fn compare<T: Identified + PartialEq + std::fmt::Debug>(
        wanted: &[T],
        found: &[T],
    ) -> Result<()> {
        let difference = Difference::between(wanted, found);
        if let Some(own) = difference.removed.first() {
            bail!("{} is not there", own.id());
        }
        if let Some(own) = difference.added.first() {
            bail!("{} is there and should not be", own.id());
        }
        if let Some((wanted, found)) = difference.changed.first() {
            bail!("{} is different: {wanted:?} is {found:?}", wanted.id());
        }
        Ok(())
    }
    compare(&wanted.symbols, &found.symbols)?;
    compare(&wanted.wires, &found.wires)?;
    compare(&wanted.junctions, &found.junctions)?;
    compare(&wanted.no_connects, &found.no_connects)?;
    compare(&wanted.labels, &found.labels)?;
    compare(&wanted.boxes, &found.boxes)?;
    compare(&wanted.notes, &found.notes)?;
    compare(&wanted.groups, &found.groups)?;
    ensure!(
        (&wanted.id, &wanted.title, wanted.paper) == (&found.id, &found.title, found.paper)
            && wanted.stamp == found.stamp,
        "the head of the sheet is different"
    );
    Ok(())
}

struct Writer<'a> {
    project: String,
    folder: &'a Path,
    old: &'a Schematic,
    new: &'a Schematic,
    /// The files of the old sheets, in their order.
    files: Vec<SheetText>,
    libraries: OnceCell<Libraries>,
}

impl Writer<'_> {
    fn sheet(&self, index: usize, new: &Sheet) -> Result<String> {
        let (nothing, empty);
        let (old, file) = match (self.old.sheets.get(index), self.files.get(index)) {
            (Some(old), Some(file)) => {
                file.format(&new.file)?;
                (old, file)
            }
            _ => {
                nothing = Sheet {
                    paper: new.paper,
                    ..Sheet::default()
                };
                let format = self.files[0].format(&self.old.sheets[0].file)?;
                empty = SheetText::empty(new, format)?;
                (&nothing, &empty)
            }
        };
        let around = Around {
            project: &self.project,
            numbers: &|id| self.numbers(index, id),
            elsewhere: &|id| self.elsewhere(id),
            definition: &|symbol| self.definition(symbol),
        };
        file.changed(old, new, &around)
    }

    fn numbers(&self, sheet: usize, id: &str) -> Vec<(String, String)> {
        let pages = &self.new.pages;
        let own = pages.iter().filter_map(|page| {
            let (above, own) = page.parent.as_ref()?;
            let above = &pages[*above];
            let is_it = above.sheet == sheet && own == id;
            is_it.then(|| (above.path.clone(), page.number.clone()))
        });
        own.collect()
    }

    fn elsewhere(&self, id: &str) -> Option<(&str, &Symbol)> {
        let mut sheets = self.old.sheets.iter().zip(&self.files);
        sheets.find_map(|(sheet, file)| {
            let symbol = sheet.symbols.iter().find(|symbol| symbol.id == id)?;
            Some((file.form(id)?, symbol))
        })
    }

    /// A symbol that was copied from one of the schematic has the definition of
    /// that one. Others come from a library.
    fn definition(&self, symbol: &Symbol) -> Result<Definition> {
        for (sheet, file) in self.old.sheets.iter().zip(&self.files) {
            let mut own = sheet.symbols.iter();
            let same = own.find(|own| {
                (own.id == symbol.id && own.lib == symbol.lib) || Arc::ptr_eq(&own.lib, &symbol.lib)
            });
            if let Some(text) = same.and_then(|same| file.definition(&same.lib.id)) {
                return Ok(Definition(text.to_string()));
            }
        }
        let libraries = match self.libraries.get() {
            Some(libraries) => libraries,
            None => {
                let own = Libraries::of(self.folder, Table::Symbols)?;
                self.libraries.get_or_init(|| own)
            }
        };
        let text = libraries.definition(&symbol.lib_id)?;
        let is_the_same = lib_symbol(&parse_sexp(&text)?, &symbol.lib_id).is_like(&symbol.lib);
        ensure!(
            is_the_same,
            "the library symbol {} changed since the draft was made. Make the draft again",
            symbol.lib_id
        );
        Ok(Definition(text))
    }
}
