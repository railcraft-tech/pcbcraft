//! Reads the schematic of a project into `pcbcraft_domain::schematic`.

mod sheet;
mod symbol;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{ensure, Context, Result};
use pcbcraft_domain::schematic::{Page, Schematic, Use};
use pcbcraft_domain::variant::Variant;

use crate::memo::Memo;
use crate::net::project_name;
use crate::variants;
use sheet::SheetFile;

pub(crate) use sheet::place_of;
pub(crate) use symbol::{field, lib_symbol};

/// Sheets deeper than this lead back to themselves.
const DEEPEST: usize = 32;

static SHEETS: Memo<SheetFile> = Memo::new();

/// All sheets below the main one. A sheet that several boxes show is read once.
pub fn read(main: &Path) -> Result<Schematic> {
    let project = project_name(main);
    let folder = main.parent().unwrap_or_else(|| Path::new("."));
    let settings = settings(&main.with_extension("kicad_pro"));
    let mut reading = Reading {
        project,
        folder,
        read: Vec::new(),
        places: HashMap::new(),
        schematic: Schematic {
            aliases: settings.aliases,
            variants: variants::in_project_file(main).unwrap_or_default(),
            ..Schematic::default()
        },
    };
    let several = settings.sheets.len() > 1;
    let tops = if several {
        settings.sheets
    } else {
        vec![(String::new(), main.to_path_buf())]
    };
    for (name, file) in tops {
        let file = folder.join(file);
        let sheet = reading.sheet(&file)?;
        let id = &reading.schematic.sheets[sheet].id;
        let path = format!("/{id}");
        let name = if several {
            format!("/{name}/")
        } else {
            "/".to_string()
        };
        reading.add_page(path, name, sheet, None, 0)?;
    }
    Ok(reading.finish())
}

struct Reading<'a> {
    project: String,
    folder: &'a Path,
    read: Vec<Arc<SheetFile>>,
    /// Where each file is in the list of sheets.
    places: HashMap<PathBuf, usize>,
    schematic: Schematic,
}

impl Reading<'_> {
    fn sheet(&mut self, file: &Path) -> Result<usize> {
        if let Some(place) = self.places.get(file) {
            return Ok(*place);
        }
        let read = SHEETS.get_or_build(file, &self.project, || {
            let text = std::fs::read_to_string(file)?;
            sheet::sheet(&text, &self.project)
        });
        let read = read.with_context(|| format!("cannot read the sheet {}", file.display()))?;
        let mut sheet = read.sheet.clone();
        let own = file.strip_prefix(self.folder).unwrap_or(file);
        sheet.file = own.to_string_lossy().into_owned();
        self.schematic.sheets.push(sheet);
        self.schematic.aliases.extend(read.aliases.iter().cloned());
        self.read.push(read);
        self.places.insert(file.to_path_buf(), self.read.len() - 1);
        Ok(self.read.len() - 1)
    }

    fn add_page(
        &mut self,
        path: String,
        name: String,
        sheet: usize,
        parent: Option<(usize, String)>,
        depth: usize,
    ) -> Result<()> {
        ensure!(depth < DEEPEST, "the sheet {name} contains itself");
        let page = self.schematic.pages.len();
        let boxes = self.schematic.sheets[sheet].boxes.clone();
        self.schematic.pages.push(Page {
            path: path.clone(),
            name: name.clone(),
            number: String::new(),
            sheet,
            parent,
        });
        for inner in boxes {
            // The file of a box is relative to the sheet that has the box.
            let from = Path::new(&self.schematic.sheets[sheet].file);
            let file = from.parent().unwrap_or(Path::new("")).join(&inner.file);
            let child = self.sheet(&self.folder.join(file))?;
            self.add_page(
                format!("{path}/{}", inner.id),
                format!("{name}{}/", inner.name),
                child,
                Some((page, inner.id)),
                depth + 1,
            )?;
        }
        Ok(())
    }

    /// Fills in what the files of other sheets say: page numbers, and before
    /// KiCad 7 the references.
    fn finish(mut self) -> Schematic {
        let sheets = self.read.iter();
        let named: BTreeSet<&String> = sheets.flat_map(|sheet| &sheet.variants).collect();
        let is_listed = |name: &String| {
            let mut listed = self.schematic.variants.iter();
            listed.any(|own| own.name == *name)
        };
        let unlisted: BTreeSet<String> = named
            .into_iter()
            .filter(|name| !is_listed(name))
            .cloned()
            .collect();
        let variants = unlisted.iter().map(|name| Variant {
            name: name.clone(),
            ..Variant::default()
        });
        self.schematic.variants.extend(variants);
        self.schematic.unlisted_variants = unlisted;
        let main = self.schematic.pages[0].path.clone();
        for page in &mut self.schematic.pages {
            // Older files leave the main sheet out of the path.
            let short = page.path.strip_prefix(&main).unwrap_or(&page.path);
            let short = if short.is_empty() { "/" } else { short };
            let mut numbers = self.read.iter().filter_map(|file| {
                let number = file.numbers.get(&page.path);
                number.or_else(|| file.numbers.get(short))
            });
            page.number = numbers.next().cloned().unwrap_or_default();
            let sheet = &mut self.schematic.sheets[page.sheet];
            for symbol in &mut sheet.symbols {
                if symbol.uses.iter().any(|used| used.path == page.path) {
                    continue;
                }
                let own = format!("{}/{}", short.trim_end_matches('/'), symbol.id);
                if let Some((reference, unit)) = self.read[0].references.get(&own) {
                    symbol.uses.push(Use::new(&page.path, reference, *unit));
                }
            }
        }
        self.schematic
    }
}

/// What the project file says about the schematic.
#[derive(Default)]
struct Settings {
    aliases: Vec<(String, Vec<String>)>,
    /// The sheets that are below no other: name and file.
    sheets: Vec<(String, PathBuf)>,
}

fn settings(project: &Path) -> Settings {
    let text = std::fs::read_to_string(project).unwrap_or_default();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let schematic = &json["schematic"];
    let aliases = schematic["bus_aliases"].as_object().into_iter().flatten();
    let sheets = schematic["top_level_sheets"].as_array();
    Settings {
        aliases: aliases
            .map(|(name, members)| {
                let members = members.as_array().into_iter().flatten();
                let members = members.filter_map(|member| member.as_str().map(str::to_string));
                (name.clone(), members.collect())
            })
            .collect(),
        sheets: sheets
            .into_iter()
            .flatten()
            .filter_map(|sheet| {
                let name = sheet["name"].as_str()?.to_string();
                Some((name, PathBuf::from(sheet["filename"].as_str()?)))
            })
            .collect(),
    }
}
