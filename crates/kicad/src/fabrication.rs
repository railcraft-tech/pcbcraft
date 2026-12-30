use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use pcbcraft_application::ports::{BoardSource, Fabrication, NetGraphSource};

use crate::memo::{Memo, Stamp};
use pcbcraft_domain::drawing::Side;
use pcbcraft_domain::footprint::Footprint;
use pcbcraft_domain::geometry::ClearanceRules;
use pcbcraft_domain::net::NetGraph;
use pcbcraft_domain::parts::{LCSC_FALLBACK_FIELD, LCSC_FIELDS};
use pcbcraft_domain::validate::Violation;

use crate::command::KiCadCli;
use crate::erc::parse_report;
use crate::panel::ensure_schematic;
use crate::scratch::ScratchDir;
use crate::variants::{ensure_in_schematic, ensure_on_board};

#[derive(Debug, Clone)]
pub struct KiCad {
    pub cli: KiCadCli,
}

/// What a DRC does with the zones first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Zones {
    AsFilled,
    Refill,
    /// Fill them and write the board as KiCad has it then. Only for copies.
    RefillAndSave,
}

impl KiCad {
    pub fn from_env() -> Self {
        Self {
            cli: KiCadCli::from_env(),
        }
    }

    /// The connections KiCad's DRC reports as missing. The last DRC of this
    /// process answers when the board and its rules have not changed since.
    pub fn unconnected(&self, board: &Path) -> Result<Vec<Violation>> {
        let board = board_file(board);
        if let Some(now) = inputs(&board) {
            if let Some((then, found)) = remembered().get(&board) {
                if *then == now {
                    return Ok(found.clone());
                }
            }
        }
        Ok(missing(&self.drc(&board)?))
    }

    /// KiCad's DRC on a board file. `is_compared` is for one that is set against
    /// another: by itself KiCad names one error of each track, and which one
    /// that is changes with the copper around it.
    pub(crate) fn run_drc(
        &self,
        path: &Path,
        zones: Zones,
        is_compared: bool,
    ) -> Result<Vec<Violation>> {
        let dir = ScratchDir::new("drc");
        let output = dir.join("drc.json");
        let mut args: Vec<String> = vec![
            "pcb".into(),
            "drc".into(),
            "--format".into(),
            "json".into(),
            "--severity-all".into(),
            "--units".into(),
            "mm".into(),
        ];
        if zones != Zones::AsFilled {
            args.push("--refill-zones".into());
        }
        if zones == Zones::RefillAndSave {
            args.push("--save-board".into());
        }
        if is_compared {
            args.push("--all-track-errors".into());
        }
        // Parity needs the schematic; a board on its own is still checked.
        if path.with_extension("kicad_sch").is_file() {
            args.push("--schematic-parity".into());
        }
        args.push("--output".into());
        args.push(output.display().to_string());
        args.push(path.display().to_string());
        self.cli.run_to_file(&args)?;
        read_report(&output, "drc")
    }

    /// The Gerbers of the layers that the board is plotted with in KiCad.
    pub(crate) fn plot(
        &self,
        board: &Path,
        variant: Option<&str>,
        output_dir: &Path,
    ) -> Result<()> {
        let mut args: Vec<String> = vec![
            "pcb".into(),
            "export".into(),
            "gerbers".into(),
            "--board-plot-params".into(),
            "--check-zones".into(),
            "--output".into(),
            output_dir.display().to_string(),
        ];
        args.extend(on_board_in(board, variant)?);
        args.push(board.display().to_string());
        self.cli.run_to_file(&args)
    }

    /// Orthographic top view of the 3D board, with the camera aimed by `frame`.
    pub fn render_top(
        &self,
        board: &Path,
        variant: Option<&str>,
        output: &Path,
        pixels: u32,
        side: &str,
        frame: pcbcraft_domain::geometry::RenderFrame,
    ) -> Result<()> {
        let mut args = vec![
            "pcb".into(),
            "render".into(),
            "--side".into(),
            side.into(),
            "--quality".into(),
            "basic".into(),
            "--background".into(),
            "transparent".into(),
            "--width".into(),
            pixels.to_string(),
            "--height".into(),
            pixels.to_string(),
            "--output".into(),
            output.display().to_string(),
        ];
        args.extend(on_board_in(board, variant)?);
        args.push("--pivot".into());
        args.push(format!("{},{},0", frame.pivot_x_cm, frame.pivot_y_cm));
        args.push("--zoom".into());
        args.push(frame.zoom.to_string());
        args.push(board.display().to_string());
        self.cli.run_to_file(&args)
    }
}

/// What KiCad's DRC last said is not connected, by board, with the files it was
/// asked about. Only these findings are kept: they depend on the board and its
/// rules alone, while others also depend on libraries that can change unseen.
static UNCONNECTED: Mutex<BTreeMap<PathBuf, (Inputs, Vec<Violation>)>> =
    Mutex::new(BTreeMap::new());

/// Boards remembered at once.
const REMEMBERED: usize = 8;

/// The board, project, and custom rules files as they were at one moment.
type Inputs = [Option<Stamp>; 3];

/// `None` when a change of the board could go unnoticed.
fn inputs(board: &Path) -> Option<Inputs> {
    let stamps = ["kicad_pcb", "kicad_pro", "kicad_dru"]
        .map(|extension| Stamp::of(&board.with_extension(extension)).ok());
    stamps[0]?.modified?;
    Some(stamps)
}

fn remembered() -> std::sync::MutexGuard<'static, BTreeMap<PathBuf, (Inputs, Vec<Violation>)>> {
    UNCONNECTED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether the board's saved plot settings place output at the auxiliary origin.
fn plots_from_aux_origin(board: &Path) -> bool {
    std::fs::read_to_string(board).is_ok_and(|text| uses_aux_origin(&text))
}

fn uses_aux_origin(board: &str) -> bool {
    let Ok(expr) = crate::net::parse_sexp(board) else {
        return false;
    };
    let Some(params) = find_form(&expr, "pcbplotparams") else {
        return false;
    };
    crate::net::children(params)
        .iter()
        .find(|item| crate::net::head(item) == Some("useauxorigin"))
        .and_then(|item| crate::net::atom_at(item, 1))
        .is_some_and(|value| matches!(value, "yes" | "true"))
}

fn find_form<'a>(expr: &'a crate::net::SExpr, name: &str) -> Option<&'a crate::net::SExpr> {
    if crate::net::head(expr) == Some(name) {
        return Some(expr);
    }
    crate::net::children(expr)
        .iter()
        .skip(1)
        .find_map(|item| find_form(item, name))
}

impl BoardSource for KiCad {
    fn load(&self, project: &Path) -> Result<Arc<pcbcraft_domain::geometry::BoardGeometry>> {
        static BOARDS: Memo<pcbcraft_domain::geometry::BoardGeometry> = Memo::new();
        let board = board_of(project)?;
        BOARDS.get_or_build(&board, "", || {
            crate::geometry::parse_board(&read_board(&board)?)
        })
    }

    fn tracks(&self, project: &Path) -> Result<Arc<pcbcraft_domain::geometry::TrackLayout>> {
        static TRACKS: Memo<pcbcraft_domain::geometry::TrackLayout> = Memo::new();
        let board = board_of(project)?;
        TRACKS.get_or_build(&board, "", || {
            crate::geometry::parse_tracks(&read_board(&board)?)
        })
    }

    fn facts(&self, project: &Path) -> Result<Arc<pcbcraft_domain::geometry::BoardFacts>> {
        static FACTS: Memo<pcbcraft_domain::geometry::BoardFacts> = Memo::new();
        let board = board_of(project)?;
        FACTS.get_or_build(&board, "", || {
            crate::geometry::parse_facts(&read_board(&board)?)
        })
    }

    fn footprints(&self, project: &Path) -> Result<Arc<Vec<Footprint>>> {
        static FOOTPRINTS: Memo<Vec<Footprint>> = Memo::new();
        let board = board_of(project)?;
        FOOTPRINTS.get_or_build(&board, "", || {
            crate::geometry::parse_footprints(&read_board(&board)?)
        })
    }

    fn rules(&self, project: &Path) -> Result<Option<Arc<ClearanceRules>>> {
        let resolved = crate::project::resolve(Some(project), None, None)?;
        let (Some(pro), Some(board)) = (resolved.pro, resolved.board) else {
            return Ok(None);
        };
        crate::geometry::load_clearance_rules(&pro, &board).map(Some)
    }
}

pub(crate) fn board_of(project: &Path) -> Result<std::path::PathBuf> {
    let resolved = crate::project::resolve(Some(project), None, None)?;
    resolved.board.context("the project has no board")
}

fn in_variant(name: Option<&str>) -> impl Iterator<Item = String> + '_ {
    let words = name.into_iter().flat_map(|name| ["--variant", name]);
    words.map(String::from)
}

/// The words that ask for a board in a variant that it has.
fn on_board_in<'a>(
    board: &Path,
    variant: Option<&'a str>,
) -> Result<impl Iterator<Item = String> + 'a> {
    if let Some(name) = variant {
        ensure_on_board(board, name)?;
    }
    Ok(in_variant(variant))
}

pub(crate) fn read_board(board: &Path) -> Result<String> {
    std::fs::read_to_string(board).with_context(|| format!("read {}", board.display()))
}

impl NetGraphSource for KiCad {
    fn load(&self, project: &Path) -> Result<NetGraph> {
        let resolved = crate::project::resolve(Some(project), None, None)?;
        crate::net::load_graph(&self.cli, &resolved)
    }
}

impl Fabrication for KiCad {
    fn export_bom(&self, schematic: &Path, variant: Option<&str>, output: &Path) -> Result<()> {
        // Projects name the LCSC field differently, so every known name is
        // exported and `jlcpcb_bom` keeps the filled one. It also joins the
        // rows that differ only in their spare parts.
        let numbers = format!("{},{LCSC_FALLBACK_FIELD}", LCSC_FIELDS.join(","));
        if let Some(name) = variant {
            ensure_in_schematic(&self.cli, schematic, name)?;
        }
        let mut args: Vec<String> = vec![
            "sch".into(),
            "export".into(),
            "bom".into(),
            "--output".into(),
            output.display().to_string(),
            "--exclude-dnp".into(),
            "--fields".into(),
            format!("Reference,Value,Footprint,{numbers}"),
            "--labels".into(),
            format!("Designator,Comment,Footprint,{numbers}"),
            "--group-by".into(),
            // Value is part of the key: parts sharing a footprint but no LCSC
            // number would otherwise merge into one row with a comma-joined value.
            format!("Footprint,Value,{numbers}"),
            "--ref-delimiter".into(),
            ",".into(),
            "--ref-range-delimiter".into(),
            String::new(),
        ];
        args.extend(in_variant(variant));
        args.push(schematic.display().to_string());
        self.cli.run_to_file(&args)
    }

    fn export_pos(&self, board: &Path, variant: Option<&str>, output: &Path) -> Result<()> {
        let mut args: Vec<String> = vec![
            "pcb".into(),
            "export".into(),
            "pos".into(),
            "--output".into(),
            output.display().to_string(),
            "--format".into(),
            "csv".into(),
            "--units".into(),
            "mm".into(),
            "--side".into(),
            "both".into(),
            "--exclude-dnp".into(),
        ];
        // Placements must be measured from the same origin as the gerbers.
        if plots_from_aux_origin(board) {
            args.push("--use-drill-file-origin".into());
        }
        args.extend(on_board_in(board, variant)?);
        args.push(board.display().to_string());
        self.cli.run_to_file(&args)
    }

    fn export_gerbers(&self, board: &Path, variant: Option<&str>, output_dir: &Path) -> Result<()> {
        self.plot(board, variant, output_dir)?;
        self.add_v_cuts(board, output_dir)
    }

    fn export_drill_split(&self, board: &Path, output_dir: &Path) -> Result<()> {
        // The gerbers follow the board's plot settings, so the drills must use the same origin.
        let origin = if plots_from_aux_origin(board) {
            "plot"
        } else {
            "absolute"
        };
        self.cli.run_to_file(&[
            "pcb".into(),
            "export".into(),
            "drill".into(),
            "--format".into(),
            "excellon".into(),
            "--excellon-units".into(),
            "mm".into(),
            "--excellon-zeros-format".into(),
            "decimal".into(),
            "--drill-origin".into(),
            origin.into(),
            "--excellon-separate-th".into(),
            "--output".into(),
            output_dir.display().to_string(),
            board.display().to_string(),
        ])
    }

    fn export_dxf_outline(&self, board: &Path, output: &Path) -> Result<()> {
        self.cli.run_to_file(&[
            "pcb".into(),
            "export".into(),
            "dxf".into(),
            "--layers".into(),
            "Edge.Cuts".into(),
            "--output-units".into(),
            "mm".into(),
            "--use-drill-origin".into(),
            "--exclude-refdes".into(),
            "--exclude-value".into(),
            "--mode-single".into(),
            "--output".into(),
            output.display().to_string(),
            board.display().to_string(),
        ])
    }

    fn export_excellon(&self, board: &Path, output: &Path) -> Result<()> {
        self.cli.run_to_file(&[
            "pcb".into(),
            "export".into(),
            "drill".into(),
            "--format".into(),
            "excellon".into(),
            "--excellon-units".into(),
            "mm".into(),
            "--drill-origin".into(),
            "plot".into(),
            "--excellon-zeros-format".into(),
            "decimal".into(),
            "--output".into(),
            output.display().to_string(),
            board.display().to_string(),
        ])
    }

    fn export_svg(&self, board: &Path, side: Side, full: bool, output: &Path) -> Result<()> {
        let layers = match (side, full) {
            (Side::Front, false) => "Edge.Cuts",
            (Side::Back, false) => "Edge.Cuts",
            (Side::Front, true) => "F.Cu,F.Mask,F.SilkS,F.Paste,Edge.Cuts",
            (Side::Back, true) => "B.Cu,B.Mask,B.SilkS,B.Paste,Edge.Cuts",
        };
        let mut args = vec![
            "pcb".into(),
            "export".into(),
            "svg".into(),
            "--page-size-mode".into(),
            "2".into(),
            "--exclude-drawing-sheet".into(),
            "--scale".into(),
            "1".into(),
            "--drill-shape-opt".into(),
            "2".into(),
            "--mode-single".into(),
            "--layers".into(),
            layers.into(),
            "--output".into(),
            output.display().to_string(),
        ];
        if side == Side::Back {
            args.push("--mirror".into());
        }
        args.push(board.display().to_string());
        self.cli.run_to_file(&args)
    }

    fn erc(&self, schematic: &Path) -> Result<Vec<Violation>> {
        let path = schematic_file(schematic);
        ensure_schematic(&path)?;
        let dir = ScratchDir::new("erc");
        let output = dir.join("erc.json");
        self.cli.run_to_file(&[
            "sch".into(),
            "erc".into(),
            "--format".into(),
            "json".into(),
            "--severity-all".into(),
            "--units".into(),
            "mm".into(),
            "--output".into(),
            output.display().to_string(),
            path.display().to_string(),
        ])?;
        read_report(&output, "erc")
    }

    fn drc(&self, board: &Path) -> Result<Vec<Violation>> {
        let path = board_file(board);
        let before = inputs(&path);
        let found = self.run_drc(&path, Zones::Refill, false)?;
        // A save during the run leaves it unclear which board was checked.
        if let Some(checked) = before.filter(|before| inputs(&path) == Some(*before)) {
            let mut known = remembered();
            if known.len() >= REMEMBERED && !known.contains_key(&path) {
                known.clear();
            }
            known.insert(path, (checked, missing(&found)));
        }
        Ok(found)
    }
}

fn missing(violations: &[Violation]) -> Vec<Violation> {
    violations
        .iter()
        .filter(|violation| violation.kind == "unconnected_items")
        .cloned()
        .collect()
}

fn read_report(path: &Path, check: &str) -> Result<Vec<Violation>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("cannot read the {check} report {}", path.display()))?;
    parse_report(&text, check)
}

fn schematic_file(path: &Path) -> PathBuf {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("kicad_pro") => path.with_extension("kicad_sch"),
        _ => path.to_path_buf(),
    }
}

fn board_file(path: &Path) -> PathBuf {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("kicad_pro") => path.with_extension("kicad_pcb"),
        _ => path.to_path_buf(),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::scratch::write_program;

    fn recording_cli(label: &str) -> (KiCad, PathBuf, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("pcbcraft-fab-args-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("args.txt");
        let script = dir.join("kicad-cli");
        write_program(
            &script,
            &format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n", log.display()),
        );
        let kicad = KiCad {
            cli: KiCadCli::at(script),
        };
        (kicad, dir, log)
    }

    fn value_after(args: &[String], flag: &str) -> Option<String> {
        let index = args.iter().position(|arg| arg == flag)?;
        args.get(index + 1).cloned()
    }

    fn recorded(log: &Path) -> Vec<String> {
        std::fs::read_to_string(log)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn bom_groups_by_value_so_different_values_never_share_a_row() {
        let (kicad, dir, log) = recording_cli("bom");
        kicad
            .export_bom(&dir.join("radio.kicad_sch"), None, &dir.join("bom.csv"))
            .unwrap();
        let args = recorded(&log);
        assert_eq!(
            value_after(&args, "--group-by").as_deref(),
            Some("Footprint,Value,LCSC,LCSC Part #,LCSC Part Number,LCSC Part,LCSC-Fallback")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn split_drill_export_pins_the_same_units_and_zeros_as_the_excellon_export() {
        let (kicad, dir, log) = recording_cli("drill");
        kicad
            .export_drill_split(&dir.join("radio.kicad_pcb"), &dir)
            .unwrap();
        let split = recorded(&log);
        kicad
            .export_excellon(&dir.join("radio.kicad_pcb"), &dir.join("radio.drl"))
            .unwrap();
        let single = recorded(&log);
        assert!(split.iter().any(|arg| arg == "--excellon-separate-th"));
        for flag in ["--format", "--excellon-units", "--excellon-zeros-format"] {
            assert!(value_after(&split, flag).is_some(), "{flag} missing");
            assert_eq!(
                value_after(&split, flag),
                value_after(&single, flag),
                "{flag}"
            );
        }
        assert_eq!(
            value_after(&split, "--excellon-units").as_deref(),
            Some("mm")
        );
        assert_eq!(
            value_after(&split, "--drill-origin").as_deref(),
            Some("absolute"),
            "a missing board keeps the absolute origin"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn split_drills_follow_the_gerbers_onto_the_aux_origin() {
        let (kicad, dir, log) = recording_cli("drill-aux");
        let board = dir.join("radio.kicad_pcb");
        std::fs::write(
            &board,
            "(kicad_pcb (setup (pcbplotparams (layerselection 0x1) (useauxorigin yes))))",
        )
        .unwrap();
        kicad.export_drill_split(&board, &dir).unwrap();
        let args = recorded(&log);
        assert_eq!(
            value_after(&args, "--drill-origin").as_deref(),
            Some("plot")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn positions_follow_the_gerbers_onto_the_aux_origin() {
        let (kicad, dir, log) = recording_cli("pos-aux");
        let board = dir.join("radio.kicad_pcb");
        for (flag, expected) in [("yes", true), ("no", false)] {
            std::fs::write(
                &board,
                format!("(kicad_pcb (setup (pcbplotparams (useauxorigin {flag}))))"),
            )
            .unwrap();
            kicad
                .export_pos(&board, None, &dir.join("pos.csv"))
                .unwrap();
            assert_eq!(
                recorded(&log).contains(&"--use-drill-file-origin".to_string()),
                expected
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_aux_origin_flag_is_read_from_the_plot_settings() {
        assert!(uses_aux_origin(
            "(kicad_pcb (setup (pcbplotparams (useauxorigin true))))"
        ));
        assert!(!uses_aux_origin(
            "(kicad_pcb (setup (pcbplotparams (useauxorigin no))))"
        ));
        assert!(!uses_aux_origin("(kicad_pcb (setup))"));
        assert!(!uses_aux_origin("not a board"));
    }

    #[test]
    fn a_drc_that_is_compared_names_every_error_of_a_track() {
        let dir = ScratchDir::new("compared");
        std::fs::create_dir_all(dir.join("")).unwrap();
        let calls = dir.join("calls.txt");
        let bin = dir.join("kicad-cli");
        write_program(
            &bin,
            &format!(
                "#!/bin/sh\necho \"$@\" >> '{}'\nwhile [ \"$1\" != --output ]; do shift; done\n\
                 printf '%s' '{}' > \"$2\"\n",
                calls.display(),
                r#"{"violations":[],"unconnected_items":[],"schematic_parity":[]}"#
            ),
        );
        let kicad = KiCad {
            cli: KiCadCli::at(bin),
        };
        let board = dir.join("radio.kicad_pcb");
        std::fs::write(&board, "(kicad_pcb)").unwrap();
        kicad.drc(&board).unwrap();
        let copy = kicad.drc_of_copy(
            &board,
            "(kicad_pcb)",
            Zones::RefillAndSave,
            &Default::default(),
        );
        copy.unwrap();
        let calls = std::fs::read_to_string(&calls).unwrap();
        let has_all: Vec<bool> = calls
            .lines()
            .map(|call| call.contains("--all-track-errors"))
            .collect();
        assert_eq!(has_all, [false, true]);
    }

    #[test]
    fn missing_connections_come_from_the_last_drc_until_the_board_or_its_rules_change() {
        let dir = ScratchDir::new("unconnected");
        std::fs::create_dir_all(dir.join("")).unwrap();
        let runs = dir.join("runs.txt");
        let bin = dir.join("kicad-cli");
        // Writes a report to the path after --output and counts the call.
        write_program(
            &bin,
            &format!(
                "#!/bin/sh\necho run >> '{}'\nwhile [ \"$1\" != --output ]; do shift; done\n\
                 printf '%s' '{}' > \"$2\"\n",
                runs.display(),
                r#"{"violations":[{"type":"clearance","severity":"error","description":"c","items":[]}],"unconnected_items":[{"type":"unconnected_items","severity":"error","description":"u","items":[]}],"schematic_parity":[]}"#
            ),
        );
        let kicad = KiCad {
            cli: KiCadCli::at(bin),
        };
        let board = dir.join("radio.kicad_pcb");
        std::fs::write(&board, "(kicad_pcb)").unwrap();
        let count = || std::fs::read_to_string(&runs).unwrap().lines().count();

        // A full DRC keeps every finding and answers the next question.
        assert_eq!(kicad.drc(&board).unwrap().len(), 2);
        let missing = kicad.unconnected(&board).unwrap();
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].kind, "unconnected_items");
        assert_eq!(count(), 1);
        // The DRC itself always runs: libraries can change without a trace here.
        kicad.drc(&board).unwrap();
        assert_eq!(count(), 2);
        // New rules, then a new board.
        std::fs::write(dir.join("radio.kicad_dru"), "(version 1)").unwrap();
        kicad.unconnected(&board).unwrap();
        assert_eq!(count(), 3);
        std::fs::write(&board, "(kicad_pcb )").unwrap();
        kicad.unconnected(&board).unwrap();
        kicad.unconnected(&board).unwrap();
        assert_eq!(count(), 4);
    }
}
