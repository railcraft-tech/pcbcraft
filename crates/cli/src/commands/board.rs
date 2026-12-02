//! `pcbcraft board setup` writes fabrication floors into the KiCad project.

use std::fs;
use std::path::Path;

use anyhow::{bail, Context, Result};
use pcbcraft_domain::fab::{self, FabProfile};
use pcbcraft_kicad::board_setup::{self, read_copper};
use pcbcraft_kicad::project::{require_file, resolve_in};
use pcbcraft_kicad::KiCadCli;

use super::args::{BoardProfile, BoardSetupArgs};
use super::output::{place, CommandOutput};

pub fn show(cwd: &Path, input: Option<&Path>) -> CommandOutput {
    match show_result(cwd, input) {
        Ok(text) => CommandOutput::text(text),
        Err(err) => CommandOutput::error(1, format!("{err:#}\n")),
    }
}

pub fn setup(cwd: &Path, args: &BoardSetupArgs) -> CommandOutput {
    match setup_result(cwd, args) {
        Ok(text) => CommandOutput::text(text),
        Err(err) => {
            let message = format!("{err:#}\n");
            let code = if is_profile_error(&err) { 2 } else { 1 };
            CommandOutput::error(code, message)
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
    require_file(&board, "board")?;
    Ok((pro, board))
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
