//! Track segments, arc tracks, and vias.

use std::collections::HashMap;
use std::ops::Range;

use anyhow::{Context, Result};
use pcbcraft_domain::geometry::{
    stadium, ClearanceClass, CopperItem, Hold, Outline, PieceKind, Shape, Source, TrackPiece, ViaAt,
};

use super::outline::arc_copper;
use super::{copper_span, make_shape, net_of};
use crate::net::{atom_at, children, head, SExpr};
use crate::sexp_util::{
    child, child_atom, child_number, is_locked, item_id, layer_tokens, xy_child,
};

/// What keeps an item in its place although it is not locked, by its id.
pub(super) fn holds(board: &SExpr) -> HashMap<&str, Hold> {
    let mut holds = HashMap::new();
    for item in children(board) {
        let hold = match head(item) {
            Some("group") => Hold::Grouped,
            Some("generated") => Hold::Tuned,
            _ => continue,
        };
        let members = child(item, "members").into_iter();
        let ids = members.flat_map(|list| (1..).map_while(|index| atom_at(list, index)));
        for id in ids {
            // A group can hold the pattern, which then holds its own tracks.
            let known = holds.entry(id).or_insert(hold);
            if hold == Hold::Tuned {
                *known = hold;
            }
        }
    }
    holds
}

/// A track, an arc, or a via whose shapes are at `shapes`. `None` for
/// everything else, and for one without an id.
pub(super) fn copper_item(
    expr: &SExpr,
    shapes: Range<usize>,
    holds: &HashMap<&str, Hold>,
) -> Option<CopperItem> {
    let (ends, length_mm) = match head(expr)? {
        "segment" | "arc" => {
            let nets = HashMap::new();
            let piece = piece_segment(expr, &nets).filter(|_| head(expr) == Some("segment"));
            let piece = piece.or_else(|| piece_arc(expr, &nets))?;
            let (PieceKind::Segment { start, end } | PieceKind::Arc { start, end, .. }) =
                piece.kind;
            ([start, end], piece.length())
        }
        "via" => ([xy_child(expr, "at")?; 2], 0.0),
        _ => return None,
    };
    let id = item_id(expr)?;
    let locked = is_locked(expr).then_some(Hold::Locked);
    (!shapes.is_empty()).then(|| CopperItem {
        id: id.to_string(),
        shapes,
        ends,
        length_mm,
        // Unlocking does not take it out of a group.
        hold: holds.get(id).copied().or(locked),
    })
}

pub(super) fn piece_segment(expr: &SExpr, nets: &HashMap<String, String>) -> Option<TrackPiece> {
    let start = xy_child(expr, "start")?;
    let end = xy_child(expr, "end")?;
    Some(TrackPiece {
        net: net_of(expr, nets).unwrap_or_default(),
        layer: track_layer(expr),
        width: child_number(expr, "width").unwrap_or(0.0),
        kind: PieceKind::Segment { start, end },
    })
}

pub(super) fn piece_arc(expr: &SExpr, nets: &HashMap<String, String>) -> Option<TrackPiece> {
    let start = xy_child(expr, "start")?;
    let mid = xy_child(expr, "mid")?;
    let end = xy_child(expr, "end")?;
    Some(TrackPiece {
        net: net_of(expr, nets).unwrap_or_default(),
        layer: track_layer(expr),
        width: child_number(expr, "width").unwrap_or(0.0),
        kind: PieceKind::Arc { start, mid, end },
    })
}

pub(super) fn via_at(
    expr: &SExpr,
    copper: &[String],
    nets: &HashMap<String, String>,
) -> Option<ViaAt> {
    let at = xy_child(expr, "at")?;
    let layers = copper_span(&layer_tokens(expr), copper);
    if layers.is_empty() {
        return None;
    }
    Some(ViaAt {
        net: net_of(expr, nets).unwrap_or_default(),
        at,
        layers,
        size: child_number(expr, "size").unwrap_or(0.0),
    })
}

pub(super) fn via_shapes(
    expr: &SExpr,
    copper: &[String],
    nets: &HashMap<String, String>,
) -> Result<Vec<Shape>> {
    let at = xy_child(expr, "at").context("via position")?;
    let size = child_number(expr, "size").unwrap_or(0.0);
    let drill = child_number(expr, "drill").unwrap_or(0.0);
    let net = net_of(expr, nets);
    let mut shapes = Vec::new();
    let disk = Outline::Circle {
        center: at,
        radius: size / 2.0,
    };
    for layer in copper_span(&layer_tokens(expr), copper) {
        shapes.push(make_shape(
            Source::Via,
            layer,
            None,
            None,
            net.clone(),
            Some(size),
            true,
            ClearanceClass::Copper { net: net.clone() },
            false,
            disk.clone(),
        ));
    }
    if drill > 0.0 {
        let mut hole = make_shape(
            Source::Hole,
            "drill".to_string(),
            None,
            None,
            net,
            Some(drill),
            true,
            ClearanceClass::Hole,
            false,
            Outline::Circle {
                center: at,
                radius: drill / 2.0,
            },
        );
        hole.drill_length_mm = Some(drill);
        shapes.push(hole);
    }
    Ok(shapes)
}

pub(super) fn track_segment(expr: &SExpr, nets: &HashMap<String, String>) -> Result<Vec<Shape>> {
    let start = xy_child(expr, "start").context("track start")?;
    let end = xy_child(expr, "end").context("track end")?;
    let width = child_number(expr, "width").unwrap_or(0.0);
    Ok(vec![track_shape(
        expr,
        nets,
        width,
        stadium(start, end, width),
    )])
}

pub(super) fn track_arc(expr: &SExpr, nets: &HashMap<String, String>) -> Result<Vec<Shape>> {
    let start = xy_child(expr, "start").context("arc start")?;
    let mid = xy_child(expr, "mid").context("arc mid")?;
    let end = xy_child(expr, "end").context("arc end")?;
    let width = child_number(expr, "width").unwrap_or(0.0);
    let outline = arc_copper(start, mid, end, width).unwrap_or_else(|| stadium(start, end, width));
    Ok(vec![track_shape(expr, nets, width, outline)])
}

fn track_shape(
    expr: &SExpr,
    nets: &HashMap<String, String>,
    width: f64,
    outline: Outline,
) -> Shape {
    let net = net_of(expr, nets);
    make_shape(
        Source::Track,
        track_layer(expr),
        None,
        None,
        net.clone(),
        Some(width),
        true,
        ClearanceClass::Copper { net },
        false,
        outline,
    )
}

fn track_layer(expr: &SExpr) -> String {
    child_atom(expr, "layer").unwrap_or("F.Cu").to_string()
}
