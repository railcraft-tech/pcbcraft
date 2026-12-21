//! Windowed geometry reports. The board parser stays in the KiCad adapter.

mod distance;
mod dump;
mod occupied;
mod summary;

pub use distance::{
    distance_between, distance_json, render_distance, DistanceOptions, DistanceReport, Neighbour,
    OutlineSource, Side, SymbolDistance, SymbolNeighbours,
};
pub use dump::{
    dump_json, dump_view, find_symbol, outline_from_json, point_from_json, symbol_view, view_json,
    DumpOptions, DumpView,
};
pub use occupied::{occupied_json, OccupiedOptions};
pub use summary::board_summary;
