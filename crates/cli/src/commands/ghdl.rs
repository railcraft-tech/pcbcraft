//! `pcbcraft ghdl run`: a test in VHDL, on the connections of the schematic or
//! on its own.

use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Result};
use clap::Args;
use pcbcraft_application::logic::{
    connect, mutate, read_sources, run_logic, Connections, WiringArgs, LIMIT,
};
use pcbcraft_application::ports::LogicJob;
use serde::Deserialize;
use serde_json::json;

use super::output::{place, Outcome, ScratchDir};
use super::{programs, schematic};

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GhdlRunArgs {
    /// VHDL files, relative to the project directory, in the order in which one
    /// needs the other. On the CLI, `-` reads standard input.
    #[serde(default)]
    pub file: Vec<PathBuf>,
    /// The VHDL itself. It comes after the files.
    #[arg(short = 'e', long)]
    #[serde(default)]
    pub vhdl: Option<String>,
    /// The entity to run.
    #[arg(long, default_value = TOP)]
    #[serde(default = "top")]
    top: String,
    /// When to stop, for example 2us. Without it a test has 1 ms, and has to
    /// call std.env.finish before.
    #[arg(long)]
    #[serde(default)]
    time: Option<String>,
    /// More options for GHDL, repeatable, for example `-gWIDTH=8` or `--vcd=out.vcd`.
    #[arg(long, allow_hyphen_values = true)]
    #[serde(default)]
    option: Vec<String>,
    /// A part of the schematic and the entity that describes it, repeatable, for
    /// example `U1=ls245`. pcbcraft then writes the entity `board` with the
    /// connections.
    #[arg(long)]
    #[serde(default)]
    part: Vec<String>,
    /// A supply net that is on from the start, repeatable.
    #[arg(long)]
    #[serde(default)]
    high: Vec<String>,
    /// A part with two pins that is a wire here, repeatable.
    #[arg(long)]
    #[serde(default)]
    wire: Vec<String>,
    /// How long a net may float or be unknown. Defaults to 50ns.
    #[arg(long)]
    #[serde(default)]
    settle: Option<String>,
    /// When the test passes, make mistakes in the connections, one after the
    /// other, and list those that it does not notice.
    #[arg(long)]
    #[serde(default)]
    mutate: bool,
    /// A .kicad_pro or .kicad_sch file. Defaults to the project in cwd.
    #[arg(long)]
    #[serde(default)]
    input: Option<PathBuf>,
}

const TOP: &str = "test";

fn top() -> String {
    TOP.into()
}

/// A test that fails ends with 1 and still gives its answer.
pub fn run(cwd: &Path, args: &GhdlRunArgs) -> Outcome {
    let files = match sources(cwd, args) {
        Ok(files) => files,
        Err(err) => return Outcome::error(2, format!("pcbcraft: {err:#}\n")),
    };
    Outcome::from_result(answer(cwd, args, files))
}

fn sources(cwd: &Path, args: &GhdlRunArgs) -> Result<Vec<(String, String)>> {
    let paths: Vec<PathBuf> = args.file.iter().map(|file| place(cwd, file)).collect();
    let mut files = read_sources(&paths)?;
    if let Some(text) = &args.vhdl {
        files.push(("vhdl".into(), text.clone()));
    }
    let has_wiring = !args.part.is_empty();
    if files.is_empty() && !has_wiring {
        bail!("pass file or vhdl, or part to see the connections of the schematic");
    }
    ensure!(
        !args.mutate || !files.is_empty(),
        "mutate tries a test, so pass file or vhdl"
    );
    for (name, given) in [
        ("high", !args.high.is_empty()),
        ("wire", !args.wire.is_empty()),
        ("settle", args.settle.is_some()),
        ("input", args.input.is_some()),
        ("mutate", args.mutate),
    ] {
        ensure!(
            has_wiring || !given,
            "{name} is only for the parts named in part"
        );
    }
    Ok(files)
}

fn answer(cwd: &Path, args: &GhdlRunArgs, files: Vec<(String, String)>) -> Result<Outcome> {
    let mut read = Vec::new();
    let connections = match args.part.is_empty() {
        true => None,
        false => {
            let opened = schematic::open(cwd, args.input.as_deref())?;
            read.push(opened.saved);
            Some(connect(
                &opened.basis,
                &WiringArgs {
                    part: args.part.clone(),
                    high: args.high.clone(),
                    wire: args.wire.clone(),
                    settle: args.settle.clone(),
                },
            )?)
        }
    };
    if files.is_empty() {
        let connections = connections.expect("one of both is there");
        return Ok(shown(&connections)?.about(read));
    }
    let scratch = ScratchDir::new("ghdl");
    let ghdl = programs::ghdl(&scratch)?;
    let job = LogicJob {
        files,
        top: args.top.clone(),
        time: args.time.clone().unwrap_or_default(),
        options: args.option.clone(),
    };
    let answer = run_logic(&ghdl, &job, connections.as_ref(), cwd, LIMIT)?;
    let mut own = answer.json();
    if let (true, Some(connections)) = (args.mutate, &connections) {
        own["mutate"] = match answer.passed() {
            true => mutate(&ghdl, &[job], connections, cwd)?.map(|own| own.json()),
            false => None,
        }
        .unwrap_or_else(|| json!({ "tried": 0, "why": "the test fails without a mistake" }));
    }
    let mut outcome = Outcome::json(own)?.about(read);
    if !answer.passed() {
        outcome.code = 1;
    }
    Ok(outcome)
}

/// The text that a test is written against. This takes no GHDL.
fn shown(connections: &Connections) -> Result<Outcome> {
    let mut own = json!({ "vhdl": connections.wiring.vhdl() });
    connections.describe(&mut own);
    Outcome::json(own)
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;
    use crate::commands::output::Frontend;

    fn run(args: Value) -> (i32, String, String) {
        let cwd = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/crosscheck");
        let args = serde_json::from_value(args).unwrap();
        let output = super::run(&cwd, &args).deliver(Frontend::Mcp);
        (output.code, output.stdout, output.stderr)
    }

    #[test]
    fn it_needs_a_source_or_parts() {
        for (args, wanted) in [
            (json!({}), "pass file or vhdl"),
            (json!({ "file": ["no.vhd"] }), "cannot read"),
            (json!({ "vhdl": "x", "high": ["VCC"] }), "high is only for"),
            (json!({ "vhdl": "x", "mutate": true }), "mutate is only for"),
            (
                json!({ "part": ["U1=x"], "mutate": true }),
                "mutate tries a test",
            ),
        ] {
            let (code, _, err) = run(args);
            assert_eq!(code, 2);
            assert!(err.contains(wanted), "{err}");
        }
    }
}
