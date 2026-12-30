//! The copper of a net that is nearest to a point, and where on it a track
//! from there would end.

use pcbcraft_domain::geometry::ways::nearest_point;
use pcbcraft_domain::geometry::{
    closest_on_segment, contains, distance, middle_line, outline_window, BoardGeometry,
    GeometryError, Point, Shape, Source,
};
use serde_json::{json, Value};

use super::draft::point_json;
use super::dump::{described, round_mm};
use super::shapes::{select_shapes, ShapeFilter};

/// How far inside the edge of a pour a track ends, the first one that is in it.
const INSIDE: [f64; 3] = [0.25, 0.1, 0.02];

#[derive(Debug, Clone, PartialEq)]
pub struct NearestOptions {
    pub layers: Option<Vec<String>>,
    /// Pads, tracks, vias, or pours, by the names of their `source`.
    pub sources: Option<Vec<String>>,
    /// Items returned at most.
    pub count: usize,
}

impl Default for NearestOptions {
    fn default() -> Self {
        Self {
            layers: None,
            sources: None,
            count: 5,
        }
    }
}

/// A piece of copper as seen from a point.
pub(super) struct Near {
    pub index: usize,
    /// From the point to the copper. Zero on it.
    pub away: f64,
    /// Where a track from the point ends.
    pub at: Point,
}

/// The nearest items of a net, the nearest first.
pub fn nearest_json(
    board: &BoardGeometry,
    net: &str,
    from: Point,
    options: &NearestOptions,
) -> Result<Vec<Value>, GeometryError> {
    let mut rows: Vec<(Near, Value)> = Vec::new();
    for near in nearest(board, net, from, options)? {
        let shape = &board.shapes[near.index];
        // A via and a through pad are one thing on several layers.
        let is_through = matches!(shape.source, Source::Pad | Source::Via);
        let same = rows.iter_mut().find(|(have, _)| {
            let other = &board.shapes[have.index];
            is_through
                && (other.source, &other.reference, &other.pad)
                    == (shape.source, &shape.reference, &shape.pad)
                && distance(have.at, near.at) < 1e-6
        });
        if let Some((_, row)) = same {
            let layers = row["layers"].as_array_mut().expect("every row has them");
            layers.push(json!(shape.layer));
            continue;
        }
        if rows.len() == options.count {
            continue;
        }
        let mut row = described(json!({}), shape);
        if let Some(row) = row.as_object_mut() {
            row.remove("layer");
        }
        row["layers"] = json!([shape.layer]);
        row["distanceMm"] = json!(round_mm(near.away));
        row["at"] = point_json(near.at);
        if let Some(item) = board.copper_with(near.index) {
            row["id"] = json!(item.id);
        }
        rows.push((near, row));
    }
    Ok(rows.into_iter().map(|(_, row)| row).collect())
}

/// The copper of a net, the nearest first.
pub(super) fn nearest(
    board: &BoardGeometry,
    net: &str,
    from: Point,
    options: &NearestOptions,
) -> Result<Vec<Near>, GeometryError> {
    let copper = [
        Source::Pad,
        Source::Track,
        Source::Via,
        Source::Zone,
        Source::Graphic,
    ];
    if let Some(name) = options.sources.iter().flatten().find(|name| {
        let is_copper = |source: Source| copper.contains(&source);
        Source::parse(name).is_some_and(|source| !is_copper(source))
    }) {
        return Err(GeometryError::Unknown(format!(
            "'{name}' is no copper; ask for pad, track, via, zone, or graphic"
        )));
    }
    let filter = ShapeFilter {
        sources: options.sources.clone(),
        layers: options.layers.clone(),
        nets: Some(vec![net.into()]),
        ..ShapeFilter::default()
    };
    let mut found: Vec<Near> = select_shapes(board, &filter)?
        .into_iter()
        .filter(|&index| {
            let shape = &board.shapes[index];
            copper.contains(&shape.source) && board.copper_layers.contains(&shape.layer)
        })
        .map(|index| {
            let (away, at) = seen_from(&board.shapes[index], from);
            Near { index, away, at }
        })
        .collect();
    let order = |near: &Near| (near.away, distance(near.at, from));
    found.sort_by(|one, other| {
        let (one, other) = (order(one), order(other));
        one.0.total_cmp(&other.0).then(one.1.total_cmp(&other.1))
    });
    Ok(found)
}

/// How far away copper is, and where on it a track ends: on the middle line of
/// a track, in the middle of a pad or via, and a little inside a pour or a drawn
/// shape.
fn seen_from(shape: &Shape, from: Point) -> (f64, Point) {
    let outline = &shape.occupied;
    let edge = nearest_point(outline, from);
    let away = distance(from, edge);
    let is_on_it = contains(outline, from);
    let inside = |depth: f64| {
        let scale = if away > 0.0 { depth / away } else { 0.0 };
        let at = Point::new(
            edge.x + (edge.x - from.x) * scale,
            edge.y + (edge.y - from.y) * scale,
        );
        contains(outline, at).then_some(at)
    };
    let own = match shape.source {
        Source::Track => middle_line(outline)
            .map(|(start, end)| closest_on_segment(from, start, end))
            // An arc.
            .or_else(|| inside(shape.width.unwrap_or_default() / 2.0).filter(|_| !is_on_it)),
        Source::Zone | Source::Graphic => None,
        _ => Some(outline_window(outline).center()).filter(|middle| contains(outline, *middle)),
    };
    let at = own
        .or(is_on_it.then_some(from))
        .or_else(|| INSIDE.into_iter().find_map(inside))
        .unwrap_or(edge);
    (if is_on_it { 0.0 } else { away }, at)
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::rectangle;

    use super::super::check::tests::shape;
    use super::super::draft::tests::{at, draft};
    use super::*;

    fn ask(net: &str, from: Point, options: &NearestOptions) -> Vec<Value> {
        nearest_json(&draft().as_board(), net, from, options).unwrap()
    }

    #[test]
    fn the_nearest_item_comes_first_with_the_place_to_go_to() {
        // SDA has a track of 0.25 along y = 0.
        let found = ask("SDA", at(1.0, 2.0), &NearestOptions::default());
        assert_eq!(found[0]["source"], "track");
        assert_eq!(found[0]["id"], "bus");
        assert_eq!(found[0]["at"], json!([1.0, 0.0]));
        assert_eq!(found[0]["distanceMm"], 1.875);
        assert_eq!(found[0]["layers"], json!(["F.Cu"]));
        assert_eq!(found[1]["ref"], "R2");
        assert_eq!(found[1]["at"], json!([1.0, 5.0]));
        assert_eq!(found[1]["distanceMm"], 2.6);
        let away: Vec<f64> = found
            .iter()
            .filter_map(|row| row["distanceMm"].as_f64())
            .collect();
        assert!(away.is_sorted() && away.len() > 2, "{away:?}");
    }

    #[test]
    fn a_via_is_one_item_on_all_its_layers() {
        let mut draft = draft();
        let via = super::super::check::Candidate::Via {
            at: at(-8.0, -8.0),
            diameter: None,
            drill: None,
        };
        draft.add("GND", &via, false).unwrap();
        let from = at(-7.0, -8.0);
        let options = NearestOptions {
            sources: Some(vec!["via".into()]),
            ..NearestOptions::default()
        };
        let found = nearest_json(&draft.as_board(), "GND", from, &options).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["layers"], json!(["F.Cu", "B.Cu"]));
        assert_eq!(found[0]["at"], json!([-8.0, -8.0]));
        assert_eq!(found[0]["distanceMm"], 0.7);
    }

    #[test]
    fn a_pour_is_met_a_little_inside_its_edge() {
        let copper = rectangle(at(0.0, 0.0), 4.0, 4.0);
        let pour = shape(Source::Zone, "B.Cu", Some("GND"), copper);
        let (away, place) = seen_from(&pour, at(3.0, 1.0));
        assert!((away - 1.0).abs() < 1e-9);
        assert!(distance(place, at(1.75, 1.0)) < 1e-9);
        let on_it = at(0.5, 0.5);
        assert_eq!(seen_from(&pour, on_it), (0.0, on_it));
        let drawn = Shape {
            source: Source::Graphic,
            ..pour.clone()
        };
        let from = at(3.0, 1.0);
        assert_eq!(seen_from(&drawn, from), seen_from(&pour, from));
    }

    #[test]
    fn filters_and_wrong_names() {
        let on_back = NearestOptions {
            layers: Some(vec!["B.Cu".into()]),
            count: 1,
            ..NearestOptions::default()
        };
        let found = ask("GND", at(0.0, 0.0), &on_back);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["at"], json!([5.0, 5.0]));
        let edges = NearestOptions {
            sources: Some(vec!["edge".into()]),
            ..NearestOptions::default()
        };
        let board = draft().as_board();
        assert!(nearest_json(&board, "GND", at(0.0, 0.0), &edges).is_err());
        let usual = NearestOptions::default();
        assert!(nearest_json(&board, "NONE", at(0.0, 0.0), &usual).is_err());
    }
}
