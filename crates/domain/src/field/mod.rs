//! Fields in and around the copper of a board: the electric field between a
//! track and its plane, a current in a net, heat in the whole board, and waves
//! along a track.
//!
//! Lengths are in millimetres. `z` goes up from the bottom of the board.

mod bricks;
mod copper;
mod crosstalk;
mod cut;
pub mod elmer;
mod flow;
mod heat;
mod inductance;
mod lines;
pub mod openems;
mod plate;
mod port;
mod stack;
mod waves;
mod wires;

pub use bricks::{Body, Bricks, Diffusion, Edge, Face, Nodes, Side};
pub use copper::{cover, is_copper, Barrel, LINES, MANY_LINES};
pub use crosstalk::SideBySide;
pub use cut::{length_of, places, widths, Cut, Impedance, Owner, Place, Strip};
pub use flow::{Flow, FlowAnswer, FlowError, Spot, Terminal};
pub use heat::{pad_spots, Heat, Warm};
pub use inductance::{Bridge, Goal, Network as WayNetwork, Way, WayArea, Ways};
pub use lines::{lines, Sizes};
pub use plate::COPPER_SIEMENS;
pub use stack::{CopperLayer, Slab, Stack, StackError, AIR, MASK_BESIDE_MM, MASK_MM};
pub use waves::{Scene, WaveError, WaveOptions};
pub use wires::{AlongError, Branch, Carried, Narrow, Pace, Part, Wires};
