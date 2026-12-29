//! Boxes that cover an outline.

use super::super::{boundary_segments, outline_window, Curve, Outline, Point, Window};

/// Strips of an outline that has slanted or round edges.
const STRIPS: usize = 6;
/// Two corners this close have the same height.
const LEVEL: f64 = 1e-4;
/// So much can be missing where arcs became chords.
const CHORD: f64 = 0.01;

/// Boxes that hold all of an outline between them: exactly, when all its edges
/// are level or upright. One box is given as none, because the window of the
/// outline is that box.
pub fn cover(outline: &Outline) -> Vec<Window> {
    let window = outline_window(outline);
    let edges = boundary_segments(outline);
    let is_square = |(from, to): &(Point, Point)| {
        (from.x - to.x).abs() <= LEVEL || (from.y - to.y).abs() <= LEVEL
    };
    let mut heights: Vec<f64> = match edges.iter().all(is_square) {
        true => edges.iter().map(|edge| edge.0.y).collect(),
        false => {
            let height = window.height() / STRIPS as f64;
            let at = |strip: usize| window.y_min + strip as f64 * height;
            (0..=STRIPS).map(at).collect()
        }
    };
    heights.sort_by(f64::total_cmp);
    heights.dedup_by(|one, other| (*one - *other).abs() <= LEVEL);
    let round = match outline {
        Outline::Circle { .. } => true,
        Outline::Path(path) => {
            let mut curves = path.segments.iter();
            curves.any(|curve| matches!(curve, Curve::Arc { .. }))
        }
    };
    let more = if round { CHORD } else { 0.0 };
    let strips = heights.windows(2);
    let strips = strips.filter_map(|pair| {
        let (low, high) = (pair[0], pair[1]);
        let (from, to) = reach(&edges, (low, high))?;
        Some(Window {
            x_min: (from - more).max(window.x_min),
            x_max: (to + more).min(window.x_max),
            y_min: low,
            y_max: high,
        })
    });
    let boxes: Vec<Window> = strips.collect();
    match boxes.len() {
        1 => Vec::new(),
        _ => boxes,
    }
}

/// From where to where the edges between two heights go. An edge along one of
/// them says nothing that those beside it do not.
fn reach(edges: &[(Point, Point)], (low, high): (f64, f64)) -> Option<(f64, f64)> {
    let mut found: Option<(f64, f64)> = None;
    for (from, to) in edges {
        let (from, to) = if from.y <= to.y {
            (from, to)
        } else {
            (to, from)
        };
        if from.y >= high - LEVEL || to.y <= low + LEVEL {
            continue;
        }
        let along = |y: f64| match to.y - from.y <= LEVEL {
            true => from.x,
            false => {
                let share = (y - from.y) / (to.y - from.y);
                from.x + (to.x - from.x) * share.clamp(0.0, 1.0)
            }
        };
        let (one, other) = (along(low), along(high));
        let (least, most) = found.unwrap_or((one, one));
        found = Some((least.min(one).min(other), most.max(one).max(other)));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::super::super::{contains, rectangle, PathOutline};
    use super::*;

    fn outline(corners: &[(f64, f64)]) -> Outline {
        let corners: Vec<Point> = corners.iter().map(|own| Point::new(own.0, own.1)).collect();
        let start = corners[0];
        let edges = corners.iter().skip(1).chain([&start]);
        let segments = edges.map(|&to| Curve::Line { to }).collect();
        Outline::Path(PathOutline { start, segments })
    }

    fn area(boxes: &[Window]) -> f64 {
        boxes.iter().map(|own| own.width() * own.height()).sum()
    }

    #[test]
    fn a_box_is_its_own_window() {
        assert_eq!(cover(&rectangle(Point::new(1.0, 2.0), 3.0, 4.0)), []);
    }

    #[test]
    fn an_outline_with_steps_is_covered_exactly() {
        // A box with a smaller one on top of it.
        let hat = outline(&[
            (0.0, 0.0),
            (4.0, 0.0),
            (4.0, 1.0),
            (3.0, 1.0),
            (3.0, 3.0),
            (1.0, 3.0),
            (1.0, 1.0),
            (0.0, 1.0),
        ]);
        let boxes = cover(&hat);
        assert_eq!(boxes.len(), 2, "{boxes:?}");
        assert!((area(&boxes) - 8.0).abs() < 1e-9, "{boxes:?}");
    }

    #[test]
    fn slanted_and_round_outlines_are_covered_with_little_more() {
        let diamond = outline(&[(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)]);
        let disc = Outline::Circle {
            center: Point::new(0.0, 0.0),
            radius: 1.0,
        };
        for (shape, most) in [(diamond, 2.8), (disc, 3.7)] {
            let boxes = cover(&shape);
            assert!(area(&boxes) < most, "{}", area(&boxes));
            for x in -20..=20 {
                for y in -20..=20 {
                    let at = Point::new(f64::from(x) / 20.0, f64::from(y) / 20.0);
                    let mut boxes = boxes.iter();
                    let is_in = boxes.any(|own| own.contains_x(at.x) && own.contains_y(at.y));
                    assert!(is_in || !contains(&shape, at), "{at:?}");
                }
            }
        }
    }
}
