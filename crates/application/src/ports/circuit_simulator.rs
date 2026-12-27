use std::time::Duration;

use pcbcraft_domain::circuit::RawPlot;

pub trait CircuitSimulator {
    /// The numbers that the simulator calculates for a netlist. An error says
    /// what it complained about, in its own words.
    fn run(&self, netlist: &str, limit: Duration) -> anyhow::Result<RawPlot>;
}
