//! Distance between two footprints, and what sits around each of them.
//!
//! A symbol's edge is its courtyard. A footprint without one falls back to the
//! bounding box of the shapes that occupy space, so silk and fab drawings never
//! grow it. "Centre" is the middle of that measured outline: board files keep no
//! footprint origin, so there is nothing else it could mean.

use std::collections::BTreeMap;
use std::fmt::Write;

use pcbcraft_domain::geometry::{
    boundary_gap, distance, filled_separation, layer_face, occupied_window, outline_window,
    overlap_depth, rectangle, symbol_face, window_gap, BoardGeometry, Face, GeometryError, Outline,
    PadForm, Point, Separation, Shape, Source, Window,
};
use serde_json::{json, Map, Value};

use super::dump::{round_mm, symbol_view};

/// Gap at or below this counts as contact, as in the JLCPCB checks.
const CONTACT: f64 = 0.005;

#[derive(Debug, Clone, Copy)]
pub struct DistanceOptions {
    /// Radius around each symbol whose objects are listed.
    pub neighbours_mm: f64,
    /// List tracks, vias, pours, and free holes too. Without it the list holds
    /// footprints, keepouts, and the board edge: what decides where a part fits.
    pub all_objects: bool,
}

impl Default for DistanceOptions {
    fn default() -> Self {
        Self {
            neighbours_mm: 2.0,
            all_objects: false,
        }
    }
}

/// Which outline of a footprint was measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutlineSource {
    Courtyard,
    Bbox,
}

impl OutlineSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Courtyard => "courtyard",
            Self::Bbox => "bbox",
        }
    }
}

/// Board side an object occupies. `Both` is copper or a hole reaching both
/// faces. `Inner` is inner copper, which belongs to neither face.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Front,
    Back,
    Both,
    Inner,
}

impl Side {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::Back => "back",
            Self::Both => "both",
            Self::Inner => "inner",
        }
    }

    fn of_face(face: Face) -> Self {
        match face {
            Face::Front => Self::Front,
            Face::Back => Self::Back,
        }
    }
}

/// One object near a symbol. Objects are not shapes: a footprint, a zone net on
/// one layer, a via with its drill, and the board edge are each one entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Neighbour {
    pub name: String,
    pub source: Source,
    pub layer: String,
    pub side: Side,
    pub reference: Option<String>,
    pub pad: Option<String>,
    pub net: Option<String>,
    /// Zero when the object overlaps the symbol.
    pub gap_mm: f64,
    /// Midpoint of the gap, as the separation engine reports it.
    pub at: Point,
    pub overlapping: bool,
    /// The other symbol of the queried pair.
    pub pair_member: bool,
}

/// Neighbours by the face they are on, relative to the symbol's own face.
/// `both_sides` holds what reaches both faces: vias, drills, through-hole
/// parts, and the board edge.
#[derive(Debug, Clone, Default)]
pub struct SymbolNeighbours {
    pub same_side: Vec<Neighbour>,
    pub opposite_side: Vec<Neighbour>,
    pub both_sides: Vec<Neighbour>,
    pub inner: Vec<Neighbour>,
}

/// One side of the query: the outline that was measured and what surrounds it.
#[derive(Debug, Clone)]
pub struct SymbolDistance {
    pub reference: String,
    pub outline_source: OutlineSource,
    /// What `symbol_face` says. Decides same side from opposite side.
    pub face: Face,
    /// `Both` for a part with copper on each face.
    pub side: Side,
    pub window: Window,
    pub center: Point,
    pub outlines: Vec<Outline>,
    pub neighbours: SymbolNeighbours,
}

#[derive(Debug, Clone)]
pub struct DistanceReport {
    pub first: SymbolDistance,
    pub second: SymbolDistance,
    pub edge_gap_mm: f64,
    pub edge_at: Point,
    pub overlapping: bool,
    /// How far one symbol must move to stop overlapping. Zero unless overlapping.
    pub overlap_mm: f64,
    pub center_gap_mm: f64,
    /// Signed, from the first symbol to the second. Y grows downward.
    pub center_dx: f64,
    pub center_dy: f64,
    pub neighbours_mm: f64,
    /// Whether the board has inner copper at all, so the renderer can drop the
    /// inner group on a two-layer board.
    pub has_inner_layers: bool,
}

pub fn distance_between(
    board: &BoardGeometry,
    first: &str,
    second: &str,
    options: DistanceOptions,
) -> Result<DistanceReport, GeometryError> {
    if !options.neighbours_mm.is_finite() || options.neighbours_mm < 0.0 {
        return Err(GeometryError::BadLength(options.neighbours_mm.to_string()));
    }
    let left = measured(board, first)?;
    let right = measured(board, second)?;

    let mut best = Separation {
        distance: f64::MAX,
        at: left.center,
    };
    for a in &left.outlines {
        for b in &right.outlines {
            let found = filled_separation(a, b);
            if found.distance < best.distance {
                best = found;
            }
        }
    }
    let overlapping = best.distance <= CONTACT;
    let (edge_gap_mm, edge_at, overlap_mm) = if overlapping {
        // Under containment filled_separation reports the middle of the inner
        // outline, so take the touching point from the boundaries and the
        // depth from the axes.
        let mut touch = Separation {
            distance: f64::MAX,
            at: left.center,
        };
        let mut depth: f64 = 0.0;
        for a in &left.outlines {
            for b in &right.outlines {
                let found = boundary_gap(a, b);
                if found.distance < touch.distance {
                    touch = found;
                }
                depth = depth.max(overlap_depth(a, b));
            }
        }
        (0.0, touch.at, depth)
    } else {
        (best.distance, best.at, 0.0)
    };

    let center_dx = right.center.x - left.center.x;
    let center_dy = right.center.y - left.center.y;
    let center_gap_mm = distance(left.center, right.center);
    let has_inner_layers = board.copper_layers.len() > 2;

    let faces = faces_by_reference(board);
    let first_neighbours = neighbours(board, &left, second, &options, &faces);
    let second_neighbours = neighbours(board, &right, first, &options, &faces);

    Ok(DistanceReport {
        first: left.into_symbol(first_neighbours),
        second: right.into_symbol(second_neighbours),
        edge_gap_mm,
        edge_at,
        overlapping,
        overlap_mm,
        center_gap_mm,
        center_dx,
        center_dy,
        neighbours_mm: options.neighbours_mm,
        has_inner_layers,
    })
}

/// A symbol's measured body, before its neighbours are known.
struct Body {
    reference: String,
    outline_source: OutlineSource,
    face: Face,
    side: Side,
    window: Window,
    center: Point,
    outlines: Vec<Outline>,
}

impl Body {
    fn into_symbol(self, neighbours: SymbolNeighbours) -> SymbolDistance {
        SymbolDistance {
            reference: self.reference,
            outline_source: self.outline_source,
            face: self.face,
            side: self.side,
            window: self.window,
            center: self.center,
            outlines: self.outlines,
            neighbours,
        }
    }
}

fn measured(board: &BoardGeometry, reference: &str) -> Result<Body, GeometryError> {
    let (_, mut shapes) = symbol_view(board, reference)?;
    shapes.retain(|shape| shape.source != Source::Keepout);
    let face = symbol_face(&shapes);
    let side = shapes
        .iter()
        .filter(|shape| shape.blocks)
        .map(|shape| shape_side(shape))
        .reduce(merge_side)
        .unwrap_or_else(|| Side::of_face(face));

    let yard: Vec<&Shape> = shapes
        .iter()
        .copied()
        .filter(|shape| shape.source == Source::Courtyard)
        .collect();

    let (outline_source, outlines, window) = if !yard.is_empty() {
        let window = occupied_window(&yard).ok_or_else(|| board.no_symbol(reference))?;
        let outlines = yard.iter().map(|shape| shape.occupied.clone()).collect();
        (OutlineSource::Courtyard, outlines, window)
    } else {
        // Only shapes that occupy space; silk, fab and text never grow the box.
        let body: Vec<&Shape> = shapes
            .iter()
            .copied()
            .filter(|shape| shape.blocks)
            .collect();
        let pool = if body.is_empty() { &shapes } else { &body };
        let window = occupied_window(pool).ok_or_else(|| board.no_symbol(reference))?;
        let outlines = vec![rectangle(window.center(), window.width(), window.height())];
        (OutlineSource::Bbox, outlines, window)
    };

    Ok(Body {
        reference: reference.to_string(),
        outline_source,
        face,
        side,
        center: window.center(),
        window,
        outlines,
    })
}

fn shape_side(shape: &Shape) -> Side {
    match layer_face(&shape.layer) {
        Some(Face::Front) => Side::Front,
        Some(Face::Back) => Side::Back,
        None if shape.source == Source::Edge
            || shape.source == Source::Hole
            || shape.source == Source::Via
            || shape.layer == "drill" =>
        {
            Side::Both
        }
        None => Side::Inner,
    }
}

fn merge_side(a: Side, b: Side) -> Side {
    match (a, b) {
        _ if a == b => a,
        (Side::Both, _) | (_, Side::Both) => Side::Both,
        // Inner copper yields to a real face: the object is on that face too.
        (Side::Inner, other) | (other, Side::Inner) => other,
        _ => Side::Both,
    }
}

/// A through-hole pad reaches both faces even when its shape names one layer.
fn pad_reaches_both(shape: &Shape) -> bool {
    matches!(
        shape.pad_form,
        Some(PadForm::Through) | Some(PadForm::NonPlated)
    )
}

/// Identity of one object, so many shapes collapse to one neighbour entry.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Footprint(String),
    Zone(String, String),
    Track(String, String),
    /// Nanometre centre, so a via's per-layer disks and its drill agree.
    Via(i64, i64),
    Edge,
    Keepout(String, usize),
    Loose(String, usize),
}

fn nanometres(value: f64) -> i64 {
    (value * 1_000_000.0).round() as i64
}

/// The part that a shape is a piece of. A rule area only belongs to one.
fn part_of(shape: &Shape) -> Option<&String> {
    let part = shape.reference.as_ref();
    part.filter(|_| shape.source != Source::Keepout)
}

fn object_key(shape: &Shape, index: usize) -> Key {
    if let Some(reference) = part_of(shape) {
        return Key::Footprint(reference.clone());
    }
    let net = shape.net.clone().unwrap_or_default();
    match shape.source {
        Source::Zone => Key::Zone(net, shape.layer.clone()),
        Source::Track => Key::Track(net, shape.layer.clone()),
        Source::Via | Source::Hole => {
            let at = outline_window(&shape.occupied).center();
            Key::Via(nanometres(at.x), nanometres(at.y))
        }
        Source::Edge => Key::Edge,
        Source::Keepout => Key::Keepout(shape.layer.clone(), index),
        _ => Key::Loose(shape.layer.clone(), index),
    }
}

fn label(shape: &Shape, key: &Key) -> String {
    match key {
        Key::Footprint(reference) => reference.clone(),
        Key::Edge => "board edge".into(),
        Key::Keepout(..) => match &shape.reference {
            Some(part) => format!("keepout of {part}"),
            None => "keepout".into(),
        },
        _ => match shape.net.as_deref() {
            Some(net) if !net.is_empty() => net.to_string(),
            _ => "(no net)".into(),
        },
    }
}

/// Order the approved report uses: kind first, then the closest of that kind.
fn kind_rank(source: Source) -> u8 {
    match source {
        Source::Courtyard | Source::Pad | Source::Hole | Source::Graphic => 0,
        Source::Zone => 1,
        Source::Track => 2,
        Source::Via => 3,
        Source::Keepout => 4,
        Source::Edge => 5,
    }
}

/// A closed board outline, and any inward clearance, contains the symbol, so
/// `filled_separation` would call it zero away. Measure those from the boundary.
fn shape_gap(outlines: &[Outline], shape: &Shape) -> Separation {
    let from_boundary = shape.inward || shape.inset || shape.source == Source::Edge;
    let mut best = Separation {
        distance: f64::MAX,
        at: Point::new(0.0, 0.0),
    };
    for outline in outlines {
        let found = if from_boundary {
            boundary_gap(outline, &shape.occupied)
        } else {
            filled_separation(outline, &shape.occupied)
        };
        if found.distance < best.distance {
            best = found;
        }
    }
    best
}

/// Mounted face of every footprint, in one pass over the shapes. Asking
/// `symbol_view` per entry would rescan the whole board for each neighbour.
fn faces_by_reference(board: &BoardGeometry) -> BTreeMap<&str, Face> {
    let mut grouped: BTreeMap<&str, Vec<&Shape>> = BTreeMap::new();
    for shape in &board.shapes {
        if let Some(reference) = shape.reference.as_deref() {
            grouped.entry(reference).or_default().push(shape);
        }
    }
    grouped
        .into_iter()
        .map(|(reference, shapes)| (reference, symbol_face(&shapes)))
        .collect()
}

fn neighbours(
    board: &BoardGeometry,
    me: &Body,
    other: &str,
    options: &DistanceOptions,
    faces: &BTreeMap<&str, Face>,
) -> SymbolNeighbours {
    let radius = options.neighbours_mm;
    let search = me.window.grown(radius);
    let mut found: BTreeMap<Key, Neighbour> = BTreeMap::new();

    for (index, shape) in board.shapes.iter().enumerate() {
        if !shape.blocks {
            continue;
        }
        if shape.reference.as_deref() == Some(me.reference.as_str()) {
            continue;
        }
        let placement =
            shape.reference.is_some() || matches!(shape.source, Source::Edge | Source::Keepout);
        if !options.all_objects && !placement {
            continue;
        }
        // Cheap box test first; the exact separation is the expensive part.
        // A containing shape fails that test by definition, so it skips it.
        let contains_me = shape.inward || shape.inset || shape.source == Source::Edge;
        if !contains_me && window_gap(search, board.shape_window(index).occupied) > 0.0 {
            continue;
        }
        let separation = shape_gap(&me.outlines, shape);
        if !separation.distance.is_finite() || separation.distance > radius + 1e-6 {
            continue;
        }
        let key = object_key(shape, index);
        let mut side = shape_side(shape);
        if shape.source == Source::Pad && pad_reaches_both(shape) {
            side = Side::Both;
        }
        let entry = Neighbour {
            name: label(shape, &key),
            source: shape.source,
            layer: shape.layer.clone(),
            side,
            reference: part_of(shape).cloned(),
            pad: shape.pad.clone(),
            net: shape.net.clone(),
            gap_mm: round_mm(separation.distance.max(0.0)),
            at: separation.at,
            overlapping: separation.distance <= CONTACT,
            pair_member: part_of(shape).is_some_and(|part| part == other),
        };
        found
            .entry(key)
            .and_modify(|kept| {
                // Every shape of an object contributes its side, so a
                // through-hole part reads "both" even when one pad is closest.
                kept.side = merge_side(kept.side, entry.side);
                if entry.gap_mm < kept.gap_mm {
                    let side = kept.side;
                    *kept = entry.clone();
                    kept.side = side;
                }
            })
            .or_insert(entry);
    }

    // A footprint is named on the face it is mounted, not on its closest layer.
    let mut entries: Vec<Neighbour> = found.into_values().collect();
    for entry in &mut entries {
        if let Some(face) = entry
            .reference
            .as_deref()
            .and_then(|reference| faces.get(reference))
        {
            if entry.side != Side::Both {
                entry.side = Side::of_face(*face);
            }
        }
        if entry.source == Source::Edge {
            entry.side = Side::Both;
        }
    }
    entries.sort_by(|a, b| {
        kind_rank(a.source)
            .cmp(&kind_rank(b.source))
            .then(a.gap_mm.total_cmp(&b.gap_mm))
            .then(a.name.cmp(&b.name))
    });

    let opposite = match me.face {
        Face::Front => Face::Back,
        Face::Back => Face::Front,
    };
    let on = |side: Side| -> Vec<Neighbour> {
        entries.iter().filter(|n| n.side == side).cloned().collect()
    };
    SymbolNeighbours {
        same_side: on(Side::of_face(me.face)),
        opposite_side: on(Side::of_face(opposite)),
        both_sides: on(Side::Both),
        inner: on(Side::Inner),
    }
}

fn face_str(face: Face) -> &'static str {
    match face {
        Face::Front => "front",
        Face::Back => "back",
    }
}

pub fn distance_json(report: &DistanceReport) -> Value {
    let mut root = Map::new();
    root.insert("unit".into(), json!("mm"));
    root.insert("a".into(), symbol_json(&report.first));
    root.insert("b".into(), symbol_json(&report.second));
    root.insert("edgeToEdgeMm".into(), json!(round_mm(report.edge_gap_mm)));
    root.insert("edgeAt".into(), point_json(report.edge_at));
    root.insert("overlapping".into(), json!(report.overlapping));
    root.insert(
        "overlapMm".into(),
        if report.overlapping {
            json!(round_mm(report.overlap_mm))
        } else {
            Value::Null
        },
    );
    root.insert(
        "centreToCentreMm".into(),
        json!(round_mm(report.center_gap_mm)),
    );
    root.insert("dxMm".into(), json!(round_mm(report.center_dx)));
    root.insert("dyMm".into(), json!(round_mm(report.center_dy)));
    root.insert(
        "neighboursDistMm".into(),
        json!(round_mm(report.neighbours_mm)),
    );
    let mut neighbours = Map::new();
    neighbours.insert(
        report.first.reference.clone(),
        neighbours_json(&report.first.neighbours),
    );
    neighbours.insert(
        report.second.reference.clone(),
        neighbours_json(&report.second.neighbours),
    );
    root.insert("neighbours".into(), Value::Object(neighbours));
    Value::Object(root)
}

fn symbol_json(symbol: &SymbolDistance) -> Value {
    json!({
        "ref": symbol.reference,
        "face": face_str(symbol.face),
        "side": symbol.side.as_str(),
        "outline": symbol.outline_source.as_str(),
        "window": {
            "xMin": round_mm(symbol.window.x_min),
            "xMax": round_mm(symbol.window.x_max),
            "yMin": round_mm(symbol.window.y_min),
            "yMax": round_mm(symbol.window.y_max),
        },
        "centre": point_json(symbol.center),
    })
}

fn neighbours_json(neighbours: &SymbolNeighbours) -> Value {
    json!({
        "sameSide": group_json(&neighbours.same_side),
        "oppositeSide": group_json(&neighbours.opposite_side),
        "bothSides": group_json(&neighbours.both_sides),
        "innerLayers": group_json(&neighbours.inner),
    })
}

fn group_json(entries: &[Neighbour]) -> Value {
    Value::Array(entries.iter().map(neighbour_json).collect())
}

fn neighbour_json(entry: &Neighbour) -> Value {
    let mut object = Map::new();
    object.insert("name".into(), json!(entry.name));
    object.insert("source".into(), json!(entry.source.as_str()));
    object.insert("layer".into(), json!(entry.layer));
    object.insert("side".into(), json!(entry.side.as_str()));
    if let Some(reference) = &entry.reference {
        object.insert("ref".into(), json!(reference));
    }
    if let Some(pad) = &entry.pad {
        object.insert("pad".into(), json!(pad));
    }
    if let Some(net) = &entry.net {
        object.insert("net".into(), json!(net));
    }
    object.insert("gapMm".into(), json!(round_mm(entry.gap_mm)));
    object.insert("at".into(), point_json(entry.at));
    object.insert("overlapping".into(), json!(entry.overlapping));
    object.insert("pairMember".into(), json!(entry.pair_member));
    Value::Object(object)
}

fn point_json(point: Point) -> Value {
    json!({ "x": round_mm(point.x), "y": round_mm(point.y) })
}

/// Rounded to the two decimals the report prints, so a value a hair below zero
/// never shows up as `-0.00`.
fn shown(value: f64) -> f64 {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

/// `board` is the file name printed in the header, for example `board.kicad_pcb`.
pub fn render_distance(report: &DistanceReport, board: &str) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} <-> {}   {}",
        report.first.reference, report.second.reference, board
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "Distance");
    if report.overlapping {
        let _ = writeln!(
            out,
            "  {:<16} {:>7.2} mm   overlapping by {:.2} mm   at {:.2}, {:.2}",
            "edge-to-edge",
            0.0,
            shown(report.overlap_mm),
            shown(report.edge_at.x),
            shown(report.edge_at.y)
        );
    } else {
        let _ = writeln!(
            out,
            "  {:<16} {:>7.2} mm   at {:.2}, {:.2}",
            "edge-to-edge",
            shown(report.edge_gap_mm),
            shown(report.edge_at.x),
            shown(report.edge_at.y)
        );
    }
    let _ = writeln!(
        out,
        "  {:<16} {:>7.2} mm   dx {:.2}  dy {:.2}",
        "centre-centre",
        shown(report.center_gap_mm),
        shown(report.center_dx),
        shown(report.center_dy)
    );
    let _ = writeln!(
        out,
        "  {:<16} {} / {}",
        "outline",
        report.first.outline_source.as_str(),
        report.second.outline_source.as_str()
    );
    let _ = writeln!(
        out,
        "  {:<16} {} {}, {} {}",
        "side",
        report.first.reference,
        face_str(report.first.face),
        report.second.reference,
        face_str(report.second.face)
    );
    if report.first.outline_source != report.second.outline_source {
        let _ = writeln!(
            out,
            "  note             one symbol is measured by its courtyard and the other by its\n\
             \x20                  bounding box, so the gap mixes two notions of edge."
        );
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Neighbours within {:.2} mm",
        shown(report.neighbours_mm)
    );

    let width = [&report.first, &report.second]
        .iter()
        .flat_map(|symbol| {
            [
                &symbol.neighbours.same_side,
                &symbol.neighbours.opposite_side,
                &symbol.neighbours.both_sides,
                &symbol.neighbours.inner,
            ]
        })
        .flatten()
        .map(|entry| entry.name.chars().count())
        .max()
        .unwrap_or(0)
        .max(8)
        + 2;

    for symbol in [&report.first, &report.second] {
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "{}  {}  {} {:.2}-{:.2} x {:.2}-{:.2}",
            symbol.reference,
            face_str(symbol.face),
            symbol.outline_source.as_str(),
            shown(symbol.window.x_min),
            shown(symbol.window.x_max),
            shown(symbol.window.y_min),
            shown(symbol.window.y_max)
        );
        write_group(&mut out, "same side", &symbol.neighbours.same_side, width);
        write_group(
            &mut out,
            "opposite side",
            &symbol.neighbours.opposite_side,
            width,
        );
        write_group(&mut out, "both sides", &symbol.neighbours.both_sides, width);
        if report.has_inner_layers {
            write_group(&mut out, "inner layers", &symbol.neighbours.inner, width);
        }
    }
    out
}

fn write_group(out: &mut String, title: &str, entries: &[Neighbour], width: usize) {
    let _ = writeln!(out, "  {title}");
    if entries.is_empty() {
        let _ = writeln!(out, "    (none)");
        return;
    }
    for entry in entries {
        let kind = source_label(entry);
        let pair = if entry.pair_member { "  (pair)" } else { "" };
        let _ = writeln!(
            out,
            "    {:<width$}{:>5.2} mm  {:<12} at {:.2}, {:.2}{}",
            entry.name,
            shown(entry.gap_mm),
            kind,
            shown(entry.at.x),
            shown(entry.at.y),
            pair,
            width = width
        );
    }
}

/// Zones and tracks name their layer, since one net can run on several.
fn source_label(entry: &Neighbour) -> String {
    match entry.source {
        Source::Zone | Source::Track => format!("{} {}", entry.source.as_str(), entry.layer),
        other => other.as_str().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::geometry::{
        apply_clearance, polygon, rectangle, stadium, ClearanceClass, ClearanceRules, NetClass,
    };

    /// One shape with everything that does not matter left at its quiet value.
    #[allow(clippy::too_many_arguments)]
    fn shape(
        source: Source,
        layer: &str,
        reference: Option<&str>,
        net: Option<&str>,
        blocks: bool,
        occupied: Outline,
    ) -> Shape {
        Shape {
            source,
            layer: layer.into(),
            reference: reference.map(str::to_string),
            pad: None,
            net: net.map(str::to_string),
            width: None,
            blocks,
            clearance_class: ClearanceClass::None,
            clearance_mm: 0.0,
            mask_expansion_mm: 0.0,
            drill_length_mm: None,
            pad_form: None,
            text_height_mm: None,
            relief: None,
            own_clearance_mm: None,
            pad_nth: 0,
            inset: false,
            inward: false,
            clearance: occupied.clone(),
            occupied,
        }
    }

    fn courtyard(reference: &str, layer: &str, cx: f64, cy: f64) -> Shape {
        shape(
            Source::Courtyard,
            layer,
            Some(reference),
            None,
            true,
            rectangle(Point::new(cx, cy), 1.9, 1.9),
        )
    }

    fn rules() -> ClearanceRules {
        ClearanceRules {
            min_clearance: 0.0,
            min_hole_clearance: 0.0,
            min_copper_edge_clearance: 0.0,
            classes: vec![NetClass {
                name: "Default".into(),
                clearance: Some(0.0),
                priority: 1,
                ..Default::default()
            }],
            patterns: Vec::new(),
            ..Default::default()
        }
    }

    /// R1 and R2 are 1.9 mm courtyards whose edges are 1.42 mm apart.
    /// C4 sits above R1, U2 is on the back under R1, GND is a two-polygon pour,
    /// a via spans four layers with its drill, /SDA is a track, the board edge
    /// is a closed loop, and D1 has pads and silk but no courtyard.
    fn pair_board() -> BoardGeometry {
        let mut shapes = vec![
            courtyard("R1", "F.CrtYd", 0.0, 0.0),
            courtyard("R2", "F.CrtYd", 3.32, 0.0),
            // 0.85 mm above R1's top edge.
            courtyard("C4", "F.CrtYd", 0.0, -2.8),
            // On the back, under R1.
            courtyard("U2", "B.CrtYd", 0.0, 0.0),
        ];
        // GND pour on F.Cu, two filled polygons, nearest edge 0.31 mm below R1.
        for offset in [0.0, 4.0] {
            shapes.push(shape(
                Source::Zone,
                "F.Cu",
                None,
                Some("GND"),
                true,
                polygon(&[
                    Point::new(-1.0 + offset, 1.26),
                    Point::new(1.0 + offset, 1.26),
                    Point::new(1.0 + offset, 3.0),
                    Point::new(-1.0 + offset, 3.0),
                ]),
            ));
        }
        // One via, four copper layers plus its drill, all sharing a centre.
        for layer in ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"] {
            shapes.push(shape(
                Source::Via,
                layer,
                None,
                Some("/SDA"),
                true,
                Outline::Circle {
                    center: Point::new(2.5, -1.5),
                    radius: 0.3,
                },
            ));
        }
        shapes.push(shape(
            Source::Hole,
            "drill",
            None,
            Some("/SDA"),
            true,
            Outline::Circle {
                center: Point::new(2.5, -1.5),
                radius: 0.15,
            },
        ));
        // A /SCL track on F.Cu, three segments, all within reach of R1.
        for start in [-2.0, -1.0, 0.0] {
            shapes.push(shape(
                Source::Track,
                "F.Cu",
                None,
                Some("/SCL"),
                true,
                stadium(Point::new(start, -1.6), Point::new(start + 1.0, -1.6), 0.2),
            ));
        }
        // An inner-layer pour, 0.4 mm from R1 in plan view.
        shapes.push(shape(
            Source::Zone,
            "In1.Cu",
            None,
            Some("GND"),
            true,
            polygon(&[
                Point::new(-1.0, -1.35),
                Point::new(1.0, -1.35),
                Point::new(1.0, -3.0),
                Point::new(-1.0, -3.0),
            ]),
        ));
        // Closed board outline. Contains every footprint, so it must be
        // measured from its boundary.
        let mut edge = shape(
            Source::Edge,
            "Edge.Cuts",
            None,
            None,
            true,
            rectangle(Point::new(0.0, 0.0), 40.0, 40.0),
        );
        edge.inset = true;
        shapes.push(edge);
        // D1: pads and a wide silk label, no courtyard.
        shapes.push(shape(
            Source::Pad,
            "F.Cu",
            Some("D1"),
            Some("VCC"),
            true,
            rectangle(Point::new(9.0, 0.0), 0.6, 0.6),
        ));
        shapes.push(shape(
            Source::Pad,
            "F.Cu",
            Some("D1"),
            Some("GND"),
            true,
            rectangle(Point::new(10.0, 0.0), 0.6, 0.6),
        ));
        let mut silk = shape(
            Source::Graphic,
            "F.SilkS",
            Some("D1"),
            None,
            false,
            rectangle(Point::new(9.5, -3.0), 6.0, 1.0),
        );
        silk.text_height_mm = Some(1.0);
        shapes.push(silk);

        let mut board = BoardGeometry {
            copper: Vec::new(),
            pours: Vec::new(),
            areas: Vec::new(),
            prints: Vec::new(),
            windows: Default::default(),
            copper_layers: vec![
                "F.Cu".into(),
                "In1.Cu".into(),
                "In2.Cu".into(),
                "B.Cu".into(),
            ],
            outer_copper_mm: None,
            inner_copper_mm: None,
            footprints: Vec::new(),
            shapes,
        };
        apply_clearance(&mut board, &rules());
        board
    }

    fn report(board: &BoardGeometry, a: &str, b: &str, radius: f64) -> DistanceReport {
        distance_between(
            board,
            a,
            b,
            DistanceOptions {
                neighbours_mm: radius,
                all_objects: true,
            },
        )
        .unwrap()
    }

    #[test]
    fn the_courtyard_decides_the_edge_and_the_centre() {
        let board = pair_board();
        let found = report(&board, "R1", "R2", 2.0);
        assert_eq!(found.first.outline_source, OutlineSource::Courtyard);
        assert_eq!(found.second.outline_source, OutlineSource::Courtyard);
        assert!(!found.overlapping);
        assert_eq!(found.overlap_mm, 0.0);
        assert!(
            (found.edge_gap_mm - 1.42).abs() < 1e-6,
            "{}",
            found.edge_gap_mm
        );
        assert!(
            (found.center_gap_mm - 3.32).abs() < 1e-6,
            "{}",
            found.center_gap_mm
        );
        assert!((found.center_dx - 3.32).abs() < 1e-6);
        assert_eq!(round_mm(found.center_dy), 0.0);
    }

    #[test]
    fn the_centre_keeps_the_sign_of_each_axis() {
        let board = pair_board();
        // R2 is to the right of R1, so going the other way flips the sign.
        let forward = report(&board, "R1", "R2", 0.0);
        let back = report(&board, "R2", "R1", 0.0);
        assert!(forward.center_dx > 0.0);
        assert!((back.center_dx + forward.center_dx).abs() < 1e-9);
        // C4 is above R1, and Y grows downward, so dy is negative.
        let up = report(&board, "R1", "C4", 0.0);
        assert!(up.center_dy < 0.0, "{}", up.center_dy);
    }

    #[test]
    fn a_footprint_without_a_courtyard_falls_back_to_its_body_box() {
        let board = pair_board();
        let found = report(&board, "R1", "D1", 0.0);
        assert_eq!(found.second.outline_source, OutlineSource::Bbox);
        // The pads span 8.7..10.3; the 6 mm silk label would have reached 12.5.
        assert!(
            (found.second.window.x_min - 8.7).abs() < 1e-6,
            "{:?}",
            found.second.window
        );
        assert!(
            (found.second.window.x_max - 10.3).abs() < 1e-6,
            "{:?}",
            found.second.window
        );
        assert!(
            found.second.window.y_min > -1.0,
            "silk must not grow the box"
        );
    }

    #[test]
    fn overlapping_courtyards_report_zero_and_a_depth() {
        let mut board = pair_board();
        // Move R2 so its courtyard overlaps R1's by 0.35 mm.
        for item in &mut board.shapes {
            if item.reference.as_deref() == Some("R2") {
                item.occupied = rectangle(Point::new(1.55, 0.0), 1.9, 1.9);
                item.clearance = item.occupied.clone();
            }
        }
        let found = report(&board, "R1", "R2", 0.0);
        assert!(found.overlapping);
        assert_eq!(found.edge_gap_mm, 0.0);
        assert!(
            (found.overlap_mm - 0.35).abs() < 1e-6,
            "{}",
            found.overlap_mm
        );
        // The contact point must lie on the shared boundary, not at a corner of R1.
        assert!(found.edge_at.x > 0.5, "{:?}", found.edge_at);
    }

    #[test]
    fn the_board_edge_is_measured_from_its_line() {
        let board = pair_board();
        let found = report(&board, "R1", "R2", 2.0);
        // Every footprint sits inside the outline, so filled_separation would
        // have called this zero. It must be the real distance instead.
        let edge = found
            .first
            .neighbours
            .both_sides
            .iter()
            .find(|n| n.source == Source::Edge);
        assert!(
            edge.is_none(),
            "the edge is 19 mm away, outside a 2 mm radius"
        );
        let wide = report(&board, "R1", "R2", 20.0);
        let edge = wide
            .first
            .neighbours
            .both_sides
            .iter()
            .find(|n| n.source == Source::Edge)
            .expect("board edge within 20 mm");
        assert_eq!(edge.name, "board edge");
        assert_eq!(edge.side, Side::Both);
        assert!((edge.gap_mm - 19.05).abs() < 0.01, "{}", edge.gap_mm);
    }

    #[test]
    fn each_object_is_listed_once() {
        let board = pair_board();
        let found = report(&board, "R1", "R2", 2.0);
        let same = &found.first.neighbours.same_side;
        let vias: Vec<&Neighbour> = found
            .first
            .neighbours
            .both_sides
            .iter()
            .filter(|n| matches!(n.source, Source::Via | Source::Hole))
            .collect();
        assert_eq!(
            vias.len(),
            1,
            "four layers and a drill are one via: {vias:#?}"
        );
        assert_eq!(vias[0].name, "/SDA");
        let zones: Vec<&Neighbour> = same
            .iter()
            .filter(|n| n.source == Source::Zone && n.layer == "F.Cu")
            .collect();
        assert_eq!(
            zones.len(),
            1,
            "two filled polygons are one pour: {zones:#?}"
        );
        assert!((zones[0].gap_mm - 0.31).abs() < 1e-6, "{}", zones[0].gap_mm);
        let tracks: Vec<&Neighbour> = same.iter().filter(|n| n.source == Source::Track).collect();
        assert_eq!(tracks.len(), 1, "three segments of one net are one track");
        assert_eq!(tracks[0].name, "/SCL");
    }

    #[test]
    fn the_radius_bounds_the_list() {
        let board = pair_board();
        let tight = report(&board, "R1", "R2", 0.5);
        let names: Vec<&str> = tight
            .first
            .neighbours
            .same_side
            .iter()
            .map(|n| n.name.as_str())
            .collect();
        assert!(names.contains(&"GND"), "{names:?}");
        assert!(!names.contains(&"C4"), "C4 is 0.85 mm away: {names:?}");
        assert!(!names.contains(&"R2"), "R2 is 1.42 mm away: {names:?}");
        let wide = report(&board, "R1", "R2", 2.0);
        let names: Vec<&str> = wide
            .first
            .neighbours
            .same_side
            .iter()
            .map(|n| n.name.as_str())
            .collect();
        assert!(names.contains(&"C4"), "{names:?}");
        assert!(names.contains(&"R2"), "{names:?}");
    }

    #[test]
    fn a_back_side_object_lands_in_the_opposite_group() {
        let board = pair_board();
        let found = report(&board, "R1", "R2", 2.0);
        assert_eq!(found.first.face, Face::Front);
        let opposite: Vec<&str> = found
            .first
            .neighbours
            .opposite_side
            .iter()
            .map(|n| n.name.as_str())
            .collect();
        assert!(opposite.contains(&"U2"), "{opposite:?}");
        let same: Vec<&str> = found
            .first
            .neighbours
            .same_side
            .iter()
            .map(|n| n.name.as_str())
            .collect();
        assert!(
            !same.contains(&"U2"),
            "a back part is not on the front: {same:?}"
        );
    }

    #[test]
    fn inner_copper_gets_its_own_group() {
        let board = pair_board();
        let found = report(&board, "R1", "R2", 2.0);
        let inner: Vec<&Neighbour> = found.first.neighbours.inner.iter().collect();
        assert_eq!(inner.len(), 1, "{inner:#?}");
        assert_eq!(inner[0].layer, "In1.Cu");
        assert_eq!(inner[0].side, Side::Inner);
        // It must not leak into either outer group.
        for group in [
            &found.first.neighbours.same_side,
            &found.first.neighbours.opposite_side,
        ] {
            assert!(
                !group.iter().any(|n| n.layer == "In1.Cu"),
                "inner copper belongs to neither face"
            );
        }
        assert!(found.has_inner_layers);
    }

    #[test]
    fn the_other_symbol_is_flagged_as_the_pair() {
        let board = pair_board();
        let found = report(&board, "R1", "R2", 2.0);
        let pair = found
            .first
            .neighbours
            .same_side
            .iter()
            .find(|n| n.name == "R2")
            .expect("R2 is 1.42 mm from R1");
        assert!(pair.pair_member);
        let others: Vec<&Neighbour> = found
            .first
            .neighbours
            .same_side
            .iter()
            .filter(|n| n.pair_member)
            .collect();
        assert_eq!(others.len(), 1, "only the paired symbol is flagged");
        // R1 never lists itself.
        assert!(!found
            .first
            .neighbours
            .same_side
            .iter()
            .any(|n| n.name == "R1"));
    }

    #[test]
    fn by_default_only_parts_keepouts_and_the_edge_are_listed() {
        let board = pair_board();
        let found = distance_between(&board, "R1", "R2", DistanceOptions::default()).unwrap();
        let groups = &found.first.neighbours;
        for entry in groups
            .same_side
            .iter()
            .chain(&groups.opposite_side)
            .chain(&groups.both_sides)
            .chain(&groups.inner)
        {
            assert!(
                entry.reference.is_some() || matches!(entry.source, Source::Edge | Source::Keepout),
                "{entry:?}"
            );
        }
        assert!(groups.same_side.iter().any(|n| n.name == "R2"));
    }

    #[test]
    fn a_missing_symbol_names_it() {
        let board = pair_board();
        let err = distance_between(&board, "R9", "R1", DistanceOptions::default()).unwrap_err();
        assert!(
            matches!(&err, GeometryError::NoSymbol { reference, .. } if reference == "R9"),
            "{err:?}"
        );
    }

    #[test]
    fn a_negative_radius_is_rejected() {
        let board = pair_board();
        let err = distance_between(
            &board,
            "R1",
            "R2",
            DistanceOptions {
                neighbours_mm: -1.0,
                ..DistanceOptions::default()
            },
        )
        .unwrap_err();
        assert!(matches!(err, GeometryError::BadLength(_)), "{err:?}");
    }

    #[test]
    fn json_states_the_unit_and_rounds_every_number() {
        let board = pair_board();
        let value = distance_json(&report(&board, "R1", "R2", 2.0));
        assert_eq!(value["unit"], json!("mm"));
        assert_eq!(value["a"]["ref"], json!("R1"));
        assert_eq!(value["a"]["outline"], json!("courtyard"));
        assert_eq!(value["a"]["face"], json!("front"));
        assert_eq!(value["edgeToEdgeMm"], json!(1.42));
        assert_eq!(value["overlapping"], json!(false));
        assert_eq!(value["overlapMm"], Value::Null);
        assert_eq!(value["centreToCentreMm"], json!(3.32));
        assert_eq!(value["neighboursDistMm"], json!(2.0));
        let same = value["neighbours"]["R1"]["sameSide"].as_array().unwrap();
        assert!(!same.is_empty());
        assert!(same
            .iter()
            .any(|n| n["name"] == json!("R2") && n["pairMember"] == json!(true)));
        assert!(!value["neighbours"]["R1"]["innerLayers"]
            .as_array()
            .unwrap()
            .is_empty());
        // No float noise anywhere in the document.
        let text = serde_json::to_string(&value).unwrap();
        assert!(!text.contains("0000000"), "{text}");
        assert!(!text.contains("-0.0,"), "{text}");
    }

    #[test]
    fn the_human_report_keeps_the_approved_shape() {
        let board = pair_board();
        let text = render_distance(&report(&board, "R1", "R2", 2.0), "board.kicad_pcb");
        assert!(text.starts_with("R1 <-> R2   board.kicad_pcb\n"), "{text}");
        assert!(text.contains("Distance\n"), "{text}");
        assert!(text.contains("edge-to-edge        1.42 mm"), "{text}");
        assert!(
            text.contains("centre-centre       3.32 mm   dx 3.32  dy 0.00"),
            "{text}"
        );
        assert!(
            text.contains("outline          courtyard / courtyard"),
            "{text}"
        );
        assert!(
            text.contains("side             R1 front, R2 front"),
            "{text}"
        );
        assert!(text.contains("Neighbours within 2.00 mm"), "{text}");
        assert!(text.contains("  same side\n"), "{text}");
        assert!(text.contains("  opposite side\n"), "{text}");
        assert!(text.contains("  inner layers\n"), "{text}");
        assert!(text.contains("(pair)"), "{text}");
        assert!(text.contains("zone F.Cu"), "{text}");
    }

    #[test]
    fn a_two_layer_board_has_no_inner_group() {
        let mut board = pair_board();
        board.copper_layers = vec!["F.Cu".into(), "B.Cu".into()];
        let found = report(&board, "R1", "R2", 2.0);
        assert!(!found.has_inner_layers);
        let text = render_distance(&found, "board.kicad_pcb");
        assert!(!text.contains("inner layers"), "{text}");
    }

    #[test]
    fn a_mixed_outline_pair_warns_in_the_human_report() {
        let board = pair_board();
        let text = render_distance(&report(&board, "R1", "D1", 2.0), "board.kicad_pcb");
        assert!(text.contains("courtyard / bbox"), "{text}");
        assert!(text.contains("note"), "{text}");
    }

    /// Not an assertion: `cargo test -p pcbcraft-application preview -- --ignored
    /// --nocapture` prints the report so the layout can be eyeballed.
    #[test]
    #[ignore]
    fn preview() {
        let board = pair_board();
        println!(
            "{}",
            render_distance(&report(&board, "R1", "R2", 2.0), "board.kicad_pcb")
        );
    }

    #[test]
    fn an_empty_group_says_none() {
        let board = pair_board();
        // R2's back side is clear.
        let text = render_distance(&report(&board, "R2", "R1", 0.6), "board.kicad_pcb");
        assert!(text.contains("(none)"), "{text}");
    }
}
