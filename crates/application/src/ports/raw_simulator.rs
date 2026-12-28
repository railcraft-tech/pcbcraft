use std::path::Path;
use std::time::Duration;

use pcbcraft_domain::circuit::RawPlot;

/// What a simulator made of a netlist that somebody wrote by hand.
#[derive(Debug, Clone, Default)]
pub struct RawRun {
    /// One for each analysis. None when the netlist only has commands.
    pub plots: Vec<RawPlot>,
    /// Warnings and errors, in its own words. A run can have some and go on.
    pub messages: Vec<String>,
    /// What the commands of the netlist printed.
    pub printed: Vec<String>,
}

pub trait RawSimulator {
    /// The netlist as it is, without a line for a title. Files that it names
    /// are relative to `dir`.
    fn run_raw(&self, netlist: &str, dir: &Path, limit: Duration) -> anyhow::Result<RawRun>;
}
