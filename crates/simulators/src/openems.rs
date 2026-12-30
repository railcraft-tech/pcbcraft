//! The `WaveSolver` port with the program openEMS.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use pcbcraft_application::ports::{
    ProgramMissing, RawCase, RawFiles, RawProgram, WaveRun, WaveSolver,
};
use pcbcraft_domain::field::openems::{Signal, Waves, CASE};

use crate::left::{self, begins_with};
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

    pub fn ensure_installed(&self) -> Result<(), ProgramMissing> {
        self.program.ensure_installed()
    }

    fn start(
        &self,
        main: &str,
        options: &[String],
        dir: &Path,
        limit: Duration,
        look: &mut dyn FnMut(),
    ) -> Result<(bool, String)> {
        let log = folder(&self.scratch)?.join("log");
        let mut args = vec![main.into()];
        if !options.iter().any(|own| own.starts_with("--numThreads")) {
            let all = std::thread::available_parallelism().map_or(1, usize::from);
            args.push("--engine=multithreaded".into());
            args.push(format!("--numThreads={}", all.min(MOST_THREADS)).into());
        }
        args.extend(options.iter().map(Into::into));
        let start = Start {
            args,
            variables: &[],
            dir,
            log: &log,
            results: &[],
            limit,
            instead: "give it more time, a coarser grid, or a smaller piece",
        };
        let (status, text) = self.program.run_watched(&start, look)?;
        Ok((status.success(), text))
    }
}

impl WaveSolver for OpenEms {
    fn run(
        &self,
        question: &Waves,
        limit: Duration,
        is_enough: &mut dyn FnMut(&[[Signal; 2]]) -> bool,
    ) -> Result<WaveRun> {
        let dir = folder(&self.scratch)?;
        fs::write(dir.join(CASE), question.xml()).with_context(|| format!("write {CASE}"))?;
        let mut watch = Watch {
            dir: &dir,
            ports: question.ports.len(),
            is_enough,
            next: Instant::now(),
            is_over: false,
        };
        let (is_success, log) = self.start(CASE, &[], &dir, limit, &mut || watch.look())?;
        if !is_success {
            bail!("openEMS cannot calculate the waves: {}", tail(&log, 3));
        }
        if let Some(name) = lost(&log, question.ports.len()) {
            bail!("openEMS left out {name}, a piece of a port, so its answer would be of another circuit");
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
            is_quiet: !ENDED_BEFORE.iter().any(|own| log.contains(own)),
        })
    }
}

/// openEMS ends by itself, and writes all it has, when it finds this file.
const STOP: &str = "ABORT";
/// What openEMS says when it ends while there is energy left: because of a file
/// or a signal, or after the most steps.
const ENDED_BEFORE: [&str; 2] = [
    "aborting simulation",
    "Max. number of timesteps was reached",
];
/// How often to look at a run. The probes grow by some hundred lines in between.
const EVERY: Duration = Duration::from_secs(1);

/// Looks now and then at what the probes have so far.
struct Watch<'a> {
    dir: &'a Path,
    ports: usize,
    is_enough: &'a mut dyn FnMut(&[[Signal; 2]]) -> bool,
    next: Instant,
    is_over: bool,
}

impl Watch<'_> {
    fn look(&mut self) {
        let started = Instant::now();
        if self.is_over || started < self.next {
            return;
        }
        if let Some(signals) = self.signals() {
            self.is_over = (self.is_enough)(&signals) && fs::write(self.dir.join(STOP), "").is_ok();
        }
        // A long run has long files. Reading them must not take the time.
        self.next = Instant::now() + EVERY.max(started.elapsed() * 10);
    }

    fn signals(&self) -> Option<Vec<[Signal; 2]>> {
        let read = |name: String| {
            let text = fs::read_to_string(self.dir.join(name)).ok()?;
            // The last line can be half written.
            Signal::parse(&text[..=text.rfind('\n')?]).ok()
        };
        let port = |port| {
            let [voltage, current] = Waves::probes(port);
            Some([read(voltage)?, read(current)?])
        };
        (0..self.ports).map(port).collect()
    }
}

/// A piece of a port that openEMS says it does not use: a resistor, or what
/// sends. It lies between the lines of the grid then, and the run goes on.
fn lost(log: &str, ports: usize) -> Option<&str> {
    let lines = log.lines().filter(|line| line.contains("Unused primitive"));
    let mut words = lines.flat_map(|line| line.split(|c: char| !c.is_ascii_alphanumeric()));
    words.find(|word| {
        let port = word.strip_prefix(['r', 'e']).map(str::parse::<usize>);
        port.is_some_and(|own| own.is_ok_and(|own| (1..=ports).contains(&own)))
    })
}

impl RawProgram for OpenEms {
    fn run_case(&self, case: &RawCase, dir: &Path, limit: Duration) -> Result<RawFiles> {
        left::write(case, dir)?;
        let before = left::before();
        let (is_success, log) = self.start(&case.main, &case.options, dir, limit, &mut || ())?;
        Ok(RawFiles {
            is_success,
            // A probe begins with a comment. Dumps of a field can be large.
            files: left::files(case, dir, before, |path| begins_with(path, b'%')),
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

    fn run(openems: &OpenEms) -> Result<WaveRun> {
        openems.run(&waves(), LIMIT, &mut |_| false)
    }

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
        let own = run(&openems(&dir, script)).unwrap();
        assert!(own.is_quiet);
        assert_eq!(own.signals[0][0].values, [1.0, 2.0]);
        assert_eq!(own.signals[0][1].values, [3.0, 4.0]);
        let warning = "echo 'RunFDTD: Warning: Max. number of timesteps was reached before'";
        let own = run(&openems(&dir, &format!("{warning}; {script}")));
        assert!(!own.unwrap().is_quiet);
        let err = run(&openems(&dir, "echo bad; exit 1"));
        assert!(err.unwrap_err().to_string().ends_with("the waves: bad"));
    }

    #[test]
    fn a_run_ends_when_what_it_has_is_enough() {
        let dir = Dir::new("openems-enough");
        // The last line of a file that it still writes is not whole.
        let script = "printf '0 1\\n1 2\\n2 3' > ut1; printf '0 3\\n1 4\\n' > it1
until test -f ABORT; do sleep 0.01; done; printf '\\n3 4\\n' >> ut1
echo 'Found file \"ABORT\", aborting simulation gracefully...'";
        let mut seen = Vec::new();
        let own = openems(&dir, script).run(&waves(), LIMIT, &mut |signals| {
            seen.push(signals[0][0].values.clone());
            true
        });
        assert_eq!(seen, [[1.0, 2.0]]);
        let own = own.unwrap();
        assert!(!own.is_quiet);
        assert_eq!(own.signals[0][0].values, [1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn a_port_that_is_not_there_is_an_error() {
        let dir = Dir::new("openems-lost");
        let says = |what: &str| {
            let script = format!(
                "echo \"Warning: Unused primitive: {what}\"; printf '0 1\\n1 2\\n' | tee ut1 > it1"
            );
            run(&openems(&dir, &script))
        };
        let err = says("Box (ID: 11) of 'r1'!").unwrap_err().to_string();
        assert!(err.contains("left out r1"), "{err}");
        // Copper that lies in other copper, which is usual, and a port of nobody.
        assert!(says("Box (ID: 1) of 'copper'!").is_ok());
        assert!(says("Box (ID: 1) of 'r7'!").is_ok());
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
