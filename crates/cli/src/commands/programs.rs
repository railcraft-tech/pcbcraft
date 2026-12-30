//! The programs that simulate, as the commands and scripts get them.
//!
//! `pcbcraft mcp --no-ngspice` turns one off for a whole server. Whoever needs
//! it then gets the reason in place of the program.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{bail, ensure, Result};
use clap::Args;
use pcbcraft_application::ports::{CircuitSimulator, LogicJob, LogicLog, LogicSimulator, RawCase};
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

    fn check(self, switches: Switches) -> Result<()> {
        if self.is_off(switches) {
            let name = self.name();
            let switch = name.to_ascii_lowercase();
            bail!("{name} is turned off: this server was started with --no-{switch}");
        }
        Ok(())
    }

    /// Whether a tool that needs it can do anything here.
    pub fn is_usable(self) -> bool {
        let nowhere = || Path::new("").to_path_buf();
        !self.is_off(switches())
            && match self {
                Self::Ngspice => Ngspice::from_env(nowhere(), None).is_installed(),
                Self::Ghdl => Ghdl::from_env(nowhere(), None).is_installed(),
                Self::Elmer => Elmer::from_env(nowhere(), None).is_installed(),
                Self::OpenEms => OpenEms::from_env(nowhere(), None).is_installed(),
            }
    }
}

fn switches() -> Switches {
    SWITCHES.get().copied().unwrap_or_default()
}

macro_rules! program {
    ($name:ident, $type:ident) => {
        pub fn $name(scratch: &ScratchDir) -> Result<$type> {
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
pub fn installed_elmer(scratch: &ScratchDir) -> Result<Elmer> {
    let elmer = elmer(scratch)?;
    ensure!(
        elmer.is_installed(),
        "Elmer is not installed: install it, or set the variable ELMERSOLVER to the program ElmerSolver"
    );
    Ok(elmer)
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
struct Off(String);

impl CircuitSimulator for Off {
    fn run(&self, _: &str, _: Duration) -> Result<RawPlot> {
        bail!("{}", self.0)
    }
}

impl LogicSimulator for Off {
    fn run(&self, _: &LogicJob, _: &Path, _: Duration) -> Result<LogicLog> {
        bail!("{}", self.0)
    }
}

/// ngspice for the tests of a project.
pub fn circuit_simulator(scratch: &ScratchDir) -> Box<dyn CircuitSimulator> {
    match ngspice(scratch) {
        Ok(ngspice) => Box::new(ngspice),
        Err(err) => Box::new(Off(err.to_string())),
    }
}

/// GHDL for the tests of a project.
pub fn logic_simulator(scratch: &ScratchDir) -> Box<dyn LogicSimulator> {
    match ghdl(scratch) {
        Ok(ghdl) => Box::new(ghdl),
        Err(err) => Box::new(Off(err.to_string())),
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
        assert!(err.contains("started with --no-openems"), "{err}");
    }
}
