//! `pcbcraft spice run`: a netlist that somebody wrote by hand, for ngspice.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::Args;
use pcbcraft_application::circuit::run_raw;
use pcbcraft_render::chart_png;
use serde::Deserialize;

use super::args::{json, spice_format, OutputFormat, SPICE_FORMATS};
use super::output::{place, MediaType, Outcome, ScratchDir, Target};
use super::programs;

const PNG_NAME: &str = "spice.png";
const JSON_NAME: &str = "spice.json";

/// The program stops a run earlier when it is larger than a minute allows.
const LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpiceRunArgs {
    /// Netlist file, relative to the project directory. On the CLI, `-` reads standard input.
    #[serde(default)]
    pub file: Option<PathBuf>,
    /// The netlist itself. Pass one of file and netlist.
    #[arg(short = 'e', long)]
    #[serde(default)]
    pub netlist: Option<String>,
    /// A signal to return, repeatable, for example `v(out)` or `i(v1)`. Omit it
    /// for all but those inside subcircuits. Of more than 20 it then names the
    /// others, unless the answer goes to a file.
    #[arg(long)]
    #[serde(default)]
    signal: Vec<String>,
    /// Add about this many points of each curve, with every peak. With more than
    /// 8 signals it takes `--signal`, or a file for the answer.
    #[arg(long)]
    #[serde(default)]
    points: Option<usize>,
    /// `json` prints the numbers. `png` draws the curves of one analysis.
    #[arg(long, value_parser = OutputFormat::parser(SPICE_FORMATS), default_value = "json")]
    #[serde(default = "json", deserialize_with = "spice_format")]
    format: OutputFormat,
    /// Output file. JSON defaults to stdout. PNG defaults to spice.png.
    #[arg(long)]
    #[serde(default)]
    output: Option<PathBuf>,
}

/// A wrong argument ends with 2; a circuit that ngspice cannot calculate ends
/// with 1.
pub fn run(cwd: &Path, args: &SpiceRunArgs) -> Outcome {
    match netlist(cwd, args) {
        Ok(netlist) => Outcome::from_result(answer(cwd, args, &netlist)),
        Err(err) => Outcome::error(2, format!("pcbcraft: {err:#}\n")),
    }
}

fn netlist(cwd: &Path, args: &SpiceRunArgs) -> Result<String> {
    match (&args.file, &args.netlist) {
        (Some(file), None) => {
            let path = place(cwd, file);
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))
        }
        (None, Some(netlist)) => Ok(netlist.clone()),
        _ => bail!("pass one of a netlist file and netlist"),
    }
}

fn answer(cwd: &Path, args: &SpiceRunArgs, netlist: &str) -> Result<Outcome> {
    let scratch = ScratchDir::new("spice");
    let ngspice = programs::ngspice(&scratch)?;
    // What it includes is beside its file.
    let dir = args.file.as_ref().map(|file| place(cwd, file));
    let dir = dir.as_deref().and_then(Path::parent).unwrap_or(cwd);
    let answer = run_raw(&ngspice, netlist, dir, LIMIT)?;
    let output = args.output.as_deref();
    if args.format == OutputFormat::Png {
        let bytes = chart_png(&answer.chart(&args.signal)?)?;
        let target = Target::of(cwd, output, PNG_NAME);
        // A picture has no place for what the JSON says under `messages`.
        let messages = answer.messages().iter();
        let notes: String = messages.map(|line| format!("ngspice: {line}\n")).collect();
        return Ok(Outcome::file(PNG_NAME, MediaType::Png, bytes, target).after(&notes));
    }
    let is_file = output.is_some_and(|path| path != Path::new("-"));
    let value = answer.json(&args.signal, args.points, is_file)?;
    match output {
        Some(path) if path != Path::new("-") => {
            let text = serde_json::to_string_pretty(&value)? + "\n";
            let target = Target::of(cwd, Some(path), JSON_NAME);
            Ok(Outcome::file(
                JSON_NAME,
                MediaType::Json,
                text.into_bytes(),
                target,
            ))
        }
        _ => Outcome::json(value),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::commands::output::Frontend;

    fn run(args: serde_json::Value) -> (i32, String) {
        let cwd = Path::new("/nonexistent");
        let args = serde_json::from_value(args).unwrap();
        let output = super::run(cwd, &args).deliver(Frontend::Mcp);
        (output.code, output.stderr)
    }

    #[test]
    fn it_takes_one_netlist() {
        for args in [json!({}), json!({ "file": "a.cir", "netlist": ".op" })] {
            let (code, err) = run(args);
            assert_eq!(code, 2);
            assert!(err.contains("pass one of"), "{err}");
        }
        let (code, err) = run(json!({ "file": "a.cir" }));
        assert_eq!(code, 2);
        assert!(err.contains("cannot read /nonexistent/a.cir"), "{err}");
    }
}
