//! The ports for simulators with the programs that calculate: ngspice, GHDL,
//! Elmer, and openEMS.
//!
//! A program gets what pcbcraft wrote, or in the raw tools what somebody else
//! wrote, as it is. All of them can start other programs and write files when
//! their input says so.

#![forbid(unsafe_code)]

mod elmer;
mod ghdl;
mod left;
mod ngspice;
mod openems;
mod program;

pub use elmer::Elmer;
pub use ghdl::Ghdl;
pub use ngspice::Ngspice;
pub use openems::OpenEms;
pub use program::Cancel;
