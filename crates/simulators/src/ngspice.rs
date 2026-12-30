//! The `CircuitSimulator` and `RawSimulator` ports with the program ngspice.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use pcbcraft_application::ports::{CircuitSimulator, ProgramMissing, RawRun, RawSimulator};
use pcbcraft_domain::circuit::RawPlot;

use crate::program::{args, Cancel, Program, Start};

/// The longest a single run may take. Circuits of a few parts take milliseconds.
const DEADLINE: Duration = Duration::from_secs(60);

pub struct Ngspice {
    program: Program,
    /// Where the files of a run go. They are removed after it.
    scratch: PathBuf,
}

/// What a run left behind.
struct Output {
    /// Empty when no analysis wrote anything.
    result: Vec<u8>,
    log: String,
}

impl Ngspice {
    /// The program that `NGSPICE` names, or the one that is installed.
    pub fn from_env(scratch: PathBuf, cancel: Cancel) -> Self {
        // On Windows `ngspice` opens a window.
        let usual = if cfg!(windows) {
            "ngspice_con"
        } else {
            "ngspice"
        };
        Self {
            program: Program::from_env("ngspice", usual, "NGSPICE", cancel),
            scratch,
        }
    }

    pub fn ensure_installed(&self) -> Result<(), ProgramMissing> {
        self.program.ensure_installed()
    }

    /// `None` when it does not say it.
    pub fn version(&self) -> Option<String> {
        self.program.version(&self.scratch)
    }

    fn output(
        &self,
        netlist: &str,
        dir: &Path,
        limit: Duration,
        explain: fn(&str) -> String,
    ) -> Result<Output> {
        let files = Files::new(&self.scratch);
        fs::write(&files.netlist, netlist).context("write the netlist")?;
        // -n: without the settings of the user, which may change the result.
        let flags = ["-n", "-b", "-r"].map(AsRef::as_ref);
        let mut args = args(flags);
        args.extend([files.result.clone().into(), files.netlist.clone().into()]);
        let (status, log) = self.program.run(&Start {
            args,
            variables: &[],
            dir,
            log: &files.log,
            results: &[&files.result],
            limit: limit.min(DEADLINE),
            instead: "ask for a shorter time or a longer step",
        })?;
        if !status.success() || is_undefined(&log) {
            bail!("ngspice cannot calculate the circuit: {}", explain(&log));
        }
        let result = fs::read(&files.result).unwrap_or_default();
        Ok(Output { result, log })
    }
}

impl CircuitSimulator for Ngspice {
    fn run(&self, netlist: &str, limit: Duration) -> Result<RawPlot> {
        let own = self.output(netlist, &self.scratch, limit, complaints)?;
        if own.result.is_empty() {
            bail!("ngspice gave no result: {}", complaints(&own.log));
        }
        Ok(RawPlot::parse(&own.result)?)
    }
}

impl RawSimulator for Ngspice {
    fn run_raw(&self, netlist: &str, dir: &Path, limit: Duration) -> Result<RawRun> {
        // The first line is a title for ngspice, whatever it says.
        let netlist = format!("* pcbcraft\n{netlist}\n");
        let own = self.output(&netlist, dir, limit, from_first_complaint)?;
        let plots = match own.result.is_empty() {
            true => Vec::new(),
            false => {
                let plots = RawPlot::parse_all(&own.result);
                plots.with_context(|| from_first_complaint(&own.log))?
            }
        };
        Ok(RawRun {
            plots,
            messages: complaining(&own.log, &["warning"]),
            printed: printed(&own.log),
        })
    }
}

/// The files of one run. Runs of one process can go on at the same time.
struct Files {
    netlist: PathBuf,
    result: PathBuf,
    log: PathBuf,
}

impl Files {
    fn new(scratch: &Path) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let file = |ending: &str| scratch.join(format!("circuit-{number}.{ending}"));
        Self {
            netlist: file("cir"),
            result: file("raw"),
            log: file("log"),
        }
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        for file in [&self.netlist, &self.result, &self.log] {
            let _ = fs::remove_file(file);
        }
    }
}

/// What ngspice says in every run, whatever the netlist asks for.
const USUAL: [&str; 20] = [
    "Note: No compatibility",
    "Circuit: ",
    "Doing analysis at",
    "Using SPARSE",
    "Using KLU",
    "No. of Data",
    "binary raw file",
    "Initial Transient Solution",
    "Operating point simulation skipped",
    "now using transient initial conditions",
    "OP information in rawfile",
    "Total ",
    "DRAM currently",
    "Maximum ngspice",
    "Current ngspice",
    "Shared ngspice",
    "Text (code)",
    "Stack =",
    "Library pages",
    "---",
];

/// What the commands of a netlist printed.
fn printed(log: &str) -> Vec<String> {
    let lines = log.lines().map(str::trim_end);
    let own = lines.filter(|line| {
        let line = line.trim();
        !line.is_empty() && !USUAL.iter().any(|usual| line.starts_with(usual))
    });
    own.map(str::to_string).collect()
}

/// ngspice ends with 0 also when it found no voltages to begin with, and goes on
/// with some that look right.
fn is_undefined(log: &str) -> bool {
    log.contains("singular matrix") && log.contains("source stepping failed")
}

const SIGNS: [&str; 6] = [
    "error",
    "singular",
    "failed",
    "too small",
    "aborted",
    "can't",
];

const NO_REASON: &str = "it does not say why";

/// The lines in which ngspice complains, each of them once.
fn complaints(log: &str) -> String {
    let lines = complaining(log, &[]);
    if lines.is_empty() {
        return NO_REASON.into();
    }
    lines.join("; ")
}

/// The lines with one of the signs of a complaint, or one of `more`.
fn complaining(log: &str, more: &[&str]) -> Vec<String> {
    const MOST: usize = 6;
    let mut lines: Vec<String> = Vec::new();
    for line in log.lines().map(str::trim) {
        let lower = line.to_ascii_lowercase();
        let is_complaint = SIGNS.iter().chain(more).any(|sign| lower.contains(sign));
        if is_complaint && !lines.iter().any(|own| own == line) && lines.len() < MOST {
            lines.push(line.to_string());
        }
    }
    lines
}

/// The log from the first complaint on. ngspice names the bad line of a netlist
/// below the complaint, and whoever wrote it needs to see that.
fn from_first_complaint(log: &str) -> String {
    const MOST: usize = 12;
    let lines = log.lines().map(str::trim).filter(|line| !line.is_empty());
    let is_complaint = |line: &&str| {
        let lower = line.to_ascii_lowercase();
        lower.contains("warning") || SIGNS.iter().any(|sign| lower.contains(sign))
    };
    let lines: Vec<&str> = lines.skip_while(|line| !is_complaint(line)).collect();
    if lines.is_empty() {
        return NO_REASON.into();
    }
    lines[..lines.len().min(MOST)].join("\n")
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::program::tests::{plays as program, Dir};

    fn dir(name: &str) -> Dir {
        Dir::new(&format!("ngspice-{name}"))
    }

    fn plays(dir: &Dir, script: &str) -> Ngspice {
        Ngspice {
            program: program(dir, "ngspice", script),
            scratch: dir.path().into(),
        }
    }

    const LIMIT: Duration = Duration::from_secs(10);

    /// The arguments are -n -b -r RESULT NETLIST.
    const ONE_POINT: &str = r#"printf 'Flags: real\nNo. Variables: 1\nNo. Points: 1\nVariables:\n\t0\ttime\ttime\nBinary:\n\0\0\0\0\0\0\360\77' > "$4""#;

    #[test]
    fn the_result_is_read_and_the_files_go_away() {
        let dir = dir("result");
        let plot = plays(&dir, ONE_POINT).run("* x", LIMIT).unwrap();
        assert_eq!(plot.names, ["time"]);
        assert_eq!(plot.real, [[1.0]]);
        let left = fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(left, 1, "only the program itself");
    }

    #[test]
    fn a_failure_says_what_ngspice_said() {
        let dir = dir("failure");
        let own = plays(
            &dir,
            "echo 'Circuit: x'; echo 'Error: bad line' >&2; exit 1",
        );
        let err = own.run("* x", LIMIT).unwrap_err().to_string();
        assert!(err.ends_with("circuit: Error: bad line"), "{err}");
        let own = plays(&dir, "exit 0");
        let err = format!("{:#}", own.run("* x", LIMIT).unwrap_err());
        assert!(err.contains("gave no result"), "{err}");
    }

    #[test]
    fn a_raw_run_gives_every_result_and_the_words_of_ngspice() {
        let dir = dir("raw");
        let netlist = "V1 a 0 1\n.op";
        let script =
            format!("echo 'Warning: strange'; echo 'Total time 1'; {ONE_POINT}; cat \"$4\" > x; cat x >> \"$4\"; rm x");
        let run = plays(&dir, &script).run_raw(netlist, dir.path(), LIMIT);
        let run = run.unwrap();
        assert_eq!(run.plots.len(), 2);
        assert_eq!(run.printed, ["Warning: strange"]);
        assert_eq!(run.messages, ["Warning: strange"]);
        let own = plays(
            &dir,
            "echo hello; echo 'Error on line 2'; echo 'q1 a b'; exit 1",
        );
        let err = own
            .run_raw(netlist, dir.path(), LIMIT)
            .unwrap_err()
            .to_string();
        assert!(err.ends_with("circuit: Error on line 2\nq1 a b"), "{err}");
    }

    #[test]
    fn a_success_without_an_operating_point_is_none() {
        let dir = dir("singular");
        let script = format!(
            "{ONE_POINT}; echo 'Warning: singular matrix:  check node n2'; \
             echo 'Warning: source stepping failed'"
        );
        let err = plays(&dir, &script).run("* x", LIMIT).unwrap_err();
        assert!(err.to_string().contains("check node n2"), "{err}");
    }
}
