//! Whether chips work together: a test in VHDL on the connections of the
//! schematic, or on what somebody else wrote.

mod connect;
mod run;
mod source;

pub use connect::{connect, Connections, WiringArgs};
pub use run::{run_logic, LogicAnswer, LIMIT};
pub use source::read_sources;
