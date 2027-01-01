//! Drills, slots, rings around them, and the copper near them.

use std::collections::{HashMap, HashSet};

use pcbcraft_domain::fab::Limits;
use pcbcraft_domain::geometry::{
    boundary_gap, contains, distance, filled_separation, is_below, outline_window, window_gap,
    BoardGeometry, Outline, PadForm, Point, Shape, Source, Window,
};

use super::copper::Copper;
use super::{is_contact, is_outer, same_pad, shape_name, Band, Check, Site, SEARCH};
use crate::validate::spatial::board_box;

/// A via pad and its drill share a centre within this distance.
const VIA_MATCH_MM: f64 = 0.01;
const CASTELLATED_DRILL_MM: f64 = 0.5;
const CASTELLATED_BOARD_MM: f64 = 10.0;

pub(super) struct Hole<'a> {
    pub shape: &'a Shape,
    pub center: Point,
    pub drill: f64,
    pub via: bool,
}

pub(super) fn holes(board: &BoardGeometry) -> Vec<Hole<'_>> {
    board
        .shapes
        .iter()
        .filter(|shape| shape.source == Source::Hole)
        .map(|shape| {
            let window = outline_window(&shape.occupied);
            Hole {
                shape,
                center: window.center(),
                drill: shape.width.unwrap_or(window.width().min(window.height())),
                via: shape.reference.is_none(),
            }
        })
        .collect()
}

fn hole_name(hole: &Hole<'_>) -> String {
    if hole.via {
        "via hole".to_string()
    } else {
        shape_name(hole.shape)
    }
}

fn plated(hole: &Hole<'_>) -> bool {
    hole.shape.pad_form != Some(PadForm::NonPlated)
}

/// The copper that belongs to each hole: pad copper by (reference, pad) and
/// via copper by centre, both built once per report.
pub(super) struct Owners<'a> {
    pads: HashMap<(&'a str, &'a str), Vec<&'a Shape>>,
    vias: HashMap<(i64, i64), Vec<&'a Shape>>,
}

fn via_key(point: Point) -> (i64, i64) {
    (
        (point.x / VIA_MATCH_MM).round() as i64,
        (point.y / VIA_MATCH_MM).round() as i64,
    )
}

impl<'a> Owners<'a> {
    pub fn new(board: &'a BoardGeometry) -> Self {
        let mut pads: HashMap<(&str, &str), Vec<&Shape>> = HashMap::new();
        let mut vias: HashMap<(i64, i64), Vec<&Shape>> = HashMap::new();
        for shape in &board.shapes {
            if !shape.layer.ends_with(".Cu") {
                continue;
            }
            match (shape.source, &shape.occupied) {
                (Source::Pad, _) => {
                    if let (Some(reference), Some(pad)) = (&shape.reference, &shape.pad) {
                        pads.entry((reference, pad)).or_default().push(shape);
                    }
                }
                (Source::Via, Outline::Circle { center, .. }) => {
                    vias.entry(via_key(*center)).or_default().push(shape);
                }
                _ => {}
            }
        }
        Self { pads, vias }
    }

    fn copper(&self, hole: &Hole<'_>) -> Vec<&'a Shape> {
        if hole.via {
            let (x, y) = via_key(hole.center);
            let mut out = Vec::new();
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(list) = self.vias.get(&(x + dx, y + dy)) {
                        out.extend(list.iter().copied().filter(|shape| owns_hole(hole, shape)));
                    }
                }
            }
            return out;
        }
        match (&hole.shape.reference, &hole.shape.pad) {
            (Some(reference), Some(pad)) => self
                .pads
                .get(&(reference.as_str(), pad.as_str()))
                .into_iter()
                .flatten()
                .copied()
                .filter(|shape| owns_hole(hole, shape))
                .collect(),
            _ => Vec::new(),
        }
    }
}

pub(super) fn owns_hole(hole: &Hole<'_>, shape: &Shape) -> bool {
    if shape.source == Source::Via && hole.via {
        let Outline::Circle { center, .. } = shape.occupied else {
            return false;
        };
        return distance(center, hole.center) <= VIA_MATCH_MM;
    }
    if shape.source != Source::Pad {
        return false;
    }
    // Several pads of a part can have no number; the one around the hole is its own.
    same_pad(hole.shape, shape)
        || (hole.shape.reference.is_some()
            && hole.shape.reference == shape.reference
            && hole.shape.pad.as_deref() == Some("")
            && shape.pad.as_deref() == Some("")
            && contains(&shape.occupied, hole.center))
}

/// Narrowest copper ring around the hole over every layer of its pad. Several
/// pads of a part can have the same number, such as the vias in a thermal pad or
/// the tabs of a shield. Each has its own hole, and another one of them counts
/// only where it lies over this hole and makes the ring wider, as in KiCad.
pub(super) fn annular(owners: &Owners<'_>, hole: &Hole<'_>) -> Option<f64> {
    let copper = owners.copper(hole);
    let is_own = |shape: &Shape| hole.via || shape.pad_nth == hole.shape.pad_nth;
    let own = copper.iter().filter(|shape| is_own(shape));
    own.map(|own| {
        let here = copper.iter().filter(|shape| shape.layer == own.layer);
        here.map(|shape| ring(hole, shape)).fold(0.0, f64::max)
    })
    .reduce(f64::min)
}

/// The narrowest place between the rim of the hole and that of the copper. 0
/// when the copper does not cover the whole hole.
fn ring(hole: &Hole<'_>, copper: &Shape) -> f64 {
    match contains(&copper.occupied, hole.center) {
        true => boundary_gap(&hole.shape.occupied, &copper.occupied).distance,
        false => 0.0,
    }
}

/// The rings of plated pads. A via has a rule of its own, [`via_diameter_line`].
pub(super) fn annular_line(holes: &[Hole<'_>], owners: &Owners<'_>, band: Band) -> Check {
    let sites = holes
        .iter()
        .filter(|hole| plated(hole) && !hole.via)
        .filter_map(|hole| {
            let ring = annular(owners, hole)?;
            band.site(ring, &[hole.shape], || {
                format!(
                    "{} {:.3} mm annular at {:.2},{:.2}",
                    hole_name(hole),
                    ring,
                    hole.center.x,
                    hole.center.y
                )
            })
        })
        .collect();
    Check::new("annular-ring", sites)
}

pub(super) fn via_diameter_line(holes: &[Hole<'_>], owners: &Owners<'_>, band: Band) -> Check {
    let sites = holes
        .iter()
        .filter(|hole| hole.via)
        .filter_map(|hole| {
            let pad = owners.copper(hole).into_iter().find_map(|shape| {
                let Outline::Circle { radius, .. } = shape.occupied else {
                    return None;
                };
                Some(radius * 2.0)
            })?;
            let extra = pad - hole.drill;
            band.site(extra, &[hole.shape], || {
                format!(
                    "via diameter {:.3} mm is {:.3} mm above the {:.3} mm hole at {:.2},{:.2}",
                    pad, extra, hole.drill, hole.center.x, hole.center.y
                )
            })
        })
        .collect();
    Check::new("via-diameter", sites)
}

pub(super) fn hole_size_line(
    holes: &[Hole<'_>],
    pth_fail: f64,
    via_fail: f64,
    via_warn: Option<f64>,
) -> Check {
    let pth = Band::fail("plated hole", pth_fail);
    let via = Band::new("via hole", Some(via_fail), via_warn);
    let sites = holes
        .iter()
        .filter(|hole| plated(hole))
        .filter_map(|hole| {
            let band = if hole.via { via } else { pth };
            band.site(hole.drill, &[hole.shape], || {
                format!(
                    "{} drill {:.3} mm at {:.2},{:.2}",
                    hole_name(hole),
                    hole.drill,
                    hole.center.x,
                    hole.center.y
                )
            })
        })
        .collect();
    Check::new("plated-hole", sites)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Via,
    Pth,
    Npth,
}

/// All five hole-to-copper rules in one pass over the copper near each hole.
pub(super) fn hole_copper_lines(
    holes: &[Hole<'_>],
    copper: &Copper<'_>,
    floors: &Limits,
) -> Vec<Check> {
    let via = floors.via_hole_copper_mm.unwrap_or(0.20);
    let rules = [
        (
            "via-hole-to-copper",
            Kind::Via,
            true,
            Band::fail("via-hole-to-copper", via),
        ),
        (
            "pth-to-copper",
            Kind::Pth,
            true,
            Band::new(
                "pth-to-copper",
                Some(floors.pth_hole_copper_outer_fail_mm.unwrap_or(0.28)),
                floors.pth_hole_copper_outer_warn_mm,
            ),
        ),
        (
            "npth-to-copper",
            Kind::Npth,
            true,
            Band::fail("npth-to-copper", floors.npth_hole_copper_mm.unwrap_or(0.20)),
        ),
        (
            "inner-via-hole-to-copper",
            Kind::Via,
            false,
            Band::fail("inner-via-hole-to-copper", via),
        ),
        (
            "inner-pth-to-copper",
            Kind::Pth,
            false,
            Band::fail(
                "inner-pth-to-copper",
                floors.pth_hole_copper_inner_mm.unwrap_or(0.30),
            ),
        ),
    ];
    let mut sites: Vec<Vec<Site>> = rules.iter().map(|_| Vec::new()).collect();
    for hole in holes {
        let kind = match hole.shape.pad_form {
            _ if hole.via => Kind::Via,
            Some(PadForm::Through) => Kind::Pth,
            Some(PadForm::NonPlated) => Kind::Npth,
            _ => continue,
        };
        let window = outline_window(&hole.shape.occupied);
        for index in copper.grid.near(window, SEARCH) {
            let shape = copper.items[index];
            if owns_hole(hole, shape) {
                continue;
            }
            let outer = is_outer(&shape.layer);
            let Some(rule) = rules.iter().position(|(_, rule_kind, rule_outer, _)| {
                *rule_kind == kind && *rule_outer == outer
            }) else {
                continue;
            };
            // A drill that wanders into copper of its own net shorts nothing.
            // KiCad's hole clearance leaves such pairs out too.
            if hole.shape.net.is_some() && hole.shape.net == shape.net {
                continue;
            }
            let gap = filled_separation(&hole.shape.occupied, &shape.occupied);
            sites[rule].extend(rules[rule].3.site(gap.distance, &[hole.shape, shape], || {
                format!(
                    "{} to {} {:.3} mm on {} at {:.2},{:.2}",
                    hole_name(hole),
                    shape_name(shape),
                    gap.distance,
                    shape.layer,
                    gap.at.x,
                    gap.at.y
                )
            }));
        }
    }
    rules
        .iter()
        .zip(sites)
        .map(|((name, ..), sites)| Check::new(name, sites))
        .collect()
}

pub(super) fn npth_diameter_line(holes: &[Hole<'_>], minimum: f64) -> Check {
    let band = Band::fail("NPTH diameter", minimum);
    let sites = holes
        .iter()
        .filter(|hole| !plated(hole))
        .filter_map(|hole| {
            band.site(hole.drill, &[hole.shape], || {
                format!(
                    "{} NPTH {:.3} mm at {:.2},{:.2}",
                    hole_name(hole),
                    hole.drill,
                    hole.center.x,
                    hole.center.y
                )
            })
        })
        .collect();
    Check::new("npth-diameter", sites)
}

pub(super) fn npth_annular_line(holes: &[Hole<'_>], owners: &Owners<'_>, minimum: f64) -> Check {
    let band = Band::warn("NPTH annular ring", minimum);
    let sites = holes
        .iter()
        .filter(|hole| !plated(hole))
        .filter_map(|hole| {
            let ring = annular(owners, hole)?;
            band.site(ring, &[hole.shape], || {
                format!(
                    "{} NPTH annular {:.3} mm at {:.2},{:.2}",
                    hole_name(hole),
                    ring,
                    hole.center.x,
                    hole.center.y
                )
            })
        })
        .collect();
    Check::new("npth-annular", sites)
}

fn slot_length(hole: &Hole<'_>) -> Option<f64> {
    hole.shape
        .drill_length_mm
        .filter(|length| *length > hole.drill + 0.01)
}

pub(super) fn slot_line(holes: &[Hole<'_>], plated_slots: bool, minimum: f64) -> Check {
    let band = if plated_slots {
        Band::fail("plated slot", minimum)
    } else {
        Band::fail("non-plated slot", minimum)
    };
    let sites = holes
        .iter()
        .filter(|hole| (hole.shape.pad_form == Some(PadForm::Through)) == plated_slots)
        .filter(|hole| slot_length(hole).is_some())
        .filter_map(|hole| {
            band.site(hole.drill, &[hole.shape], || {
                format!(
                    "{} slot width {:.3} mm at {:.2},{:.2}",
                    hole_name(hole),
                    hole.drill,
                    hole.center.x,
                    hole.center.y
                )
            })
        })
        .collect();
    Check::new(
        if plated_slots {
            "plated-slot"
        } else {
            "npth-slot"
        },
        sites,
    )
}

/// A slot shorter than twice its width cannot be routed as a slot.
pub(super) fn slot_length_line(holes: &[Hole<'_>]) -> Check {
    let band = Band::fail("slot length to width", 2.0).ratio();
    let sites = holes
        .iter()
        .filter(|hole| hole.drill > 0.0)
        .filter_map(|hole| {
            let length = slot_length(hole)?;
            band.site(length / hole.drill, &[hole.shape], || {
                format!(
                    "{} slot length {:.3} mm is under twice its {:.3} mm width at {:.2},{:.2}",
                    hole_name(hole),
                    length,
                    hole.drill,
                    hole.center.x,
                    hole.center.y
                )
            })
        })
        .collect();
    Check::new("slot-length", sites)
}

/// Plated pad holes cut by the board outline: castellations.
pub(super) struct Castellated<'h, 'a> {
    pub holes: Vec<&'h Hole<'a>>,
    pub pads: HashSet<(String, String)>,
}

pub(super) fn castellated<'h, 'a>(
    holes: &'h [Hole<'a>],
    outer: Option<&Shape>,
) -> Castellated<'h, 'a> {
    let mut found = Castellated {
        holes: Vec::new(),
        pads: HashSet::new(),
    };
    let Some(outer) = outer else {
        return found;
    };
    for hole in holes {
        if hole.via || hole.shape.pad_form != Some(PadForm::Through) {
            continue;
        }
        let cut = !contains(&outer.occupied, hole.center)
            || is_contact(boundary_gap(&hole.shape.occupied, &outer.occupied).distance);
        if !cut {
            continue;
        }
        if let (Some(reference), Some(pad)) = (&hole.shape.reference, &hole.shape.pad) {
            found.pads.insert((reference.clone(), pad.clone()));
        }
        found.holes.push(hole);
    }
    found
}

pub(super) fn castellation_line(board: &BoardGeometry, castellated: &Castellated<'_, '_>) -> Check {
    let drill = Band::fail("castellated hole", CASTELLATED_DRILL_MM);
    let mut sites: Vec<Site> = castellated
        .holes
        .iter()
        .filter_map(|hole| {
            drill.site(hole.drill, &[hole.shape], || {
                format!(
                    "{} castellated hole {:.3} mm at {:.2},{:.2}",
                    hole_name(hole),
                    hole.drill,
                    hole.center.x,
                    hole.center.y
                )
            })
        })
        .collect();
    if !castellated.holes.is_empty() {
        if let Some(bounds) = board_box(board) {
            let side = bounds.width().min(bounds.height());
            sites.extend(
                Band::fail("board side with castellated holes", CASTELLATED_BOARD_MM).site(
                    side,
                    &[],
                    || format!("board {:.2}×{:.2} mm", bounds.width(), bounds.height()),
                ),
            );
        }
    }
    Check::new("castellated-hole", sites)
}

/// Hole edge to hole edge. With `via`, every pair that has a via in it: the
/// JLCPCB page gives a value for via holes and one for pad holes, and none for
/// a via beside a pad hole, so that pair gets the smaller, via one. Without
/// it, pairs of plated pad holes.
pub(super) fn hole_spacing_line(holes: &[Hole<'_>], via: bool, minimum: f64) -> Check {
    let selected: Vec<(&Hole<'_>, Window)> = holes
        .iter()
        .filter(|hole| via || (!hole.via && hole.shape.pad_form == Some(PadForm::Through)))
        .map(|hole| (hole, outline_window(&hole.shape.occupied)))
        .collect();
    let band = if via {
        Band::fail("via hole spacing", minimum)
    } else {
        Band::fail("PTH hole spacing", minimum)
    };
    let mut sites = Vec::new();
    for (index, (hole, window)) in selected.iter().enumerate() {
        for (other, other_window) in selected.iter().skip(index + 1) {
            if via && !hole.via && !other.via {
                continue;
            }
            if !is_below(window_gap(*window, *other_window), minimum) {
                continue;
            }
            let gap = filled_separation(&hole.shape.occupied, &other.shape.occupied);
            let both = [hole.shape, other.shape];
            sites.extend(band.site(gap.distance, &both, || {
                format!(
                    "{} to {} {:.3} mm at {:.2},{:.2}",
                    hole_name(hole),
                    hole_name(other),
                    gap.distance,
                    gap.at.x,
                    gap.at.y
                )
            }));
        }
    }
    Check::new(
        if via {
            "via-hole-spacing"
        } else {
            "pth-hole-spacing"
        },
        sites,
    )
}
