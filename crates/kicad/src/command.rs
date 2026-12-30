use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use pcbcraft_application::ports::ProgramMissing;

/// The longest a single `kicad-cli` run may take. A DRC with zone refill on a
/// large board takes minutes; anything far beyond that is a hung process,
/// which in the MCP server would hold a thread and pile up on retries.
const DEADLINE: Duration = Duration::from_secs(600);

#[derive(Debug, Clone)]
pub struct KiCadCli {
    pub bin: PathBuf,
    /// A folder with settings to use in place of those of the user.
    pub settings: Option<PathBuf>,
}

impl KiCadCli {
    pub fn from_env() -> Self {
        let bin = std::env::var("KICAD_CLI").unwrap_or_else(|_| "kicad-cli".into());
        Self::at(PathBuf::from(bin))
    }

    pub fn at(bin: PathBuf) -> Self {
        Self {
            bin,
            settings: None,
        }
    }

    /// `KICAD_CLI` when it is set, otherwise `bin`.
    pub fn from_env_or(bin: PathBuf) -> Self {
        match std::env::var_os("KICAD_CLI") {
            Some(_) => Self::from_env(),
            None => Self::at(bin),
        }
    }

    /// As it says it, such as `10.0.9`.
    pub fn full_version(&self) -> Result<String> {
        Ok(self.run(&["version".to_string()])?.trim().to_string())
    }

    /// The first two numbers, such as 10 and 0.
    pub fn version(&self) -> Result<(u32, u32)> {
        let text = self.full_version()?;
        let mut numbers = text.split('.').map(str::parse);
        match (numbers.next(), numbers.next()) {
            (Some(Ok(major)), Some(Ok(minor))) => Ok((major, minor)),
            _ => bail!("{} names no version: {text}", self.bin.display()),
        }
    }

    pub fn run(&self, args: &[String]) -> Result<String> {
        self.run_within(args, DEADLINE)
    }

    fn run_within(&self, args: &[String], deadline: Duration) -> Result<String> {
        let mut command = Command::new(&self.bin);
        if let Some(settings) = &self.settings {
            command.env("KICAD_CONFIG_HOME", settings);
        }
        let (status, stdout, stderr) = output_within(command, args, deadline)?;
        if !status.success() {
            bail!(
                "{} {} failed:\n{stderr}",
                self.bin.display(),
                args.join(" ")
            );
        }
        Ok(stdout)
    }

    pub fn run_to_file(&self, args: &[String]) -> Result<()> {
        self.run(args).map(|_| ())
    }
}

/// Run `kicad-cli` under the usual deadline and hand back its exit status,
/// stdout, and stderr, for a caller that reads the status itself.
pub(crate) fn output(bin: &Path, args: &[String]) -> Result<(ExitStatus, String, String)> {
    output_within(Command::new(bin), args, DEADLINE)
}

fn output_within(
    mut command: Command,
    args: &[String],
    deadline: Duration,
) -> Result<(ExitStatus, String, String)> {
    let bin = PathBuf::from(command.get_program());
    let child = command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => missing(&bin).into(),
            _ => anyhow!("cannot run {}: {err}", bin.display()),
        })?;

    wait(child, deadline).with_context(|| format!("{} {}", bin.display(), args.join(" ")))
}

fn missing(bin: &Path) -> ProgramMissing {
    ProgramMissing {
        name: "KiCad",
        what: format!("there is no program {}", bin.display()),
        hint: "install KiCad 10, or set KICAD_CLI to the kicad-cli binary".into(),
    }
}

/// Wait for `child`, reading its output as it comes so a full pipe cannot
/// stall it, and kill it once `deadline` has passed.
fn wait(mut child: Child, deadline: Duration) -> Result<(ExitStatus, String, String)> {
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut text);
            }
            String::from_utf8_lossy(&text).into_owned()
        })
    };
    let stdout = drain(
        child
            .stdout
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    );
    let stderr = drain(
        child
            .stderr
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    );
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!(
                "did not finish within {} s and was stopped",
                deadline.as_secs()
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let stdout = stdout.join().unwrap_or_default();
    let stderr = stderr.join().unwrap_or_default();
    Ok((status, stdout, stderr))
}

pub fn arg(flag: &str, value: impl AsRef<Path>) -> [String; 2] {
    [flag.to_string(), value.as_ref().display().to_string()]
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_missing_binary_says_how_to_fix_it() {
        let cli = KiCadCli::at(PathBuf::from("/nonexistent/kicad-cli"));
        let err = cli.run(&["version".into()]).unwrap_err();
        assert!(err.to_string().contains("set KICAD_CLI"), "{err:#}");
    }

    #[test]
    fn a_hung_run_is_stopped_at_the_deadline() {
        let cli = KiCadCli::at(PathBuf::from("/bin/sh"));
        let started = Instant::now();
        let err = cli
            .run_within(&["-c".into(), "sleep 5".into()], Duration::from_millis(200))
            .unwrap_err();
        assert!(format!("{err:#}").contains("did not finish"), "{err:#}");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn output_and_failures_come_back() {
        let cli = KiCadCli::at(PathBuf::from("/bin/sh"));
        assert_eq!(cli.run(&["-c".into(), "printf hi".into()]).unwrap(), "hi");
        let err = cli
            .run(&["-c".into(), "echo bad >&2; exit 2".into()])
            .unwrap_err();
        assert!(err.to_string().contains("bad"), "{err:#}");
    }
}
