//! The programs that simulate, as the commands and scripts get them.
//!
//! `pcbcraft mcp --no-ngspice` turns one off for a whole server. Whoever needs
//! it then gets the reason in place of the program.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{ensure, Result};
use clap::Args;
use pcbcraft_application::export::ProgramState;
use pcbcraft_application::ports::{
    CircuitSimulator, LogicJob, LogicLog, LogicSimulator, ProgramMissing, RawCase,
};
use pcbcraft_domain::circuit::RawPlot;
use pcbcraft_simulators::{Elmer, Ghdl, Ngspice, OpenEms};

use super::output::{place, ScratchDir};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Simulator {
    Ngspice,
    Ghdl,
    Elmer,
    OpenEms,
}

/// The switches of `pcbcraft mcp`.
#[derive(Debug, Clone, Copy, Default, Args)]
pub struct Switches {
    /// Do not use ngspice: no spice_run, and no simulated circuits in scripts
    /// and tests.
    #[arg(long)]
    no_ngspice: bool,
    /// Do not use GHDL: no ghdl_run, and no tests of logic.
    #[arg(long)]
    no_ghdl: bool,
    /// Do not use Elmer: no elmer_run, no provider elmer for impedances, no
    /// impedance, current, and heat in scripts, and no pair-impedance in tests.
    #[arg(long)]
    no_elmer: bool,
    /// Do not use openEMS: no openems_run, and no fields in scripts.
    #[arg(long)]
    no_openems: bool,
}

static SWITCHES: OnceLock<Switches> = OnceLock::new();

/// For the rest of the process.
pub fn turn_off(switches: Switches) {
    let _ = SWITCHES.set(switches);
}

impl Simulator {
    const ALL: [Self; 4] = [Self::Ngspice, Self::Ghdl, Self::Elmer, Self::OpenEms];

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|own| own.name() == name)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Ngspice => "ngspice",
            Self::Ghdl => "GHDL",
            Self::Elmer => "Elmer",
            Self::OpenEms => "openEMS",
        }
    }

    fn is_off(self, switches: Switches) -> bool {
        match self {
            Self::Ngspice => switches.no_ngspice,
            Self::Ghdl => switches.no_ghdl,
            Self::Elmer => switches.no_elmer,
            Self::OpenEms => switches.no_openems,
        }
    }

    fn check(self, switches: Switches) -> Result<(), ProgramMissing> {
        if !self.is_off(switches) {
            return Ok(());
        }
        let name = self.name();
        let switch = name.to_ascii_lowercase();
        Err(ProgramMissing {
            name,
            what: format!("{name} is turned off for this server"),
            hint: format!("start it without --no-{switch}"),
        })
    }

    /// Why nothing that needs it can work here.
    pub fn missing(self) -> Option<ProgramMissing> {
        let nowhere = || Path::new("").to_path_buf();
        let found = || match self {
            Self::Ngspice => Ngspice::from_env(nowhere(), None).ensure_installed(),
            Self::Ghdl => Ghdl::from_env(nowhere(), None).ensure_installed(),
            Self::Elmer => Elmer::from_env(nowhere(), None).ensure_installed(),
            Self::OpenEms => OpenEms::from_env(nowhere(), None).ensure_installed(),
        };
        self.check(switches()).and_then(|()| found()).err()
    }

    /// Whether a tool that needs it can do anything here.
    pub fn is_usable(self) -> bool {
        self.missing().is_none()
    }
}

fn switches() -> Switches {
    SWITCHES.get().copied().unwrap_or_default()
}

macro_rules! program {
    ($name:ident, $type:ident) => {
        pub fn $name(scratch: &ScratchDir) -> Result<$type, ProgramMissing> {
            Simulator::$type.check(switches())?;
            let cancel = crate::script::cancel_flag();
            Ok($type::from_env(scratch.to_path_buf(), cancel))
        }
    };
}

program!(ngspice, Ngspice);
program!(ghdl, Ghdl);
program!(elmer, Elmer);
program!(openems, OpenEms);

/// Elmer, or why it cannot be asked: turned off, or not installed.
pub fn installed_elmer(scratch: &ScratchDir) -> Result<Elmer, ProgramMissing> {
    let elmer = elmer(scratch)?;
    elmer.ensure_installed()?;
    Ok(elmer)
}

/// The programs that a test can ask besides KiCad, as they are here.
pub fn of_tests(scratch: &ScratchDir) -> Vec<ProgramState> {
    let versions = [
        (
            Simulator::Ngspice,
            installed_version(ngspice(scratch), Ngspice::version),
        ),
        (
            Simulator::Ghdl,
            installed_version(ghdl(scratch), Ghdl::version),
        ),
        (
            Simulator::Elmer,
            installed_version(elmer(scratch), Elmer::version),
        ),
    ];
    let state = |(simulator, version): (Simulator, Option<String>)| ProgramState {
        name: simulator.name().into(),
        version,
        missing: simulator.missing().map(|own| own.what),
        ..ProgramState::default()
    };
    versions.into_iter().map(state).collect()
}

/// `None` when it is turned off, not there, or does not say it.
fn installed_version<T>(
    program: Result<T, ProgramMissing>,
    version: impl Fn(&T) -> Option<String>,
) -> Option<String> {
    program.ok().and_then(|own| version(&own))
}

/// How long a raw run may take when nobody says.
pub const SECONDS: u64 = 120;

pub fn seconds() -> u64 {
    SECONDS
}

/// A case that is a file, and the folder that it runs in: what it names is
/// beside it.
pub fn case_in_file(cwd: &Path, file: &Path) -> Result<(RawCase, PathBuf)> {
    let path = place(cwd, file);
    ensure!(path.is_file(), "no file {}", path.display());
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let case = RawCase {
        main: name.into_owned(),
        ..RawCase::default()
    };
    Ok((case, path.parent().unwrap_or(cwd).to_path_buf()))
}

/// Where a case runs that is only a text.
pub fn work_folder(cwd: &Path, output: Option<&Path>, scratch: &ScratchDir) -> PathBuf {
    output.map_or_else(|| scratch.join("work"), |output| place(cwd, output))
}

/// What the tests of a project get for a program that is turned off. It says so
/// when they need it, and not before.
struct Off(ProgramMissing);

impl CircuitSimulator for Off {
    fn run(&self, _: &str, _: Duration) -> Result<RawPlot> {
        Err(self.0.clone().into())
    }
}

impl LogicSimulator for Off {
    fn run(&self, _: &LogicJob, _: &Path, _: Duration) -> Result<LogicLog> {
        Err(self.0.clone().into())
    }
}

/// ngspice for the tests of a project.
pub fn circuit_simulator(scratch: &ScratchDir) -> Box<dyn CircuitSimulator> {
    match ngspice(scratch) {
        Ok(ngspice) => Box::new(ngspice),
        Err(missing) => Box::new(Off(missing)),
    }
}

/// GHDL for the tests of a project.
pub fn logic_simulator(scratch: &ScratchDir) -> Box<dyn LogicSimulator> {
    match ghdl(scratch) {
        Ok(ghdl) => Box::new(ghdl),
        Err(missing) => Box::new(Off(missing)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_says_that_it_is_the_reason() {
        let switches = Switches {
            no_openems: true,
            ..Switches::default()
        };
        assert!(Simulator::Ngspice.check(switches).is_ok());
        let err = Simulator::OpenEms.check(switches).unwrap_err().to_string();
        assert!(err.contains("start it without --no-openems"), "{err}");
    }
}
