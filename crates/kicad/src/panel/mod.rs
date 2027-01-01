//! A panel as KiCad files: a board that has the copies as they are, its project,
//! and its rules. The boards themselves are only read.

mod alike;
mod board;
mod once;
mod own;
mod project;
mod rules;
mod template;
mod texts;
mod turn;
mod v_cut;

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_application::ports::{MadePanel, PanelFiles, PanelSource, WrittenPanel};
use pcbcraft_application::validate::relative_path;
use pcbcraft_domain::geometry::OwnRules;
use pcbcraft_domain::panel::{number_of, Panel};
use pcbcraft_domain::validate::Violation;

use crate::closed_board::{digest, read};
use crate::fabrication::{KiCad, Zones};
use crate::geometry::{board_items, load_clearance_rules, parse_board};
use crate::record;
use crate::saved::open_in_kicad;
use crate::scratch::ScratchDir;

/// The boards that a panel was made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelOrigin {
    pub boards: Vec<PanelBoard>,
    /// The names of the copies that are turned by 180 degrees.
    pub turned: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelBoard {
    pub board: PathBuf,
    /// Whether the file of the board is another one now, or not there.
    pub is_outdated: bool,
    /// The numbers of its copies. `None` when all copies are of this board.
    copies: Option<Range<usize>>,
}

impl PanelBoard {
    /// Whether a copy, such as `B2`, is one of this board.
    pub fn has(&self, copy: &str) -> bool {
        let Some(own) = &self.copies else {
            return true;
        };
        number_of(copy).is_some_and(|number| own.contains(&number))
    }
}

/// `None` when this board is no panel of pcbcraft.
pub fn origin(panel: &Path) -> Option<PanelOrigin> {
    let project = std::fs::read_to_string(panel.with_extension(PROJECT)).ok()?;
    let mut next = 1;
    let boards = project::panel_of(&project)?.into_iter().map(|own| {
        let board = folder_of(panel).join(own.board);
        // Without the `panel/../..` in between, for messages.
        let board = board.canonicalize().unwrap_or(board);
        let now = std::fs::read_to_string(&board);
        let first = next;
        next += own.copies.unwrap_or(0);
        PanelBoard {
            is_outdated: now.map_or(true, |text| digest(&text) != own.sha256),
            board,
            copies: own.copies.map(|_| first..next),
        }
    });
    let boards = boards.collect();
    Some(PanelOrigin {
        boards,
        turned: project::turned_of(&project),
    })
}

const BOARD: &str = "kicad_pcb";
const PROJECT: &str = "kicad_pro";
const RULES: &str = "kicad_dru";

impl PanelFiles for KiCad {
    fn source(&self, board: &Path) -> Result<PanelSource> {
        ensure!(
            origin(board).is_none(),
            "{} is a panel already. Make one of its boards",
            board.display()
        );
        let file = read(board)?;
        let checked = self.drc_of_copy(board, &file, Zones::RefillAndSave, &OwnRules::default());
        let (violations, text) = checked?;
        let project = board.with_extension(PROJECT);
        let rules = project
            .is_file()
            .then(|| load_clearance_rules(&project, board));
        let geometry = parse_board(&text).with_context(|| format!("read {}", board.display()))?;
        let items = board_items(&text)?.into_iter();
        Ok(PanelSource {
            board: board.to_path_buf(),
            file,
            make: alike::make_of(&text, &geometry)?,
            geometry: Arc::new(geometry),
            rules: rules.transpose()?,
            violations,
            edges: board::edge_ids(&text),
            nets: items
                .filter_map(|(id, item)| Some((id, item.net?)))
                .collect(),
            text,
        })
    }

    fn may_write(&self, output: &Path) -> Result<()> {
        let is_board = output.extension().is_some_and(|own| own == BOARD);
        ensure!(
            is_board,
            "{} does not end in .{BOARD}, and a panel is a board of KiCad",
            output.display()
        );
        let there = [BOARD, PROJECT, RULES].map(|own| output.with_extension(own));
        let Some(first) = there.iter().find(|file| file.exists()) else {
            return Ok(());
        };
        let project = std::fs::read_to_string(output.with_extension(PROJECT));
        ensure!(
            project.is_ok_and(|text| project::panel_of(&text).is_some()),
            "{} exists and is not from a panel that pcbcraft made. Name another output",
            first.display()
        );
        ensure!(
            !open_in_kicad(output),
            "KiCad has {} open. Close it there first",
            output.display()
        );
        Ok(())
    }

    fn make(&self, sources: &[PanelSource], panel: &Panel, output: &Path) -> Result<MadePanel> {
        let sources = sources.iter().map(|own| Beside::of(own, output));
        let sources = sources.collect::<Result<Vec<Beside>>>()?;
        let boards = sources.iter().map(|own| board::BoardText {
            name: own.source.board.display().to_string(),
            text: &own.text,
            folder: &own.folder,
        });
        let made = board::panel_text(&boards.collect::<Vec<_>>(), panel)?;
        let of = sources
            .iter()
            .zip(&made.nets)
            .map(|(own, nets)| project::Source {
                board: relative_path(folder_of(output), &own.source.board),
                sha256: digest(&own.source.file),
                project: own.project.as_deref(),
                rules: own.source.rules.as_deref(),
                nets,
            });
        let of: Vec<project::Source> = of.collect();
        let name = output.with_extension(PROJECT);
        let name = name.file_name().unwrap_or_default().to_string_lossy();
        let has_tabs = !panel.tabs.is_empty();
        let has_rules = sources.iter().any(|own| own.rules.is_some()) || has_tabs;
        let mut left_out = Vec::new();
        // The rules of a board hold for its own copies, so each has its turn.
        let with_rules_of = sources.iter().enumerate().map(|(index, own)| {
            let rules = has_rules.then(|| {
                let text = own.rules.as_deref().unwrap_or_default();
                rules::panel_rules(text, panel.names, &made.areas, has_tabs)
            });
            left_out.extend(rules.iter().flat_map(|own| own.left_out.clone()));
            Ok(MadePanel {
                board: made.text.clone(),
                project: project::panel_project(&of, index, panel, &name)?,
                rules: rules.map(|own| own.text),
                violations: Vec::new(),
                origins: HashMap::new(),
                left_out: Vec::new(),
            })
        });
        let with_rules_of = with_rules_of.collect::<Result<Vec<MadePanel>>>()?;
        left_out.dedup();
        let violations = std::thread::scope(|scope| {
            let runs = with_rules_of.iter();
            let runs: Vec<_> = runs.map(|own| scope.spawn(|| self.checked(own))).collect();
            let found = runs.into_iter().map(|run| {
                let found = run.join();
                found.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            });
            found.collect::<Result<Vec<_>>>()
        })?;
        let first = with_rules_of.into_iter().next();
        Ok(MadePanel {
            violations,
            origins: made.origins,
            left_out,
            ..first.context("a panel needs a board")?
        })
    }

    fn write(&self, output: &Path, made: &MadePanel) -> Result<WrittenPanel> {
        self.may_write(output)?;
        let old = std::fs::read_to_string(output);
        let was_other = old.is_ok_and(|old| old != made.board);
        let files = files(output, made);
        for (file, text) in &files {
            record::replace(file, text).with_context(|| format!("write {}", file.display()))?;
        }
        if made.rules.is_none() {
            // Those of an older panel in the same place.
            record::clear(&output.with_extension(RULES))?;
        }
        Ok(WrittenPanel {
            files: files.into_iter().map(|(file, _)| file).collect(),
            was_other,
        })
    }
}

/// The project comes first. It says that the others may be written over.
fn files<'a>(output: &Path, made: &'a MadePanel) -> Vec<(PathBuf, &'a str)> {
    let mut files = vec![(output.with_extension(PROJECT), made.project.as_str())];
    if let Some(rules) = &made.rules {
        files.push((output.with_extension(RULES), rules));
    }
    files.push((output.to_path_buf(), &made.board));
    files
}

/// The files of a board that a panel takes something of.
struct Beside<'a> {
    source: &'a PanelSource,
    /// Of the board, with what its variables stand for.
    text: String,
    /// The way from the panel to the board.
    folder: String,
    project: Option<String>,
    rules: Option<String>,
}

impl<'a> Beside<'a> {
    fn of(source: &'a PanelSource, output: &Path) -> Result<Self> {
        let read_beside = |extension: &str| {
            let file = source.board.with_extension(extension);
            file.is_file().then(|| read(&file)).transpose()
        };
        let (project, rules) = (read_beside(PROJECT)?, read_beside(RULES)?);
        let variables = texts::variables(&source.text, &source.board, project.as_deref());
        Ok(Self {
            text: texts::resolved(&source.text, &variables),
            folder: relative_path(folder_of(output), folder_of(&source.board)),
            source,
            project,
            rules,
        })
    }
}

/// A panel has no schematic. What is asked of one, such as the parts, their numbers,
/// and their angles in the CPL, is the same for every copy, so the board answers it.
pub(crate) fn ensure_schematic(schematic: &Path) -> Result<()> {
    if schematic.is_file() {
        return Ok(());
    }
    let Some(origin) = origin(schematic) else {
        return Ok(());
    };
    let boards = origin.boards.iter();
    let boards = boards.map(|own| own.board.with_extension(PROJECT).display().to_string());
    bail!(
        "a panel has no schematic, and each copy has the parts of its board. Take the project of the board: {}",
        boards.collect::<Vec<_>>().join(" or ")
    )
}

impl KiCad {
    /// What the DRC says about a panel that is not written yet.
    fn checked(&self, made: &MadePanel) -> Result<Vec<Violation>> {
        let dir = ScratchDir::new("panel");
        let trial = dir.join("panel.kicad_pcb");
        for (file, text) in files(&trial, made) {
            std::fs::write(file, text)?;
        }
        let found = self.run_drc(&trial, Zones::AsFilled, true);
        found.context("check the panel with the DRC of KiCad")
    }
}

fn folder_of(file: &Path) -> &Path {
    file.parent().unwrap_or(Path::new(""))
}

#[cfg(test)]
mod tests;
