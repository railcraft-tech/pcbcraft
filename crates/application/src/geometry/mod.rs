//! Windowed geometry reports. The board parser stays in the KiCad adapter.

mod check;
mod distance;
mod dump;
mod free;
mod guides;
mod occupied;
mod summary;
mod unrouted;

pub use check::{check_json, parse_point, Candidate};
pub use distance::{
    distance_between, distance_json, render_distance, DistanceOptions, DistanceReport, Neighbour,
    OutlineSource, Side, SymbolDistance, SymbolNeighbours,
};
pub(crate) use dump::round_mm;
pub use dump::{
    dump_json, dump_view, find_symbol, outline_from_json, point_from_json, symbol_view, view_json,
    DumpOptions, DumpView,
};
pub use free::{free_json, Fit, FreeOptions};
pub use guides::Guides;
pub use occupied::{occupied_json, OccupiedOptions};
pub use summary::board_summary;
pub use unrouted::{unrouted_json, BoardItem};
