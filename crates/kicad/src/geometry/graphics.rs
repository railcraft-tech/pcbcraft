//! Lines, shapes, and text on any layer, and courtyards drawn from them.

use std::collections::HashMap;
use std::ops::Range;

use pcbcraft_domain::geometry::{
    is_print_layer, offset_outline, polygon, rotate_point, round_rect, stadium, ClearanceClass,
    Curve, Outline, Point, Print, Shape, Source, Text, THINNEST_PEN_MM,
};
use pcbcraft_domain::schematic::Align;

use super::edges::{chain_segments, loop_outline, stroke, EdgeSeg};
use super::outline::{arc_copper, dist, Place};
use super::{make_shape, net_of};
use crate::net::{atom_at, children, head, SExpr};
use crate::sexp_util::{
    at_pair, child, child_atom, child_number, is_locked, item_id, layer_tokens, number_at,
    pts_outline, stroke_width, xy_child,
};

/// One courtyard line or arc of a footprint, already placed on the board.
pub(super) struct YardSeg {
    pub(super) layer: String,
    pub(super) width: f64,
    pub(super) seg: EdgeSeg,
}

/// A line, a shape, or a text, on each of its layers. On copper it can have a
/// net, and then it is copper of this net like a track.
pub(super) fn graphic(
    expr: &SExpr,
    place: Place,
    nets: &HashMap<String, String>,
    shapes: &mut Vec<Shape>,
    edge_lines: &mut Vec<EdgeSeg>,
    reference: Option<&str>,
) {
    let net = net_of(expr, nets).filter(|net| !net.is_empty());
    let first = shapes.len();
    for layer in layers_of(expr) {
        draw(expr, layer, place, shapes, edge_lines, reference);
    }
    for shape in &mut shapes[first..] {
        if let ClearanceClass::Copper { net: own } = &mut shape.clearance_class {
            own.clone_from(&net);
            shape.net.clone_from(&net);
        }
    }
}

/// Copper that the solder mask leaves open is on two: `(layers "F.Cu" "F.Mask")`.
fn layers_of(expr: &SExpr) -> Vec<String> {
    match child_atom(expr, "layer") {
        Some(layer) => vec![layer.to_string()],
        None => layer_tokens(expr),
    }
}

fn draw(
    expr: &SExpr,
    layer: String,
    place: Place,
    shapes: &mut Vec<Shape>,
    edge_lines: &mut Vec<EdgeSeg>,
    reference: Option<&str>,
) {
    let width = stroke_width(expr).unwrap_or(0.0);
    let kind = head(expr).unwrap_or("");
    let courtyard = layer.contains("CrtYd");
    let edge = layer == "Edge.Cuts";
    let grown = |outline: Outline| {
        if width > 0.0 {
            offset_outline(&outline, width / 2.0)
        } else {
            outline
        }
    };
    let outline = match kind {
        "fp_line" | "gr_line" => {
            let (Some(start), Some(end)) = (xy_child(expr, "start"), xy_child(expr, "end")) else {
                return;
            };
            let start = place.map_point(start);
            let end = place.map_point(end);
            if edge {
                edge_lines.push((start, end, None));
                return;
            }
            if courtyard {
                shapes.push(courtyard_stroke(
                    &layer,
                    reference,
                    (start, end, None),
                    width,
                ));
                return;
            }
            stadium(start, end, width.max(0.0))
        }
        "fp_rect" | "gr_rect" => {
            let (Some(start), Some(end)) = (xy_child(expr, "start"), xy_child(expr, "end")) else {
                return;
            };
            // Corners are mapped one by one: a footprint at 45° turns the rectangle.
            let outline = match child_number(expr, "radius").filter(|radius| *radius > 0.0) {
                Some(radius) => place.map_outline(round_rect(
                    Point::new((start.x + end.x) / 2.0, (start.y + end.y) / 2.0),
                    (end.x - start.x).abs(),
                    (end.y - start.y).abs(),
                    radius,
                    0.0,
                )),
                None => polygon(
                    &[
                        start,
                        Point::new(end.x, start.y),
                        end,
                        Point::new(start.x, end.y),
                    ]
                    .map(|corner| place.map_point(corner)),
                ),
            };
            if edge {
                shapes.push(edge_outline(layer, width, outline));
                return;
            }
            if has_nothing_inside(expr, &layer) {
                push_border(shapes, &layer, reference, width, &outline);
                return;
            }
            grown(outline)
        }
        "fp_poly" | "gr_poly" | "fp_ellipse" | "gr_ellipse" => {
            let outline = if kind.ends_with("poly") {
                pts_outline(expr)
            } else {
                ellipse_arcs(expr).map(|arcs| loop_outline(&arcs))
            };
            let Some(outline) = outline else {
                return;
            };
            let outline = place.map_outline(outline);
            if edge {
                shapes.push(edge_outline(layer, width, outline));
                return;
            }
            if has_nothing_inside(expr, &layer) {
                push_border(shapes, &layer, reference, width, &outline);
                return;
            }
            grown(outline)
        }
        "fp_circle" | "gr_circle" => {
            let (Some(center), Some(end)) = (xy_child(expr, "center"), xy_child(expr, "end"))
            else {
                return;
            };
            let center = place.map_point(center);
            let mut radius = dist(center, place.map_point(end));
            if has_nothing_inside(expr, &layer) {
                let line = Outline::Circle { center, radius };
                push_border(shapes, &layer, reference, width, &line);
                return;
            }
            // The board is cut along the centreline, like every other Edge.Cuts piece.
            if width > 0.0 && !edge {
                radius += width / 2.0;
            }
            Outline::Circle { center, radius }
        }
        "fp_arc" | "gr_arc" => {
            let (Some(start), Some(mid), Some(end)) = (
                xy_child(expr, "start"),
                xy_child(expr, "mid"),
                xy_child(expr, "end"),
            ) else {
                return;
            };
            let start = place.map_point(start);
            let mid = place.map_point(mid);
            let end = place.map_point(end);
            if edge {
                edge_lines.push((start, end, Some(mid)));
                return;
            }
            let width = width.max(THINNEST_PEN_MM);
            arc_copper(start, mid, end, width).unwrap_or_else(|| stadium(start, end, width))
        }
        "fp_text" | "gr_text" => {
            if hidden(expr) {
                return;
            }
            let text = words_of(expr, reference);
            let text = text_of(expr, place, text);
            // On copper it would be the width of a track.
            let pen = text.stroke.filter(|_| layer.ends_with("SilkS"));
            push_graphic(
                shapes,
                &layer,
                reference,
                pen.unwrap_or(0.0),
                text.outline(),
            );
            if let Some(shape) = shapes.last_mut() {
                shape.text_height_mm = Some(text.height);
            }
            return;
        }
        "fp_curve" | "gr_curve" | "fp_ellipse_arc" | "gr_ellipse_arc" => {
            let pieces = if kind.ends_with("curve") {
                bezier_lines(expr)
            } else {
                ellipse_arcs(expr)
            };
            for (start, end, mid) in pieces.into_iter().flatten() {
                let piece = (
                    place.map_point(start),
                    place.map_point(end),
                    mid.map(|mid| place.map_point(mid)),
                );
                if edge {
                    edge_lines.push(piece);
                } else if courtyard {
                    shapes.push(courtyard_stroke(&layer, reference, piece, width));
                } else {
                    let outline = stroke(piece, width.max(0.0));
                    push_graphic(shapes, &layer, reference, width, outline);
                }
            }
            return;
        }
        _ => return,
    };
    push_graphic(shapes, &layer, reference, width, outline);
}

/// Whether only the line around a closed shape is on the board. The drawing of a
/// body and a courtyard stand for the area inside them, and the edge of the
/// board is a cut, so those keep it.
fn has_nothing_inside(expr: &SExpr, layer: &str) -> bool {
    let stands_for_an_area =
        layer.contains("CrtYd") || layer.ends_with(".Fab") || layer == "Edge.Cuts";
    !stands_for_an_area && is_hollow(expr)
}

/// Whether a closed shape is drawn without a fill. Before KiCad 6 no file said
/// so: polygons had one, and everything else that has a line did not.
pub(super) fn is_hollow(expr: &SExpr) -> bool {
    match child_atom(expr, "fill") {
        Some(fill) => matches!(fill, "no" | "none"),
        None => {
            let is_polygon = head(expr).is_some_and(|kind| kind.ends_with("_poly"));
            !is_polygon && stroke_width(expr).is_some_and(|width| width > 0.0)
        }
    }
}

/// The line around a closed shape, piece by piece.
pub(super) fn border(outline: &Outline, width: f64) -> Vec<Outline> {
    let pieces: Vec<EdgeSeg> = match outline {
        Outline::Circle { center, radius } => {
            let at = |x: f64, y: f64| Point::new(center.x + radius * x, center.y + radius * y);
            let (right, left) = (at(1.0, 0.0), at(-1.0, 0.0));
            vec![
                (right, left, Some(at(0.0, 1.0))),
                (left, right, Some(at(0.0, -1.0))),
            ]
        }
        Outline::Path(path) => {
            let mut from = path.start;
            let pieces = path.segments.iter().map(|curve| {
                let (to, mid) = match curve {
                    Curve::Line { to } => (*to, None),
                    Curve::Arc { to, mid } => (*to, Some(*mid)),
                };
                (std::mem::replace(&mut from, to), to, mid)
            });
            pieces.collect()
        }
    };
    let pieces = pieces.into_iter();
    let width = width.max(THINNEST_PEN_MM);
    pieces.map(|piece| stroke(piece, width)).collect()
}

fn push_border(
    shapes: &mut Vec<Shape>,
    layer: &str,
    reference: Option<&str>,
    width: f64,
    outline: &Outline,
) {
    for piece in border(outline, width) {
        push_graphic(shapes, layer, reference, width, piece);
    }
}

/// Pieces a bezier is drawn with. KiCad itself flattens to a similar count.
const BEZIER_PIECES: usize = 24;

/// The cubic bezier of `(pts (xy …) ×4)` as [`BEZIER_PIECES`] lines.
pub(super) fn bezier_lines(expr: &SExpr) -> Option<Vec<EdgeSeg>> {
    let pts = child(expr, "pts")?;
    let controls: Vec<Point> = children(pts)
        .iter()
        .skip(1)
        .filter(|item| head(item) == Some("xy"))
        .filter_map(|item| Some(Point::new(number_at(item, 1)?, number_at(item, 2)?)))
        .collect();
    let [p0, p1, p2, p3] = controls.as_slice() else {
        return None;
    };
    let points: Vec<Point> = (0..=BEZIER_PIECES)
        .map(|step| {
            let t = step as f64 / BEZIER_PIECES as f64;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            Point::new(
                a * p0.x + b * p1.x + c * p2.x + d * p3.x,
                a * p0.y + b * p1.y + c * p2.y + d * p3.y,
            )
        })
        .collect();
    let pieces = points.windows(2).map(|piece| (piece[0], piece[1], None));
    Some(pieces.collect())
}

/// Arcs of a circle that a whole ellipse is drawn with.
const ELLIPSE_PIECES: f64 = 48.0;

/// An ellipse of KiCad 11, or the part of it from `start_angle` to `end_angle`.
fn ellipse_arcs(expr: &SExpr) -> Option<Vec<EdgeSeg>> {
    let center = xy_child(expr, "center")?;
    let (major, minor) = (
        child_number(expr, "major_radius")?,
        child_number(expr, "minor_radius")?,
    );
    let turn = child_number(expr, "rotation_angle").unwrap_or(0.0);
    let ends = child_number(expr, "start_angle").zip(child_number(expr, "end_angle"));
    let (start, sweep) = ends.map_or((0.0, 360.0), |(start, end)| {
        (start, (end - start).rem_euclid(360.0))
    });
    let pieces = (sweep / 360.0 * ELLIPSE_PIECES).ceil().max(1.0);
    let at = |piece: f64| {
        // A whole one ends exactly where it starts.
        let part = if ends.is_none() && piece == pieces {
            0.0
        } else {
            piece / pieces
        };
        let angle = (start + sweep * part).to_radians();
        let own = Point::new(major * angle.cos(), minor * angle.sin());
        rotate_point(own, center, turn)
    };
    let pieces = (0..pieces as usize).map(|piece| {
        let piece = piece as f64;
        (at(piece), at(piece + 1.0), Some(at(piece + 0.5)))
    });
    Some(pieces.collect())
}

fn push_graphic(
    shapes: &mut Vec<Shape>,
    layer: &str,
    reference: Option<&str>,
    width: f64,
    outline: Outline,
) {
    let courtyard = layer.contains("CrtYd");
    let edge = layer == "Edge.Cuts";
    let source = if courtyard {
        Source::Courtyard
    } else if edge {
        Source::Edge
    } else {
        Source::Graphic
    };
    let copper_graphic = layer.ends_with(".Cu");
    let blocks = courtyard || edge || copper_graphic;
    let clearance_class = if edge {
        ClearanceClass::Edge
    } else if copper_graphic {
        ClearanceClass::Copper { net: None }
    } else {
        ClearanceClass::None
    };
    shapes.push(make_shape(
        source,
        layer.to_string(),
        reference.map(str::to_string),
        None,
        None,
        (width > 0.0).then_some(width),
        blocks,
        clearance_class,
        edge,
        outline,
    ));
}

fn edge_outline(layer: String, width: f64, outline: Outline) -> Shape {
    make_shape(
        Source::Edge,
        layer,
        None,
        None,
        None,
        Some(width),
        true,
        ClearanceClass::Edge,
        true,
        outline,
    )
}

/// Courtyard lines and arcs: closed loops become filled outlines like `fp_rect`,
/// anything open stays a set of thin strokes.
pub(super) fn courtyard_loops(
    yard: Vec<YardSeg>,
    reference: &Option<String>,
    shapes: &mut Vec<Shape>,
) {
    let mut layers: Vec<String> = yard.iter().map(|piece| piece.layer.clone()).collect();
    layers.sort();
    layers.dedup();
    for layer in layers {
        let same: Vec<&YardSeg> = yard.iter().filter(|piece| piece.layer == layer).collect();
        let width = same[0].width;
        let segments = same.iter().map(|piece| piece.seg).collect();
        for (chain, closed) in chain_segments(segments) {
            if !closed {
                for seg in chain {
                    shapes.push(courtyard_stroke(&layer, reference.as_deref(), seg, width));
                }
                continue;
            }
            let outline = loop_outline(&chain);
            let outline = if width > 0.0 {
                offset_outline(&outline, width / 2.0)
            } else {
                outline
            };
            shapes.push(make_shape(
                Source::Courtyard,
                layer.clone(),
                reference.clone(),
                None,
                None,
                (width > 0.0).then_some(width),
                true,
                ClearanceClass::None,
                false,
                outline,
            ));
        }
    }
}

fn courtyard_stroke(layer: &str, reference: Option<&str>, seg: EdgeSeg, width: f64) -> Shape {
    make_shape(
        Source::Courtyard,
        layer.to_string(),
        reference.map(str::to_string),
        None,
        None,
        Some(width),
        true,
        ClearanceClass::None,
        false,
        stroke(seg, width.max(THINNEST_PEN_MM)),
    )
}

pub(super) fn silk_property(
    expr: &SExpr,
    place: Place,
    reference: &Option<String>,
    shapes: &mut Vec<Shape>,
) {
    let layer = child_atom(expr, "layer").unwrap_or("");
    if !layer.ends_with("SilkS") || hidden(expr) {
        return;
    }
    let text = text_of(expr, place, words_of(expr, None));
    let mut shape = make_shape(
        Source::Graphic,
        layer.to_string(),
        reference.clone(),
        None,
        None,
        text.stroke,
        false,
        ClearanceClass::None,
        false,
        text.outline(),
    );
    shape.text_height_mm = Some(text.height);
    shapes.push(shape);
}

/// What a text says. The name of the variable is much longer than what KiCad
/// draws for it.
fn words_of(expr: &SExpr, reference: Option<&str>) -> String {
    // `(fp_text user "R1" …)` and `(property "Reference" "R1" …)` name their
    // kind first.
    let index = if head(expr) == Some("gr_text") { 1 } else { 2 };
    let words = atom_at(expr, index).unwrap_or("");
    match reference {
        Some(reference) => words.replace("${REFERENCE}", reference),
        None => words.to_string(),
    }
}

/// A text of the board, or of a footprint at `place`. The angle in
/// `(at x y angle)` is absolute, footprint rotation included, so only the
/// position goes through `place`.
fn text_of(expr: &SExpr, place: Place, words: String) -> Text {
    let (at, rotation) = at_pair(child(expr, "at")).unwrap_or((Point::new(0.0, 0.0), 0.0));
    let (height, width) = font_size(expr);
    let justify = child(expr, "effects").and_then(|effects| child(effects, "justify"));
    let is = |word: &str| {
        let words = justify.map(children).unwrap_or_default().iter();
        words
            .skip(1)
            .any(|own| matches!(own, SExpr::Atom(own) if own == word))
    };
    let align = |start: &str, end: &str| match (is(start), is(end)) {
        (true, _) => Align::Start,
        (_, true) => Align::End,
        _ => Align::Centre,
    };
    let field = match (head(expr), atom_at(expr, 1)) {
        (Some("property"), Some(name)) => Some(name.to_string()),
        (Some("fp_text"), Some("reference")) => Some("Reference".into()),
        (Some("fp_text"), Some("value")) => Some("Value".into()),
        _ => None,
    };
    Text {
        words,
        field,
        at: place.map_point(at),
        rotation: rotation.rem_euclid(360.0),
        height,
        width,
        stroke: font_thickness(expr),
        across: align("left", "right"),
        down: align("top", "bottom"),
        is_mirrored: is("mirror"),
        is_italic: is_italic(expr),
        has_other_font: font(expr).and_then(|font| child(font, "face")).is_some(),
        stays_upright: stays_upright(expr),
        is_hidden: hidden(expr),
    }
}

/// A text or a line that is printed, with the shapes it was read as. The lines
/// of footprints are left out.
pub(super) fn print_of(
    expr: &SExpr,
    place: Place,
    part: Option<&str>,
    shapes: Range<usize>,
) -> Option<Print> {
    let layer = child_atom(expr, "layer").filter(|layer| is_print_layer(layer))?;
    let is_text = match head(expr)? {
        "gr_text" | "fp_text" | "property" => true,
        kind if kind.starts_with("gr_") => false,
        _ => return None,
    };
    Some(Print {
        id: item_id(expr).map(str::to_string),
        layer: layer.to_string(),
        part: part.map(str::to_string),
        locked: is_locked(expr),
        shapes,
        text: is_text.then(|| text_of(expr, place, words_of(expr, part))),
    })
}

/// Whether KiCad turns a text that would stand on its head. It does so with those of
/// footprints, unless they are `(unlocked yes)`. Before KiCad 8 that was a word
/// behind the place.
pub(crate) fn stays_upright(expr: &SExpr) -> bool {
    let is_of_footprint = !head(expr).is_some_and(|kind| kind.starts_with("gr_"));
    let is_free = child_atom(expr, "unlocked").is_some_and(|word| word != "no");
    let words = child(expr, "at").map(children).unwrap_or_default();
    let mut words = words.iter();
    let was_free = words.any(|word| matches!(word, SExpr::Atom(word) if word == "unlocked"));
    is_of_footprint && !is_free && !was_free
}

/// KiCad 8 writes `(hide yes)`; older files put a bare `hide` on the text or in
/// its `(effects …)`.
pub(crate) fn hidden(expr: &SExpr) -> bool {
    let flagged = |node: &SExpr| {
        children(node)
            .iter()
            .skip(1)
            // Bare atoms before the first list are the text itself, not flags.
            .skip_while(|item| matches!(item, SExpr::Atom(_)))
            .any(|item| match item {
                SExpr::Atom(text) => text == "hide",
                SExpr::List(_) => head(item) == Some("hide") && atom_at(item, 1) != Some("no"),
            })
    };
    flagged(expr) || child(expr, "effects").is_some_and(flagged)
}

fn font_thickness(expr: &SExpr) -> Option<f64> {
    child_number(font(expr)?, "thickness")
}

fn font(expr: &SExpr) -> Option<&SExpr> {
    child(child(expr, "effects")?, "font")
}

/// KiCad 8 writes `(italic yes)`, and older files have the bare word.
fn is_italic(expr: &SExpr) -> bool {
    let words = font(expr).map(children).unwrap_or_default();
    words.iter().any(|own| match own {
        SExpr::Atom(word) => word == "italic",
        SExpr::List(_) => head(own) == Some("italic") && atom_at(own, 1) != Some("no"),
    })
}

/// How high and how wide the letters are.
pub(super) fn font_size(expr: &SExpr) -> (f64, f64) {
    let size = child(expr, "effects")
        .and_then(|effects| child(effects, "font"))
        .and_then(|font| child(font, "size"));
    let Some(size) = size else {
        return (1.0, 1.0);
    };
    let at = |index: usize| number_at(size, index).filter(|size| *size > 0.0);
    (at(1).unwrap_or(1.0), at(2).unwrap_or(1.0))
}
