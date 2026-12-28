use std::time::Duration;

use pcbcraft_domain::circuit::{RawNetlist, RawPlot};

/// What a simulator made of a netlist that somebody wrote by hand.
#[derive(Debug, Clone, Default)]
pub struct RawRun {
    /// One for each analysis, and at least one.
    pub plots: Vec<RawPlot>,
    /// Warnings and errors, in its own words. A run can have some and go on.
    pub messages: Vec<String>,
}

pub trait RawSimulator {
    fn run_raw(&self, netlist: &RawNetlist, limit: Duration) -> anyhow::Result<RawRun>;
}
