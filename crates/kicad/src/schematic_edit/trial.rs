//! A copy of a project with a change in it, for KiCad to look at.

use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use anyhow::{ensure, Context, Result};
use pcbcraft_application::ports::{
    ErcFinding, SchematicFiles, SchematicTrial, SheetFile, TrialNet,
};
use pcbcraft_domain::schematic::Schematic;

use super::sheet::{SheetText, KICAD_11};
use super::store::copy_of;
use super::{same, write};
use crate::erc::parse_erc;
use crate::libraries::{settings_folder, Libraries, Table};
use crate::netlist::parse_design;
use crate::schematic::read;
use crate::scratch::{copy_library_tables, ScratchDir};
use crate::{KiCad, KiCadCli};

impl SchematicFiles for KiCad {
    fn read(&self, main: &Path) -> Result<Schematic> {
        read(main)
    }

    fn can_change(&self, main: &Path, schematic: &Schematic) -> Result<()> {
        let folder = main.parent().unwrap_or(Path::new("."));
        let mut newest = 0;
        for sheet in &schematic.sheets {
            let text = fs::read_to_string(folder.join(&sheet.file));
            let text = text.with_context(|| format!("cannot read the sheet {}", sheet.file))?;
            newest = newest.max(SheetText::new(text)?.format(&sheet.file)?);
        }
        if newest >= KICAD_11 {
            let version = self.cli.version()?;
            ensure!(
                version.0 >= 11,
                "the sheets have the format of KiCad 11, and {} is that of KiCad {}.{}. Set \
                 KICAD_CLI to the kicad-cli of KiCad 11",
                self.cli.bin.display(),
                version.0,
                version.1
            );
        }
        Ok(())
    }

    fn trial(
        &self,
        main: &Path,
        old: &Schematic,
        new: &Schematic,
    ) -> Result<Box<dyn SchematicTrial>> {
        ensure!(
            read(main)? == *old,
            "the schematic was saved since the draft was made. Make the draft again"
        );
        for sheet in &new.sheets[old.sheets.len()..] {
            // It may belong to another project, or be left from this one.
            ensure!(
                !main.with_file_name(&sheet.file).exists(),
                "the file {} is there already. Give the new sheet another one with file",
                sheet.file
            );
        }
        let sheets = write(main, old, new)?;
        let copy = Copy::of(main, new, sheets, &self.cli)?;
        same(new, &read(&copy.main)?).context(
            "pcbcraft wrote something else than the draft says. Nothing was saved. Please report it",
        )?;
        Ok(Box::new(copy))
    }
}

pub(crate) struct Copy {
    folder: ScratchDir,
    pub main: PathBuf,
    /// The main sheet of the project.
    origin: PathBuf,
    sheets: Vec<SheetFile>,
    pub cli: KiCadCli,
    /// The files of KiCad's drawings, by the names of the pages.
    drawings: HashMap<String, String>,
    is_drawn: Mutex<bool>,
}

impl Copy {
    /// Copies what KiCad needs to read the schematic, with the new texts of
    /// `sheets`.
    pub fn of(
        main: &Path,
        schematic: &Schematic,
        sheets: Vec<SheetFile>,
        cli: &KiCadCli,
    ) -> Result<Self> {
        let folder = ScratchDir::new("schematic");
        let from = main.parent().unwrap_or(Path::new("."));
        // Sheets beside the folder of the project stay beside it.
        let up = |sheet: &SheetFile| {
            let parts = Path::new(&sheet.file).components();
            parts.filter(|part| *part == Component::ParentDir).count()
        };
        let mut home = folder.to_path_buf();
        for _ in 0..sheets.iter().map(up).max().unwrap_or(0) {
            home.push(ABOVE);
        }
        home.push(PROJECT);
        fs::create_dir_all(&home)?;
        for SheetFile {
            file,
            before,
            after,
        } in &sheets
        {
            if Path::new(file).is_absolute() {
                ensure!(
                    after.is_none(),
                    "{file} is a sheet with a full path. Give it one that starts at the project"
                );
                continue;
            }
            let to = home.join(file);
            if let Some(above) = to.parent() {
                fs::create_dir_all(above)?;
            }
            let text = after.as_ref().or(before.as_ref());
            fs::write(&to, text.map_or("", String::as_str))?;
        }
        let name = main.file_name().context("the main sheet has no name")?;
        let project = Path::new(name).with_extension("kicad_pro");
        if from.join(&project).is_file() {
            fs::copy(from.join(&project), home.join(&project))?;
        }
        copy_library_tables(from, &home)?;
        Ok(Self {
            main: home.join(name),
            origin: main.to_path_buf(),
            sheets,
            cli: KiCadCli {
                bin: cli.bin.clone(),
                settings: settings(&folder, from, schematic)?,
            },
            folder,
            drawings: drawings(schematic),
            is_drawn: Mutex::new(false),
        })
    }

    fn run(&self, words: &[&str], output: &Path) -> Result<()> {
        let mut args: Vec<String> = words.iter().map(|word| word.to_string()).collect();
        args.extend([output, &self.main].map(|path| path.display().to_string()));
        self.cli.run(&args).map(drop)
    }
}

impl SchematicTrial for Copy {
    fn nets(&self) -> Result<Vec<TrialNet>> {
        let output = self.folder.join("nets.xml");
        let words = [
            "sch", "export", "netlist", "--format", "kicadxml", "--output",
        ];
        self.run(&words, &output)?;
        let (_, groups) = parse_design(&fs::read_to_string(&output)?)?;
        let nets = groups.into_iter().map(|group| TrialNet {
            pins: group
                .pins
                .into_iter()
                .map(|pin| (pin.reference, pin.number))
                .collect(),
            name: group.name,
        });
        Ok(nets.collect())
    }

    fn erc(&self) -> Result<Vec<ErcFinding>> {
        let output = self.folder.join("erc.json");
        let words = [
            "sch",
            "erc",
            "--format",
            "json",
            "--severity-all",
            "--units",
            "mm",
            "--output",
        ];
        self.run(&words, &output)?;
        let found = parse_erc(&fs::read_to_string(&output)?)?.into_iter();
        let found = found.map(|(sheet, violation)| ErcFinding { sheet, violation });
        Ok(found.collect())
    }

    fn svg(&self, page: &str) -> Result<String> {
        let file = self.drawings.get(page);
        let file = file.with_context(|| format!("there is no page {page}"))?;
        let folder = self.folder.join("drawings");
        let mut is_drawn = self.is_drawn.lock().unwrap_or_else(|err| err.into_inner());
        if !*is_drawn {
            // All of them, because KiCad 10 draws the main sheet for any --pages.
            self.run(&["sch", "export", "svg", "--output"], &folder)?;
            *is_drawn = true;
        }
        let svg = fs::read_to_string(folder.join(file));
        svg.with_context(|| format!("KiCad drew no {file} for the page {page}"))
    }

    fn sheets(&self) -> &[SheetFile] {
        &self.sheets
    }

    fn keep(&self) -> Result<PathBuf> {
        let folder = copy_of(&self.origin);
        ensure!(
            !folder.exists(),
            "the copy {} is still there from another change. Delete it when nobody needs it",
            folder.display()
        );
        let is_nested = self.folder.join(ABOVE).is_dir();
        let top = if is_nested { ABOVE } else { PROJECT };
        if let Err(err) = copy_folder(&self.folder.join(top), &folder.join(top)) {
            let _ = fs::remove_dir_all(&folder);
            return Err(err).with_context(|| format!("cannot write {}", folder.display()));
        }
        main_of_copy(&folder, &self.origin).context("the main sheet has no name")
    }
}

/// The folders of a copy: that of the project, inside as many others as the
/// sheets lead out of it.
const PROJECT: &str = "project";
const ABOVE: &str = "above";

/// Where the main sheet is in a copy.
pub(super) fn main_of_copy(copy: &Path, main: &Path) -> Option<PathBuf> {
    let mut home = copy.to_path_buf();
    while home.join(ABOVE).is_dir() {
        home.push(ABOVE);
    }
    Some(home.join(PROJECT).join(main.file_name()?))
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

/// Settings with only the symbol libraries that the schematic uses. For an ERC
/// KiCad reads every library that it knows, which takes seconds.
fn settings(folder: &Path, project: &Path, schematic: &Schematic) -> Result<Option<PathBuf>> {
    let Some(own) = settings_folder(Table::Symbols) else {
        return Ok(None);
    };
    let symbols = schematic.sheets.iter().flat_map(|sheet| &sheet.symbols);
    let used = symbols.filter_map(|symbol| Some(symbol.lib_id.split_once(':')?.0));
    let table = Libraries::of(project, Table::Symbols)?.table(&used.collect());
    let to = folder.join("settings");
    // Each KiCad reads the folder of its own version, and the program that runs
    // can be another one than the newest that has settings.
    for version in ["10.0", "11.0"] {
        let to = to.join(version);
        fs::create_dir_all(&to)?;
        for file in ["kicad_common.json", Table::Footprints.file()] {
            if own.join(file).is_file() {
                fs::copy(own.join(file), to.join(file))?;
            }
        }
        fs::write(to.join(Table::Symbols.file()), &table)?;
    }
    Ok(Some(to))
}

/// The names that KiCad gives the drawings of the pages: the file of the topmost
/// sheet, and the names of the sheets below it.
fn drawings(schematic: &Schematic) -> HashMap<String, String> {
    let mut names: Vec<String> = Vec::new();
    for page in &schematic.pages {
        let sheet = &schematic.sheets[page.sheet];
        let name = match &page.parent {
            None => {
                let file = Path::new(&sheet.file).file_stem().unwrap_or_default();
                file.to_string_lossy().into_owned()
            }
            Some((above, id)) => {
                let mut boxes = schematic.sheets[schematic.pages[*above].sheet].boxes.iter();
                let name = boxes.find(|own| own.id == *id).map(|own| own.name.as_str());
                format!("{}-{}", names[*above], name.unwrap_or_default())
            }
        };
        names.push(name);
    }
    let pages = schematic.pages.iter().map(|page| page.name.clone());
    let files = names
        .iter()
        .map(|name| name.replace(['/', '\\'], "_") + ".svg");
    pages.zip(files).collect()
}
