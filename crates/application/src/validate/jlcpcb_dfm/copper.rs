//! Copper-to-copper spacing and copper to the board edge.

use std::collections::{HashMap, HashSet};

use pcbcraft_domain::geometry::{
    boundary_gap, boundary_segments, contains, filled_separation, outline_window, segment_distance,
    window_gap, BoardGeometry, PadForm, Point, Shape, Source,
};

use super::{
    is_contact, is_outer, pair_name, parts_of, same_pad, shape_name, Band, Check, Site, CONTACT,
    SEARCH,
};
use crate::validate::spatial::{cells, interior, segment_window, span, Grid};

/// Zones wider than this are compared edge by edge instead of through the cells.
const LARGE_ZONE_MM: f64 = 8.0;

pub(super) struct Hit {
    pub distance: f64,
    pub label: String,
    pub parts: Vec<String>,
    pub same_net: bool,
    /// Both are vias or plated pads.
    pub is_drilled: bool,
    pub at: Point,
    pub smd_to_smd: bool,
    pub smd_to_track: bool,
    pub inner: bool,
    /// Copper gap minus the solder-mask expansion of each pad. Tracks expand by 0.
    pub mask_gap: f64,
}

/// Copper shapes in a 1 mm grid, built once per report. Copper graphics without
/// a net, such as a logo, are indexed for the hole checks but take no part in
/// the spacing hits.
pub(super) struct Copper<'a> {
    pub items: Vec<&'a Shape>,
    pub grid: Grid,
}

impl<'a> Copper<'a> {
    pub fn new(board: &'a BoardGeometry) -> Self {
        let items: Vec<&Shape> = board
            .shapes
            .iter()
            .filter(|shape| {
                matches!(
                    shape.source,
                    Source::Track | Source::Pad | Source::Via | Source::Zone | Source::Graphic
                ) && shape.layer.ends_with(".Cu")
            })
            .collect();
        let grid = Grid::new(items.iter().map(|shape| {
            let window = outline_window(&shape.occupied);
            let side = window.width().max(window.height());
            (window, shape.is_area_of_net() && side > LARGE_ZONE_MM)
        }));
        Self { items, grid }
    }

    fn spaced(&self, index: usize) -> bool {
        let shape = self.items[index];
        shape.source != Source::Graphic || shape.is_area_of_net()
    }

    pub fn hits(&self) -> Vec<Hit> {
        let mut hits = Vec::new();
        for index in 0..self.items.len() {
            if self.grid.is_large(index) || !self.spaced(index) {
                continue;
            }
            for other in self.grid.near_small(self.grid.window(index), SEARCH) {
                if other > index && self.spaced(other) {
                    self.consider(index, other, &mut hits);
                }
            }
        }
        for &zone in self.grid.large_items() {
            let edges = ZoneEdges::new(self.items[zone]);
            for index in 0..self.items.len() {
                let shape = self.items[index];
                if index == zone
                    || !self.spaced(index)
                    || (self.grid.is_large(index) && index < zone)
                    || shape.layer != self.items[zone].layer
                    || same_pad(shape, self.items[zone])
                    || window_gap(self.grid.window(zone), self.grid.window(index)) > SEARCH
                {
                    continue;
                }
                let (distance, at) = edges.gap(self.items[zone], shape);
                if distance > SEARCH || self.filled(zone, index, distance, at) {
                    continue;
                }
                hits.push(hit(self.items[zone], shape, distance, at));
            }
        }
        hits.retain(|hit| !is_contact(hit.distance) || !hit.same_net);
        hits
    }

    /// Whether the gap between two shapes of one net is not there on the board,
    /// because a third shape of that net covers its middle: two tracks that
    /// meet through a short piece between them, or that lie in a pour.
    fn filled(&self, left: usize, right: usize, distance: f64, at: Point) -> bool {
        let a = self.items[left];
        if is_contact(distance) || a.net.is_none() || a.net != self.items[right].net {
            return false;
        }
        let here = segment_window(at, at);
        self.grid.near(here, 0.0).into_iter().any(|index| {
            let shape = self.items[index];
            index != left
                && index != right
                && shape.net == a.net
                && shape.layer == a.layer
                && contains(&shape.occupied, at)
        })
    }

    fn consider(&self, left: usize, right: usize, hits: &mut Vec<Hit>) {
        let a = self.items[left];
        let b = self.items[right];
        if a.layer != b.layer || same_pad(a, b) {
            return;
        }
        if window_gap(self.grid.window(left), self.grid.window(right)) > SEARCH {
            return;
        }
        let gap = filled_separation(&a.occupied, &b.occupied);
        if gap.distance > SEARCH || self.filled(left, right, gap.distance, gap.at) {
            return;
        }
        hits.push(hit(a, b, gap.distance, gap.at));
    }
}

/// Boundary segments of one large zone, bucketed by cell.
struct ZoneEdges {
    cells: HashMap<(i32, i32), Vec<(Point, Point)>>,
}

impl ZoneEdges {
    fn new(zone: &Shape) -> Self {
        let mut cells_of: HashMap<(i32, i32), Vec<(Point, Point)>> = HashMap::new();
        for (start, end) in boundary_segments(&zone.occupied) {
            for cell in cells(segment_window(start, end), 0.0) {
                cells_of.entry(cell).or_default().push((start, end));
            }
        }
        Self { cells: cells_of }
    }

    /// Edge-to-edge gap from the zone to `other`. A shape whose inside lies in
    /// the other's copper overlaps it, which reads as 0.
    fn gap(&self, zone: &Shape, other: &Shape) -> (f64, Point) {
        let mut best = f64::INFINITY;
        let mut at = interior(&other.occupied);
        for (start, end) in boundary_segments(&other.occupied) {
            for cell in cells(segment_window(start, end), SEARCH) {
                let Some(edges) = self.cells.get(&cell) else {
                    continue;
                };
                for (zone_start, zone_end) in edges {
                    let (gap, mid) = segment_distance(start, end, *zone_start, *zone_end);
                    if gap < best {
                        best = gap;
                        at = mid;
                    }
                }
            }
        }
        let inside = contains(&zone.occupied, interior(&other.occupied))
            || contains(&other.occupied, interior(&zone.occupied));
        if inside && !is_contact(best) {
            (0.0, at)
        } else {
            (best, at)
        }
    }
}

fn hit(a: &Shape, b: &Shape, distance: f64, at: Point) -> Hit {
    let same_net = a.net.is_some() && a.net == b.net;
    let smd =
        |shape: &Shape| shape.pad_form.is_some_and(PadForm::is_flat) && shape.source == Source::Pad;
    let trackish = |shape: &Shape| {
        matches!(shape.source, Source::Track | Source::Via) || shape.is_area_of_net()
    };
    let drilled =
        |shape: &Shape| shape.source == Source::Via || shape.pad_form == Some(PadForm::Through);
    let expansion = |shape: &Shape| {
        if shape.pad_form.is_some_and(PadForm::is_flat) {
            shape.mask_expansion_mm
        } else {
            0.0
        }
    };
    Hit {
        distance,
        label: format!(
            "{} {} {:.3} mm at {:.2},{:.2}",
            pair_name(a, b),
            a.layer,
            distance,
            at.x,
            at.y
        ),
        parts: parts_of(&[a, b]),
        same_net,
        is_drilled: drilled(a) && drilled(b),
        at,
        smd_to_smd: smd(a) && smd(b),
        smd_to_track: (smd(a) && trackish(b)) || (smd(b) && trackish(a)),
        inner: !is_outer(&a.layer),
        mask_gap: (distance - expansion(a) - expansion(b)).max(0.0),
    }
}

pub(super) fn clearance_line(
    name: &'static str,
    hits: &[Hit],
    keep: impl Fn(&Hit) -> bool,
    distance_of: impl Fn(&Hit) -> f64,
    band_of: impl Fn(&Hit) -> Band,
) -> Check {
    let sites = hits
        .iter()
        .filter(|hit| keep(hit))
        .filter_map(|hit| {
            let site = band_of(hit).site(distance_of(hit), &[], || hit.label.clone())?;
            Some(Site {
                at: Some(hit.at),
                parts: hit.parts.clone(),
                ..site
            })
        })
        .collect();
    Check::new(name, sites)
}

/// How near copper may come to the edges of a board.
#[derive(Clone, Copy)]
pub(super) struct EdgeBands {
    pub outline: Band,
    /// A cut-out is milled, also in a board whose sides are scored.
    pub cutout: Band,
}

/// Every copper shape against the outline of the board and against each cut-out
/// in it. Pads cut by the edge on purpose (castellations) are left to their own
/// check.
pub(super) fn copper_edge_line(
    board: &BoardGeometry,
    castellated: &HashSet<(String, String)>,
    bands: EdgeBands,
) -> Check {
    let edges = board
        .shapes
        .iter()
        .filter(|shape| shape.source == Source::Edge);
    let (outlines, cutouts): (Vec<&Shape>, Vec<&Shape>) = edges.partition(|shape| shape.inset);
    let mut sites = Vec::new();
    if outlines.is_empty() {
        let missing = Band::fail("", CONTACT);
        sites.extend(missing.site(0.0, &[], || {
            "Edge.Cuts has no closed outline, so nothing was measured to the board edge".into()
        }));
        return Check::new("copper-to-edge", sites);
    }
    let cutouts: Vec<_> = cutouts
        .into_iter()
        .map(|cutout| (cutout, outline_window(&cutout.occupied)))
        .collect();
    for shape in &board.shapes {
        let is_copper = shape.layer.ends_with(".Cu") && shape.source != Source::Keepout;
        if !is_copper || castellated_pad(shape, castellated) {
            continue;
        }
        let point = interior(&shape.occupied);
        let holds = |edge: &Shape| contains(&edge.occupied, point);
        // A pour that was filled before the cut-out was drawn.
        let covers = |edge: &Shape| contains(&shape.occupied, interior(&edge.occupied));
        let lost = if !outlines.iter().any(|outline| holds(outline)) {
            Some((bands.outline, "crosses the board edge"))
        } else if cutouts.iter().any(|(cutout, _)| covers(cutout)) {
            Some((bands.cutout, "covers a cut-out"))
        } else if cutouts.iter().any(|(cutout, _)| holds(cutout)) {
            Some((bands.cutout, "lies in a cut-out"))
        } else {
            None
        };
        if let Some((band, how)) = lost {
            sites.extend(band.site(0.0, &[shape], || {
                let name = shape_name(shape);
                format!("{name} {how} at {:.2},{:.2}", point.x, point.y)
            }));
            continue;
        }
        let mut measure = |band: Band, edge: &Shape, what: &str| {
            let gap = boundary_gap(&shape.occupied, &edge.occupied);
            sites.extend(band.site(gap.distance, &[shape], || {
                format!(
                    "{} {:.3} mm from {what} at {:.2},{:.2}",
                    shape_name(shape),
                    gap.distance,
                    gap.at.x,
                    gap.at.y
                )
            }));
        };
        for outline in &outlines {
            measure(bands.outline, outline, "the edge");
        }
        let window = outline_window(&shape.occupied);
        for (cutout, own) in &cutouts {
            if window_gap(window, *own) <= SEARCH {
                measure(bands.cutout, cutout, "a cut-out");
            }
        }
    }
    Check::new("copper-to-edge", sites)
}

fn castellated_pad(shape: &Shape, castellated: &HashSet<(String, String)>) -> bool {
    if shape.source != Source::Pad || castellated.is_empty() {
        return false;
    }
    match (&shape.reference, &shape.pad) {
        (Some(reference), Some(pad)) => castellated.contains(&(reference.clone(), pad.clone())),
        _ => false,
    }
}

/// Largest closed outline: the board itself rather than a cutout.
pub(super) fn outer_edge(board: &BoardGeometry) -> Option<&Shape> {
    board
        .shapes
        .iter()
        .filter(|shape| shape.source == Source::Edge && shape.inset)
        .max_by(|left, right| {
            span(outline_window(&left.occupied)).total_cmp(&span(outline_window(&right.occupied)))
        })
}
