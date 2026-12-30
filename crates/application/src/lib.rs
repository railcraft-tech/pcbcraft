//! Use cases. Ports are implemented by the adapter crates.

#![forbid(unsafe_code)]

pub mod board;
pub mod board_update;
pub mod calendar;
pub mod chart;
pub mod circuit;
pub mod config;
pub mod digest;
pub mod export;
pub mod field;
pub mod footprint;
pub mod geometry;
pub mod live;
pub mod logic;
pub mod net;
pub mod overlay;
pub mod panel;
pub mod parts;
pub mod ports;
pub mod product;
pub mod schematic;
pub mod solids;
pub mod stackup;
pub mod validate;
mod workers;
