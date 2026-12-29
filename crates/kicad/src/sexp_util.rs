//! Small readers for KiCad s-expressions shared by the board parsers.

use pcbcraft_domain::geometry::{Curve, Outline, PathOutline, Point};

use crate::net::{atom_at, children, head, SExpr};

pub(crate) fn child<'a>(expr: &'a SExpr, name: &str) -> Option<&'a SExpr> {
    children(expr).iter().find(|item| head(item) == Some(name))
}

pub(crate) fn child_atom<'a>(expr: &'a SExpr, name: &str) -> Option<&'a str> {
    child(expr, name).and_then(|item| atom_at(item, 1))
}

/// The id KiCad gives an item. Files before KiCad 8 call it `tstamp`.
pub(crate) fn item_id(expr: &SExpr) -> Option<&str> {
    child_atom(expr, "uuid").or_else(|| child_atom(expr, "tstamp"))
}

/// Whether KiCad gives such a thing in a footprint an id. Anything else says what
/// the footprint is.
pub(crate) fn gets_id(kind: &str) -> bool {
    const OTHERS: [&str; 9] = [
        "property",
        "pad",
        "zone",
        "point",
        "group",
        "dimension",
        "table",
        "image",
        "barcode",
    ];
    kind.starts_with("fp_") || OTHERS.contains(&kind)
}

/// `(locked yes)`, or the word `locked` in files before KiCad 8. The first
/// word of a footprint is its name.
pub(crate) fn is_locked(expr: &SExpr) -> bool {
    let named = usize::from(head(expr) == Some("footprint"));
    let mut words = children(expr).iter().skip(1 + named);
    child(expr, "locked").is_some_and(|mark| atom_at(mark, 1) != Some("no"))
        || words.any(|word| matches!(word, SExpr::Atom(text) if text == "locked"))
}

pub(crate) fn child_number(expr: &SExpr, name: &str) -> Option<f64> {
    child_atom(expr, name)?.parse().ok()
}

pub(crate) fn number_at(expr: &SExpr, index: usize) -> Option<f64> {
    atom_at(expr, index)?.parse().ok()
}

/// `(name x y …)` as a point.
pub(crate) fn xy_child(expr: &SExpr, name: &str) -> Option<Point> {
    let item = child(expr, name)?;
    Some(Point::new(number_at(item, 1)?, number_at(item, 2)?))
}

/// `(at x y [angle])`: the point and the angle in degrees, 0 when absent.
pub(crate) fn at_pair(item: Option<&SExpr>) -> Option<(Point, f64)> {
    let item = item?;
    let point = Point::new(number_at(item, 1)?, number_at(item, 2)?);
    Some((point, number_at(item, 3).unwrap_or(0.0)))
}

/// `(size w h)`.
pub(crate) fn size_of(expr: &SExpr) -> Option<(f64, f64)> {
    let size = child(expr, "size")?;
    Some((number_at(size, 1)?, number_at(size, 2)?))
}

/// The bare atoms of `(layers …)`.
pub(crate) fn layer_tokens(expr: &SExpr) -> Vec<String> {
    child(expr, "layers")
        .map(|layers| {
            children(layers)
                .iter()
                .skip(1)
                .filter_map(|item| match item {
                    SExpr::Atom(text) => Some(text.clone()),
                    SExpr::List(_) => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The value of `(property "name" "value" …)`.
pub(crate) fn property(expr: &SExpr, name: &str) -> Option<String> {
    children(expr).iter().find_map(|item| {
        if head(item) == Some("property") && atom_at(item, 1) == Some(name) {
            atom_at(item, 2).map(str::to_string)
        } else {
            None
        }
    })
}

/// Stroke width from `(stroke (width w))`, or the KiCad 5 `(width w)` beside it.
pub(crate) fn stroke_width(expr: &SExpr) -> Option<f64> {
    child(expr, "stroke")
        .and_then(|stroke| child_number(stroke, "width"))
        .or_else(|| child_number(expr, "width"))
}

/// The first `(name value)` anywhere below `expr`, as a number.
pub(crate) fn descendant_number(expr: &SExpr, name: &str) -> Option<f64> {
    if head(expr) == Some(name) {
        return number_at(expr, 1);
    }
    children(expr)
        .iter()
        .skip(1)
        .find_map(|item| descendant_number(item, name))
}

/// Thickness of the stackup layer `name`, searched anywhere below `expr`.
pub(crate) fn layer_thickness(expr: &SExpr, name: &str) -> Option<f64> {
    if head(expr) == Some("layer") && atom_at(expr, 1) == Some(name) {
        return child_number(expr, "thickness");
    }
    children(expr)
        .iter()
        .skip(1)
        .find_map(|item| layer_thickness(item, name))
}

/// The closed outline of `(pts (xy …) (arc (start …) (mid …) (end …)) …)`.
/// Arc entries stay arcs; the last point joins back to the first.
pub(crate) fn pts_outline(expr: &SExpr) -> Option<Outline> {
    let pts = child(expr, "pts")?;
    let mut path: Option<PathOutline> = None;
    let mut last = Point::new(0.0, 0.0);
    for item in children(pts).iter().skip(1) {
        let (from, arc) = match head(item) {
            Some("xy") => {
                let (Some(x), Some(y)) = (number_at(item, 1), number_at(item, 2)) else {
                    continue;
                };
                (Point::new(x, y), None)
            }
            Some("arc") => {
                let (Some(from), Some(mid), Some(to)) = (
                    xy_child(item, "start"),
                    xy_child(item, "mid"),
                    xy_child(item, "end"),
                ) else {
                    continue;
                };
                (from, Some((mid, to)))
            }
            _ => continue,
        };
        let path = path.get_or_insert_with(|| {
            last = from;
            PathOutline {
                start: from,
                segments: Vec::new(),
            }
        });
        if !same(from, last) {
            path.segments.push(Curve::Line { to: from });
        }
        last = from;
        if let Some((mid, to)) = arc {
            path.segments.push(Curve::Arc { to, mid });
            last = to;
        }
    }
    let mut path = path?;
    if !same(last, path.start) {
        path.segments.push(Curve::Line { to: path.start });
    } else if let Some(Curve::Line { to } | Curve::Arc { to, .. }) = path.segments.last_mut() {
        *to = path.start;
    }
    if path.segments.is_empty() {
        return None;
    }
    Some(Outline::Path(path))
}

fn same(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < 1e-7 && (a.y - b.y).abs() < 1e-7
}
