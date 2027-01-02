//! Windowed geometry reports. The board parser stays in the KiCad adapter.

mod almost;
mod already_there;
mod areas;
mod arrange;
mod attempt;
mod attempt_marks;
mod bodies;
mod check;
mod corners;
mod custom;
mod distance;
mod draft;
mod draft_marks;
mod dump;
mod escape;
mod free;
mod guides;
mod narrow;
mod nearest;
mod net_colors;
mod occupied;
mod outline_index;
mod own_rules;
mod place;
mod planes;
mod pours;
mod prints;
mod returns;
mod route;
mod runs;
mod shapes;
mod sheet;
mod stitch;
mod stuck;
mod summary;
mod unroute;
mod unrouted;
mod verify;
mod via_places;
mod widen;
mod widths;

pub use areas::{link_name, pad_link, ZoneOptions};
pub use arrange::{ArrangeOptions, Movable, NearWish, Sides};
pub use attempt::{Attempt, AttemptOptions, Interrupted, Refusal, Stop};
pub(crate) use bodies::body_shapes;
pub use check::{check_json, parse_point, Candidate};
pub use distance::{
    distance_between, distance_json, render_distance, DistanceOptions, DistanceReport, Neighbour,
    OutlineSource, Side, SymbolDistance, SymbolNeighbours,
};
pub(crate) use draft::UNLOCK;
pub use draft::{point_json, Draft, DraftItem, Face, MoveTo};
pub use draft_marks::DraftPicture;
pub use dump::{
    dump_json, dump_view, find_symbol, outline_from_json, point_from_json, round_mm, segments_json,
    symbol_view, view_json, DumpOptions, DumpView,
};
pub use escape::{escape_pad, escape_part, EscapeOptions};
pub use free::{free_json, Fit, FreeOptions};
pub use guides::{grid, Guides};
pub(crate) use narrow::is_too_narrow;
pub use nearest::{nearest_json, NearestOptions};
pub use net_colors::NetColors;
pub use occupied::{occupied_json, OccupiedOptions};
pub(crate) use outline_index::{PointGrid, Segments};
pub(crate) use own_rules::read_own_rules;
pub use own_rules::KIND as OWN_RULES;
pub use place::PlaceOptions;
pub(crate) use planes::{board_area, covered, plane_layers, SOLID_FILL};
pub use pours::Refilled;
pub use prints::{texts, TextFilter, TextLook, TextOptions};
pub use returns::BesideOptions;
pub(crate) use returns::{
    ground_net, is_signal, Barrel, Need, Planes, SignalVia, NEAR_MM, PLANE_FILL,
};
pub use route::{Avoid, Costs, Cuts, ImproveOptions, Pitch, RouteEnd, RouteOptions};
pub use shapes::{
    centre_json, find_pad, net_pads, outline_map, select_shapes, shape_map, window_json,
    ShapeFilter,
};
pub use sheet::Sheet;
pub use stitch::{StitchOptions, StitchTo};
pub use summary::{board_outline, board_overview, board_summary, board_summary_page};
pub(crate) use unroute::foreign_on_pads;
pub use unroute::Selection;
pub use unrouted::{unrouted_json, BoardItem};
pub use verify::verify;
pub(crate) use verify::{by_place, by_uuid, difference, total, unmatched, violation_json};
pub use via_places::{ViaPlaceOptions, ViaPlaces};
pub use widen::Widening;

/// Boards for the tests of other modules.
#[cfg(test)]
pub(crate) mod samples {
    pub(crate) use super::check::tests::rules;
    pub(crate) use super::custom::tests::{least, no_tracks, no_vias, with};
    pub(crate) use super::draft::tests::draft;
}
