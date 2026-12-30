#![forbid(unsafe_code)]

pub mod board_setup;
mod board_text;
mod board_update;
mod closed_board;
pub mod command;
pub mod components_db;
mod custom_rules;
mod draft;
pub mod dxf;
pub mod erc;
pub mod excellon;
pub mod fabrication;
pub mod footprint_lib;
mod form;
pub mod geometry;
mod layout;
mod libraries;
mod memo;
mod saved_board;
mod sexp_util;
mod solids;

pub mod gerbers;
pub mod net;
pub mod net_classes;
pub mod netlist;
mod new_zone;
mod own_rules;
pub mod panel;
pub mod placement_files;
mod print;
pub mod project;
mod record;
pub mod rotation_db;
pub mod saved;
pub mod schematic;
mod schematic_edit;
pub mod scratch;
mod turn_over;
pub mod used_parts;
mod variants;
mod waiting_change;

pub use command::KiCadCli;
pub use components_db::{ProjectCards, SqliteComponents};
pub use fabrication::KiCad;
pub use footprint_lib::{render_footprint, write_footprint, EasyedaLibrary};
