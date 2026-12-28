//! Whether chips work together: the connections of a schematic as VHDL, and what
//! GHDL says about a test on them.

mod messages;
mod wiring;

pub use messages::{Ending, Message, Said, Severity};
pub use wiring::{ident, Check, Level, Model, ModelPin, Net, Placed, Pull, Wiring, BOARD};
