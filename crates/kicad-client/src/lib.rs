//! Works on what is open in a running KiCad. KiCad's API is the matter of
//! another program, `pcbcraft-kicad-bridge`, which has a repository and a licence
//! of its own. This crate starts it, talks to it in lines of JSON, and gets it
//! when it is missing.
//!
//! This crate never opens a `.kicad_*` file. Files belong to `pcbcraft-kicad`,
//! which in turn never asks a running KiCad.

#![forbid(unsafe_code)]

mod board;
mod bridge;
mod kicads;
mod program;
mod schematic;
#[cfg(all(test, unix))]
mod testing;

pub use kicads::KicadApi;
pub use schematic::LiveSchematic;
