//! `pcbcraft panel make`: several copies of a board in one piece.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::{Args, ValueEnum};
use pcbcraft_application::panel::{self, Request, TabSides};
use pcbcraft_domain::fab;
use pcbcraft_domain::panel::{Cut, Rails, Wishes};
use pcbcraft_kicad::project::{require_file, resolve_in};
use pcbcraft_kicad::saved::SavedFile;
use pcbcraft_kicad::KiCad;
use serde::Deserialize;

use super::output::{place, Outcome};

const GAP_MM: f64 = 2.0;
const RAIL_MM: f64 = 5.0;
const TAB_MM: f64 = 5.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CutKind {
    /// Milled around, held by tabs with rows of holes.
    #[default]
    Tabs,
    /// Scored in straight lines. Only for rectangular boards.
    VCut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RailKind {
    Frame,
    TopBottom,
    LeftRight,
    None,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SideKind {
    #[default]
    Auto,
    All,
    TopBottom,
    LeftRight,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OnErrors {
    #[default]
    Refuse,
    Keep,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PanelFab {
    #[default]
    Jlcpcb,
    Pcbway,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelMakeArgs {
    /// Boards from top to bottom.
    #[arg(long)]
    rows: usize,
    /// Boards from left to right.
    #[arg(long)]
    columns: usize,
    /// How the boards come apart.
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    cut: CutKind,
    /// Between two boards and to the rails, in millimetres. Defaults to 2. With
    /// V-cuts there is none.
    #[arg(long, value_name = "MM")]
    #[serde(default)]
    gap: Option<f64>,
    /// Where the rails are. Defaults to frame with tabs, and to top-bottom with
    /// V-cuts.
    #[arg(long, value_enum)]
    #[serde(default)]
    rails: Option<RailKind>,
    /// Width of the rails in millimetres. Defaults to 5.
    #[arg(long, value_name = "MM")]
    #[serde(default)]
    rail_width: Option<f64>,
    /// Width of a tab in millimetres. Defaults to 5.
    #[arg(long, value_name = "MM")]
    #[serde(default)]
    tab_width: Option<f64>,
    /// The sides of a board that have tabs.
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    tab_sides: SideKind,
    /// Put fiducials and tooling holes into the rails.
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set, value_name = "BOOL")]
    #[serde(default = "yes")]
    marks: bool,
    /// Whose limits the answer compares the panel with.
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    fab: PanelFab,
    /// The .kicad_pcb file of the panel. Defaults to panel/<board>-panel.kicad_pcb
    /// beside the board.
    #[arg(long, short)]
    #[serde(default)]
    output: Option<PathBuf>,
    /// What to do when the DRC finds errors that the board does not have.
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    on_errors: OnErrors,
    /// Check everything and write nothing.
    #[arg(long)]
    #[serde(default)]
    dry_run: bool,
    /// The .kicad_pcb file, when it is not next to the project file.
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

pub fn make(cwd: &Path, args: &PanelMakeArgs) -> Outcome {
    Outcome::from_result(made(cwd, args))
}

fn made(cwd: &Path, args: &PanelMakeArgs) -> Result<Outcome> {
    let project = resolve_in(cwd, args.input.as_deref(), None, args.board.as_deref())?;
    let board = project.board.context("the project has no board")?;
    require_file(&board, "board")?;
    let saved = SavedFile::of(&board);
    let output = match &args.output {
        Some(output) => place(cwd, output),
        None => beside(&board)?,
    };
    let fab = match args.fab {
        PanelFab::Jlcpcb => fab::jlcpcb(),
        PanelFab::Pcbway => fab::pcbway(),
    };
    let request = Request {
        board: &board,
        output: &output,
        wishes: args.wishes()?,
        sides: match args.tab_sides {
            SideKind::Auto => TabSides::Auto,
            SideKind::All => TabSides::All,
            SideKind::TopBottom => TabSides::TopBottom,
            SideKind::LeftRight => TabSides::LeftRight,
        },
        fab: &fab,
        keeps_errors: args.on_errors == OnErrors::Keep,
        is_trial: args.dry_run,
    };
    let (answer, is_good) = panel::make(&KiCad::from_env(), &request)?;
    let mut outcome = Outcome::json(answer)?.about([saved]);
    outcome.code = i32::from(!is_good);
    Ok(outcome)
}

/// A folder with two projects has none to find by itself, so the panel gets a
/// folder of its own.
fn beside(board: &Path) -> Result<PathBuf> {
    let name = board.file_stem().context("the board has no name")?;
    let name = format!("{}-panel.kicad_pcb", name.to_string_lossy());
    Ok(board.with_file_name("panel").join(name))
}

impl PanelMakeArgs {
    fn wishes(&self) -> Result<Wishes> {
        let cut = match self.cut {
            CutKind::Tabs => Cut::Tabs,
            CutKind::VCut => Cut::VCut,
        };
        if cut == Cut::VCut {
            if self.gap.is_some_and(|gap| gap != 0.0) {
                bail!("with V-cuts the boards touch each other, so there is no gap");
            }
            if self.tab_width.is_some() || self.tab_sides != SideKind::Auto {
                bail!("a panel with V-cuts has no tabs");
            }
        }
        let rails = match (self.rails, cut) {
            (Some(RailKind::Frame), _) | (None, Cut::Tabs) => Rails::Frame,
            (Some(RailKind::TopBottom), _) | (None, Cut::VCut) => Rails::TopBottom,
            (Some(RailKind::LeftRight), _) => Rails::LeftRight,
            (Some(RailKind::None), _) => Rails::None,
        };
        Ok(Wishes {
            rows: self.rows,
            columns: self.columns,
            cut,
            gap_mm: self.gap.unwrap_or(GAP_MM),
            rails,
            rail_mm: self.rail_width.unwrap_or(RAIL_MM),
            tab_mm: self.tab_width.unwrap_or(TAB_MM),
            marks: self.marks,
        })
    }
}
