//! `pcbcraft panel make`: several copies of a board in one piece.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::{Args, ValueEnum};
use pcbcraft_application::panel::{self, Request, TabSides};
use pcbcraft_domain::fab;
use pcbcraft_domain::panel::{Cut, Places, Rails, Side, Wishes};
use pcbcraft_kicad::project::{require_file, resolve_in};
use pcbcraft_kicad::saved::SavedFile;
use pcbcraft_kicad::KiCad;
use serde::Deserialize;

use super::args::one_or_more;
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
    Top,
    Bottom,
    Left,
    Right,
}

impl SideKind {
    /// None for `auto`.
    fn sides(self) -> &'static [Side] {
        match self {
            Self::Auto => &[],
            Self::All => &Side::ALL,
            Self::TopBottom => &[Side::Top, Side::Bottom],
            Self::LeftRight => &[Side::Left, Side::Right],
            Self::Top => &[Side::Top],
            Self::Bottom => &[Side::Bottom],
            Self::Left => &[Side::Left],
            Self::Right => &[Side::Right],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OneSide {
    Top,
    Bottom,
    Left,
    Right,
}

impl OneSide {
    fn side(self) -> Side {
        match self {
            Self::Top => Side::Top,
            Self::Bottom => Side::Bottom,
            Self::Left => Side::Left,
            Self::Right => Side::Right,
        }
    }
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
    /// The side of the boards that is at both ends of the panel, for example the
    /// one with the connector. For that, the boards in the other half are turned by
    /// 180°. With the side across from it, the connectors face each other.
    #[arg(long, value_enum, value_name = "SIDE")]
    #[serde(default)]
    outside: Option<OneSide>,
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
    /// The sides of a board that have tabs, one or several: `left`, or
    /// `left,top-bottom`. Between two boards there are only tabs when both of the
    /// sides that meet there have them.
    #[arg(long, value_enum, value_delimiter = ',', value_name = "SIDE")]
    #[serde(default, deserialize_with = "one_or_more")]
    tab_sides: Vec<SideKind>,
    /// Where the tabs are, instead of a search: `left=104.5`, with X on the board
    /// for the top and the bottom, and Y for the left and the right. Several of
    /// them, and `left-right=104.5` for both sides.
    #[arg(long, value_delimiter = ',', value_name = "SIDE=MM")]
    #[serde(default, deserialize_with = "one_or_more")]
    tab_at: Vec<String>,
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
        sides: args.sides()?,
        fab: &fab,
        keeps_errors: args.on_errors == OnErrors::Keep,
        is_trial: args.dry_run,
    };
    let (answer, is_good) = panel::make(&KiCad::from_env(), &request)?;
    let mut outcome = Outcome::json(answer)?.about([saved]);
    outcome.code = i32::from(!is_good);
    Ok(outcome)
}

/// `left=104.5`
fn place_of(text: &str) -> Result<(&'static [Side], f64)> {
    let parts = text.split_once('=').and_then(|(side, along)| {
        let side = SideKind::from_str(side.trim(), false).ok()?;
        let along: f64 = along.trim().parse().ok()?;
        (side != SideKind::Auto && along.is_finite()).then_some((side.sides(), along))
    });
    parts.with_context(|| {
        format!("'{text}' is no place for a tab. Write the side and millimetres on the board, such as left=104.5 or top-bottom=120")
    })
}

/// A folder with two projects has none to find by itself, so the panel gets a
/// folder of its own.
fn beside(board: &Path) -> Result<PathBuf> {
    let name = board.file_stem().context("the board has no name")?;
    let name = format!("{}-panel.kicad_pcb", name.to_string_lossy());
    Ok(board.with_file_name("panel").join(name))
}

impl PanelMakeArgs {
    fn sides(&self) -> Result<TabSides> {
        let has_auto = self.tab_sides.contains(&SideKind::Auto);
        if has_auto && self.tab_sides.iter().any(|own| *own != SideKind::Auto) {
            bail!("--tab-sides auto chooses the sides itself, so it goes alone");
        }
        let on: BTreeSet<Side> = self
            .tab_sides
            .iter()
            .flat_map(|own| own.sides())
            .copied()
            .collect();
        if self.tab_at.is_empty() {
            return Ok(match on.is_empty() {
                true => TabSides::Auto,
                false => TabSides::On(on),
            });
        }
        if !on.is_empty() {
            bail!("--tab-at says where all tabs are, and --tab-sides where to look for places. Pass one of them");
        }
        let mut places = Places::default();
        for own in &self.tab_at {
            let (sides, along) = place_of(own)?;
            sides.iter().for_each(|side| places.add(*side, along));
        }
        Ok(TabSides::At(places))
    }

    fn wishes(&self) -> Result<Wishes> {
        let cut = match self.cut {
            CutKind::Tabs => Cut::Tabs,
            CutKind::VCut => Cut::VCut,
        };
        if cut == Cut::VCut {
            if self.gap.is_some_and(|gap| gap != 0.0) {
                bail!("with V-cuts the boards touch each other, so there is no gap");
            }
            if self.tab_width.is_some() || self.sides()? != TabSides::Auto {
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
            outside: self.outside.map(OneSide::side),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sides(more: serde_json::Value) -> Result<TabSides> {
        let mut own = json!({"rows": 2, "columns": 1});
        let more = more.as_object().unwrap().clone();
        own.as_object_mut().unwrap().extend(more);
        serde_json::from_value::<PanelMakeArgs>(own)?.sides()
    }

    #[test]
    fn sides_are_one_or_several() {
        let on = |own: &[Side]| TabSides::On(own.iter().copied().collect());
        assert_eq!(sides(json!({})).unwrap(), TabSides::Auto);
        assert_eq!(sides(json!({"tab_sides": "auto"})).unwrap(), TabSides::Auto);
        // As scripts had it before there were several.
        let all = sides(json!({"tab_sides": "all"})).unwrap();
        assert_eq!(all, on(&Side::ALL));
        let three = sides(json!({"tab_sides": ["left", "top-bottom"]})).unwrap();
        assert_eq!(three, on(&[Side::Left, Side::Top, Side::Bottom]));
        assert!(sides(json!({"tab_sides": ["left", "auto"]})).is_err());
        assert!(sides(json!({"tab_sides": "middle"})).is_err());
    }

    #[test]
    fn places_name_a_side_and_millimetres() {
        let own = sides(json!({"tab_at": ["left=104.5", "top-bottom=20"]})).unwrap();
        let mut places = Places::default();
        places.add(Side::Left, 104.5);
        places.add(Side::Top, 20.0);
        places.add(Side::Bottom, 20.0);
        assert_eq!(own, TabSides::At(places));
        for wrong in ["left", "left=", "auto=3", "4=left", "left=inf"] {
            let error = sides(json!({"tab_at": wrong})).unwrap_err().to_string();
            assert!(error.contains(wrong), "{error}");
        }
        assert!(sides(json!({"tab_at": "left=3", "tab_sides": "left"})).is_err());
    }
}
