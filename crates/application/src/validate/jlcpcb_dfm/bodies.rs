//! Component bodies: distance to the board edge and to each other.

use std::collections::{BTreeMap, HashMap};

use pcbcraft_domain::footprint::Footprint;
use pcbcraft_domain::geometry::{
    filled_separation, outline_window, window_gap, BoardGeometry, FootprintName, Outline, Shape,
    Window,
};

use super::edge::{BoardEdge, Gap};
use super::{is_contact, references_of, Band, Check, Site, Spec, CONTACT};

const BODY_EDGE_MM: f64 = 2.5;

/// A part closer to an edge than the machine that places the parts can hold the
/// board. One that no machine places is only named: somebody still has to solder
/// it there. What is only copper has no body.
pub(super) fn body_edge_line(board: &BoardGeometry, parts: &[Footprint], spec: &Spec) -> Check {
    let by_hand = references_of(parts, |part| !part.is_placed());
    let only_copper = references_of(parts, Footprint::is_only_copper);
    let Some(edge) = BoardEdge::of(board) else {
        return Check::new("body-to-edge", Vec::new());
    };
    let bodies = bodies(board);
    let mut sites = Vec::new();
    // An exemption for a part that is not on the board is a typo; the part it
    // meant is then held to the edge rule. Warn, with the close references.
    let references: Vec<&str> = bodies.iter().map(|body| body.reference.as_str()).collect();
    for name in &spec.allow_overhang {
        if !references.contains(&name.as_str()) {
            let message = pcbcraft_domain::names::unknown("footprint", name, &references);
            sites.extend(
                Band::warn("", 0.0).site(-1.0, &[], || format!("allowOverhang: {message}")),
            );
        }
    }
    for body in bodies {
        let is_body = !only_copper.contains(body.reference.as_str());
        if !is_body || spec.allow_overhang.contains(&body.reference) {
            continue;
        }
        for (side, gap) in edge.gaps(&body.outlines, BODY_EDGE_MM) {
            let is_named = spec.rails.iter().any(|rail| rail == side);
            let excuse = if by_hand.contains(body.reference.as_str()) {
                Some("not in the position file")
            } else if is_named && edge.is_on_rail(side, gap.at, BODY_EDGE_MM) {
                Some("rail on that edge")
            } else {
                None
            };
            let band = match excuse {
                Some(_) => Band::warn("", BODY_EDGE_MM),
                None => Band::fail("", BODY_EDGE_MM),
            };
            let site = band.site(gap.mm, &[], || body.edge_text(side, gap, excuse));
            sites.extend(site.map(|site| Site {
                at: Some(gap.at),
                parts: vec![body.reference.clone()],
                body: Some(body.bounds),
                ..site
            }));
        }
    }
    Check::new("body-to-edge", sites)
}

impl Body {
    /// Where the edge is, and which rectangle was measured: a drawing that does
    /// not belong to the body is found by it.
    fn edge_text(&self, side: &str, gap: Gap, excuse: Option<&str>) -> String {
        let place = if gap.mm < 0.0 {
            format!("reaches {:.3} mm past the {side} edge", -gap.mm)
        } else {
            format!("{:.3} mm from the {side} edge", gap.mm)
        };
        let bounds = self.bounds;
        format!(
            "{} {place}{} at {:.2},{:.2}, body {:.2}-{:.2} x {:.2}-{:.2} on {}",
            self.reference,
            excuse.map_or(String::new(), |excuse| format!(" ({excuse})")),
            gap.at.x,
            gap.at.y,
            bounds.x_min,
            bounds.x_max,
            bounds.y_min,
            bounds.y_max,
            self.layer,
        )
    }
}

pub(super) fn body_spacing_line(board: &BoardGeometry) -> Check {
    let bodies = bodies(board);
    let mut sites = Vec::new();
    for (index, body) in bodies.iter().enumerate() {
        for other in bodies.iter().skip(index + 1) {
            // Parts on opposite faces share the plan view but never touch.
            if body.back != other.back || window_gap(body.bounds, other.bounds) > 2.0 {
                continue;
            }
            let both = |site: Site| Site {
                parts: vec![body.reference.clone(), other.reference.clone()],
                ..site
            };
            let mut best = f64::INFINITY;
            for left in &body.outlines {
                for right in &other.outlines {
                    best = best.min(filled_separation(left, right).distance);
                }
            }
            if is_contact(best) {
                let site = Band::fail("", CONTACT).site(0.0, &[], || {
                    format!("{} overlaps {}", body.reference, other.reference)
                });
                sites.extend(site.map(both));
                continue;
            }
            let Some(limit) = package_gap(body.package, other.package) else {
                continue;
            };
            let site = Band::warn("", limit).site(best, &[], || {
                format!(
                    "{} to {} {:.3} mm, recommended {:.2} mm",
                    body.reference, other.reference, best, limit
                )
            });
            sites.extend(site.map(both));
        }
    }
    Check::new("body-spacing", sites)
}

struct Body {
    reference: String,
    /// On the back face: its fab or courtyard drawing is on a `B.` layer.
    back: bool,
    /// The layer it is drawn on.
    layer: String,
    package: Option<Package>,
    outlines: Vec<Outline>,
    bounds: Window,
}

fn bodies(board: &BoardGeometry) -> Vec<Body> {
    let names = footprint_names(&board.footprints);
    body_shapes(board)
        .into_iter()
        .map(|(reference, chosen)| {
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
            Body {
                back: chosen.iter().all(|shape| shape.layer.starts_with("B.")),
                layer: chosen[0].layer.clone(),
                package: names.get(&reference).and_then(|name| package(name)),
                reference,
                outlines,
                bounds,
            }
        })
        .collect()
}

/// What shows the body of each part: the drawings on its fabrication layer, or
/// else its courtyard. Every part here has at least one.
pub(crate) fn body_shapes(board: &BoardGeometry) -> BTreeMap<String, Vec<&Shape>> {
    // Sorted by reference, so the report lists pairs in the same order every run.
    let mut groups: BTreeMap<String, Vec<&Shape>> = BTreeMap::new();
    for shape in &board.shapes {
        let Some(reference) = shape.reference.clone() else {
            continue;
        };
        // A text is as long as its words, whatever the size of the part.
        if shape.text_height_mm.is_some() {
            continue;
        }
        if shape.layer.ends_with(".Fab") || shape.layer.contains("CrtYd") {
            groups.entry(reference).or_default().push(shape);
        }
    }
    for shapes in groups.values_mut() {
        if shapes.iter().any(|shape| shape.layer.ends_with(".Fab")) {
            shapes.retain(|shape| shape.layer.ends_with(".Fab"));
        }
    }
    groups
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
