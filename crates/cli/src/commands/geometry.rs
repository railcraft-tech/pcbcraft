//! `pcbcraft geometry` subcommands. Parsing lives in the KiCad crate.

use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{bail, ensure, Context, Result};
use clap::{Args, Subcommand};
use pcbcraft_application::board::rules::{self, NetRules};
use pcbcraft_application::geometry::{
    board_overview, board_summary, board_summary_page, check_json, distance_between, distance_json,
    dump_json, find_symbol, free_json, occupied_json, parse_point, render_distance, unrouted_json,
    verify, Candidate, DistanceOptions, DistanceReport, Draft, DumpOptions, Fit, FreeOptions,
    Guides, OccupiedOptions,
};
use pcbcraft_application::ports::{DraftFindings, NetClassStore};
use pcbcraft_domain::geometry::{
    parse_millimetres, parse_window, BoardGeometry, ClearanceRules, Point, Window,
};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::net_class::NetClassTable;
use pcbcraft_kicad::geometry::{load_board_items, load_cached, load_clearance_rules};
use pcbcraft_kicad::net_classes::KicadNetClasses;
use pcbcraft_kicad::project::{require_file, resolve_in};
use pcbcraft_kicad::saved::{open_in_kicad, SavedFile};
use pcbcraft_render::MAX_SIDE;
use serde::Deserialize;
use serde_json::Value;

use super::args::{
    distance_format, dump_format, human, json, net_class_format, OutputFormat, PictureColor,
    DISTANCE_FORMATS, DUMP_FORMATS, NET_CLASS_FORMATS,
};
use super::board_picture::{Picture, Shown};
use super::marks;
use super::output::{place, MediaType, Outcome, Target, EMITTED_IMAGE_SIDE};

#[derive(Subcommand)]
pub enum GeometryKind {
    /// Outlines on the whole board, or inside a window.
    Dump(DumpArgs),
    /// Whether a point is inside a blocking area, and how far the free space reaches.
    IsOccupied(OccupiedArgs),
    /// Shapes of one footprint placed on the board.
    FindSymbol(FindSymbolArgs),
    /// Distance between two footprints, and what sits around each of them.
    GetDistanceBetween(DistanceArgs),
    /// Whether a via or a track that is not on the board yet can go there.
    Check(CheckArgs),
    /// The nearest places to a point where a via or a part fits.
    FindFree(FindFreeArgs),
}

fn default_precision() -> f64 {
    0.01
}

fn default_size() -> f64 {
    10.0
}

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DumpArgs {
    /// Window `XMIN-XMAXxYMIN-YMAX`, for example `0-50x0-40`. Omit it to dump the whole board.
    #[serde(default)]
    pub(crate) window: Option<String>,
    /// Include silk, fab, mask, paste, and text.
    #[arg(long)]
    #[serde(default)]
    all: bool,
    /// Add a sampled `points` list beside each outline.
    #[arg(long)]
    #[serde(default)]
    detailed: bool,
    /// Sampling step in millimetres for `--detailed`.
    #[arg(long, default_value_t = 0.01)]
    #[serde(default = "default_precision")]
    detailed_precision: f64,
    /// Comma-separated layers to keep, for example `F.Cu` or `F.Cu,F.CrtYd`.
    /// Edge.Cuts and drills are always kept. Omit it to keep every layer.
    #[arg(long, value_delimiter = ',')]
    #[serde(default)]
    layer: Option<Vec<String>>,
    /// Comma-separated nets to keep, for example `GND` or `GND,VBUS`.
    /// The board outline is always kept. Omit it to keep every net.
    #[arg(long, value_delimiter = ',')]
    #[serde(default)]
    net: Option<Vec<String>>,
    /// `json` prints the outlines. `png` draws them.
    #[arg(long, value_parser = OutputFormat::parser(DUMP_FORMATS), default_value = "json")]
    #[serde(default = "json", deserialize_with = "dump_format")]
    format: OutputFormat,
    /// A mark drawn on the PNG in board millimetres, as JSON, for example
    /// `{"kind":"marker","at":[20,20],"text":"1"}`. Repeatable. Needs `--format png`.
    #[arg(long, value_parser = marks::mark_json)]
    #[serde(default)]
    mark: Vec<serde_json::Value>,
    /// Name every part on the picture. Needs `--format png`.
    #[arg(long)]
    #[serde(default)]
    labels: bool,
    /// Draw a grid with this many millimetres between lines, numbered along
    /// the top and left edge. Needs `--format png`.
    #[arg(long, value_name = "MM")]
    #[serde(default)]
    grid: Option<f64>,
    /// Width of the picture in pixels. Without it the picture is as large as
    /// it is useful. Needs `--format png`.
    #[arg(long, value_name = "PX")]
    #[serde(default)]
    width: Option<u32>,
    /// What the copper has a colour for. With `net` clearances are left out,
    /// and the nets with most copper are named. Needs `--format png`.
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub(crate) color: PictureColor,
    /// Comma-separated nets drawn in blue over the faded picture. Needs `--format png`.
    #[arg(long, value_delimiter = ',')]
    #[serde(default)]
    highlight: Vec<String>,
    /// Output file. JSON defaults to stdout. PNG defaults to pcb-geometry.png.
    #[arg(long)]
    #[serde(default)]
    output: Option<PathBuf>,
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OccupiedArgs {
    /// X in board millimetres, as pcbnew shows it with the page origin.
    #[arg(long, allow_negative_numbers = true)]
    x: f64,
    /// Y in board millimetres. Y grows downward.
    #[arg(long, allow_negative_numbers = true)]
    y: f64,
    /// Side of the square around the point, in millimetres. The free-space
    /// rays stop at its edge.
    #[arg(long, default_value_t = 10.0)]
    #[serde(default = "default_size")]
    size: f64,
    /// Add the shapes inside the square under `nearby`. They are most of the reply.
    #[arg(long)]
    #[serde(default)]
    nearby: bool,
    /// With `--nearby`, add a sampled `points` list beside each outline.
    #[arg(long)]
    #[serde(default)]
    detailed: bool,
    /// Sampling step in millimetres for `--detailed`.
    #[arg(long, default_value_t = 0.01)]
    #[serde(default = "default_precision")]
    detailed_precision: f64,
    /// Comma-separated layers that count, for example `F.Cu` or `F.Cu,F.CrtYd`.
    /// Edge.Cuts and drills always count. Omit it to count every layer.
    #[arg(long, value_delimiter = ',')]
    #[serde(default)]
    layer: Option<Vec<String>>,
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindSymbolArgs {
    /// Footprint reference, for example U1.
    reference: String,
    /// Add every shape of the footprint under `layers`, as `dump` prints them.
    #[arg(long)]
    #[serde(default)]
    outlines: bool,
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DistanceArgs {
    /// Footprint reference, for example R1.
    symbol1: String,
    /// The other footprint reference, for example R2.
    symbol2: String,
    /// Radius around each footprint whose objects are listed. `2` and `2mm`
    /// both mean 2 mm.
    #[arg(long)]
    #[serde(default)]
    neighbours_dist: Option<String>,
    /// List tracks, vias, pours, and free holes among the neighbours too.
    /// Without it only footprints, keepouts, and the board edge are listed.
    #[arg(long)]
    #[serde(default)]
    all_objects: bool,
    /// `human` prints the report. `json` prints the same numbers.
    #[arg(long, value_parser = OutputFormat::parser(DISTANCE_FORMATS), default_value = "human")]
    #[serde(default = "human", deserialize_with = "distance_format")]
    format: OutputFormat,
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckArgs {
    /// Net the new copper belongs to, for example GND.
    #[arg(long)]
    net: String,
    /// Centre of a new via, `X,Y` in board millimetres.
    #[arg(long, allow_hyphen_values = true, conflicts_with = "track")]
    #[serde(default)]
    via: Option<String>,
    /// A corner of a new track, `X,Y` in board millimetres. Repeat it for
    /// every corner, at least twice. Needs `--layer`.
    #[arg(long, allow_hyphen_values = true)]
    #[serde(default)]
    track: Vec<String>,
    /// Copper layer of the track, for example F.Cu.
    #[arg(long)]
    #[serde(default)]
    layer: Option<String>,
    /// Track width in millimetres. Defaults to the net class.
    #[arg(long)]
    #[serde(default)]
    width: Option<f64>,
    /// Via diameter in millimetres. Defaults to the net class.
    #[arg(long)]
    #[serde(default)]
    diameter: Option<f64>,
    /// Via drill in millimetres. Defaults to the net class.
    #[arg(long)]
    #[serde(default)]
    drill: Option<f64>,
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

fn default_radius() -> f64 {
    5.0
}

fn default_step() -> f64 {
    0.1
}

fn default_count() -> usize {
    5
}

fn front() -> String {
    "front".into()
}

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindFreeArgs {
    /// Where to look around, `X,Y` in board millimetres.
    #[arg(long, allow_hyphen_values = true)]
    near: String,
    /// Look for a via of this net.
    #[arg(long, conflicts_with = "size")]
    #[serde(default)]
    net: Option<String>,
    /// Via diameter in millimetres. Defaults to the net class.
    #[arg(long)]
    #[serde(default)]
    diameter: Option<f64>,
    /// Via drill in millimetres. Defaults to the net class.
    #[arg(long)]
    #[serde(default)]
    drill: Option<f64>,
    /// Look for a part whose courtyard is `WIDTHxHEIGHT` millimetres, as it
    /// lies on the board.
    #[arg(long)]
    #[serde(default)]
    size: Option<String>,
    /// Face of the part: `front` or `back`.
    #[arg(long, default_value = "front")]
    #[serde(default = "front")]
    side: String,
    /// Comma-separated parts that do not count, such as the one being moved.
    #[arg(long, value_delimiter = ',')]
    #[serde(default)]
    ignore: Vec<String>,
    /// How far from the point to look, in millimetres.
    #[arg(long, default_value_t = 5.0)]
    #[serde(default = "default_radius")]
    radius: f64,
    /// Distance between tried places, in millimetres.
    #[arg(long, default_value_t = 0.1)]
    #[serde(default = "default_step")]
    step: f64,
    /// Places returned at most.
    #[arg(long, default_value_t = 5)]
    #[serde(default = "default_count")]
    count: usize,
    /// Also name so many places at which a via nearly fits, with what is in the
    /// way. Without it there are three when nothing is free.
    #[arg(long)]
    #[serde(default)]
    almost: Option<usize>,
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

fn candidate(args: &CheckArgs) -> Result<Candidate> {
    match (&args.via, args.track.as_slice()) {
        (Some(at), []) => {
            if args.layer.is_some() || args.width.is_some() {
                bail!("layer and width are for a track; a via goes through every layer");
            }
            Ok(Candidate::Via {
                at: parse_point(at)?,
                diameter: args.diameter,
                drill: args.drill,
            })
        }
        (None, [_, ..]) => {
            if args.diameter.is_some() || args.drill.is_some() {
                bail!("diameter and drill are for a via");
            }
            let points = args
                .track
                .iter()
                .map(|text| parse_point(text))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Candidate::Track {
                points,
                layer: args.layer.clone().context("a track needs layer")?,
                width: args.width,
            })
        }
        _ => bail!("give either via (one X,Y) or track (two or more X,Y)"),
    }
}

fn fit(args: &FindFreeArgs) -> Result<Fit> {
    match (&args.net, &args.size) {
        (Some(net), None) => Ok(Fit::Via {
            net: net.clone(),
            diameter: args.diameter,
            drill: args.drill,
        }),
        (None, Some(size)) => {
            if args.almost.is_some() {
                bail!("almost is for a via: give net instead of size");
            }
            let sides = size
                .split_once(['x', 'X'])
                .and_then(|(width, height)| {
                    Some((width.trim().parse().ok()?, height.trim().parse().ok()?))
                })
                .with_context(|| format!("size '{size}' is not WIDTHxHEIGHT in millimetres"))?;
            let back = match args.side.as_str() {
                "front" => false,
                "back" => true,
                other => bail!("side must be front or back, not '{other}'"),
            };
            Ok(Fit::Part {
                width: sides.0,
                height: sides.1,
                back,
                ignore: args.ignore.clone(),
            })
        }
        _ => bail!("give either net (to place a via) or size (to place a part)"),
    }
}

/// `board unrouted`: what KiCad still reports as not connected.
pub fn unrouted(cwd: &Path, args: &UnroutedArgs) -> Outcome {
    Outcome::from_result((|| {
        let project = resolve_in(cwd, args.input.as_deref(), None, args.board.as_deref())?;
        let board = project.board.context("project has no board")?;
        require_file(&board, "board")?;
        let saved = SavedFile::of(&board);
        Ok(Outcome::json(unrouted_of(&board)?)?.about([saved]))
    })())
}

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetRulesArgs {
    /// Net name as KiCad writes it, for example GND or /USB_P.
    #[arg(long)]
    pub net: String,
    /// `human` prints one line per rule. `json` prints the same as data.
    #[arg(long, value_parser = OutputFormat::parser(NET_CLASS_FORMATS), default_value = "human")]
    #[serde(default = "human", deserialize_with = "net_class_format")]
    pub format: OutputFormat,
    #[arg(long)]
    #[serde(default)]
    pub board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    pub input: Option<PathBuf>,
}

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnroutedArgs {
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SummaryArgs {
    /// Return the outline, layers and counts without listing footprints and nets.
    #[arg(long, conflicts_with = "limit")]
    #[serde(default)]
    overview: bool,
    /// List at most this many footprints and nets each.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=100))]
    #[serde(default)]
    limit: Option<u32>,
    /// Start at this zero-based position in each list.
    #[arg(long, requires = "limit")]
    #[serde(default)]
    offset: Option<usize>,
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

/// `board summary`: the outline, copper layers, footprints, and nets, plus
/// which file was read, when it was saved, and whether KiCad has it open.
pub fn summary(cwd: &Path, args: &SummaryArgs) -> Outcome {
    Outcome::from_result((|| {
        anyhow::ensure!(
            !args.overview || args.limit.is_none(),
            "overview and limit are mutually exclusive"
        );
        anyhow::ensure!(
            args.offset.is_none() || args.limit.is_some(),
            "offset requires limit"
        );
        anyhow::ensure!(
            args.limit.is_none_or(|limit| (1..=100).contains(&limit)),
            "limit must be between 1 and 100"
        );
        let Loaded { board, saved, .. } =
            Loaded::open(cwd, args.input.as_deref(), args.board.as_deref())?;
        let mut value = if args.overview {
            board_overview(&board)
        } else if let Some(limit) = args.limit {
            board_summary_page(&board, args.offset.unwrap_or(0), limit as usize)
        } else {
            board_summary(&board)
        };
        value["board"] = serde_json::json!(saved.path.display().to_string());
        if let Some(age) = saved.saved.and_then(|saved| saved.elapsed().ok()) {
            value["savedSecondsAgo"] = serde_json::json!(age.as_secs());
        }
        value["openInKicad"] = serde_json::json!(open_in_kicad(&saved.path));
        Ok(Outcome::json(value)?.about([saved]))
    })())
}

pub fn run(cwd: &Path, kind: GeometryKind) -> Outcome {
    Outcome::from_result(execute(cwd, kind))
}

fn execute(cwd: &Path, kind: GeometryKind) -> Result<Outcome> {
    match kind {
        GeometryKind::Dump(mut args) => {
            let (window, input) = dump_target(cwd, args.window.take(), args.input.take())?;
            let loaded = Loaded::open(cwd, input.as_deref(), args.board.as_deref())?;
            Ok(dump(cwd, &loaded, window, args, Shown::default())?.about([loaded.saved]))
        }
        GeometryKind::IsOccupied(args) => {
            let loaded = Loaded::open(cwd, args.input.as_deref(), args.board.as_deref())?;
            Ok(Outcome::json(is_occupied(&loaded, args)?)?.about([loaded.saved]))
        }
        GeometryKind::FindSymbol(args) => {
            let loaded = Loaded::open(cwd, args.input.as_deref(), args.board.as_deref())?;
            let value = find_symbol(&loaded.board, &args.reference, args.outlines)?;
            Ok(Outcome::json(value)?.about([loaded.saved]))
        }
        GeometryKind::Check(args) => {
            let loaded = Loaded::open(cwd, args.input.as_deref(), args.board.as_deref())?;
            Ok(Outcome::json(check(&loaded, &args)?)?.about([loaded.saved]))
        }
        GeometryKind::FindFree(args) => {
            let loaded = Loaded::open(cwd, args.input.as_deref(), args.board.as_deref())?;
            Ok(Outcome::json(find_free(&loaded, &args)?)?.about([loaded.saved]))
        }
        GeometryKind::GetDistanceBetween(args) => {
            let loaded = Loaded::open(cwd, args.input.as_deref(), args.board.as_deref())?;
            let report = distance(&loaded, &args)?;
            let outcome = match args.format {
                OutputFormat::Json => Outcome::json(distance_json(&report))?,
                _ => {
                    let name = loaded.saved.path.file_name().unwrap_or_default();
                    Outcome::text(render_distance(&report, &name.to_string_lossy()))
                }
            };
            Ok(outcome.about([loaded.saved]))
        }
    }
}

// What the commands answer about an open board. The commands above and a
// script's `Board` both call these, so they cannot give different answers.

/// Whether new copper fits, as `geometry check` prints it.
pub(crate) fn check(loaded: &Loaded, args: &CheckArgs) -> Result<Value> {
    let candidate = candidate(args)?;
    let mut value = check_json(&loaded.board, &loaded.rules, &args.net, &candidate)?;
    value["customRules"] = loaded.custom_rules().into();
    Ok(value)
}

/// The nearest free places, as `geometry find-free` prints them.
pub(crate) fn find_free(loaded: &Loaded, args: &FindFreeArgs) -> Result<Value> {
    let fit = fit(args)?;
    let near = parse_point(&args.near)?;
    let options = FreeOptions {
        radius: args.radius,
        step: args.step,
        count: args.count,
        almost: args.almost,
    };
    let mut value = free_json(&loaded.board, &loaded.rules, near, &fit, &options)?;
    value["customRules"] = loaded.custom_rules().into();
    Ok(value)
}

/// What is at a point, as `geometry is-occupied` prints it.
pub(crate) fn is_occupied(loaded: &Loaded, args: OccupiedArgs) -> Result<Value> {
    if !args.size.is_finite() || args.size <= 0.0 {
        bail!("size must be a positive number of millimetres");
    }
    let options = OccupiedOptions {
        size: args.size,
        detailed: args.detailed,
        precision: args.detailed_precision,
        layers: args.layer,
        nearby: args.nearby,
    };
    Ok(occupied_json(
        &loaded.board,
        Point::new(args.x, args.y),
        options,
    )?)
}

/// Two footprints and what sits around them, before it is printed.
pub(crate) fn distance(loaded: &Loaded, args: &DistanceArgs) -> Result<DistanceReport> {
    if args.symbol1 == args.symbol2 {
        bail!("symbol1 and symbol2 must name different footprints");
    }
    let neighbours_mm = match &args.neighbours_dist {
        Some(text) => parse_millimetres(text)?,
        None => 2.0,
    };
    let options = DistanceOptions {
        neighbours_mm,
        all_objects: args.all_objects,
    };
    Ok(distance_between(
        &loaded.board,
        &args.symbol1,
        &args.symbol2,
        options,
    )?)
}

/// What one net has to keep to, as `board rules` prints it.
pub(crate) fn rules_of(loaded: &Loaded, net: &str) -> Result<NetRules> {
    let nets: Vec<&str> = loaded
        .board
        .shapes
        .iter()
        .filter_map(|shape| shape.net.as_deref())
        .collect();
    if !nets.contains(&net) {
        bail!("{}", unknown("net", net, &nets));
    }
    let layers = &loaded.board.copper_layers;
    Ok(rules::net_rules(
        loaded.classes()?,
        &loaded.rules,
        layers,
        net,
    ))
}

/// [`rules_of`] as data.
pub(crate) fn rules_json(loaded: &Loaded, net: &str) -> Result<Value> {
    let mut value = rules_of(loaded, net)?.to_json();
    value["customRules"] = loaded.custom_rules().into();
    Ok(value)
}

/// What KiCad's DRC says about a draft and not about its board, with what it
/// says about the board, to pass as `before` for the next draft.
pub(crate) fn verify_draft(
    loaded: &Loaded,
    draft: &Draft,
    before: Option<&DraftFindings>,
) -> Result<(DraftFindings, Value)> {
    let kicad = pcbcraft_kicad::KiCad::from_env();
    verify(&kicad, &loaded.saved.path, draft, before)
}

/// The missing connections KiCad reports for the board file as it is now.
pub(crate) fn unrouted_of(board: &Path) -> Result<Value> {
    let items = load_board_items(board)?;
    let violations = pcbcraft_kicad::KiCad::from_env().unconnected(board)?;
    Ok(unrouted_json(&violations, &items))
}

/// The outlines or the picture of `window`. `args.window` and `args.input`
/// are read by the caller. The marks of `draft` go over the board and under
/// the grid and the names.
pub(crate) fn dump(
    cwd: &Path,
    loaded: &Loaded,
    window: Option<Window>,
    args: DumpArgs,
    shown: Shown,
) -> Result<Outcome> {
    let png = args.format == OutputFormat::Png;
    if !args.mark.is_empty() && !png {
        bail!("mark needs format png");
    }
    let marks = marks::parse(&args.mark)?;
    let highlight = Guides {
        highlight: args.highlight,
        ..Guides::default()
    };
    let guides = Guides {
        labels: args.labels,
        grid: args.grid,
        ..Guides::default()
    };
    if !(highlight.is_empty() && guides.is_empty()) && !png {
        bail!("labels, grid, and highlight need format png");
    }
    ensure!(
        png || args.color == PictureColor::Layer,
        "color needs format png"
    );
    if let Some(width) = args.width {
        ensure!(png, "width needs format png");
        ensure!(
            (MIN_WIDTH..=MAX_SIDE).contains(&width),
            "width is from {MIN_WIDTH} to {MAX_SIDE} pixels"
        );
    }
    let options = DumpOptions {
        all: args.all,
        detailed: args.detailed,
        precision: args.detailed_precision,
        layers: args.layer,
        nets: args.net,
    };
    let target = dump_file_target(cwd, args.format, args.output.as_deref());
    if png {
        let target = target.expect("png is always a file");
        let picture = Picture {
            window,
            options,
            highlight,
            guides,
            marks,
            by_net: args.color == PictureColor::Net,
            // What goes into a reply is shrunk to this size anyway, and a
            // smaller picture is drawn several times faster.
            max_side: match target {
                Target::Inline => EMITTED_IMAGE_SIDE,
                _ => MAX_SIDE,
            },
            width: args.width,
        };
        return picture.draw(&loaded.board, shown, target);
    }
    let value = dump_json(&loaded.board, window, &options)?;
    match target {
        Some(Target::Inline) => Ok(Outcome::inline_json(value, JSON_NAME)),
        Some(target) => {
            let text = serde_json::to_string_pretty(&value)?;
            Ok(Outcome::file(
                JSON_NAME,
                MediaType::Json,
                text.into_bytes(),
                target,
            ))
        }
        None => Outcome::json(value),
    }
}

/// Narrower pictures show nothing.
const MIN_WIDTH: u32 = 64;
pub(super) const PNG_NAME: &str = "pcb-geometry.png";
const JSON_NAME: &str = "pcb-geometry.json";

/// The file a dump goes to. `None` prints the JSON on stdout.
fn dump_file_target(cwd: &Path, format: OutputFormat, output: Option<&Path>) -> Option<Target> {
    match (format, output) {
        (OutputFormat::Png, output) => Some(Target::of(cwd, output, PNG_NAME)),
        (_, Some(path)) if path != Path::new("-") => Some(Target::of(cwd, Some(path), JSON_NAME)),
        _ => None,
    }
}

fn dump_target(
    cwd: &Path,
    window: Option<String>,
    input: Option<PathBuf>,
) -> Result<(Option<Window>, Option<PathBuf>)> {
    let Some(text) = window else {
        return Ok((None, input));
    };
    match parse_window(&text) {
        Ok(window) => Ok((Some(window), input)),
        Err(_) if input.is_none() && looks_like_project(cwd, &text) => {
            Ok((None, Some(PathBuf::from(text))))
        }
        Err(err) => Err(err.into()),
    }
}

fn looks_like_project(cwd: &Path, text: &str) -> bool {
    let path = Path::new(text);
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext, "kicad_pcb" | "kicad_pro" | "kicad_sch"))
        || place(cwd, path).exists()
}

/// A board, the clearance rules of its project, and the files they came from.
#[derive(Clone)]
pub(crate) struct Loaded {
    pub board: Arc<BoardGeometry>,
    pub rules: Arc<ClearanceRules>,
    pub saved: SavedFile,
    /// The `.kicad_pro` the rules came from.
    pub project: SavedFile,
    /// The custom rules of the board, if it has any.
    custom: SavedFile,
    /// Read on first use: most commands do not need them.
    classes: OnceCell<NetClassTable>,
}

impl Loaded {
    pub fn open(cwd: &Path, input: Option<&Path>, board: Option<&Path>) -> Result<Self> {
        let project = resolve_in(cwd, input, None, board)?;
        let path = project.board.clone().context("project has no board")?;
        require_file(&path, "board")?;
        let saved = SavedFile::of(&path);
        let pro = project_file(&project, &path)?;
        let project_saved = SavedFile::of(&pro);
        let custom = SavedFile::of(&path.with_extension("kicad_dru"));
        let rules = load_clearance_rules(&pro, &path)?;
        let board = load_cached(&project.cache_dir(), &path, &rules)?;
        Ok(Self {
            board,
            rules,
            saved,
            project: project_saved,
            custom,
            classes: OnceCell::new(),
        })
    }

    /// The same files with the board and the rules of a draft.
    pub fn with_draft(&self, draft: &Draft) -> Result<Self> {
        let own = draft.own_rules();
        let classes = match own.is_empty() {
            true => self.classes.clone(),
            false => OnceCell::from(own.over_classes(self.classes()?)),
        };
        Ok(Self {
            board: draft.as_board(),
            rules: Arc::clone(draft.rules()),
            classes,
            ..self.clone()
        })
    }

    /// Whether the board has custom rules.
    pub fn custom_rules(&self) -> bool {
        !self.rules.custom.is_empty()
    }

    pub fn classes(&self) -> Result<&NetClassTable> {
        if let Some(classes) = self.classes.get() {
            return Ok(classes);
        }
        let classes = KicadNetClasses.read(&self.project.path)?;
        Ok(self.classes.get_or_init(|| classes))
    }

    /// Whether the board, its project, or its custom rules were saved since it
    /// was opened.
    pub fn stale(&self) -> bool {
        [&self.saved, &self.project, &self.custom]
            .into_iter()
            .any(|file| SavedFile::of(&file.path).saved != file.saved)
    }
}

/// `board rules`: what one net has to keep to, and which class says so.
pub fn net_rules(cwd: &Path, args: &NetRulesArgs) -> Outcome {
    Outcome::from_result((|| {
        let loaded = Loaded::open(cwd, args.input.as_deref(), args.board.as_deref())?;
        let outcome = match args.format {
            OutputFormat::Json => Outcome::json(rules_json(&loaded, &args.net)?)?,
            _ => Outcome::text(rules_of(&loaded, &args.net)?.render()),
        };
        Ok(outcome.about([loaded.project, loaded.saved]))
    })())
}

fn project_file(project: &pcbcraft_domain::project::Project, board: &Path) -> Result<PathBuf> {
    if let Some(pro) = &project.pro {
        require_file(pro, "project")?;
        return Ok(pro.clone());
    }
    let stem = board
        .file_stem()
        .context("board file name")?
        .to_string_lossy();
    let sibling = board
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!("{stem}.kicad_pro"));
    if sibling.is_file() {
        return Ok(sibling);
    }
    bail!(
        "clearance rules are missing: no .kicad_pro beside {}",
        board.display()
    )
}

#[cfg(test)]
mod tests {
    use super::{dump_file_target, DistanceArgs, DumpArgs, GeometryKind};
    use crate::commands::args::OutputFormat;
    use crate::commands::output::Target;
    use clap::Parser;
    use std::path::Path;

    #[derive(Parser)]
    struct Probe {
        #[command(subcommand)]
        kind: GeometryKind,
    }

    fn distance_of(args: &[&str]) -> DistanceArgs {
        match Probe::try_parse_from(args).expect("parses").kind {
            GeometryKind::GetDistanceBetween(args) => args,
            _ => panic!("expected get-distance-between"),
        }
    }

    #[test]
    fn get_distance_between_reads_both_symbols_the_radius_and_the_project() {
        let args = distance_of(&[
            "probe",
            "get-distance-between",
            "R1",
            "R2",
            "--neighbours-dist",
            "1.5mm",
            "--format",
            "json",
            "board.kicad_pro",
        ]);
        assert_eq!(args.symbol1, "R1");
        assert_eq!(args.symbol2, "R2");
        assert_eq!(args.neighbours_dist.as_deref(), Some("1.5mm"));
        assert_eq!(args.format, OutputFormat::Json);
        assert_eq!(args.input.as_deref(), Some(Path::new("board.kicad_pro")));
    }

    #[test]
    fn omitted_distance_fields_match_the_flag_defaults() {
        let flags = distance_of(&["probe", "get-distance-between", "R1", "R2"]);
        assert_eq!(flags.format, OutputFormat::Human);
        assert!(flags.neighbours_dist.is_none());
        // What MCP sends when the caller omits the same fields.
        let mcp: DistanceArgs =
            serde_json::from_str(r#"{"symbol1":"R1","symbol2":"R2"}"#).expect("deserializes");
        assert_eq!(mcp.format, flags.format);
        assert_eq!(mcp.neighbours_dist, flags.neighbours_dist);
    }

    #[test]
    fn an_unknown_format_is_refused() {
        assert!(Probe::try_parse_from([
            "probe",
            "get-distance-between",
            "R1",
            "R2",
            "--format",
            "yaml",
        ])
        .is_err());
    }

    #[test]
    fn text_is_an_alias_for_human_and_a_format_outside_the_subset_is_refused() {
        let flags = distance_of(&[
            "probe",
            "get-distance-between",
            "R1",
            "R2",
            "--format",
            "text",
        ]);
        assert_eq!(flags.format, OutputFormat::Human);
        let mcp: DistanceArgs =
            serde_json::from_str(r#"{"symbol1":"R1","symbol2":"R2","format":"text"}"#).unwrap();
        assert_eq!(mcp.format, OutputFormat::Human);
        assert!(serde_json::from_str::<DistanceArgs>(
            r#"{"symbol1":"R1","symbol2":"R2","format":"png"}"#
        )
        .is_err());
        assert!(Probe::try_parse_from(["probe", "dump", "--format", "human"]).is_err());
        let dump: DumpArgs = serde_json::from_str(r#"{"format":"png"}"#).unwrap();
        assert_eq!(dump.format, OutputFormat::Png);
        assert!(serde_json::from_str::<DumpArgs>(r#"{"format":"yaml"}"#).is_err());
        let omitted: DumpArgs = serde_json::from_str("{}").unwrap();
        assert_eq!(omitted.format, OutputFormat::Json);
    }

    #[test]
    fn a_radius_in_a_foreign_unit_is_refused() {
        assert!(pcbcraft_domain::geometry::parse_millimetres("2in").is_err());
        assert_eq!(
            pcbcraft_domain::geometry::parse_millimetres("2mm").unwrap(),
            2.0
        );
    }

    #[test]
    fn json_defaults_to_stdout_and_png_defaults_to_the_picture_file() {
        let cwd = Path::new("/project");
        assert_eq!(dump_file_target(cwd, OutputFormat::Json, None), None);
        assert_eq!(
            dump_file_target(cwd, OutputFormat::Json, Some(Path::new("-"))),
            None
        );
        assert_eq!(
            dump_file_target(cwd, OutputFormat::Json, Some(Path::new("d.json"))),
            Some(Target::Given(cwd.join("d.json")))
        );
        assert_eq!(
            dump_file_target(cwd, OutputFormat::Png, None),
            Some(Target::Default(cwd.join("pcb-geometry.png")))
        );
        assert_eq!(
            dump_file_target(cwd, OutputFormat::Png, Some(Path::new("-"))),
            Some(Target::Stdout)
        );
        assert_eq!(
            dump_file_target(cwd, OutputFormat::Png, Some(Path::new("board.png"))),
            Some(Target::Given(cwd.join("board.png")))
        );
    }
}
