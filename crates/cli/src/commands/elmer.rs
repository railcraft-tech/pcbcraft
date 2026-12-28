//! `pcbcraft elmer run`: an input that somebody wrote by hand, for ElmerSolver.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, ensure, Result};
use clap::Args;
use pcbcraft_application::field::elmer_answer;
use pcbcraft_application::ports::{RawCase, RawProgram};
use serde::Deserialize;

use super::output::{Outcome, ScratchDir};
use super::programs::{self, case_in_file, work_folder, SECONDS};

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElmerRunArgs {
    /// Solver input file (.sif), relative to the project directory. It runs in
    /// its own folder. On the CLI, `-` reads standard input.
    #[serde(default)]
    pub file: Option<PathBuf>,
    /// The solver input itself. Pass one of file and sif.
    #[arg(short = 'e', long)]
    #[serde(default)]
    pub sif: Option<String>,
    /// The text of a .grd file for ElmerGrid. Its mesh is in the folder `mesh`,
    /// so the solver input has `Mesh DB "." "mesh"`.
    #[arg(long)]
    #[serde(default)]
    grid: Option<String>,
    /// Folder for the results. Without it they are gone after the run, and only
    /// the answer stays.
    #[arg(long)]
    #[serde(default)]
    output: Option<PathBuf>,
    /// When to stop. Defaults to 120.
    #[arg(long, default_value_t = SECONDS)]
    #[serde(default = "programs::seconds")]
    seconds: u64,
}

const CASE: &str = "case.sif";
const GRID: &str = "mesh.grd";

/// A wrong argument ends with 2; what Elmer cannot calculate ends with 1.
pub fn run(cwd: &Path, args: &ElmerRunArgs) -> Outcome {
    match case(cwd, args) {
        Ok((case, dir)) => Outcome::from_result(answer(cwd, args, &case, dir)),
        Err(err) => Outcome::error(2, format!("pcbcraft: {err:#}\n")),
    }
}

/// The input, and the folder of its file.
fn case(cwd: &Path, args: &ElmerRunArgs) -> Result<(RawCase, Option<PathBuf>)> {
    match (&args.file, &args.sif) {
        (Some(file), None) => {
            ensure!(
                args.grid.is_none() && args.output.is_none(),
                "grid and output are only for sif; a file runs in its own folder"
            );
            let (case, dir) = case_in_file(cwd, file)?;
            Ok((case, Some(dir)))
        }
        (None, Some(sif)) => {
            let mut files = vec![(CASE.to_string(), sif.clone())];
            if let Some(grid) = &args.grid {
                files.insert(0, (GRID.into(), grid.clone()));
            }
            let case = RawCase {
                main: CASE.into(),
                files,
                options: Vec::new(),
            };
            Ok((case, None))
        }
        _ => bail!("pass one of file and sif"),
    }
}

fn answer(
    cwd: &Path,
    args: &ElmerRunArgs,
    case: &RawCase,
    dir: Option<PathBuf>,
) -> Result<Outcome> {
    let scratch = ScratchDir::new("elmer");
    let elmer = programs::elmer(&scratch)?;
    let dir = dir.unwrap_or_else(|| work_folder(cwd, args.output.as_deref(), &scratch));
    let run = elmer.run_case(case, &dir, Duration::from_secs(args.seconds))?;
    Outcome::json(elmer_answer(&run)?)
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;
    use crate::commands::output::Frontend;

    #[test]
    fn it_takes_one_input() {
        let run = |args: Value| {
            let args = serde_json::from_value(args).unwrap();
            let output = super::run(Path::new("/nonexistent"), &args).deliver(Frontend::Mcp);
            (output.code, output.stderr)
        };
        for (args, wanted) in [
            (json!({}), "pass one of file and sif"),
            (
                json!({ "file": "a.sif", "sif": "x" }),
                "pass one of file and sif",
            ),
            (json!({ "file": "a.sif", "grid": "x" }), "only for sif"),
            (json!({ "file": "a.sif" }), "no file /nonexistent/a.sif"),
        ] {
            let (code, err) = run(args);
            assert_eq!(code, 2);
            assert!(err.contains(wanted), "{err}");
        }
    }
}
