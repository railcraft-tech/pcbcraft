//! Component bodies: distance to the board edge and to each other.

use std::collections::{BTreeMap, HashMap};

use pcbcraft_domain::geometry::{
    filled_separation, outline_window, window_gap, BoardGeometry, FootprintName, Outline, Shape,
    Window,
};

use super::{line_from_sites, Band, Spec, CONTACT};
use crate::validate::spatial::board_box;
use crate::validate::validator::Line;

const BODY_EDGE_MM: f64 = 2.5;

pub(super) fn body_edge_line(board: &BoardGeometry, spec: &Spec) -> Line {
    let Some(board_box) = board_box(board) else {
        return Line::passed("body-to-edge", Vec::new());
    };
    let bodies = bodies(board);
    let mut sites = Vec::new();
    // An exemption for a part that is not on the board is a typo; the part it
    // meant is then held to the edge rule. Warn, with the close references.
    let references: Vec<&str> = bodies.iter().map(|body| body.reference.as_str()).collect();
    for name in &spec.allow_overhang {
        if !references.contains(&name.as_str()) {
            let message = pcbcraft_domain::names::unknown("footprint", name, &references);
            sites.extend(Band::warn("", 0.0).site(-1.0, || format!("allowOverhang: {message}")));
        }
    }
    for body in bodies {
        if spec.allow_overhang.contains(&body.reference) {
            continue;
        }
        let gaps = [
            ("left", body.bounds.x_min - board_box.x_min),
            ("right", board_box.x_max - body.bounds.x_max),
            // Y grows downward: the smallest Y is the top edge in pcbnew.
            ("top", body.bounds.y_min - board_box.y_min),
            ("bottom", board_box.y_max - body.bounds.y_max),
        ];
        for (side, gap) in gaps {
            let railed = spec.rails.iter().any(|rail| rail == side);
            let band = if railed {
                Band::warn("", BODY_EDGE_MM)
            } else {
                Band::fail("", BODY_EDGE_MM)
            };
            sites.extend(band.site(gap, || {
                format!(
                    "{} {:.3} mm from the {side} edge{}",
                    body.reference,
                    gap,
                    if railed { " (rail on that edge)" } else { "" }
                )
            }));
        }
    }
    line_from_sites("body-to-edge", sites)
}

pub(super) fn body_spacing_line(board: &BoardGeometry) -> Line {
    let bodies = bodies(board);
    let mut sites = Vec::new();
    for (index, body) in bodies.iter().enumerate() {
        for other in bodies.iter().skip(index + 1) {
            // Parts on opposite faces share the plan view but never touch.
            if body.back != other.back || window_gap(body.bounds, other.bounds) > 2.0 {
                continue;
            }
            let mut best = f64::INFINITY;
            for left in &body.outlines {
                for right in &other.outlines {
                    best = best.min(filled_separation(left, right).distance);
                }
            }
            if best < CONTACT {
                sites.extend(Band::fail("", CONTACT).site(0.0, || {
                    format!("{} overlaps {}", body.reference, other.reference)
                }));
                continue;
            }
            let Some(limit) = package_gap(body.package, other.package) else {
                continue;
            };
            sites.extend(Band::warn("", limit).site(best, || {
                format!(
                    "{} to {} {:.3} mm, recommended {:.2} mm",
                    body.reference, other.reference, best, limit
                )
            }));
        }
    }
    line_from_sites("body-spacing", sites)
}
struct Body {
    reference: String,
    /// On the back face: its fab or courtyard drawing is on a `B.` layer.
    back: bool,
    package: Option<Package>,
    outlines: Vec<Outline>,
    bounds: Window,
}

fn bodies(board: &BoardGeometry) -> Vec<Body> {
    // Sorted by reference, so the report lists pairs in the same order every run.
    let mut groups: BTreeMap<String, Vec<&Shape>> = BTreeMap::new();
    for shape in &board.shapes {
        let Some(reference) = shape.reference.clone() else {
            continue;
        };
        if shape.layer.ends_with(".Fab") || shape.layer.contains("CrtYd") {
            groups.entry(reference).or_default().push(shape);
        }
    }
    let names = footprint_names(&board.footprints);
    groups
        .into_iter()
        .filter_map(|(reference, shapes)| {
            let fab: Vec<&Shape> = shapes
                .iter()
                .copied()
                .filter(|shape| shape.layer.ends_with(".Fab"))
                .collect();
            let chosen = if fab.is_empty() { shapes } else { fab };
            if chosen.is_empty() {
                return None;
            }
            let outlines: Vec<Outline> =
                chosen.iter().map(|shape| shape.occupied.clone()).collect();
            let mut bounds = outline_window(&outlines[0]);
            for outline in outlines.iter().skip(1) {
                let next = outline_window(outline);
                bounds.x_min = bounds.x_min.min(next.x_min);
                bounds.y_min = bounds.y_min.min(next.y_min);
                bounds.x_max = bounds.x_max.max(next.x_max);
                bounds.y_max = bounds.y_max.max(next.y_max);
            }
            Some(Body {
                back: chosen.iter().all(|shape| shape.layer.starts_with("B.")),
                package: names.get(&reference).and_then(|name| package(name)),
                reference,
                outlines,
                bounds,
            })
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Package {
    C0201,
    C0402,
    C0603,
    C0805,
    C1206,
    Qfn,
    Qfp,
    Sop,
    Sot,
    Bga,
}

fn package(name: &str) -> Option<Package> {
    // Without the library, whose name can hold another package:
    // `Package_TO_SOT_SMD:TO-252-2` is not a SOT.
    let name = name.rsplit(':').next().unwrap_or(name).to_ascii_lowercase();
    if name.contains("0201") {
        Some(Package::C0201)
    } else if name.contains("0402") {
        Some(Package::C0402)
    } else if name.contains("0603") {
        Some(Package::C0603)
    } else if name.contains("0805") {
        Some(Package::C0805)
    } else if name.contains("1206") {
        Some(Package::C1206)
    } else if name.contains("bga") {
        Some(Package::Bga)
    } else if name.contains("qfp") {
        Some(Package::Qfp)
    } else if name.contains("qfn") || name.contains("xdfn") || name.contains("dfn") {
        Some(Package::Qfn)
    } else if name.contains("soic") || name.contains("sop") || name.contains("tssop") {
        Some(Package::Sop)
    } else if name.contains("sot") {
        Some(Package::Sot)
    } else {
        None
    }
}

fn package_gap(left: Option<Package>, right: Option<Package>) -> Option<f64> {
    let (left, right) = (left?, right?);
    let table = [
        [0.15, 0.15, 0.18, 0.18, 0.25, 1.0, 0.5, 0.4, 0.2, 1.0],
        [0.15, 0.15, 0.18, 0.18, 0.25, 1.0, 0.5, 0.4, 0.2, 1.0],
        [0.18, 0.18, 0.18, 0.18, 0.25, 1.0, 0.5, 0.4, 0.2, 1.0],
        [0.18, 0.18, 0.18, 0.18, 0.25, 1.0, 0.5, 0.4, 0.2, 1.0],
        [0.25, 0.25, 0.25, 0.25, 0.35, 1.0, 0.5, 0.4, 0.2, 1.0],
        [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.5],
        [0.5, 0.5, 0.5, 0.5, 0.5, 1.0, 1.25, 1.25, 1.0, 1.5],
        [0.4, 0.4, 0.4, 0.4, 0.4, 1.0, 1.25, 0.5, 0.4, 1.0],
        [0.2, 0.2, 0.2, 0.2, 0.2, 1.0, 1.0, 0.4, 0.4, 1.0],
        [1.0, 1.0, 1.0, 1.0, 1.0, 1.5, 1.5, 1.0, 1.0, 2.0],
    ];
    Some(table[left as usize][right as usize])
}

fn footprint_names(footprints: &[FootprintName]) -> HashMap<String, String> {
    footprints
        .iter()
        .map(|footprint| (footprint.reference.clone(), footprint.name.clone()))
        .collect()
}
