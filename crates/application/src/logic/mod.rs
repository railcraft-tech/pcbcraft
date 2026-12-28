//! Whether chips work together: a test in VHDL on the connections of the
//! schematic, or on what somebody else wrote.

mod connect;
mod run;

pub use connect::{connect, Connections, WiringArgs};
pub use run::{run_logic, LogicAnswer};
