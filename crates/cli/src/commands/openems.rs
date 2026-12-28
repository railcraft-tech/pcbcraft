//! `pcbcraft openems run`: an input that somebody wrote by hand, for openEMS.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, ensure, Result};
use clap::Args;
use pcbcraft_application::field::openems_answer;
use pcbcraft_application::ports::{RawCase, RawProgram};
use serde::Deserialize;

use super::output::{Outcome, ScratchDir};
use super::programs::{self, case_in_file, work_folder, SECONDS};

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenemsRunArgs {
    /// Input file of openEMS (.xml), relative to the project directory. It runs
    /// in its own folder. On the CLI, `-` reads standard input.
    #[serde(default)]
    pub file: Option<PathBuf>,
    /// The input itself. Pass one of file and xml.
    #[arg(short = 'e', long)]
    #[serde(default)]
    pub xml: Option<String>,
    /// A frequency at which to calculate each probe, repeatable.
    #[arg(long)]
    #[serde(default)]
    hertz: Vec<f64>,
    /// More options of openEMS, repeatable, for example `--numThreads=6`.
    #[arg(long, allow_hyphen_values = true)]
    #[serde(default)]
    option: Vec<String>,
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

const CASE: &str = "case.xml";

/// A wrong argument ends with 2; what openEMS cannot calculate ends with 1.
pub fn run(cwd: &Path, args: &OpenemsRunArgs) -> Outcome {
    match case(cwd, args) {
        Ok((case, dir)) => Outcome::from_result(answer(cwd, args, &case, dir)),
        Err(err) => Outcome::error(2, format!("pcbcraft: {err:#}\n")),
    }
}

/// The input, and the folder of its file.
fn case(cwd: &Path, args: &OpenemsRunArgs) -> Result<(RawCase, Option<PathBuf>)> {
    let (mut case, dir) = match (&args.file, &args.xml) {
        (Some(file), None) => {
            ensure!(
                args.output.is_none(),
                "output is only for xml; a file runs in its own folder"
            );
            let (case, dir) = case_in_file(cwd, file)?;
            (case, Some(dir))
        }
        (None, Some(xml)) => {
            let case = RawCase {
                main: CASE.into(),
                files: vec![(CASE.into(), xml.clone())],
                options: Vec::new(),
            };
            (case, None)
        }
        _ => bail!("pass one of file and xml"),
    };
    case.options = args.option.clone();
    Ok((case, dir))
}

fn answer(
    cwd: &Path,
    args: &OpenemsRunArgs,
    case: &RawCase,
    dir: Option<PathBuf>,
) -> Result<Outcome> {
    let scratch = ScratchDir::new("openems");
    let openems = programs::openems(&scratch)?;
    let dir = dir.unwrap_or_else(|| work_folder(cwd, args.output.as_deref(), &scratch));
    let run = openems.run_case(case, &dir, Duration::from_secs(args.seconds))?;
    Outcome::json(openems_answer(&run, &args.hertz)?)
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
            (json!({}), "pass one of file and xml"),
            (json!({ "file": "a.xml", "output": "x" }), "only for xml"),
            (json!({ "file": "a.xml" }), "no file /nonexistent/a.xml"),
        ] {
            let (code, err) = run(args);
            assert_eq!(code, 2);
            assert!(err.contains(wanted), "{err}");
        }
    }
}
