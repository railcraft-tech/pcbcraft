//! The stackups that factories make, and how wide a track has to be on them.
//! Who offers stackups and who calculates comes from outside. Nothing here
//! depends on which of them it is, and none stands in for another.

mod calculate;
mod list;

pub use calculate::{calculate, Asked, Calculator, Candidate, Epsilon, OnBoard, Origin, Target};
pub use list::{build, list, named, Factory, Wanted};

/// Lengths of tracks and sheets as people write them.
fn millimetres(mm: f64) -> f64 {
    (mm * 1e4).round() / 1e4
}
