//! Zone fills and rule-area keepouts.

use std::collections::HashMap;

use pcbcraft_domain::geometry::{ClearanceClass, Shape, Source};

use super::{make_shape, net_of};
use crate::net::{atom_at, children, head, SExpr};
use crate::sexp_util::{child, child_atom, layer_tokens, pts_outline};

pub(super) fn zone_shapes(
    expr: &SExpr,
    copper: &[String],
    nets: &HashMap<String, String>,
) -> Vec<Shape> {
    let net = net_of(expr, nets);
    let layers = zone_layers(expr, copper);
    let mut shapes = Vec::new();
    if let Some(blocks) = keepout_blocks(expr) {
        if let Some(outline) = pts_outline(child(expr, "polygon").unwrap_or(expr)) {
            for layer in &layers {
                shapes.push(make_shape(
                    Source::Keepout,
                    layer.clone(),
                    None,
                    None,
                    net.clone(),
                    None,
                    blocks,
                    ClearanceClass::None,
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

/// None for an ordinary zone; for a keepout, whether anything is `not_allowed`.
fn keepout_blocks(expr: &SExpr) -> Option<bool> {
    let keepout = child(expr, "keepout")?;
    Some(
        children(keepout)
            .iter()
            .skip(1)
            .any(|item| atom_at(item, 1) == Some("not_allowed")),
    )
}
