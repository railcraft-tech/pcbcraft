//! Zones: their fills, their rules for filling them, and rule areas.

use std::collections::HashMap;

use pcbcraft_domain::geometry::{
    ClearanceClass, Forbids, IslandRule, NamedArea, PadLink, Pour, Shape, Source,
};

use super::{make_shape, net_of};
use crate::net::{atom_at, children, head, SExpr};
use crate::sexp_util::{child, child_atom, child_number, item_id, layer_tokens, pts_outline};

/// `reference` is the part that a rule area belongs to. It moves with it, while
/// copper is filled anew.
pub(super) fn zone_shapes(
    expr: &SExpr,
    reference: Option<&str>,
    copper: &[String],
    nets: &HashMap<String, String>,
) -> Vec<Shape> {
    let net = net_of(expr, nets);
    let layers = zone_layers(expr, copper);
    let mut shapes = Vec::new();
    if let Some(forbids) = forbidden(expr) {
        if let Some(outline) = pts_outline(child(expr, "polygon").unwrap_or(expr)) {
            for layer in &layers {
                shapes.push(make_shape(
                    Source::Keepout,
                    layer.clone(),
                    reference.map(str::to_string),
                    None,
                    net.clone(),
                    None,
                    forbids.anything(),
                    ClearanceClass::Keepout(forbids),
                    false,
                    outline.clone(),
                ));
            }
        }
    }
    for item in children(expr).iter().skip(1) {
        if head(item) != Some("filled_polygon") {
            continue;
        }
        let Some(outline) = pts_outline(item) else {
            continue;
        };
        let own = child_atom(item, "layer").map(|layer| vec![layer.to_string()]);
        for layer in own.unwrap_or_else(|| layers.clone()) {
            // Zones on silk, mask, or fab layers are drawings, not copper.
            let shape = if layer.ends_with(".Cu") {
                make_shape(
                    Source::Zone,
                    layer,
                    None,
                    None,
                    net.clone(),
                    None,
                    true,
                    ClearanceClass::Copper { net: net.clone() },
                    false,
                    outline.clone(),
                )
            } else {
                make_shape(
                    Source::Graphic,
                    layer,
                    None,
                    None,
                    None,
                    None,
                    false,
                    ClearanceClass::None,
                    false,
                    outline.clone(),
                )
            };
            shapes.push(shape);
        }
    }
    shapes
}

/// A zone or rule area that has a name.
pub(super) fn named_area(expr: &SExpr, copper: &[String]) -> Option<NamedArea> {
    let name = child_atom(expr, "name").filter(|name| !name.is_empty())?;
    let outline = pts_outline(child(expr, "polygon")?)?;
    Some(NamedArea::new(
        name.to_string(),
        zone_layers(expr, copper),
        outline,
    ))
}

/// `(layer …)`, or every entry of `(layers …)` with `*.Cu` and `F&B.Cu` expanded.
pub(super) fn zone_layers(expr: &SExpr, copper: &[String]) -> Vec<String> {
    if let Some(layer) = child_atom(expr, "layer") {
        return vec![layer.to_string()];
    }
    let mut layers: Vec<String> = Vec::new();
    for token in layer_tokens(expr) {
        let expanded = match token.as_str() {
            "*.Cu" => copper.to_vec(),
            "F&B.Cu" => vec!["F.Cu".to_string(), "B.Cu".to_string()],
            _ => vec![token],
        };
        for layer in expanded {
            if !layers.contains(&layer) {
                layers.push(layer);
            }
        }
    }
    if layers.is_empty() {
        layers.push("F.Cu".to_string());
    }
    layers
}

/// What `(zone_connect …)` of a pad or a footprint says instead of the zone.
pub(super) fn pad_link(expr: &SExpr) -> Option<PadLink> {
    link_of(child_atom(expr, "zone_connect")?)
}

/// A way to connect pads by the number that the file has for it.
pub(crate) fn link_of(number: &str) -> Option<PadLink> {
    Some(match number {
        "0" => PadLink::None,
        "1" => PadLink::Thermal,
        "2" => PadLink::Solid,
        "3" => PadLink::ThermalThrough,
        _ => return None,
    })
}

/// `None` for an ordinary zone.
fn forbidden(expr: &SExpr) -> Option<Forbids> {
    let keepout = child(expr, "keepout")?;
    let not_allowed = |what: &str| child_atom(keepout, what) == Some("not_allowed");
    Some(Forbids {
        tracks: not_allowed("tracks"),
        vias: not_allowed("vias"),
        pads: not_allowed("pads"),
        pours: not_allowed("copperpour"),
        parts: not_allowed("footprints"),
    })
}

/// A copper zone with its rules, by KiCad's defaults where the file has none.
/// `None` for a rule area, a drawing on another layer, and a teardrop, which
/// is not poured but shaped.
pub(super) fn pour(
    expr: &SExpr,
    copper: &[String],
    nets: &HashMap<String, String>,
) -> Option<Pour> {
    let teardrop = child(expr, "attr").and_then(|attr| child(attr, "teardrop"));
    if child(expr, "keepout").is_some() || teardrop.is_some() {
        return None;
    }
    let mut layers = zone_layers(expr, copper);
    layers.retain(|layer| copper.contains(layer));
    let mut polygons = children(expr)
        .iter()
        .filter(|item| head(item) == Some("polygon"))
        .filter_map(pts_outline);
    let outline = polygons.next().filter(|_| !layers.is_empty())?;
    let pads = child(expr, "connect_pads");
    let fill = child(expr, "fill");
    let in_fill = |name: &str| fill.and_then(|fill| child_number(fill, name));
    Some(Pour {
        id: item_id(expr).unwrap_or_default().into(),
        name: child_atom(expr, "name").unwrap_or_default().into(),
        net: net_of(expr, nets).filter(|net| !net.is_empty()),
        layers,
        outline,
        holes: polygons.collect(),
        priority: child_number(expr, "priority").unwrap_or(0.0) as u32,
        gap_mm: pads
            .and_then(|pads| child_number(pads, "clearance"))
            .unwrap_or(0.5),
        min_width_mm: child_number(expr, "min_thickness").unwrap_or(0.25),
        pads: match pads.and_then(|pads| atom_at(pads, 1)) {
            Some("yes") => PadLink::Solid,
            Some("no") => PadLink::None,
            Some("thru_hole_only") => PadLink::ThermalThrough,
            _ => PadLink::Thermal,
        },
        thermal_gap_mm: in_fill("thermal_gap").unwrap_or(0.5),
        bridge_mm: in_fill("thermal_bridge_width").unwrap_or(0.5),
        islands: match in_fill("island_removal_mode") {
            Some(1.0) => IslandRule::Keep,
            Some(2.0) => IslandRule::RemoveBelow(in_fill("island_area_min").unwrap_or(0.0)),
            _ => IslandRule::Remove,
        },
    })
}
