//! `pcbcraft board setup` writes fabrication floors into the KiCad project.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use pcbcraft_domain::fab::{self, FabProfile};
use pcbcraft_kicad::board_setup::{self, read_copper};
use pcbcraft_kicad::project::{require_file, resolve_in};
use pcbcraft_kicad::KiCadCli;
use serde::Serialize;

use pcbcraft_application::board::net_classes::{self, AddReport};
use pcbcraft_application::board::net_coverage::{self, Overlap};
use pcbcraft_domain::geometry::{parse_millimetres, BoardGeometry, ClearanceRules};
use pcbcraft_domain::net_class::{format_mm, validate, NetClass, NetClassTable};
use pcbcraft_kicad::geometry::{load_cached, load_clearance_rules};
use pcbcraft_kicad::net_classes::KicadNetClasses;

use super::args::{
    BoardProfile, BoardSetupArgs, NetClassAddArgs, NetClassListArgs, NetClassRemoveArgs,
    OutputFormat,
};
use super::output::{place, Outcome};

pub fn show(cwd: &Path, input: Option<&Path>) -> Outcome {
    match show_result(cwd, input) {
        Ok(text) => Outcome::text(text),
        Err(err) => Outcome::error(1, format!("{err:#}\n")),
    }
}

pub fn setup(cwd: &Path, args: &BoardSetupArgs) -> Outcome {
    match setup_result(cwd, args) {
        Ok(text) => Outcome::text(text),
        Err(err) => {
            let message = format!("{err:#}\n");
            let code = if is_profile_error(&err) { 2 } else { 1 };
            Outcome::error(code, message)
        }
    }
}

fn is_profile_error(err: &anyhow::Error) -> bool {
    let text = format!("{err:#}");
    text.contains("profile") || text.contains("no track limit") || text.contains("no mask limit")
}

fn show_result(cwd: &Path, input: Option<&Path>) -> Result<String> {
    let (pro, board) = project_files(cwd, input)?;
    board_setup::show(&pro, &board)
}

fn setup_result(cwd: &Path, args: &BoardSetupArgs) -> Result<String> {
    let profile = match args.profile {
        BoardProfile::Show => return show_result(cwd, args.input.as_deref()),
        BoardProfile::Jlcpcb => builtin(args, "jlcpcb", fab::jlcpcb())?,
        BoardProfile::Pcbway => builtin(args, "pcbway", fab::pcbway())?,
        BoardProfile::Custom => custom_profile(cwd, args)?,
    };
    let (pro, board) = project_files(cwd, args.input.as_deref())?;
    let copper = read_copper(&fs::read_to_string(&board)?)?;
    let limits = fab::limits(&profile, copper.layers, copper.outer_mm, &args.mask)?;
    let cli = KiCadCli::from_env();
    board_setup::apply(&pro, &board, &limits, &cli.bin)
}

fn project_files(
    cwd: &Path,
    input: Option<&Path>,
) -> Result<(std::path::PathBuf, std::path::PathBuf)> {
    let (pro, board) = project_and_board(cwd, input)?;
    require_file(&board, "board")?;
    Ok((pro, board))
}

/// The `.kicad_pro`, and the board path it implies (which may not exist).
fn project_and_board(
    cwd: &Path,
    input: Option<&Path>,
) -> Result<(std::path::PathBuf, std::path::PathBuf)> {
    let project = resolve_in(cwd, input, None, None)?;
    let pro = match &project.pro {
        Some(pro) => pro.clone(),
        None => {
            let board = project.board.as_ref().context("no project file")?;
            let sibling = board.with_extension("kicad_pro");
            if sibling.is_file() {
                sibling
            } else {
                bail!("no .kicad_pro next to {}", board.display());
            }
        }
    };
    let board = project
        .board
        .clone()
        .unwrap_or_else(|| pro.with_extension("kicad_pcb"));
    require_file(&pro, "project")?;
    Ok((pro, board))
}

pub fn net_classes_list(cwd: &Path, args: &NetClassListArgs) -> Outcome {
    let result: Result<Outcome> = (|| {
        let (pro, _) = project_and_board(cwd, args.input.as_deref())?;
        let table = net_classes::list(&KicadNetClasses, &pro)?;
        let (loaded, note) = noted(rules_and_board(cwd, args.input.as_deref(), &pro));
        let overlaps = loaded.map(|(rules, board)| {
            net_coverage::overlaps(&rules, &net_coverage::board_nets(&board))
        });
        let outcome = match args.format {
            OutputFormat::Json => Outcome::serialized(&ClassList { table, overlaps })?,
            _ => {
                let shared = net_coverage::render_overlaps(&overlaps.unwrap_or_default());
                Outcome::text(render_classes(&table) + shared.as_str())
            }
        };
        Ok(outcome.after(&note))
    })();
    result.unwrap_or_else(|err| Outcome::error(1, format!("{err:#}\n")))
}

pub fn net_classes_add(cwd: &Path, args: &NetClassAddArgs) -> Outcome {
    let class = match class_from_args(args) {
        Ok(class) => class,
        Err(err) => return Outcome::error(2, format!("{err:#}\n")),
    };
    let result: Result<Outcome> = (|| {
        let (pro, board) = project_and_board(cwd, args.input.as_deref())?;
        let report = net_classes::add(&KicadNetClasses, &pro, &class, &args.pattern, args.replace)?;
        let text = match report {
            AddReport::Added { class, patterns } => {
                let mut line = format!("added {}", class.name);
                for (field, value) in class.lengths() {
                    line.push_str(&format!("  {field} {}", format_mm(value)));
                }
                if let Some(priority) = class.priority {
                    line.push_str(&format!("  priority {priority}"));
                }
                format!("{line}\n{}", pattern_lines(&class.name, &patterns))
            }
            AddReport::Updated {
                name,
                changes,
                patterns,
            } => {
                let mut text = String::new();
                if !changes.is_empty() {
                    let mut line = format!("updated {name}");
                    for (field, from, to) in changes {
                        let from = from.unwrap_or_else(|| "(Default)".into());
                        let to = to.unwrap_or_else(|| "(Default)".into());
                        line.push_str(&format!("  {field} {from} -> {to}"));
                    }
                    text.push_str(&format!("{line}\n"));
                }
                text.push_str(&pattern_lines(&name, &patterns));
                text
            }
            AddReport::Unchanged(name) => format!("{name} already has these values\n"),
        };
        // The class is written by now, so a board that cannot be read is no failure.
        let (loaded, note) = noted(match args.pattern.is_empty() {
            true => Ok(None),
            false => rules_and_board(cwd, args.input.as_deref(), &pro),
        });
        let caught: String = loaded
            .map(|(rules, board)| {
                let nets = net_coverage::board_nets(&board);
                net_coverage::caught(&rules, &class.name, &args.pattern, &nets)
            })
            .unwrap_or_default()
            .iter()
            .map(net_coverage::Catch::render)
            .collect();
        Ok(Outcome::text(text + caught.as_str() + open_note(&board).as_str()).after(&note))
    })();
    result.unwrap_or_else(|err| Outcome::error(1, format!("{err:#}\n")))
}

/// The net classes, and the nets that more than one of them claims.
#[derive(Serialize)]
struct ClassList {
    #[serde(flatten)]
    table: NetClassTable,
    /// Missing when the project has no board to take the nets from.
    #[serde(skip_serializing_if = "Option::is_none")]
    overlaps: Option<Vec<Overlap>>,
}

type RulesAndBoard = (Arc<ClearanceRules>, Arc<BoardGeometry>);

/// The rules of the project as it is now, and its board if there is one.
fn rules_and_board(cwd: &Path, input: Option<&Path>, pro: &Path) -> Result<Option<RulesAndBoard>> {
    let project = resolve_in(cwd, input, None, None)?;
    let path = project
        .board
        .clone()
        .unwrap_or_else(|| pro.with_extension("kicad_pcb"));
    if !path.is_file() {
        return Ok(None);
    }
    let rules = load_clearance_rules(pro, &path)?;
    let board = load_cached(&project.cache_dir(), &path, &rules)?;
    Ok(Some((rules, board)))
}

/// Nothing and a note for stderr when the board cannot be read.
fn noted(loaded: Result<Option<RulesAndBoard>>) -> (Option<RulesAndBoard>, String) {
    match loaded {
        Ok(loaded) => (loaded, String::new()),
        Err(err) => (None, format!("the nets were not checked: {err:#}\n")),
    }
}

pub fn net_classes_remove(cwd: &Path, args: &NetClassRemoveArgs) -> Outcome {
    let result = (|| {
        let (pro, board) = project_and_board(cwd, args.input.as_deref())?;
        let report = net_classes::remove(&KicadNetClasses, &pro, &args.name, args.force)?;
        let mut text = format!("removed {}\n", report.name);
        for reference in &report.references {
            text.push_str(&format!(
                "removed {} {} -> {}\n",
                net_classes::kind_name(reference),
                reference.text,
                reference.class
            ));
        }
        Ok(text + open_note(&board).as_str())
    })();
    finish(result, 1)
}

/// A line saying KiCad has the project open, whose next save would undo this.
fn open_note(board: &std::path::Path) -> String {
    if pcbcraft_kicad::saved::open_in_kicad(board) {
        "KiCad has this project open, or left its lock file behind in a crash. If it is open, close it without saving and open it again, or its next save puts the old net classes back\n".into()
    } else {
        String::new()
    }
}

fn pattern_lines(class: &str, patterns: &[String]) -> String {
    patterns
        .iter()
        .map(|pattern| format!("added pattern {pattern} -> {class}\n"))
        .collect()
}

fn finish(result: Result<String>, code: i32) -> Outcome {
    match result {
        Ok(text) => Outcome::text(text),
        Err(err) => Outcome::error(code, format!("{err:#}\n")),
    }
}

fn class_from_args(args: &NetClassAddArgs) -> Result<NetClass> {
    let mut class = NetClass::named(args.name.clone());
    class.priority = args.priority;
    for (field, text) in [
        ("clearance", &args.clearance),
        ("track_width", &args.track_width),
        ("via_diameter", &args.via_diameter),
        ("via_drill", &args.via_drill),
        ("microvia_diameter", &args.microvia_diameter),
        ("microvia_drill", &args.microvia_drill),
        ("diff_pair_width", &args.diff_pair_width),
        ("diff_pair_gap", &args.diff_pair_gap),
        ("diff_pair_via_gap", &args.diff_pair_via_gap),
    ] {
        if let Some(text) = text {
            let mm = parse_millimetres(text)
                .with_context(|| format!("--{}", field.replace('_', "-")))?;
            class.set_length(field, Some(mm));
        }
    }
    validate(&class)?;
    Ok(class)
}

fn render_classes(table: &NetClassTable) -> String {
    let mut lines = Vec::new();
    for class in &table.classes {
        let mut line = class.name.clone();
        if let Some(priority) = class.priority {
            line.push_str(&format!("  priority {priority}"));
        }
        let lengths = class.lengths();
        if lengths.is_empty() {
            line.push_str("  (all from Default)");
        }
        for (field, value) in lengths {
            line.push_str(&format!("  {field} {}", format_mm(value)));
        }
        let refs = table.references_to(&class.name);
        if !refs.is_empty() {
            let names = refs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>();
            line.push_str(&format!("  nets {}", names.join(", ")));
        }
        lines.push(line);
    }
    if lines.is_empty() {
        lines.push("no net classes".into());
    }
    lines.push(String::new());
    lines.join("\n")
}

fn builtin(args: &BoardSetupArgs, name: &str, profile: FabProfile) -> Result<FabProfile> {
    if args.file.is_some() {
        bail!("{name} does not take a profile file");
    }
    Ok(profile)
}

fn custom_profile(cwd: &Path, args: &BoardSetupArgs) -> Result<FabProfile> {
    let file = args.file.as_ref().context("custom profile needs a file")?;
    let path = place(cwd, file);
    let text = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    fab::from_json(&text)
}

#[cfg(test)]
mod tests {
    use super::super::args::{BoardProfile, BoardSetupArgs};

    #[test]
    fn mcp_profiles_are_the_cli_profiles_and_an_unknown_one_is_refused() {
        for (name, profile) in [
            ("jlcpcb", BoardProfile::Jlcpcb),
            ("pcbway", BoardProfile::Pcbway),
            ("custom", BoardProfile::Custom),
            ("show", BoardProfile::Show),
        ] {
            let args: BoardSetupArgs =
                serde_json::from_value(serde_json::json!({ "profile": name })).unwrap();
            assert_eq!(args.profile, profile);
            assert_eq!(args.mask, "green");
        }
        let err =
            serde_json::from_value::<BoardSetupArgs>(serde_json::json!({"profile": "oshpark"}))
                .unwrap_err()
                .to_string();
        assert!(err.contains("oshpark"), "{err}");
    }

    #[test]
    fn a_built_in_profile_refuses_a_profile_file() {
        let args = BoardSetupArgs {
            profile: BoardProfile::Jlcpcb,
            file: Some("rules.json".into()),
            input: None,
            mask: "green".into(),
        };
        let err = super::builtin(&args, "jlcpcb", pcbcraft_domain::fab::jlcpcb()).unwrap_err();
        assert!(err.to_string().contains("does not take a profile file"));
    }
}
