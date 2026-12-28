//! The `WaveSolver` port with the program openEMS.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use pcbcraft_application::ports::{RawCase, RawFiles, RawProgram, WaveRun, WaveSolver};
use pcbcraft_domain::field::openems::{Signal, Waves, CASE};

use crate::left;
use crate::program::{folder, tail, Cancel, Program, Start};

pub struct OpenEms {
    program: Program,
    /// Where the files of a run go. They are removed after it.
    scratch: PathBuf,
}

/// More than these are slower, because all of them wait for the same memory.
const MOST_THREADS: usize = 3;

impl OpenEms {
    /// The program that `OPENEMS` names, or the one that is installed.
    pub fn from_env(scratch: PathBuf, cancel: Cancel) -> Self {
        Self {
            program: Program::from_env("openEMS", "openEMS", "OPENEMS", cancel),
            scratch,
        }
    }

    pub fn is_installed(&self) -> bool {
        self.program.is_installed()
    }

    fn start(
        &self,
        main: &str,
        options: &[String],
        dir: &Path,
        limit: Duration,
    ) -> Result<(bool, String)> {
        let log = folder(&self.scratch)?.join("log");
        let mut args = vec![main.into()];
        if !options.iter().any(|own| own.starts_with("--numThreads")) {
            let all = std::thread::available_parallelism().map_or(1, usize::from);
            args.push("--engine=multithreaded".into());
            args.push(format!("--numThreads={}", all.min(MOST_THREADS)).into());
        }
        args.extend(options.iter().map(Into::into));
        let (status, text) = self.program.run(&Start {
            args,
            variables: &[],
            dir,
            log: &log,
            results: &[],
            limit,
            instead: "give it more time, a coarser grid, or a smaller piece",
        })?;
        Ok((status.success(), text))
    }
}

impl WaveSolver for OpenEms {
    fn run(&self, question: &Waves, limit: Duration) -> Result<WaveRun> {
        let dir = folder(&self.scratch)?;
        fs::write(dir.join(CASE), question.xml()).with_context(|| format!("write {CASE}"))?;
        let (is_success, log) = self.start(CASE, &[], &dir, limit)?;
        if !is_success {
            bail!("openEMS cannot calculate the waves: {}", tail(&log, 3));
        }
        let read = |name: String| -> Result<Signal> {
            let text = fs::read_to_string(dir.join(&name));
            let text = text.with_context(|| format!("openEMS gave no result: {}", tail(&log, 3)));
            Ok(Signal::parse(&text?)?)
        };
        let mut signals = Vec::new();
        for port in 0..question.ports.len() {
            let [voltage, current] = Waves::probes(port);
            signals.push([read(voltage)?, read(current)?]);
        }
        let _ = fs::remove_dir_all(&dir);
        Ok(WaveRun {
            signals,
            has_ended: !log.contains("Max. number of timesteps was reached"),
        })
    }
}

impl RawProgram for OpenEms {
    fn run_case(&self, case: &RawCase, dir: &Path, limit: Duration) -> Result<RawFiles> {
        left::write(case, dir)?;
        let before = left::before();
        let (is_success, log) = self.start(&case.main, &case.options, dir, limit)?;
        Ok(RawFiles {
            is_success,
            files: left::files(case, dir, before),
            log,
        })
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::program::tests::{plays, Dir};
    use pcbcraft_domain::field::openems::WavePort;

    const LIMIT: Duration = Duration::from_secs(10);

    fn openems(dir: &Dir, script: &str) -> OpenEms {
        OpenEms {
            program: plays(dir, "openEMS", script),
            scratch: dir.path().into(),
        }
    }

    fn waves() -> Waves {
        Waves {
            lines: [vec![0.0, 1.0], vec![0.0, 1.0], vec![0.0, 1.0]],
            ports: vec![WavePort {
                block: [(0.0, 0.0), (0.0, 0.0), (0.0, 1.0)],
                is_pad_up: true,
            }],
            ohms: 50.0,
            hertz: 1e9,
            ..Waves::default()
        }
    }

    #[test]
    fn each_port_has_a_voltage_and_a_current() {
        let dir = Dir::new("openems");
        let script = "printf '%% t\\n0 1\\n1 2\\n' > ut1; printf '0 3\\n1 4\\n' > it1";
        let own = openems(&dir, script).run(&waves(), LIMIT).unwrap();
        assert!(own.has_ended);
        assert_eq!(own.signals[0][0].values, [1.0, 2.0]);
        assert_eq!(own.signals[0][1].values, [3.0, 4.0]);
        let err = openems(&dir, "echo bad; exit 1").run(&waves(), LIMIT);
        assert!(err.unwrap_err().to_string().ends_with("the waves: bad"));
    }

    #[test]
    fn the_threads_are_those_that_were_asked_for() {
        let dir = Dir::new("openems-raw");
        let case = RawCase {
            main: "case.xml".into(),
            files: vec![("case.xml".into(), "<openEMS/>".into())],
            options: vec!["--numThreads=1".into()],
        };
        let own = openems(&dir, r#"echo "$@"; echo 1 > ut1"#);
        let place = dir.path().join("work");
        let own = own.run_case(&case, &place, LIMIT).unwrap();
        assert_eq!(own.log, "case.xml --numThreads=1\n");
        assert_eq!(own.files.len(), 1);
        assert!(own.is_success);
    }
}
