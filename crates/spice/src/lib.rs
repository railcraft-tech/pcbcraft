//! The `CircuitSimulator` and `RawSimulator` ports with the program ngspice.
//!
//! A netlist can hold commands that ngspice runs, and they can start programs.
//! So this takes only what `domain::circuit::Netlist` wrote, or a `RawNetlist`,
//! which holds nothing but lines that were checked.

#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use pcbcraft_application::ports::{CircuitSimulator, RawRun, RawSimulator};
use pcbcraft_domain::circuit::{RawNetlist, RawPlot};

/// The longest a single run may take. Circuits of a few parts take milliseconds.
const DEADLINE: Duration = Duration::from_secs(60);

/// A result that grows beyond this is a circuit that goes wild.
const MOST_BYTES: u64 = 256 << 20;

pub struct Ngspice {
    bin: PathBuf,
    /// Where the files of a run go. They are removed after it.
    scratch: PathBuf,
}

impl Ngspice {
    /// The program that `NGSPICE` names, or the one that is installed.
    pub fn from_env(scratch: PathBuf) -> Self {
        // On Windows `ngspice` opens a window.
        let usual = if cfg!(windows) {
            "ngspice_con"
        } else {
            "ngspice"
        };
        let bin = std::env::var_os("NGSPICE").map_or_else(|| usual.into(), PathBuf::from);
        Self { bin, scratch }
    }

    fn start(&self, files: &Files) -> Result<Child> {
        let log = File::create(&files.log).context("make the log of ngspice")?;
        let mut command = Command::new(&self.bin);
        // -n: without the settings of the user, which may hold commands.
        command.args(["-n", "-b", "-r"]);
        command.arg(&files.result).arg(&files.netlist);
        command.current_dir(&self.scratch).stdin(Stdio::null());
        command.stdout(log.try_clone()?).stderr(log);
        command.spawn().map_err(|err| {
            let hint = match err.kind() {
                ErrorKind::NotFound => {
                    "; install ngspice, or set the variable NGSPICE to the program"
                }
                _ => "",
            };
            anyhow!("cannot run {}: {err}{hint}", self.bin.display())
        })
    }
}

impl Ngspice {
    /// The result file and the log.
    fn output(
        &self,
        netlist: &str,
        limit: Duration,
        explain: fn(&str) -> String,
    ) -> Result<(Vec<u8>, String)> {
        let files = Files::new(&self.scratch);
        fs::write(&files.netlist, netlist).context("write the netlist")?;
        let child = self.start(&files)?;
        let status = wait(child, &files.result, limit.min(DEADLINE))?;
        let log = fs::read(&files.log).unwrap_or_default();
        let log = String::from_utf8_lossy(&log).into_owned();
        if !status.success() || is_undefined(&log) {
            bail!("ngspice cannot calculate the circuit: {}", explain(&log));
        }
        let result = fs::read(&files.result);
        let result =
            result.with_context(|| format!("ngspice gave no result: {}", explain(&log)))?;
        Ok((result, log))
    }
}

impl CircuitSimulator for Ngspice {
    fn run(&self, netlist: &str, limit: Duration) -> Result<RawPlot> {
        let (result, _) = self.output(netlist, limit, complaints)?;
        Ok(RawPlot::parse(&result)?)
    }
}

impl RawSimulator for Ngspice {
    fn run_raw(&self, netlist: &RawNetlist, limit: Duration) -> Result<RawRun> {
        let (result, log) = self.output(netlist.text(), limit, from_first_complaint)?;
        let plots = RawPlot::parse_all(&result);
        Ok(RawRun {
            plots: plots.with_context(|| from_first_complaint(&log))?,
            messages: complaining(&log, &["warning"]),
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

fn wait(mut child: Child, result: &Path, limit: Duration) -> Result<ExitStatus> {
    let started = Instant::now();
    let mut pause = Duration::from_millis(1);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        let size = fs::metadata(result).map_or(0, |file| file.len());
        let is_late = started.elapsed() > limit;
        if is_late || size > MOST_BYTES {
            let _ = child.kill();
            let _ = child.wait();
            if is_late {
                bail!("ngspice did not finish within {:.0} s; ask for a shorter time or a longer step", limit.as_secs_f64());
            }
            bail!(
                "the result grew beyond {} MiB; ask for a shorter time or a longer step",
                MOST_BYTES >> 20
            );
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(20));
    }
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

    struct Dir(PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn dir(name: &str) -> Dir {
        let name = format!("pcbcraft-spice-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Dir(path)
    }

    /// A shell that runs the netlist as its script: `sh -n` would only read it,
    /// so a program in between takes the arguments of ngspice.
    fn plays(dir: &Dir, script: &str) -> Ngspice {
        let bin = dir.0.join("ngspice");
        let source = dir.0.join("source");
        fs::write(&source, format!("#!/bin/sh\n{script}\n")).unwrap();
        // Another process writes the program, so that no thread of this one has
        // it open for writing when it starts.
        let copy = Command::new("/bin/sh")
            .args(["-c", r#"cp "$1" "$2" && chmod 755 "$2""#, "sh"])
            .args([&source, &bin])
            .status();
        assert!(copy.unwrap().success());
        fs::remove_file(source).unwrap();
        Ngspice {
            bin,
            scratch: dir.0.clone(),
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
        let left = fs::read_dir(&dir.0).unwrap().count();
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
        let netlist = RawNetlist::read("V1 a 0 1\n.op").unwrap();
        let script =
            format!("echo 'Warning: strange'; {ONE_POINT}; cat \"$4\" > x; cat x >> \"$4\"; rm x");
        let run = plays(&dir, &script).run_raw(&netlist, LIMIT).unwrap();
        assert_eq!(run.plots.len(), 2);
        assert_eq!(run.messages, ["Warning: strange"]);
        let own = plays(
            &dir,
            "echo hello; echo 'Error on line 2'; echo 'q1 a b'; exit 1",
        );
        let err = own.run_raw(&netlist, LIMIT).unwrap_err().to_string();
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

    #[test]
    fn a_run_that_takes_too_long_is_stopped() {
        let dir = dir("late");
        let started = Instant::now();
        let own = plays(&dir, "exec sleep 5");
        let err = own.run("* x", Duration::from_millis(200)).unwrap_err();
        assert!(err.to_string().contains("did not finish"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn a_missing_program_says_how_to_get_it() {
        let dir = dir("missing");
        let own = Ngspice {
            bin: "/nonexistent/ngspice".into(),
            scratch: dir.0.clone(),
        };
        let err = own.run("* x", LIMIT).unwrap_err().to_string();
        assert!(err.contains("install ngspice"), "{err}");
    }
}
