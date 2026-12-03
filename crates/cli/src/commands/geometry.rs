//! `pcbcraft geometry` subcommands. Parsing lives in the KiCad crate.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::{Args, Subcommand};
use pcbcraft_application::geometry::{
    distance_between, distance_json, dump_json, dump_view, find_symbol, occupied_json,
    render_distance, DistanceOptions, DumpOptions, OccupiedOptions,
};
use pcbcraft_domain::geometry::{parse_millimetres, parse_window, GeometryError, Point};
use pcbcraft_kicad::geometry::{load_cached, read_clearance_rules};
use pcbcraft_kicad::project::{require_file, resolve_in};
use pcbcraft_render::{geometry_png, PICTURE_MARGIN_MM};
use serde::Deserialize;

use super::args::{
    distance_format, dump_format, human, json, OutputFormat, DISTANCE_FORMATS, DUMP_FORMATS,
};
use super::output::{place, CommandOutput};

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
    window: Option<String>,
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
    /// `json` prints the outlines. `png` draws them.
    #[arg(long, value_parser = OutputFormat::parser(DUMP_FORMATS), default_value = "json")]
    #[serde(default = "json", deserialize_with = "dump_format")]
    format: OutputFormat,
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
    #[arg(long, allow_negative_numbers = true)]
    x: f64,
    #[arg(long, allow_negative_numbers = true)]
    y: f64,
    /// Side of the square around the point, in millimetres.
    #[arg(long, default_value_t = 10.0)]
    #[serde(default = "default_size")]
    size: f64,
    #[arg(long)]
    #[serde(default)]
    detailed: bool,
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

pub fn run(cwd: &Path, kind: GeometryKind) -> CommandOutput {
    CommandOutput::from_result(execute(cwd, kind))
}

fn execute(cwd: &Path, kind: GeometryKind) -> Result<CommandOutput> {
    match kind {
        GeometryKind::Dump(args) => {
            let format = args.format;
            let output = args.output.clone();
            let (window, input) = dump_target(cwd, args.window, args.input)?;
            let board = load(cwd, &input, args.board.as_deref())?;
            let options = DumpOptions {
                all: args.all,
                detailed: args.detailed,
                precision: args.detailed_precision,
                layers: args.layer,
            };
            write_dump(cwd, &board, window, &options, format, output.as_deref())
        }
        GeometryKind::IsOccupied(args) => {
            if !args.size.is_finite() || args.size <= 0.0 {
                bail!("size must be a positive number of millimetres");
            }
            let board = load(cwd, &args.input, args.board.as_deref())?;
            let value = occupied_json(
                &board,
                Point::new(args.x, args.y),
                OccupiedOptions {
                    size: args.size,
                    detailed: args.detailed,
                    precision: args.detailed_precision,
                    layers: args.layer,
                },
            )
            .map_err(anyhow_geometry)?;
            Ok(CommandOutput::text(format!(
                "{}\n",
                serde_json::to_string_pretty(&value)?
            )))
        }
        GeometryKind::FindSymbol(args) => {
            let board = load(cwd, &args.input, args.board.as_deref())?;
            let value = find_symbol(&board, &args.reference).map_err(anyhow_geometry)?;
            Ok(CommandOutput::text(format!(
                "{}\n",
                serde_json::to_string_pretty(&value)?
            )))
        }
        GeometryKind::GetDistanceBetween(args) => {
            if args.symbol1 == args.symbol2 {
                bail!("symbol1 and symbol2 must name different footprints");
            }
            let neighbours_mm = match &args.neighbours_dist {
                Some(text) => parse_millimetres(text).map_err(anyhow_geometry)?,
                None => 2.0,
            };
            let (board, path) = load_named(cwd, &args.input, args.board.as_deref())?;
            let report = distance_between(
                &board,
                &args.symbol1,
                &args.symbol2,
                DistanceOptions { neighbours_mm },
            )
            .map_err(anyhow_geometry)?;
            match args.format {
                OutputFormat::Json => Ok(CommandOutput::text(format!(
                    "{}\n",
                    serde_json::to_string_pretty(&distance_json(&report))?
                ))),
                _ => {
                    let name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    Ok(CommandOutput::text(render_distance(&report, &name)))
                }
            }
        }
    }
}

fn write_dump(
    cwd: &Path,
    board: &pcbcraft_domain::geometry::BoardGeometry,
    window: Option<pcbcraft_domain::geometry::Window>,
    options: &DumpOptions,
    format: OutputFormat,
    output: Option<&Path>,
) -> Result<CommandOutput> {
    match format {
        OutputFormat::Png => {
            // The picture shows a margin around the window, so shapes that reach
            // only the margin are drawn too. Otherwise a zone shows the cut-out
            // of a via that was left out as an empty hole.
            let picture = window.map(|window| window.grown(PICTURE_MARGIN_MM));
            let view = dump_view(board, picture, options).map_err(anyhow_geometry)?;
            let path = match dump_destination(format, output)? {
                DumpDestination::Stdout => bail!("png output cannot be stdout"),
                DumpDestination::File(path) => place(cwd, &path),
            };
            let bytes = geometry_png(
                &view.shapes,
                window.unwrap_or(view.window),
                options.detailed,
                options.precision,
            )?;
            write_bytes(&path, &bytes)?;
            Ok(CommandOutput::note(format!("Wrote {}\n", path.display())))
        }
        _ => {
            let value = dump_json(board, window, options).map_err(anyhow_geometry)?;
            let text = serde_json::to_string_pretty(&value)?;
            match dump_destination(format, output)? {
                DumpDestination::Stdout => Ok(CommandOutput::text(format!("{text}\n"))),
                DumpDestination::File(path) => {
                    let path = place(cwd, &path);
                    write_bytes(&path, text.as_bytes())?;
                    Ok(CommandOutput::note(format!("Wrote {}\n", path.display())))
                }
            }
        }
    }
}

enum DumpDestination {
    Stdout,
    File(PathBuf),
}

fn dump_destination(format: OutputFormat, output: Option<&Path>) -> Result<DumpDestination> {
    match (format, output) {
        (OutputFormat::Png, Some(path)) if path == Path::new("-") => {
            bail!("png output cannot be stdout")
        }
        (OutputFormat::Png, Some(path)) => Ok(DumpDestination::File(path.to_path_buf())),
        (OutputFormat::Png, None) => Ok(DumpDestination::File(PathBuf::from("pcb-geometry.png"))),
        (_, Some(path)) if path == Path::new("-") => Ok(DumpDestination::Stdout),
        (_, Some(path)) => Ok(DumpDestination::File(path.to_path_buf())),
        (_, None) => Ok(DumpDestination::Stdout),
    }
}

fn write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(path, bytes).with_context(|| format!("cannot write {}", path.display()))
}

fn dump_target(
    cwd: &Path,
    window: Option<String>,
    input: Option<PathBuf>,
) -> Result<(Option<pcbcraft_domain::geometry::Window>, Option<PathBuf>)> {
    let Some(text) = window else {
        return Ok((None, input));
    };
    match parse_window(&text) {
        Ok(window) => Ok((Some(window), input)),
        Err(_) if input.is_none() && looks_like_project(cwd, &text) => {
            Ok((None, Some(PathBuf::from(text))))
        }
        Err(err) => Err(anyhow_window(err)),
    }
}

fn looks_like_project(cwd: &Path, text: &str) -> bool {
    let path = Path::new(text);
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext, "kicad_pcb" | "kicad_pro" | "kicad_sch"))
        || place(cwd, path).exists()
}

pub fn load_geometry(
    cwd: &Path,
    input: Option<&Path>,
    board: Option<&Path>,
) -> Result<std::sync::Arc<pcbcraft_domain::geometry::BoardGeometry>> {
    load(cwd, &input.map(Path::to_path_buf), board)
}

fn load(
    cwd: &Path,
    input: &Option<PathBuf>,
    board: Option<&Path>,
) -> Result<std::sync::Arc<pcbcraft_domain::geometry::BoardGeometry>> {
    load_named(cwd, input, board).map(|(geometry, _)| geometry)
}

/// Same as [`load`], and also the board file the geometry came from.
fn load_named(
    cwd: &Path,
    input: &Option<PathBuf>,
    board: Option<&Path>,
) -> Result<(
    std::sync::Arc<pcbcraft_domain::geometry::BoardGeometry>,
    PathBuf,
)> {
    let project = resolve_in(cwd, input.as_deref(), None, board)?;
    let board_path = project.board.clone().context("project has no board")?;
    require_file(&board_path, "board")?;
    let pro = project_file(&project, &board_path)?;
    let rules_text =
        fs::read_to_string(&pro).with_context(|| format!("cannot read {}", pro.display()))?;
    let rules = read_clearance_rules(&rules_text)?;
    let geometry = load_cached(&project.cache_dir(), &board_path, &rules)?;
    Ok((geometry, board_path))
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

fn anyhow_window(err: GeometryError) -> anyhow::Error {
    anyhow::anyhow!("{err}")
}

fn anyhow_geometry(err: GeometryError) -> anyhow::Error {
    anyhow::anyhow!("{err}")
}

#[cfg(test)]
mod tests {
    use super::{dump_destination, DistanceArgs, DumpArgs, DumpDestination, GeometryKind};
    use crate::commands::args::OutputFormat;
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
        assert!(matches!(
            dump_destination(OutputFormat::Json, None).unwrap(),
            DumpDestination::Stdout
        ));
        match dump_destination(OutputFormat::Png, None).unwrap() {
            DumpDestination::File(path) => assert_eq!(path, Path::new("pcb-geometry.png")),
            DumpDestination::Stdout => panic!("png must be a file"),
        }
        assert!(dump_destination(OutputFormat::Png, Some(Path::new("-"))).is_err());
        match dump_destination(OutputFormat::Png, Some(Path::new("board.png"))).unwrap() {
            DumpDestination::File(path) => assert_eq!(path, Path::new("board.png")),
            DumpDestination::Stdout => panic!("named png must be a file"),
        }
    }
}
