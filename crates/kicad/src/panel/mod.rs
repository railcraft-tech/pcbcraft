//! A panel as KiCad files: a board that has the copies as they are, its project,
//! and its rules. The board itself is only read.

mod board;
mod own;
mod project;
mod rules;
mod template;
mod texts;
mod turn;
mod v_cut;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{ensure, Context, Result};
use pcbcraft_application::ports::{MadePanel, PanelFiles, PanelSource};
use pcbcraft_application::validate::relative_path;
use pcbcraft_domain::geometry::OwnRules;
use pcbcraft_domain::panel::Panel;

use crate::closed_board::{digest, read};
use crate::fabrication::{KiCad, Zones};
use crate::form::Form;
use crate::geometry::{board_items, load_clearance_rules, parse_board};
use crate::record;
use crate::saved::open_in_kicad;
use crate::scratch::ScratchDir;

/// The board that a panel was made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelOrigin {
    pub board: PathBuf,
    /// Whether the file of the board is another one now, or not there.
    pub is_outdated: bool,
}

/// `None` when this board is no panel of pcbcraft.
pub fn origin(panel: &Path) -> Option<PanelOrigin> {
    let project = std::fs::read_to_string(panel.with_extension(PROJECT)).ok()?;
    let (board, sha256) = project::panel_of(&project)?;
    let board = folder_of(panel).join(board);
    let now = std::fs::read_to_string(&board);
    Some(PanelOrigin {
        is_outdated: now.map_or(true, |text| digest(&text) != sha256),
        board,
    })
}

const BOARD: &str = "kicad_pcb";
const PROJECT: &str = "kicad_pro";
const RULES: &str = "kicad_dru";

impl PanelFiles for KiCad {
    fn source(&self, board: &Path) -> Result<PanelSource> {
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
            geometry: Arc::new(geometry),
            rules: rules.transpose()?,
            thickness_mm: thickness(&text),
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

    fn make(&self, source: &PanelSource, panel: &Panel, output: &Path) -> Result<MadePanel> {
        let folder = relative_path(folder_of(output), folder_of(&source.board));
        let read_beside = |extension: &str| {
            let file = source.board.with_extension(extension);
            file.is_file().then(|| read(&file)).transpose()
        };
        let (project, rules) = (read_beside(PROJECT)?, read_beside(RULES)?);
        let variables = texts::variables(&source.text, &source.board, project.as_deref());
        let text = texts::resolved(&source.text, &variables);
        let made = board::panel_text(&text, panel, &folder)?;
        let sha256 = digest(&source.file);
        let of = project::Source {
            board: &relative_path(folder_of(output), &source.board),
            sha256: &sha256,
            project: project.as_deref(),
            rules: source.rules.as_deref(),
        };
        let name = output.with_extension(PROJECT);
        let name = name.file_name().unwrap_or_default().to_string_lossy();
        let project = project::panel_project(&of, panel, &made.nets, &name)?;
        let has_tabs = !panel.tabs.is_empty();
        let rules = (rules.is_some() || has_tabs).then(|| {
            let text = rules.as_deref().unwrap_or_default();
            rules::panel_rules(text, panel.names, &made.areas, has_tabs)
        });
        let left_out = rules.as_ref().map(|own| own.left_out.clone());
        let mut made = MadePanel {
            board: made.text,
            project,
            rules: rules.map(|own| own.text),
            violations: Vec::new(),
            origins: made.origins,
            left_out: left_out.unwrap_or_default(),
        };
        let dir = ScratchDir::new("panel");
        let trial = dir.join("panel.kicad_pcb");
        for (file, text) in files(&trial, &made) {
            std::fs::write(file, text)?;
        }
        made.violations = self
            .run_drc(&trial, Zones::AsFilled, true)
            .context("check the panel with the DRC of KiCad")?;
        Ok(made)
    }

    fn write(&self, output: &Path, made: &MadePanel) -> Result<Vec<PathBuf>> {
        self.may_write(output)?;
        let files = files(output, made);
        for (file, text) in &files {
            record::replace(file, text).with_context(|| format!("write {}", file.display()))?;
        }
        if made.rules.is_none() {
            // Those of an older panel in the same place.
            record::clear(&output.with_extension(RULES))?;
        }
        Ok(files.into_iter().map(|(file, _)| file).collect())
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

fn folder_of(file: &Path) -> &Path {
    file.parent().unwrap_or(Path::new(""))
}

fn thickness(text: &str) -> Option<f64> {
    let general = Form::first(text)?.child(text, "general")?;
    let own = general.child(text, "thickness")?.numbers(text);
    own.first().copied()
}

#[cfg(test)]
mod tests;
