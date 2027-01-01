//! Drafts of schematics. A draft says step by step what belongs on the sheets:
//! parts, groups, and which pins are connected. Lines, labels, frames, and free
//! places are computed from that.
//!
//! Places on a sheet are in steps of 1.27 mm, the grid that pins sit on. The room
//! between things is in millimetres.

mod apply;
#[cfg(test)]
mod apply_tests;
#[cfg(test)]
mod change_tests;
mod draft;
mod footprints;
mod libraries;
mod picture;
mod read;
mod report;
mod steps;
mod take;
#[cfg(test)]
pub(crate) mod tests;
mod verify;

pub use apply::{apply, resolve, status, Desk, Proposal};
pub use draft::{Basis, Draft, Drawn, Sheets};
pub use libraries::Libraries;
pub use picture::{Show, View};
pub use read::{PartOnNets, PinOnNet};
pub use steps::Step;
