//! The `LogicSimulator` port with the program GHDL.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use pcbcraft_application::ports::{LogicJob, LogicLog, LogicSimulator, ProgramMissing};

use crate::program::{folder, Cancel, Program, Start};

pub struct Ghdl {
    program: Program,
    /// Where the files of a run go. Whoever made it removes it.
    scratch: PathBuf,
}

/// Options that say how to read the source. The others are for the run.
const READING: [&str; 7] = [
    "--std",
    "-f",
    "--ieee",
    "--syn-binding",
    "-P",
    "-W",
    "--no-vital",
];

impl Ghdl {
    /// The program that `GHDL` names, or the one that is installed.
    pub fn from_env(scratch: PathBuf, cancel: Cancel) -> Self {
        Self {
            program: Program::from_env("GHDL", "ghdl", "GHDL", cancel),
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
}

impl Ghdl {
    /// Runs with `own` for the files of the run.
    fn run_in(&self, own: &Path, job: &LogicJob, dir: &Path, limit: Duration) -> Result<LogicLog> {
        let mut files = Vec::new();
        for (name, text) in &job.files {
            let path = own.join(name);
            fs::write(&path, text).with_context(|| format!("write {name}"))?;
            files.push(path);
        }
        let is_reading = |option: &&String| READING.iter().any(|own| option.starts_with(own));
        let (reading, running): (Vec<_>, Vec<_>) = job.options.iter().partition(is_reading);
        let mut units = vec![format!("--workdir={}", own.display())];
        if !reading.iter().any(|option| option.starts_with("--std")) {
            units.push("--std=08".into());
        }
        units.extend(reading.into_iter().cloned());

        let log = own.join("ghdl.log");
        let start = |args: Vec<std::ffi::OsString>| {
            self.program.run(&Start {
                args,
                variables: &[],
                dir,
                log: &log,
                results: &[],
                limit,
                instead: "give the test an end with std.env.finish, or pass a shorter time",
            })
        };
        // The messages name files as they were given.
        let prefix = format!("{}{}", own.display(), std::path::MAIN_SEPARATOR);
        let mut args = vec!["-a".into()];
        args.extend(units.iter().map(Into::into));
        args.extend(files.iter().map(Into::into));
        let (status, text) = start(args)?;
        let text = text.replace(&prefix, "");
        if !status.success() {
            return Ok(LogicLog {
                has_run: false,
                text,
            });
        }
        let mut args = vec!["--elab-run".into()];
        args.extend(units.iter().map(Into::into));
        args.push(job.top.clone().into());
        args.push(format!("--stop-time={}", job.time).into());
        args.extend(running.into_iter().map(Into::into));
        let (_, run) = start(args)?;
        Ok(LogicLog {
            has_run: true,
            // What it warned about while reading comes first.
            text: text + &run.replace(&prefix, ""),
        })
    }
}

impl LogicSimulator for Ghdl {
    fn run(&self, job: &LogicJob, dir: &Path, limit: Duration) -> Result<LogicLog> {
        let own = folder(&self.scratch)?;
        let log = self.run_in(&own, job, dir, limit);
        // One question can take hundreds of runs, each with a library of its own.
        let _ = fs::remove_dir_all(&own);
        log
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::program::tests::{plays, Dir};

    fn job(options: &[&str]) -> LogicJob {
        LogicJob {
            files: vec![
                ("a.vhd".into(), "entity a".into()),
                ("b.vhd".into(), "x".into()),
            ],
            top: "test".into(),
            time: "1ms".into(),
            options: options.iter().map(|own| own.to_string()).collect(),
        }
    }

    #[test]
    fn it_reads_the_files_and_then_runs_the_top() {
        let dir = Dir::new("ghdl");
        let ghdl = Ghdl {
            program: plays(&dir, "GHDL", r#"echo "$@""#),
            scratch: dir.path().into(),
        };
        let limit = Duration::from_secs(10);
        let own = ghdl.run(&job(&["-gN=3", "--std=93"]), dir.path(), limit);
        let own = own.unwrap();
        assert!(own.has_run);
        let lines: Vec<&str> = own.text.lines().collect();
        assert!(lines[0].starts_with("-a --workdir="), "{lines:?}");
        assert!(lines[0].ends_with("--std=93 a.vhd b.vhd"), "{lines:?}");
        assert!(lines[1].starts_with("--elab-run "), "{lines:?}");
        assert!(
            lines[1].ends_with("--std=93 test --stop-time=1ms -gN=3"),
            "{lines:?}"
        );
    }

    #[test]
    fn a_mistake_in_the_source_stops_before_the_run() {
        let dir = Dir::new("ghdl-mistake");
        let ghdl = Ghdl {
            program: plays(&dir, "GHDL", r#"echo "$0: $1 no"; exit 1"#),
            scratch: dir.path().into(),
        };
        let own = ghdl
            .run(&job(&[]), dir.path(), Duration::from_secs(10))
            .unwrap();
        assert!(!own.has_run);
        assert_eq!(own.text.lines().count(), 1);
        let left = fs::read_dir(dir.path()).unwrap().flatten();
        assert!(!left
            .map(|own| own.path())
            .any(|own| own.join("a.vhd").exists()));
    }
}
