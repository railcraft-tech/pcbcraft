//! Talks to a running KiCad over its API: protobuf messages on a local socket.
//!
//! This crate never opens a `.kicad_*` file. Files belong to `pcbcraft-kicad`,
//! which in turn never opens a socket.

#![forbid(unsafe_code)]

mod board;
mod copper;
#[cfg(all(test, unix))]
mod fake;
mod footprint;
mod messages;
mod open_board;
mod open_schematic;
mod session;
mod transport;

pub use board::KicadApi;
pub use open_schematic::LiveSchematic;
