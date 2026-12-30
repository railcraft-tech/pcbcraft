//! Starting a program, waiting for it, and stopping one that goes wild.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use pcbcraft_application::ports::{ProgramMissing, RunStopped};

/// Set by whoever no longer waits for the answer.
pub type Cancel = Option<Arc<AtomicBool>>;

/// More than this is a run that goes wild.
const MOST_BYTES: u64 = 256 << 20;

pub struct Program {
    name: &'static str,
    bin: PathBuf,
    /// What to do when it is not there.
    hint: String,
    cancel: Cancel,
}

/// One start of a [`Program`].
pub struct Start<'a> {
    pub args: Vec<OsString>,
    /// Variables that are set for it.
    pub variables: &'a [(&'a str, &'a str)],
    /// Where it runs.
    pub dir: &'a Path,
    /// Gets all that it prints.
    pub log: &'a Path,
    /// Files that must not grow without an end, besides the log.
    pub results: &'a [&'a Path],
    pub limit: Duration,
    /// What to ask for instead when it takes too long or writes too much.
    pub instead: &'static str,
}

impl Program {
    /// The program that `variable` names, or else `usual` from the path.
    pub fn from_env(name: &'static str, usual: &str, variable: &str, cancel: Cancel) -> Self {
        let bin = std::env::var_os(variable).map_or_else(|| usual.into(), PathBuf::from);
        Self {
            name,
            bin,
            hint: format!("install {name}, or set the variable {variable} to the program"),
            cancel,
        }
    }

    /// Another program of the same package, in the same folder.
    pub fn beside(&self, name: &'static str, usual: &str) -> Self {
        Self {
            name,
            bin: self.bin.with_file_name(usual),
            hint: self.hint.clone(),
            cancel: self.cancel.clone(),
        }
    }

    /// Without it: that it is not there, and how to get it.
    pub fn ensure_installed(&self) -> Result<(), ProgramMissing> {
        if self.is_installed() {
            return Ok(());
        }
        Err(ProgramMissing {
            name: self.name,
            what: format!("there is no program {}", self.bin.display()),
            hint: self.hint.clone(),
        })
    }

    /// Whether there is such a file, on the path when it has no folder.
    fn is_installed(&self) -> bool {
        let is_file =
            |path: &Path| path.is_file() || cfg!(windows) && path.with_extension("exe").is_file();
        if self.bin.components().count() > 1 {
            return is_file(&self.bin);
        }
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut folders = std::env::split_paths(&path);
        folders.any(|dir| is_file(&dir.join(&self.bin)))
    }

    /// What it calls itself when it is asked, such as `6.1.0`.
    pub fn version(&self, scratch: &Path) -> Option<String> {
        let dir = folder(scratch).ok()?;
        let (_, text) = self
            .run(&Start {
                args: vec!["--version".into()],
                variables: &[],
                dir: &dir,
                log: &dir.join("log"),
                results: &[],
                limit: Duration::from_secs(10),
                instead: "look at the program",
            })
            .ok()?;
        first_number(&text)
    }

    /// Runs it to its end. The text is all that it printed.
    pub fn run(&self, start: &Start) -> Result<(ExitStatus, String)> {
        self.run_watched(start, &mut || ())
    }

    /// The same, and calls `look` many times a second while it runs.
    pub fn run_watched(
        &self,
        start: &Start,
        look: &mut dyn FnMut(),
    ) -> Result<(ExitStatus, String)> {
        let log = File::create(start.log)
            .with_context(|| format!("cannot write the log of {}", self.name))?;
        let mut command = Command::new(&self.bin);
        command.args(&start.args).current_dir(start.dir);
        command.envs(start.variables.iter().copied());
        command.stdin(Stdio::null());
        command.stdout(log.try_clone()?).stderr(log);
        let child = command.spawn().map_err(|err| {
            // A folder to run in that is not there is not found either.
            let missing = match err.kind() {
                ErrorKind::NotFound => self.ensure_installed().err(),
                _ => None,
            };
            let other = || anyhow!("cannot run {}: {err}", self.bin.display());
            missing.map_or_else(other, Into::into)
        })?;

        let status = self.wait(child, start, look)?;
        let log = fs::read(start.log).unwrap_or_default();
        let log = String::from_utf8_lossy(&log).into_owned();
        if let Some(signal) = signal_of(status) {
            // The last lines are those of ordinary progress and say nothing of it.
            bail!(
                "{} crashed (signal {signal}), so its installation may be broken. Last it said: {}",
                self.name,
                tail(&log, 3)
            );
        }
        Ok((status, log))
    }

    fn wait(&self, mut child: Child, start: &Start, look: &mut dyn FnMut()) -> Result<ExitStatus> {
        let started = Instant::now();
        let mut pause = Duration::from_millis(1);
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            let is_set = |flag: &Arc<AtomicBool>| flag.load(Ordering::Relaxed);
            if self.cancel.as_ref().is_some_and(is_set) {
                stop(&mut child);
                bail!("{} was cancelled", self.name);
            }
            if let Some(reason) = enough(child.id(), started.elapsed(), start) {
                stop(&mut child);
                return Err(RunStopped(format!("{} {reason}", self.name)).into());
            }
            look();
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(20));
        }
    }
}

/// The first number of a text with all its dots. Every program puts its version
/// before the first other number, each in words of its own.
fn first_number(text: &str) -> Option<String> {
    let from = &text[text.find(|own: char| own.is_ascii_digit())?..];
    let end = from.find(|own: char| !own.is_ascii_digit() && own != '.');
    let own = from[..end.unwrap_or(from.len())].trim_end_matches('.');
    Some(own.to_string())
}

/// Why a run has to be stopped.
fn enough(id: u32, elapsed: Duration, start: &Start) -> Option<String> {
    if elapsed > start.limit {
        let seconds = start.limit.as_secs_f64();
        let instead = start.instead;
        return Some(format!("did not finish within {seconds:.0} s; {instead}"));
    }
    let files = start.results.iter().chain([&start.log]);
    let sizes = files.map(|path| fs::metadata(path).map_or(0, |file| file.len()));
    if sizes.max().is_some_and(|size| size > MOST_BYTES) {
        let most = MOST_BYTES >> 20;
        let instead = start.instead;
        return Some(format!("wrote more than {most} MiB; {instead}"));
    }
    let (own, all) = (
        kibibytes(&format!("/proc/{id}/status"), "VmRSS:")?,
        memory()?,
    );
    (own > all / 2).then(|| {
        let own = own >> 20;
        let instead = start.instead;
        format!("took {own} GiB of memory, more than half of this computer; {instead}")
    })
}

/// What ended a program that did not end by itself.
fn signal_of(status: ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    return std::os::unix::process::ExitStatusExt::signal(&status);
    #[cfg(not(unix))]
    return status.code().filter(|_| false);
}

/// Stops a program and all that it started. A launcher only waits for another
/// program, and so does GHDL when it was built with LLVM or GCC. They stay in the
/// process group of this one, so that Ctrl+C in a terminal still reaches them.
fn stop(child: &mut Child) {
    let started = started_by(child.id());
    let _ = child.kill();
    if !started.is_empty() {
        let mut command = Command::new("kill");
        command
            .arg("-KILL")
            .args(started.iter().map(u32::to_string));
        command.stdin(Stdio::null()).stdout(Stdio::null());
        let _ = command.stderr(Stdio::null()).status();
    }
    let _ = child.wait();
}

/// The processes below one, at any depth. Only Linux says it in files.
fn started_by(id: u32) -> Vec<u32> {
    let parent = |id: u32| -> Option<u32> {
        let text = fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
        // The name before it is in brackets and can have any letters.
        let after = text.rsplit_once(')')?.1;
        after.split_whitespace().nth(1)?.parse().ok()
    };
    let entries = fs::read_dir("/proc").into_iter().flatten().flatten();
    let all = entries.filter_map(|entry| {
        let id = entry.file_name().to_str()?.parse().ok()?;
        Some((id, parent(id)?))
    });
    let all: Vec<(u32, u32)> = all.collect();
    let mut own = vec![id];
    let mut next = 0;
    while let Some(above) = own.get(next).copied() {
        let below = all.iter().filter(|(_, parent)| *parent == above);
        own.extend(below.map(|(id, _)| *id));
        next += 1;
    }
    own.split_off(1)
}

/// How much memory the computer has. Only Linux says it in a file.
fn memory() -> Option<u64> {
    use std::sync::OnceLock;
    static ALL: OnceLock<Option<u64>> = OnceLock::new();
    *ALL.get_or_init(|| kibibytes("/proc/meminfo", "MemTotal:"))
}

fn kibibytes(file: &str, key: &str) -> Option<u64> {
    let text = fs::read_to_string(file).ok()?;
    let line = text.lines().find_map(|line| line.strip_prefix(key))?;
    line.trim().trim_end_matches("kB").trim().parse().ok()
}

/// A new folder for the files of one run. Two runs of one script must not find
/// the files of each other.
pub fn folder(scratch: &Path) -> Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let own = scratch.join(format!("run-{number}"));
    fs::create_dir_all(&own).with_context(|| format!("make {}", own.display()))?;
    Ok(own)
}

/// The end of what a program printed.
pub fn tail(log: &str, count: usize) -> String {
    let lines: Vec<&str> = log
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    lines[lines.len().saturating_sub(count)..].join("; ")
}

/// Arguments of several types as one list.
pub fn args<const N: usize>(all: [&OsStr; N]) -> Vec<OsString> {
    all.into_iter().map(OsStr::to_os_string).collect()
}

/// Programs that play the real ones.
#[cfg(all(test, unix))]
pub mod tests {
    use super::*;

    pub struct Dir(PathBuf);

    impl Dir {
        pub fn new(name: &str) -> Self {
            let name = format!("pcbcraft-program-{name}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A program that runs `script` whatever its arguments are.
    pub fn plays(dir: &Dir, name: &'static str, script: &str) -> Program {
        let bin = dir.0.join("program");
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
        Program {
            name,
            bin,
            hint: format!("install {name}"),
            cancel: None,
        }
    }

    fn start<'a>(dir: &'a Dir, log: &'a Path, limit: Duration) -> Start<'a> {
        Start {
            args: Vec::new(),
            variables: &[],
            dir: dir.path(),
            log,
            results: &[],
            limit,
            instead: "ask for less",
        }
    }

    #[test]
    fn a_program_says_its_version_in_its_own_words() {
        let dir = Dir::new("version");
        let says = |text: &str| {
            let program = plays(&dir, "ngspice", &format!("echo '{text}'"));
            program.version(dir.path())
        };
        let of = |text: &str| says(text).unwrap_or_default();
        assert_eq!(
            of("******\n** ngspice-47 : Circuit level simulation program"),
            "47"
        );
        assert_eq!(of("GHDL 6.1.0 (6.0.0.r794) [Dunoon edition]"), "6.1.0");
        assert_eq!(of("ELMER SOLVER (v 26.2) STARTED AT: 2026/12/30"), "26.2");
        assert_eq!(says("no idea"), None);
    }

    #[test]
    fn a_run_that_takes_too_long_is_stopped() {
        let dir = Dir::new("late");
        let log = dir.path().join("log");
        let program = plays(&dir, "x", "exec sleep 5");
        let started = Instant::now();
        let err = program.run(&start(&dir, &log, Duration::from_millis(200)));
        let err = err.unwrap_err().to_string();
        assert!(
            err.contains("did not finish within 0 s; ask for less"),
            "{err}"
        );
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn what_a_launcher_started_is_stopped_with_it() {
        let dir = Dir::new("launcher");
        let log = dir.path().join("log");
        let program = plays(&dir, "x", "sleep 60 & echo $!; wait");
        let err = program.run(&start(&dir, &log, Duration::from_millis(300)));
        assert!(err.unwrap_err().to_string().contains("did not finish"));
        let id = fs::read_to_string(&log).unwrap();
        let stat = format!("/proc/{}/stat", id.trim());
        let started = Instant::now();
        // It is gone, or waits for whoever takes over the orphans to notice.
        while fs::read_to_string(&stat).is_ok_and(|text| !text.contains(") Z")) {
            assert!(started.elapsed() < Duration::from_secs(3), "it goes on");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_crash_is_no_answer_and_no_mistake_of_the_input() {
        // Without a core dump, which takes long on a full disk.
        let dir = Dir::new("crash");
        let log = dir.path().join("log");
        let program = plays(&dir, "x", "ulimit -c 0; echo almost done; kill -SEGV $$");
        let err = program.run(&start(&dir, &log, Duration::from_secs(5)));
        let err = err.unwrap_err().to_string();
        assert!(err.contains("x crashed (signal 11)"), "{err}");
        assert!(err.ends_with("Last it said: almost done"), "{err}");
    }

    #[test]
    fn a_run_that_nobody_waits_for_is_stopped() {
        let dir = Dir::new("cancel");
        let log = dir.path().join("log");
        let mut program = plays(&dir, "x", "exec sleep 5");
        program.cancel = Some(Arc::new(AtomicBool::new(true)));
        let started = Instant::now();
        let err = program.run(&start(&dir, &log, Duration::from_secs(60)));
        assert_eq!(err.unwrap_err().to_string(), "x was cancelled");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn a_missing_program_says_how_to_get_it() {
        let dir = Dir::new("missing");
        let log = dir.path().join("log");
        let variable = "PCBCRAFT_TEST_NO_SUCH_VARIABLE";
        let program = Program::from_env("Thing", "no-such-thing-here", variable, None);
        assert!(!program.is_installed());
        let err = program.run(&start(&dir, &log, Duration::from_secs(1)));
        let err = err.unwrap_err();
        assert_eq!(err.downcast_ref::<ProgramMissing>().unwrap().name, "Thing");
        let err = err.to_string();
        assert!(err.contains("install Thing, or set the variable"), "{err}");
        assert!(Program::from_env("sh", "sh", variable, None).is_installed());
    }
}
