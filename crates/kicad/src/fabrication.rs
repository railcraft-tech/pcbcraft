use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use std::sync::Arc;

use pcbcraft_application::ports::{BoardSource, Fabrication, NetGraphSource};

use crate::memo::Memo;
use pcbcraft_domain::drawing::Side;
use pcbcraft_domain::net::NetGraph;
use pcbcraft_domain::validate::{Design, Violation};

use crate::command::KiCadCli;
use crate::erc::parse_report;
use crate::netlist::parse_design;

/// Value is part of the key: parts sharing a footprint but no LCSC number
/// would otherwise merge into one row with a comma-joined value.
const BOM_GROUP_BY: &str = "Footprint,Value,LCSC Part #";

pub struct KiCad {
    pub cli: KiCadCli,
}

impl KiCad {
    pub fn from_env() -> Self {
        Self {
            cli: KiCadCli::from_env(),
        }
    }

    /// Orthographic top view of the 3D board. `frame` aims the camera at one square.
    pub fn render_top(
        &self,
        board: &Path,
        output: &Path,
        pixels: u32,
        side: &str,
        frame: Option<pcbcraft_domain::geometry::RenderFrame>,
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
        if let Some(frame) = frame {
            args.push("--pivot".into());
            args.push(format!("{},{},0", frame.pivot_x_cm, frame.pivot_y_cm));
            args.push("--zoom".into());
            args.push(frame.zoom.to_string());
        }
        args.push(board.display().to_string());
        self.cli.run_to_file(&args)
    }
}

/// Whether the board's saved plot settings place output at the auxiliary origin.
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
}

fn board_of(project: &Path) -> Result<std::path::PathBuf> {
    let resolved = crate::project::resolve(Some(project), None, None)?;
    resolved.board.context("the project has no board")
}

fn read_board(board: &Path) -> Result<String> {
    std::fs::read_to_string(board).with_context(|| format!("read {}", board.display()))
}

impl NetGraphSource for KiCad {
    fn load(&self, project: &Path) -> Result<NetGraph> {
        let resolved = crate::project::resolve(Some(project), None, None)?;
        crate::net::load_graph(&self.cli, &resolved)
    }
}

impl Fabrication for KiCad {
    fn export_bom(&self, schematic: &Path, output: &Path) -> Result<()> {
        self.cli.run_to_file(&[
            "sch".into(),
            "export".into(),
            "bom".into(),
            "--output".into(),
            output.display().to_string(),
            "--exclude-dnp".into(),
            "--fields".into(),
            "Reference,Value,Footprint,LCSC Part #".into(),
            "--labels".into(),
            "Designator,Comment,Footprint,LCSC Part #".into(),
            "--group-by".into(),
            BOM_GROUP_BY.into(),
            "--ref-delimiter".into(),
            ",".into(),
            "--ref-range-delimiter".into(),
            String::new(),
            schematic.display().to_string(),
        ])
    }

    fn export_pos(&self, board: &Path, output: &Path) -> Result<()> {
        self.cli.run_to_file(&[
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
            board.display().to_string(),
        ])
    }

    fn export_gerbers(&self, board: &Path, output_dir: &Path) -> Result<()> {
        self.cli.run_to_file(&[
            "pcb".into(),
            "export".into(),
            "gerbers".into(),
            "--board-plot-params".into(),
            "--check-zones".into(),
            "--output".into(),
            output_dir.display().to_string(),
            board.display().to_string(),
        ])
    }

    fn export_drill_split(&self, board: &Path, output_dir: &Path) -> Result<()> {
        // The gerbers follow the board's plot settings, so the drills must use the same origin.
        let origin = match std::fs::read_to_string(board) {
            Ok(text) if uses_aux_origin(&text) => "plot",
            _ => "absolute",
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
            (Side::Side, false) => "Edge.Cuts",
            (Side::Back, false) => "Edge.Cuts",
            (Side::Side, true) => "F.Cu,F.Mask,F.SilkS,F.Paste,Edge.Cuts",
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
        let dir = std::env::temp_dir().join(format!("pcbcraft-erc-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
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
        let text = std::fs::read_to_string(&output)?;
        parse_report(&text, "erc")
    }

    fn drc(&self, board: &Path) -> Result<Vec<Violation>> {
        let path = board_file(board);
        let dir = std::env::temp_dir().join(format!("pcbcraft-drc-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let output = dir.join("drc.json");
        self.cli.run_to_file(&[
            "pcb".into(),
            "drc".into(),
            "--format".into(),
            "json".into(),
            "--severity-all".into(),
            "--units".into(),
            "mm".into(),
            "--refill-zones".into(),
            "--output".into(),
            output.display().to_string(),
            path.display().to_string(),
        ])?;
        let text = std::fs::read_to_string(&output)?;
        parse_report(&text, "drc")
    }

    fn design(&self, schematic: &Path) -> Result<Design> {
        let path = schematic_file(schematic);
        let dir = std::env::temp_dir().join(format!("pcbcraft-net-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let output = dir.join("net.xml");
        self.cli.run_to_file(&[
            "sch".into(),
            "export".into(),
            "netlist".into(),
            "--format".into(),
            "kicadxml".into(),
            "--output".into(),
            output.display().to_string(),
            path.display().to_string(),
        ])?;
        let text = std::fs::read_to_string(&output)?;
        Ok(parse_design(&text)?.0)
    }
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
    use std::os::unix::fs::PermissionsExt;

    fn recording_cli(label: &str) -> (KiCad, PathBuf, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("pcbcraft-fab-args-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("args.txt");
        let script = dir.join("kicad-cli");
        std::fs::write(
            &script,
            format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n", log.display()),
        )
        .unwrap();
        let mut permissions = std::fs::metadata(&script).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions).unwrap();
        let kicad = KiCad {
            cli: KiCadCli { bin: script },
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
            .export_bom(&dir.join("radio.kicad_sch"), &dir.join("bom.csv"))
            .unwrap();
        let args = recorded(&log);
        assert_eq!(
            value_after(&args, "--group-by").as_deref(),
            Some("Footprint,Value,LCSC Part #")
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
}
