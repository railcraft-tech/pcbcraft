//! Ways through the free cells of several layers. It knows cells, layers, and
//! prices. What closes a cell, and for whom, is up to the caller.

mod line;
mod queue;
mod search;
mod walls;

pub use line::{elbows, through, tighten, Leg, Way};
pub use search::{Areas, Ground, Prices, Search, CELL};
pub use walls::{Owner, Walls};
