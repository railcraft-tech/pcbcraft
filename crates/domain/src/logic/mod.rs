//! Whether chips work together: the connections of a schematic as VHDL, what
//! GHDL says about a test on them, and mistakes that a good test notices.

mod messages;
mod mistakes;
mod twins;
mod wiring;

pub use messages::{Ending, Message, Said, Severity};
pub use mistakes::{Mistake, Seen, Told};
pub use twins::{Alone, TWINS};
pub use wiring::{ident, Check, Level, Model, ModelPin, Net, Placed, Pull, Wiring, BOARD};
