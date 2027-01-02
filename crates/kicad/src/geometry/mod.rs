//! Read copper, holes, courtyards, and keepouts from a `.kicad_pcb` file.

mod binary;
mod cache;
mod edges;
mod facts;
mod footprints;
mod graphics;
mod items;
mod outline;
mod pads;
mod snags;
mod tracks;
mod zones;

pub use cache::{cache_name, load_cached, load_clearance_rules};
pub use facts::parse_facts;
pub(crate) use footprints::library_footprint;
pub use footprints::parse_footprints;
pub(crate) use graphics::{hidden, stays_upright};
pub use items::{board_items, load_board_items};
pub(crate) use tracks::holds;
pub(crate) use zones::link_of;

use std::collections::HashMap;

use anyhow::{Context, Result};
use pcbcraft_domain::geometry::{
    BoardGeometry, ClearanceClass, ClearanceRules, CustomRule, CustomRules, FootprintName, Minimum,
    Outline, Point, Print, Quantity, Shape, Source, TrackLayout, FILLED_LENGTHS,
};
use serde_json::Value;

use crate::board_text::board_sexp;
use crate::custom_rules::read_custom_rules;
use crate::net::{atom_at, children, head, SExpr};
use crate::own_rules::key_of;
use crate::sexp_util::{
    at_pair, child, child_atom, child_number, descendant_number, is_locked, layer_thickness,
    property, stroke_width, xy_child,
};
use edges::{chain_edge, mark_cutouts, EdgeSeg};
use graphics::{courtyard_loops, graphic, print_of, silk_property, YardSeg};
use outline::Place;

pub fn parse_board(text: &str) -> Result<BoardGeometry> {
    let expr = board_sexp(text)?;
    let copper = copper_layers(&expr);
    let nets = net_table(&expr);
    let mask_expansion = descendant_number(&expr, "pad_to_mask_clearance").unwrap_or(0.0);
    let format = child_number(&expr, "version").unwrap_or(0.0);
    let mut shapes = Vec::new();
    let mut footprints = Vec::new();
    let mut copper_items = Vec::new();
    let mut pours = Vec::new();
    let mut areas = Vec::new();
    let mut prints = Vec::new();
    let mut edge_lines: Vec<EdgeSeg> = Vec::new();
    let holds = tracks::holds(&expr);
    for item in children(&expr).iter().skip(1) {
        let first = shapes.len();
        match head(item) {
            Some("footprint") => {
                footprint(
                    item,
                    &copper,
                    &nets,
                    (mask_expansion, format),
                    &mut shapes,
                    &mut footprints,
                    &mut edge_lines,
                    &mut prints,
                )?;
                let zones = children(item).iter();
                let zones = zones.filter(|own| head(own) == Some("zone"));
                let part = property(item, "Reference");
                let named = zones.filter_map(|zone| zones::named_area(zone, &copper));
                areas.extend(named.map(|area| area.of_part(part.clone())));
            }
            Some("segment") => shapes.extend(tracks::track_segment(item, &nets)?),
            Some("arc") => shapes.extend(tracks::track_arc(item, &nets)?),
            Some("via") => shapes.extend(tracks::via_shapes(item, &copper, &nets)?),
            Some("zone") => {
                shapes.extend(zones::zone_shapes(item, None, &copper, &nets));
                pours.extend(zones::pour(item, &copper, &nets));
                areas.extend(zones::named_area(item, &copper));
            }
            Some(name) if name.starts_with("gr_") => {
                let place = Place::identity();
                graphic(item, place, &nets, &mut shapes, &mut edge_lines, None);
                prints.extend(print_of(item, place, None, first..shapes.len()));
            }
            _ => {}
        }
        copper_items.extend(tracks::copper_item(item, first..shapes.len(), &holds));
    }
    shapes.extend(chain_edge(edge_lines));
    mark_cutouts(&mut shapes);
    let outer_copper_mm = layer_thickness(&expr, "F.Cu").or_else(|| layer_thickness(&expr, "B.Cu"));
    let inner_copper_mm =
        layer_thickness(&expr, "In1.Cu").or_else(|| layer_thickness(&expr, "In2.Cu"));
    Ok(BoardGeometry {
        copper_layers: copper,
        shapes,
        outer_copper_mm,
        inner_copper_mm,
        footprints,
        copper: copper_items,
        pours,
        areas,
        prints,
        windows: Default::default(),
    })
}

/// Segment and arc centerlines, vias, and pad anchors. The copper outline is not enough.
pub fn parse_tracks(text: &str) -> Result<TrackLayout> {
    let expr = board_sexp(text)?;
    let copper = copper_layers(&expr);
    let nets = net_table(&expr);
    let mut pieces = Vec::new();
    let mut vias = Vec::new();
    let mut pads = Vec::new();
    for item in children(&expr).iter().skip(1) {
        match head(item) {
            Some("segment") => pieces.extend(tracks::piece_segment(item, &nets)),
            Some("arc") => pieces.extend(tracks::piece_arc(item, &nets)),
            Some("via") => vias.extend(tracks::via_at(item, &copper, &nets)),
            Some("footprint") => pads.extend(pads::footprint_pads(item, &copper, &nets)),
            _ => {}
        }
    }
    Ok(TrackLayout { pieces, vias, pads })
}

/// The rules of a `.kicad_pro`, and of the `.kicad_dru` beside the board when
/// there is one.
pub fn read_all_rules(project: &str, custom: Option<&str>) -> Result<ClearanceRules> {
    let mut rules = read_clearance_rules(project)?;
    rules.custom.rules = custom.map(read_custom_rules).unwrap_or_default();
    let value: Value = serde_json::from_str(project).context("project file")?;
    if is_ignored(&value, "connection_width") {
        // KiCad does not look then, whatever the custom rules say.
        let is_other = |rule: &CustomRule| rule.limit.name() != Quantity::ConnectionWidth.name();
        rules.custom.rules.retain(is_other);
    }
    Ok(rules)
}

/// Whether the project says that a broken rule does not matter.
fn is_ignored(project: &Value, rule: &str) -> bool {
    severity(project, rule) == Some("ignore")
}

/// `None` leaves it to KiCad, which ignores some rules then.
fn severity<'a>(project: &'a Value, rule: &str) -> Option<&'a str> {
    let severities = project.pointer("/board/design_settings/rule_severities")?;
    severities[rule].as_str()
}

pub fn read_clearance_rules(text: &str) -> Result<ClearanceRules> {
    let value: Value = serde_json::from_str(text).context("project file")?;
    let rules = value
        .pointer("/board/design_settings/rules")
        .context("board design rules are missing")?;
    let min_clearance = rules
        .get(key_of(Minimum::Clearance))
        .and_then(Value::as_f64)
        .context("min_clearance is missing")?;
    let number =
        |key: &str, fallback: f64| rules.get(key).and_then(Value::as_f64).unwrap_or(fallback);
    let least = |minimum, fallback| number(key_of(minimum), fallback);
    let mut classes = Vec::new();
    let mut custom = CustomRules::default();
    if let Some(list) = value
        .pointer("/net_settings/classes")
        .and_then(Value::as_array)
    {
        for class in list {
            let Some(name) = class.get("name").and_then(Value::as_str) else {
                continue;
            };
            let length = |key: &str| class.get(key).and_then(Value::as_f64);
            let filled = FILLED_LENGTHS.iter().filter(|key| length(key).is_some());
            let filled = filled.map(|key| key.to_string()).collect();
            custom.filled.push((name.to_string(), filled));
            classes.push(pcbcraft_domain::geometry::NetClass {
                name: name.to_string(),
                clearance: length("clearance"),
                track_width: length("track_width"),
                via_diameter: length("via_diameter"),
                via_drill: length("via_drill"),
                priority: class.get("priority").and_then(Value::as_i64).unwrap_or(0),
            });
        }
    }
    let mut patterns = Vec::new();
    if let Some(list) = value
        .pointer("/net_settings/netclass_patterns")
        .and_then(Value::as_array)
    {
        for pattern in list {
            let (Some(class_name), Some(text)) = (
                pattern.get("netclass").and_then(Value::as_str),
                pattern.get("pattern").and_then(Value::as_str),
            ) else {
                continue;
            };
            patterns.push(pcbcraft_domain::geometry::NetPattern::new(class_name, text));
        }
    }
    // A net can be assigned to one class (older files) or to a list of them.
    let mut assignments = Vec::new();
    if let Some(map) = value
        .pointer("/net_settings/netclass_assignments")
        .and_then(Value::as_object)
    {
        for (net, classes) in map {
            let names = match classes {
                Value::Array(names) => names.iter().filter_map(Value::as_str).collect(),
                Value::String(name) => vec![name.as_str()],
                _ => Vec::new(),
            };
            assignments.extend(
                names
                    .into_iter()
                    .map(|name| (net.clone(), name.to_string())),
            );
        }
    }
    let ignores = |rule: &str| is_ignored(&value, rule);
    Ok(ClearanceRules {
        min_clearance,
        min_bridges: match ignores("starved_thermal") {
            true => 0,
            false => number("min_resolved_spokes", 2.0) as usize,
        },
        min_connection: match ignores("connection_width") {
            true => 0.0,
            false => least(Minimum::Connection, 0.0),
        },
        no_plated_hole_in_yard: severity(&value, "pth_inside_courtyard") == Some("error"),
        no_plain_hole_in_yard: severity(&value, "npth_inside_courtyard") == Some("error"),
        min_silk_clearance: number("min_silk_clearance", 0.0),
        min_hole_to_hole: least(Minimum::HoleToHole, 0.0),
        min_track_width: least(Minimum::TrackWidth, 0.0),
        min_via_diameter: least(Minimum::ViaDiameter, 0.0),
        min_via_drill: least(Minimum::ViaDrill, 0.0),
        min_via_annular_width: least(Minimum::AnnularWidth, 0.0),
        assignments,
        min_hole_clearance: least(Minimum::HoleClearance, min_clearance),
        min_copper_edge_clearance: least(Minimum::EdgeClearance, min_clearance),
        classes,
        patterns,
        custom,
    })
}

#[allow(clippy::too_many_arguments)]
fn footprint(
    expr: &SExpr,
    copper: &[String],
    nets: &HashMap<String, String>,
    (mask_expansion, format): (f64, f64),
    shapes: &mut Vec<Shape>,
    footprints: &mut Vec<FootprintName>,
    edge_lines: &mut Vec<EdgeSeg>,
    prints: &mut Vec<Print>,
) -> Result<()> {
    let (at, rot) = at_pair(child(expr, "at")).unwrap_or((Point::new(0.0, 0.0), 0.0));
    // A footprint saved on the board already has its flip baked into pad coordinates,
    // so placing it is only a rotation and a move; mirroring again would throw every
    // back-side part across its origin.
    let place = Place { at, rot };
    let reference = property(expr, "Reference");
    let name = atom_at(expr, 1);
    // Mounting holes are often all named `REF**`: their pads are different ones.
    let same = shapes.iter().filter(|shape| shape.source == Source::Pad);
    let same = same.filter(|shape| shape.reference == reference);
    let first_nth = same.map(|pad| pad.pad_nth + 1).max().unwrap_or(0);
    if let (Some(reference), Some(name)) = (&reference, name) {
        footprints.push(FootprintName {
            reference: reference.clone(),
            name: name.to_string(),
            value: property(expr, "Value").unwrap_or_default(),
            at,
            rotation: rot,
            back: child_atom(expr, "layer") == Some("B.Cu"),
            locked: is_locked(expr),
            snags: snags::of(expr, format),
        });
    }
    let mut yard: Vec<YardSeg> = Vec::new();
    let mut numbers: HashMap<&str, u16> = HashMap::new();
    for item in children(expr).iter().skip(1) {
        let first = shapes.len();
        match head(item) {
            Some(kind @ ("fp_line" | "fp_arc"))
                if child_atom(item, "layer").is_some_and(|l| l.contains("CrtYd")) =>
            {
                let mid = if kind == "fp_arc" {
                    let Some(mid) = xy_child(item, "mid") else {
                        continue;
                    };
                    Some(place.map_point(mid))
                } else {
                    None
                };
                if let (Some(start), Some(end)) = (xy_child(item, "start"), xy_child(item, "end")) {
                    yard.push(YardSeg {
                        layer: child_atom(item, "layer").unwrap_or("").to_string(),
                        width: stroke_width(item).unwrap_or(0.0),
                        seg: (place.map_point(start), place.map_point(end), mid),
                    });
                }
            }
            Some("pad") => {
                let mut pad = pads::pad_shapes(
                    item,
                    &place,
                    copper,
                    nets,
                    &reference,
                    name.unwrap_or(""),
                    (mask_expansion, zones::pad_link(expr)),
                )?;
                // One of the pad goes before that of the footprint, and zero
                // is none.
                let own = child_number(item, "clearance").or(child_number(expr, "clearance"));
                let own = own.filter(|own| *own > 0.0);
                let known = numbers.entry(atom_at(item, 1).unwrap_or(""));
                let nth = known.and_modify(|nth| *nth += 1).or_insert(first_nth);
                for shape in &mut pad {
                    shape.pad_nth = *nth;
                    shape.own_clearance_mm = own;
                }
                shapes.extend(pad);
            }
            Some("property") => silk_property(item, place, &reference, shapes),
            Some("zone") => {
                let part = reference.as_deref();
                shapes.extend(zones::zone_shapes(item, part, copper, nets));
            }
            Some(kind) if kind.starts_with("fp_") => {
                graphic(item, place, nets, shapes, edge_lines, reference.as_deref());
            }
            _ => {}
        }
        let part = reference.as_deref();
        prints.extend(print_of(item, place, part, first..shapes.len()));
    }
    courtyard_loops(yard, &reference, shapes);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn make_shape(
    source: Source,
    layer: String,
    reference: Option<String>,
    pad: Option<String>,
    net: Option<String>,
    width: Option<f64>,
    blocks: bool,
    clearance_class: ClearanceClass,
    inset: bool,
    occupied: Outline,
) -> Shape {
    Shape {
        source,
        layer,
        reference,
        pad,
        net,
        width,
        blocks,
        clearance_class,
        clearance_mm: 0.0,
        mask_expansion_mm: 0.0,
        drill_length_mm: None,
        pad_form: None,
        text_height_mm: None,
        relief: None,
        own_clearance_mm: None,
        pad_nth: 0,
        inset,
        inward: false,
        clearance: occupied.clone(),
        occupied,
    }
}

fn copper_layers(expr: &SExpr) -> Vec<String> {
    let Some(layers) = child(expr, "layers") else {
        return Vec::new();
    };
    children(layers)
        .iter()
        .skip(1)
        .filter_map(|item| {
            let name = atom_at(item, 1)?;
            let kind = atom_at(item, 2).unwrap_or("");
            (kind == "signal" || kind == "power" || name.ends_with(".Cu")).then(|| name.to_string())
        })
        .collect()
}

fn net_table(expr: &SExpr) -> HashMap<String, String> {
    let mut nets = HashMap::new();
    for item in children(expr).iter().skip(1) {
        if head(item) == Some("net") {
            if let (Some(id), Some(name)) = (atom_at(item, 1), atom_at(item, 2)) {
                nets.insert(id.to_string(), name.to_string());
            }
        }
    }
    nets
}

/// Copper layers a pad lists; `*.Cu` means all of them.
fn listed_copper(tokens: &[String], copper: &[String]) -> Vec<String> {
    if tokens.iter().any(|token| token == "*.Cu") {
        return copper.to_vec();
    }
    tokens
        .iter()
        .filter(|token| copper.iter().any(|name| name == *token))
        .cloned()
        .collect()
}

/// Every copper layer between the outermost two a via lists.
fn copper_span(tokens: &[String], copper: &[String]) -> Vec<String> {
    if tokens.iter().any(|token| token == "*.Cu") || tokens.is_empty() {
        return copper.to_vec();
    }
    let indexes: Vec<usize> = tokens
        .iter()
        .filter_map(|token| copper.iter().position(|name| name == token))
        .collect();
    match (indexes.iter().min(), indexes.iter().max()) {
        (Some(&min), Some(&max)) => copper[min..=max].to_vec(),
        _ => Vec::new(),
    }
}

fn net_of(expr: &SExpr, nets: &HashMap<String, String>) -> Option<String> {
    let token = atom_at(child(expr, "net")?, 1)?;
    Some(
        nets.get(token)
            .cloned()
            .unwrap_or_else(|| token.to_string()),
    )
}

#[cfg(test)]
mod tests;
