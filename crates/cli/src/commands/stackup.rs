//! `pcbcraft stackup` and `pcbcraft impedance`: the stackups of factories, and
//! how wide a track has to be on them.

use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Result};
use clap::{Args, ValueEnum};
use pcbcraft_application::ports::BoardSource;
use pcbcraft_application::stackup::{
    self as stackups, Asked, Calculator, Candidate, Epsilon, Factory, OnBoard, Origin, Target,
    Wanted,
};
use pcbcraft_domain::field::Stack;
use pcbcraft_domain::stackup::Build;
use pcbcraft_kicad::board_setup::{apply_stackup, read_build};
use pcbcraft_kicad::project::{require_file, resolve_in};
use pcbcraft_kicad::saved::SavedFile;
use pcbcraft_kicad::{KiCad, KiCadCli};
use serde::{Deserialize, Deserializer};
use serde_json::json;

use super::geometry::Loaded;
use super::output::Outcome;
use super::providers::{self, calculator_names, factory_names, FACTORIES};

/// The name for the stackup that the board file has.
const BOARD: &str = "board";

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StackupListArgs {
    /// Whose stackups.
    #[arg(long, value_parser = factory_names())]
    provider: String,
    /// Copper layers. Defaults to those of the board.
    #[arg(long)]
    #[serde(default)]
    layers: Option<usize>,
    /// Thickness of the finished board in millimetres. Defaults to that of the
    /// board, or 1.6.
    #[arg(long, value_name = "MM")]
    #[serde(default)]
    thickness: Option<f64>,
    /// Copper outside in ounces. Defaults to that of the board, or 1.
    #[arg(long, value_name = "OZ")]
    #[serde(default)]
    outer_oz: Option<f64>,
    /// Copper inside in ounces. Defaults to that of the board, or 0.5.
    #[arg(long, value_name = "OZ")]
    #[serde(default)]
    inner_oz: Option<f64>,
    /// Ask the provider again instead of using answers of the last 7 days.
    #[arg(long)]
    #[serde(default)]
    refresh: bool,
    /// The .kicad_pcb file, when it is not next to the project file.
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ViaKind {
    /// The holes are filled and plated over, so that a via can be in a pad.
    FilledCapped,
    /// The holes stay open.
    Open,
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StackupApplyArgs {
    /// Name of the stackup, for example JLC04161H-7628.
    name: String,
    /// Whose stackup it is.
    #[arg(long, value_parser = factory_names())]
    provider: String,
    /// Also write into the board what becomes of the holes of its vias. Without it
    /// that stays as it is.
    #[arg(long, value_enum)]
    #[serde(default)]
    vias: Option<ViaKind>,
    /// Ask the provider again instead of using answers of the last 7 days.
    #[arg(long)]
    #[serde(default)]
    refresh: bool,
    /// The .kicad_pcb file, when it is not next to the project file.
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

fn front() -> String {
    "F.Cu".into()
}

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImpedanceArgs {
    /// Who calculates. No other one stands in for it.
    #[arg(long, value_parser = calculator_names())]
    provider: String,
    /// Look for the width that has this impedance. Of a pair, between its tracks.
    #[arg(long)]
    #[serde(default)]
    ohms: Option<f64>,
    /// Say which impedance this width has, in millimetres.
    #[arg(long, value_name = "MM")]
    #[serde(default)]
    width: Option<f64>,
    /// The line is a differential pair. Needs --gap.
    #[arg(long)]
    #[serde(default)]
    pair: bool,
    /// Between the two tracks of a pair, in millimetres.
    #[arg(long, value_name = "MM")]
    #[serde(default)]
    gap: Option<f64>,
    /// To ground on the same layer on both sides of the line, in millimetres.
    /// Without it there is none near.
    #[arg(long, value_name = "MM")]
    #[serde(default)]
    ground_gap: Option<f64>,
    /// The layer of the line.
    #[arg(long, default_value = "F.Cu")]
    #[serde(default = "front")]
    layer: String,
    /// The plane above it. Defaults to the next layer.
    #[arg(long, value_name = "LAYER")]
    #[serde(default)]
    above: Option<String>,
    /// The plane below it. Defaults to the next layer.
    #[arg(long, value_name = "LAYER")]
    #[serde(default)]
    below: Option<String>,
    /// Comma-separated stackups by name, and `board` for that of the board.
    /// Defaults to that of the board.
    #[arg(long, value_delimiter = ',', value_name = "NAME")]
    #[serde(default)]
    stackup: Vec<String>,
    /// Copper layers. With this or the next three, all stackups of the provider
    /// without an extra fee are calculated.
    #[arg(long)]
    #[serde(default)]
    layers: Option<usize>,
    /// Thickness of the finished board in millimetres.
    #[arg(long, value_name = "MM")]
    #[serde(default)]
    thickness: Option<f64>,
    /// Copper outside in ounces.
    #[arg(long, value_name = "OZ")]
    #[serde(default)]
    outer_oz: Option<f64>,
    /// Copper inside in ounces.
    #[arg(long, value_name = "OZ")]
    #[serde(default)]
    inner_oz: Option<f64>,
    /// Permittivity of the insulation: `material` for that of each sheet, or one
    /// number for all. Defaults to 4.3 for jlcpcb, as on its page, and to
    /// `material` for elmer.
    #[arg(long)]
    #[serde(default, deserialize_with = "number_or_text")]
    epsilon: Option<String>,
    /// Ask the provider again instead of using answers of the last days.
    #[arg(long)]
    #[serde(default)]
    refresh: bool,
    /// The .kicad_pcb file, when it is not next to the project file.
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

fn number_or_text<'de, D: Deserializer<'de>>(own: D) -> Result<Option<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Own {
        Number(f64),
        Text(String),
    }
    Ok(Option::deserialize(own)?.map(|own| match own {
        Own::Number(own) => own.to_string(),
        Own::Text(own) => own,
    }))
}

pub fn list(cwd: &Path, args: &StackupListArgs) -> Outcome {
    Outcome::from_result((|| {
        let catalog = providers::catalog(&args.provider, args.refresh)?;
        let factory = Factory {
            name: &args.provider,
            catalog: catalog.as_ref(),
        };
        let wanted = Wanted {
            layers: args.layers,
            thickness_mm: args.thickness,
            outer_oz: args.outer_oz,
            inner_oz: args.inner_oz,
        };
        let board = board_file(cwd, args.input.as_deref(), args.board.as_deref())?;
        let build = stackups::build(factory, wanted, build_of(board.as_deref())?)?;
        Outcome::json(stackups::list(factory, &build)?)
    })())
}

pub fn apply(cwd: &Path, args: &StackupApplyArgs) -> Outcome {
    Outcome::from_result((|| {
        let path = resolve_in(cwd, args.input.as_deref(), None, args.board.as_deref())?.board;
        let Some(path) = path else {
            bail!("the project has no board");
        };
        require_file(&path, "board")?;
        let catalog = providers::catalog(&args.provider, args.refresh)?;
        let factory = Factory {
            name: &args.provider,
            catalog: catalog.as_ref(),
        };
        let offer = stackups::named(factory, &args.name, build_of(Some(&path))?)?;
        let filled_vias = args.vias.map(|own| own == ViaKind::FilledCapped);
        let change = apply_stackup(
            &path,
            &offer.stackup,
            filled_vias,
            &KiCadCli::from_env().bin,
        )?;
        let mut order = format!(
            "name {} in the order, and ask for impedance control if a line needs it",
            offer.stackup.name
        );
        if change.has_filled_vias {
            order += ". Ask there for vias that are filled and capped too: the Gerber and drill files do not say it";
        }
        let mut own = json!({
            "provider": args.provider,
            "stackup": offer.stackup.name,
            "board": path.display().to_string(),
            "changed": !change.is_same,
            "layers": offer.stackup.layers(),
            "layersBefore": change.layers_before,
            "thicknessMm": round(change.thickness_mm),
            "thicknessBeforeMm": change.thickness_before_mm,
            "filledVias": change.has_filled_vias,
            "extraFee": offer.has_extra_fee,
            "order": order,
        });
        if let Some(backup) = change.backup {
            own["backup"] = json!(backup.display().to_string());
        }
        if let Some(note) = offer.note {
            own["note"] = json!(note);
        }
        Ok(Outcome::json(own)?.about([SavedFile::of(&path)]))
    })())
}

pub fn impedance(cwd: &Path, args: &ImpedanceArgs) -> Outcome {
    Outcome::from_result(impedance_result(cwd, args))
}

fn impedance_result(cwd: &Path, args: &ImpedanceArgs) -> Result<Outcome> {
    let asked = asked(args)?;
    let path = board_file(cwd, args.input.as_deref(), args.board.as_deref())?;
    let board = match &path {
        Some(path) => Some(Loaded::open(cwd, args.input.as_deref(), Some(path))?),
        None => None,
    };
    let candidates = candidates(args, board.as_ref(), path.as_deref())?;
    let zones = |layer: &str| {
        let shapes = board.iter().flat_map(|own| own.board.shapes.iter());
        let own = shapes.filter(|own| own.is_area_of_net() && own.layer == layer);
        let mut nets: Vec<String> = own.filter_map(|own| own.net.clone()).collect();
        nets.sort_unstable();
        nets.dedup();
        nets
    };
    let on_board = board.as_ref().map(|own| OnBoard {
        layers: own.board.copper_layers.len(),
        narrowest_mm: own.rules.min_track_width,
        zones: &zones,
    });
    let own = providers::with_calculator(&args.provider, args.refresh, |own, others| {
        let calculator = Calculator {
            name: &args.provider,
            own,
            others,
        };
        stackups::calculate(calculator, &asked, &candidates, on_board.as_ref())
    })?;
    let own = Outcome::json(own)?;
    Ok(match board {
        Some(board) => own.about([board.saved]),
        None => own,
    })
}

/// The question, when it is one that makes sense.
fn asked(args: &ImpedanceArgs) -> Result<Asked> {
    let target = match (args.ohms, args.width) {
        (Some(ohms), None) => Target::Ohms(ohms),
        (None, Some(width)) => Target::Width(width),
        _ => bail!("pass one of ohms, to look for a width, and width, to calculate its ohms"),
    };
    ensure!(
        !args.pair || args.gap.is_some(),
        "a pair needs gap, the distance between its two tracks, for example 0.15"
    );
    ensure!(
        args.pair || args.gap.is_none(),
        "gap is between the two tracks of a pair, so pass pair as well. For ground beside a line it is ground_gap"
    );
    let epsilon = args.epsilon.as_deref().map(str::parse::<Epsilon>);
    Ok(Asked {
        target,
        gap: args.gap,
        ground_gap: args.ground_gap,
        layer: args.layer.clone(),
        above: args.above.clone(),
        below: args.below.clone(),
        epsilon: epsilon.transpose().map_err(anyhow::Error::msg)?,
    })
}

/// The stackups to calculate: those that were named, or that of the board, or
/// what the provider makes for such an order.
fn candidates(
    args: &ImpedanceArgs,
    board: Option<&Loaded>,
    path: Option<&Path>,
) -> Result<Vec<Candidate>> {
    let wanted = Wanted {
        layers: args.layers,
        thickness_mm: args.thickness,
        outer_oz: args.outer_oz,
        inner_oz: args.inner_oz,
    };
    if !args.stackup.is_empty() {
        ensure!(
            wanted == Wanted::default(),
            "pass stackup, or layers, thickness, outer_oz, and inner_oz, but not both"
        );
        let own = args.stackup.iter().map(|name| match name == BOARD {
            true => of_board(board),
            false => by_name(name, args.refresh, build_of(path)?),
        });
        return own.collect();
    }
    if wanted == Wanted::default() && board.is_some() {
        return Ok(vec![of_board(board)?]);
    }
    ensure!(
        FACTORIES.contains(&args.provider.as_str()),
        "{} has no stackups of its own. Name one with stackup, for example from stackup_list",
        args.provider
    );
    let catalog = providers::catalog(&args.provider, args.refresh)?;
    let factory = Factory {
        name: &args.provider,
        catalog: catalog.as_ref(),
    };
    let build = stackups::build(factory, wanted, build_of(path)?)?;
    let all = catalog.list(&build)?.all.into_iter();
    let all = all.filter(|own| own.is_plain());
    let all: Vec<Candidate> = all
        .map(|own| Candidate::offered(&args.provider, own))
        .collect();
    ensure!(
        !all.is_empty(),
        "{} has no stackup without an extra fee for this. stackup_list shows the others",
        args.provider
    );
    Ok(all)
}

fn of_board(board: Option<&Loaded>) -> Result<Candidate> {
    let Some(board) = board else {
        bail!("there is no board here. Name a stackup, for example from stackup_list");
    };
    let facts = KiCad::from_env().facts(&board.saved.path)?;
    let stack = Stack::of(&board.board, &facts)?.known()?;
    Ok(Candidate {
        stackup: stack.sheets(BOARD)?,
        origin: Origin::Board(stack.assumed),
    })
}

/// From whichever factory has it.
fn by_name(name: &str, refresh: bool, board: Option<Build>) -> Result<Candidate> {
    let mut last = None;
    for factory in FACTORIES {
        let catalog = providers::catalog(factory, refresh)?;
        let own = Factory {
            name: factory,
            catalog: catalog.as_ref(),
        };
        match stackups::named(own, name, board) {
            Ok(offer) => return Ok(Candidate::offered(factory, offer)),
            Err(err) => last = Some(err),
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("nobody has stackups")))
}

/// The board of the project, if there is any here. One that was named, or whose
/// project is here, has to be there.
fn board_file(cwd: &Path, input: Option<&Path>, board: Option<&Path>) -> Result<Option<PathBuf>> {
    let is_named = input.is_some() || board.is_some();
    if !is_named && !has_project(cwd) {
        return Ok(None);
    }
    let own = resolve_in(cwd, input, None, board)?.board;
    match own {
        Some(path) if path.is_file() => Ok(Some(path)),
        // A project can begin with its schematic.
        Some(_) | None if !is_named => Ok(None),
        Some(path) => require_file(&path, "board").map(|()| Some(path)),
        None => bail!("the project has no board"),
    }
}

fn has_project(dir: &Path) -> bool {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut names = files.map(|own| own.path());
    names.any(|own| own.extension().is_some_and(|own| own == "kicad_pro"))
}

fn build_of(board: Option<&Path>) -> Result<Option<Build>> {
    let Some(path) = board else { return Ok(None) };
    let text = std::fs::read_to_string(path)?;
    read_build(&text).map(Some)
}

fn round(mm: f64) -> f64 {
    (mm * 1e4).round() / 1e4
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;
    use crate::commands::output::Frontend;

    fn told(args: Value) -> String {
        let args = serde_json::from_value(args).unwrap();
        // No project, no board, and nothing that has to ask anybody.
        let output = impedance(&std::env::temp_dir(), &args).deliver(Frontend::Mcp);
        assert_eq!(output.code, 1, "{}", output.stdout);
        output.stderr
    }

    #[test]
    fn a_question_that_makes_no_sense_is_refused_before_anybody_is_asked() {
        for (args, wanted) in [
            (json!({"provider": "elmer"}), "pass one of ohms"),
            (
                json!({"provider": "elmer", "ohms": 50, "width": 0.2}),
                "pass one of ohms",
            ),
            (
                json!({"provider": "elmer", "ohms": 90, "pair": true}),
                "a pair needs gap",
            ),
            (
                json!({"provider": "elmer", "ohms": 90, "gap": 0.15}),
                "pass pair as well",
            ),
            (
                json!({"provider": "elmer", "ohms": 50, "epsilon": "FR4"}),
                "epsilon is",
            ),
            (
                json!({"provider": "elmer", "ohms": 50}),
                "has no stackups of its own",
            ),
            (
                json!({"provider": "elmer", "ohms": 50, "stackup": ["board"]}),
                "no board here",
            ),
            (
                json!({"provider": "elmer", "ohms": 50, "stackup": ["x"], "layers": 4}),
                "but not both",
            ),
        ] {
            let told = told(args);
            assert!(told.contains(wanted), "{told}");
        }
    }

    #[test]
    fn a_provider_has_to_be_named() {
        let own = serde_json::from_value::<ImpedanceArgs>(json!({"ohms": 50}));
        assert!(own.unwrap_err().to_string().contains("provider"));
        let own = serde_json::from_value::<StackupListArgs>(json!({"layers": 4}));
        assert!(own.unwrap_err().to_string().contains("provider"));
    }

    #[test]
    fn epsilon_is_taken_as_a_number_too() {
        let own = |own: Value| {
            let args = json!({"provider": "elmer", "ohms": 50, "epsilon": own});
            let args: ImpedanceArgs = serde_json::from_value(args).unwrap();
            asked(&args).unwrap().epsilon
        };
        assert_eq!(own(json!(4.3)), Some(Epsilon::Number(4.3)));
        assert_eq!(own(json!("4.3")), Some(Epsilon::Number(4.3)));
        assert_eq!(own(json!("material")), Some(Epsilon::Material));
        assert_eq!(own(json!(null)), None);
    }
}
