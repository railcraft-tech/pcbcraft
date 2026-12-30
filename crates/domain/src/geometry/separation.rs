//! Distance between filled outlines. Arcs are measured on their circle, not as chords.

use super::{
    add, angle_of, circle_circle as crossings, circle_through, contains, curve_box, distance,
    distance_to_segment, line_circle, on_arc, point_window_gap, scale, sub, window_gap, Curve,
    Outline, PathOutline, Point, Window,
};

const TOUCH: f64 = 1e-4;

/// Edges are skipped only when their boxes are this much farther apart than
/// the best gap, so rounding cannot skip the edge that decides.
const ROUNDING: f64 = 1e-9;

/// The same for a limit set before any edge is measured. An edge shorter than
/// 0.01 mm is measured from its start, which overstates its gap by up to that.
const SHORT_EDGE: f64 = 0.02;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Separation {
    pub distance: f64,
    pub at: Point,
}

/// Gap between two filled outlines; 0 when they touch, cross, or one holds
/// the other. When one holds the other, `at` is the middle of the inner one,
/// so a via inside a courtyard is reported where the via is.
pub fn filled_separation(a: &Outline, b: &Outline) -> Separation {
    // `boundary_gap` is symmetric and, for two paths, the costly part. Measure once.
    let gap = boundary_gap(a, b);
    let inner = if contains_other(a, b, gap.distance) {
        Some(b)
    } else if contains_other(b, a, gap.distance) {
        Some(a)
    } else {
        None
    };
    match inner {
        Some(inner) => Separation {
            distance: 0.0,
            at: middle(inner),
        },
        None => gap,
    }
}

/// Whether two filled outlines touch, cross, or hold each other. The distance of
/// two that cross is not always exactly 0.
pub fn overlap(a: &Outline, b: &Outline) -> bool {
    filled_separation(a, b).distance < 1e-6
}

fn middle(outline: &Outline) -> Point {
    let window = super::outline_window(outline);
    Point::new(
        (window.x_min + window.x_max) / 2.0,
        (window.y_min + window.y_max) / 2.0,
    )
}

/// Straight edges stay exact. Arcs become chords within 0.01 mm of the curve.
pub fn boundary_segments(outline: &Outline) -> Vec<(Point, Point)> {
    match outline {
        Outline::Circle { center, radius } => {
            let count = 24;
            (0..count)
                .map(|index| {
                    let a0 = std::f64::consts::TAU * (index as f64 / count as f64);
                    let a1 = std::f64::consts::TAU * ((index + 1) as f64 / count as f64);
                    (
                        Point::new(center.x + radius * a0.cos(), center.y + radius * a0.sin()),
                        Point::new(center.x + radius * a1.cos(), center.y + radius * a1.sin()),
                    )
                })
                .collect()
        }
        Outline::Path(path) => {
            let mut out = Vec::new();
            let mut cursor = path.start;
            for curve in &path.segments {
                match curve {
                    Curve::Line { to } => out.push((cursor, *to)),
                    Curve::Arc { to, mid } => {
                        if let Some((center, radius)) = circle_through(cursor, *mid, *to) {
                            let sweep = super::signed_sweep(cursor, *mid, *to, center);
                            let step = 0.01_f64.max(radius.abs() * 0.05);
                            let count = (sweep.abs() * radius / step).ceil().max(1.0) as usize;
                            let mut previous = cursor;
                            for index in 1..count {
                                let angle = angle_of(sub(cursor, center))
                                    + sweep * (index as f64 / count as f64);
                                let point = Point::new(
                                    center.x + radius * angle.cos(),
                                    center.y + radius * angle.sin(),
                                );
                                out.push((previous, point));
                                previous = point;
                            }
                            out.push((previous, *to));
                        } else {
                            out.push((cursor, *to));
                        }
                    }
                }
                cursor = match curve {
                    Curve::Line { to } | Curve::Arc { to, .. } => *to,
                };
            }
            out
        }
    }
}

/// Shortest distance one outline must move to stop overlapping the other.
/// Zero when the two only touch or stay apart.
///
/// `boundary_gap` cannot answer this: two crossing boundaries are zero apart, so
/// it reports 0 for every partial overlap and a number only under containment.
/// This is a separating-axis minimum translation distance instead. Exact for
/// convex outlines; a concave outline is measured on the axes of its own edges,
/// which can overstate the depth. Arcs and circles are measured on the polygon
/// [`boundary_segments`] gives them.
pub fn overlap_depth(a: &Outline, b: &Outline) -> f64 {
    let left = boundary_segments(a);
    let right = boundary_segments(b);
    let left_points = corners(&left);
    let right_points = corners(&right);
    if left_points.is_empty() || right_points.is_empty() {
        return 0.0;
    }
    let mut best = f64::MAX;
    for (start, end) in left.iter().chain(right.iter()) {
        let edge = sub(*end, *start);
        let length = (edge.x * edge.x + edge.y * edge.y).sqrt();
        if length < TOUCH {
            continue;
        }
        // Outward normal of this edge, unit length, so projections are millimetres.
        let axis = Point::new(-edge.y / length, edge.x / length);
        let (a_min, a_max) = project(&left_points, axis);
        let (b_min, b_max) = project(&right_points, axis);
        let overlap = (a_max - b_min).min(b_max - a_min);
        if overlap <= 0.0 {
            // This axis separates them, so they do not overlap at all.
            return 0.0;
        }
        if overlap < best {
            best = overlap;
        }
    }
    if best == f64::MAX {
        0.0
    } else {
        best
    }
}

fn corners(segments: &[(Point, Point)]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(segments.len() + 1);
    for (start, _) in segments {
        out.push(*start);
    }
    if let Some((_, end)) = segments.last() {
        out.push(*end);
    }
    out
}

fn project(points: &[Point], axis: Point) -> (f64, f64) {
    let mut min = f64::MAX;
    let mut max = f64::MIN;
    for point in points {
        let value = dot(*point, axis);
        if value < min {
            min = value;
        }
        if value > max {
            max = value;
        }
    }
    (min, max)
}

pub fn boundary_gap(a: &Outline, b: &Outline) -> Separation {
    match (a, b) {
        (
            Outline::Circle {
                center: ca,
                radius: ra,
            },
            Outline::Circle {
                center: cb,
                radius: rb,
            },
        ) => circle_circle(*ca, *ra, *cb, *rb),
        (Outline::Circle { center, radius }, Outline::Path(path))
        | (Outline::Path(path), Outline::Circle { center, radius }) => {
            circle_path(*center, *radius, path)
        }
        (Outline::Path(left), Outline::Path(right)) => path_path(left, right),
    }
}

/// `gap` is `boundary_gap(outer, inner)`, passed in so the caller measures it
/// once. It is tested first: walking a big outline to see what it contains is
/// the costly part, and touching outlines do not need it.
fn contains_other(outer: &Outline, inner: &Outline, gap: f64) -> bool {
    gap > TOUCH
        && match (outer, inner) {
            (Outline::Circle { center, radius }, other) => {
                distance(*center, anchor(other)) < *radius
            }
            (Outline::Path(_), other) => contains(outer, anchor(other)),
        }
}

fn circle_circle(ca: Point, ra: f64, cb: Point, rb: f64) -> Separation {
    let apart = distance(ca, cb);
    if apart < TOUCH {
        // Concentric: the gap is the same in every direction.
        return Separation {
            distance: (ra - rb).abs(),
            at: Point::new(ca.x + (ra + rb) / 2.0, ca.y),
        };
    }
    let dir = scale(sub(cb, ca), 1.0 / apart);
    let (gap, on_a, on_b) = if apart >= ra + rb {
        (
            apart - ra - rb,
            add(ca, scale(dir, ra)),
            sub(cb, scale(dir, rb)),
        )
    } else if apart <= (ra - rb).abs() {
        // Nested: the boundaries come closest on the side the inner circle is pushed to.
        let side = if ra >= rb { dir } else { scale(dir, -1.0) };
        (
            (ra - rb).abs() - apart,
            add(ca, scale(side, ra)),
            add(cb, scale(side, rb)),
        )
    } else {
        let at = crossings((ca, ra), (cb, rb))
            .first()
            .copied()
            .unwrap_or_else(|| midpoint(ca, cb));
        return Separation { distance: 0.0, at };
    };
    Separation {
        distance: gap,
        at: midpoint(on_a, on_b),
    }
}

fn midpoint(a: Point, b: Point) -> Point {
    Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

/// Midpoint of the gap between a circle of `radius` around `center` and `hit`,
/// or `hit` itself when the circle reaches it.
fn circle_gap_mid(center: Point, radius: f64, hit: Point) -> Point {
    let apart = distance(center, hit);
    if apart <= radius || apart < TOUCH {
        return hit;
    }
    let edge = add(center, scale(sub(hit, center), radius / apart));
    midpoint(edge, hit)
}

fn circle_path(center: Point, radius: f64, path: &PathOutline) -> Separation {
    let mut best = f64::MAX;
    let mut at = center;
    for (start, curve) in curves(path) {
        // A pour has thousands of edges and only a few are near.
        if point_window_gap(center, curve_box(start, curve)) - radius > best + ROUNDING {
            continue;
        }
        let (gap, hit) = circle_curve(center, radius, start, curve);
        if gap < best {
            best = gap;
            at = hit;
        }
    }
    Separation { distance: best, at }
}

/// From a circle to one edge, and the middle of the gap.
pub(super) fn circle_curve(
    center: Point,
    radius: f64,
    start: Point,
    curve: &Curve,
) -> (f64, Point) {
    match curve {
        Curve::Line { to } => point_segment(center, start, *to, radius),
        Curve::Arc { to, mid } => point_arc(center, start, *mid, *to, radius),
    }
}

fn point_segment(center: Point, start: Point, end: Point, radius: f64) -> (f64, Point) {
    let dist = distance_to_segment(center, start, end);
    let hit = closest_on_segment(center, start, end);
    (
        (dist - radius).max(0.0),
        circle_gap_mid(center, radius, hit),
    )
}

fn point_arc(center: Point, start: Point, mid: Point, end: Point, radius: f64) -> (f64, Point) {
    let Some((arc_center, arc_radius)) = circle_through(start, mid, end) else {
        return point_segment(center, start, end, radius);
    };
    let mut best = f64::MAX;
    let mut nearest = start;
    for candidate in [start, end] {
        let gap = (distance(center, candidate) - radius).max(0.0);
        if gap < best {
            best = gap;
            nearest = candidate;
        }
    }
    let toward = sub(center, arc_center);
    let length = distance(toward, Point::new(0.0, 0.0));
    if length > TOUCH {
        let on = add(arc_center, scale(toward, arc_radius / length));
        if on_arc(start, mid, end, arc_center, on) {
            let gap = (distance(center, on) - radius).max(0.0);
            if gap < best {
                best = gap;
                nearest = on;
            }
        }
    }
    (best, circle_gap_mid(center, radius, nearest))
}

fn path_path(left: &PathOutline, right: &PathOutline) -> Separation {
    // The gap is at most the distance between any two points of the outlines.
    // Edges farther than that from the whole other outline cannot decide, and
    // against a pour that is nearly all of them.
    let limit = nearest_corner(left.start, right).min(nearest_corner(right.start, left));
    let left_edges = edges_near(left, path_box(right), limit + SHORT_EDGE);
    let right_edges = edges_near(right, path_box(left), limit + SHORT_EDGE);
    let mut best = f64::MAX;
    let mut at = left.start;
    for (a0, a_curve, a_box) in &left_edges {
        for (b0, b_curve, b_box) in &right_edges {
            if window_gap(*a_box, *b_box) > best + ROUNDING {
                continue;
            }
            let (gap, hit) = curve_curve(*a0, a_curve, *b0, b_curve);
            if gap < best {
                best = gap;
                at = hit;
            }
        }
    }
    Separation { distance: best, at }
}

/// Each edge with the point it starts at.
pub(super) fn curves(path: &PathOutline) -> impl Iterator<Item = (Point, &Curve)> {
    let mut cursor = path.start;
    path.segments.iter().map(move |curve| {
        let start = cursor;
        cursor = match curve {
            Curve::Line { to } | Curve::Arc { to, .. } => *to,
        };
        (start, curve)
    })
}

fn nearest_corner(point: Point, path: &PathOutline) -> f64 {
    curves(path)
        .map(|(start, _)| distance(point, start))
        .fold(f64::MAX, f64::min)
}

/// Holds every edge; an arc counts with its whole circle.
pub(super) fn path_box(path: &PathOutline) -> Window {
    let empty = Window {
        x_min: f64::MAX,
        x_max: f64::MIN,
        y_min: f64::MAX,
        y_max: f64::MIN,
    };
    curves(path).fold(empty, |all, (start, curve)| {
        let edge = curve_box(start, curve);
        Window {
            x_min: all.x_min.min(edge.x_min),
            x_max: all.x_max.max(edge.x_max),
            y_min: all.y_min.min(edge.y_min),
            y_max: all.y_max.max(edge.y_max),
        }
    })
}

/// The edges whose box is within `limit` of `window`, in their order.
fn edges_near(path: &PathOutline, window: Window, limit: f64) -> Vec<(Point, &Curve, Window)> {
    curves(path)
        .map(|(start, curve)| (start, curve, curve_box(start, curve)))
        .filter(|(_, _, edge)| window_gap(*edge, window) <= limit)
        .collect()
}

fn curve_curve(a0: Point, a: &Curve, b0: Point, b: &Curve) -> (f64, Point) {
    match (a, b) {
        (Curve::Line { to: a1 }, Curve::Line { to: b1 }) => segment_segment(a0, *a1, b0, *b1),
        (Curve::Line { to: a1 }, Curve::Arc { to: b1, mid }) => segment_arc(a0, *a1, b0, *mid, *b1),
        (Curve::Arc { to: a1, mid }, Curve::Line { to: b1 }) => {
            let (gap, at) = segment_arc(b0, *b1, a0, *mid, *a1);
            (gap, at)
        }
        (Curve::Arc { to: a1, mid: am }, Curve::Arc { to: b1, mid: bm }) => {
            arc_arc(a0, *am, *a1, b0, *bm, *b1)
        }
    }
}

/// Exact gap between two isolated segments, and the midpoint of that gap.
/// Crossing or touching segments give 0 at the crossing point. Unlike the
/// path helper below, this is exact for parallel segments on their own.
pub fn segment_distance(a0: Point, a1: Point, b0: Point, b1: Point) -> (f64, Point) {
    let r = sub(a1, a0);
    let q = sub(b1, b0);
    let denom = r.x * q.y - r.y * q.x;
    if denom.abs() > 1e-12 {
        let w = sub(b0, a0);
        let s = (w.x * q.y - w.y * q.x) / denom;
        let t = (w.x * r.y - w.y * r.x) / denom;
        if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
            return (0.0, add(a0, scale(r, s)));
        }
    }
    [
        segment_point(a0, a1, b0),
        segment_point(a0, a1, b1),
        segment_point(b0, b1, a0),
        segment_point(b0, b1, a1),
    ]
    .into_iter()
    .min_by(|l, r| l.0.total_cmp(&r.0))
    .expect("four candidates")
}

fn segment_segment(a0: Point, a1: Point, b0: Point, b1: Point) -> (f64, Point) {
    let u = sub(a1, a0);
    let v = sub(b1, b0);
    let w = sub(a0, b0);
    let uu = dot(u, u);
    let vv = dot(v, v);
    let uv = dot(u, v);
    let uw = dot(u, w);
    let vw = dot(v, w);
    let denom = uu * vv - uv * uv;
    let (s, t) = if uu < TOUCH && vv < TOUCH {
        (0.0, 0.0)
    } else if uu < TOUCH {
        (0.0, (vw / vv).clamp(0.0, 1.0))
    } else if vv < TOUCH || denom.abs() < 1e-12 {
        // `b` is a point, or the two run parallel. Either way project `b0` onto
        // `a`. For a parallel pair that answer can overstate the gap, but every
        // outline here is closed, so a vertex of `a` nearest the inside of `b`
        // is also shared by an edge of `a` that is not parallel to `b`, and that
        // pair takes the branch below. The minimum over the path is exact.
        ((-uw / uu).clamp(0.0, 1.0), 0.0)
    } else {
        let s = ((uv * vw - vv * uw) / denom).clamp(0.0, 1.0);
        let t = ((uv * s + vw) / vv).clamp(0.0, 1.0);
        let s = ((uv * t - uw) / uu).clamp(0.0, 1.0);
        (s, t)
    };
    let pa = add(a0, scale(u, s));
    let pb = add(b0, scale(v, t));
    let gap = distance(pa, pb);
    (gap, Point::new((pa.x + pb.x) / 2.0, (pa.y + pb.y) / 2.0))
}

fn segment_arc(a0: Point, a1: Point, start: Point, mid: Point, end: Point) -> (f64, Point) {
    let Some((center, radius)) = circle_through(start, mid, end) else {
        return segment_segment(a0, a1, start, end);
    };
    if distance(a0, a1) > TOUCH {
        for crossing in line_circle(a0, a1, center, radius) {
            if distance_to_segment(crossing, a0, a1) < 1e-9
                && on_arc(start, mid, end, center, crossing)
            {
                return (0.0, crossing);
            }
        }
    }
    let mut best = f64::MAX;
    let mut at = start;
    for (gap, hit) in [segment_point(a0, a1, start), segment_point(a0, a1, end)] {
        if gap < best {
            best = gap;
            at = hit;
        }
    }
    let foot = closest_on_segment(center, a0, a1);
    let away = sub(foot, center);
    let length = distance(away, Point::new(0.0, 0.0));
    if length > TOUCH {
        let on = add(center, scale(away, radius / length));
        if on_arc(start, mid, end, center, on) {
            let gap = distance(foot, on);
            if gap < best {
                best = gap;
                at = Point::new((foot.x + on.x) / 2.0, (foot.y + on.y) / 2.0);
            }
        }
    }
    // The infinite line may miss the arc while an endpoint of the segment is closer
    // to the arc interior. Project the segment endpoints onto the arc as well.
    for end_point in [a0, a1] {
        let (gap, hit) = point_arc(end_point, start, mid, end, 0.0);
        if gap < best {
            best = gap;
            at = hit;
        }
    }
    (best, at)
}

/// Exact gap between two arcs. The minimum lies at a crossing of the arcs, on the
/// line through both centres (four pairings: near and far side of each circle),
/// or at an endpoint of one arc measured to the other arc.
fn arc_arc(a0: Point, am: Point, a1: Point, b0: Point, bm: Point, b1: Point) -> (f64, Point) {
    let (circle_a, circle_b) = match (circle_through(a0, am, a1), circle_through(b0, bm, b1)) {
        (Some(a), Some(b)) => (a, b),
        (None, Some(_)) => return segment_arc(a0, a1, b0, bm, b1),
        (Some(_), None) => return segment_arc(b0, b1, a0, am, a1),
        (None, None) => return segment_segment(a0, a1, b0, b1),
    };
    let ((ca, ra), (cb, rb)) = (circle_a, circle_b);
    for crossing in crossings(circle_a, circle_b) {
        if on_arc(a0, am, a1, ca, crossing) && on_arc(b0, bm, b1, cb, crossing) {
            return (0.0, crossing);
        }
    }
    let mut best = f64::MAX;
    let mut at = a0;
    for (gap, hit) in [
        point_arc(a0, b0, bm, b1, 0.0),
        point_arc(a1, b0, bm, b1, 0.0),
        point_arc(b0, a0, am, a1, 0.0),
        point_arc(b1, a0, am, a1, 0.0),
    ] {
        if gap < best {
            best = gap;
            at = hit;
        }
    }
    let apart = distance(ca, cb);
    if apart > TOUCH {
        let dir = scale(sub(cb, ca), 1.0 / apart);
        for side_a in [1.0, -1.0] {
            let on_a = add(ca, scale(dir, side_a * ra));
            if !on_arc(a0, am, a1, ca, on_a) {
                continue;
            }
            for side_b in [1.0, -1.0] {
                let on_b = add(cb, scale(dir, side_b * rb));
                if !on_arc(b0, bm, b1, cb, on_b) {
                    continue;
                }
                let gap = distance(on_a, on_b);
                if gap < best {
                    best = gap;
                    at = midpoint(on_a, on_b);
                }
            }
        }
    }
    (best, at)
}

fn segment_point(start: Point, end: Point, point: Point) -> (f64, Point) {
    let hit = closest_on_segment(point, start, end);
    (
        distance(hit, point),
        Point::new((hit.x + point.x) / 2.0, (hit.y + point.y) / 2.0),
    )
}

pub fn closest_on_segment(point: Point, start: Point, end: Point) -> Point {
    let length_sq = distance(start, end).powi(2);
    if length_sq < TOUCH {
        return start;
    }
    let t = ((point.x - start.x) * (end.x - start.x) + (point.y - start.y) * (end.y - start.y))
        / length_sq;
    add(start, scale(sub(end, start), t.clamp(0.0, 1.0)))
}

fn dot(a: Point, b: Point) -> f64 {
    a.x * b.x + a.y * b.y
}

pub(super) fn anchor(outline: &Outline) -> Point {
    match outline {
        Outline::Circle { center, .. } => *center,
        Outline::Path(path) => path.start,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{polygon, rectangle, round_rect, stadium};

    #[test]
    fn segment_distance_is_exact_for_side_by_side_parallel_segments() {
        let (gap, at) = segment_distance(
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(3.0, 0.5),
            Point::new(8.0, 0.5),
        );
        assert!((gap - 0.5).abs() < 1e-9, "{gap}");
        assert!((at.y - 0.25).abs() < 1e-9, "{at:?}");
    }

    #[test]
    fn segment_distance_is_zero_for_crossing_segments() {
        let (gap, at) = segment_distance(
            Point::new(-1.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(0.0, -1.0),
            Point::new(0.0, 1.0),
        );
        assert_eq!(gap, 0.0);
        assert!(at.x.abs() < 1e-9 && at.y.abs() < 1e-9);
    }

    #[test]
    fn segment_distance_measures_end_to_end_for_collinear_segments() {
        let (gap, _) = segment_distance(
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(1.3, 0.0),
            Point::new(2.0, 0.0),
        );
        assert!((gap - 0.3).abs() < 1e-9, "{gap}");
    }

    #[test]
    fn rectangles_report_the_parallel_gap() {
        let left = rectangle(Point::new(0.0, 0.0), 1.0, 1.0);
        let right = rectangle(Point::new(1.4, 0.0), 1.0, 1.0);
        let gap = filled_separation(&left, &right);
        assert!((gap.distance - 0.4).abs() < 1e-6, "{}", gap.distance);
    }

    #[test]
    fn a_circle_inside_a_rectangle_has_no_copper_gap() {
        let board = rectangle(Point::new(0.0, 0.0), 10.0, 10.0);
        let pad = Outline::Circle {
            center: Point::new(0.0, 0.0),
            radius: 0.5,
        };
        assert_eq!(filled_separation(&board, &pad).distance, 0.0);
        let edge = boundary_gap(&board, &pad).distance;
        assert!(edge > 4.0, "{edge}");
    }

    #[test]
    fn round_rect_corners_do_not_shrink_a_flat_gap() {
        let left = round_rect(Point::new(0.0, 0.0), 1.0, 0.4, 0.05, 0.0);
        let right = round_rect(Point::new(1.3, 0.0), 1.0, 0.4, 0.05, 0.0);
        let gap = filled_separation(&left, &right).distance;
        assert!((gap - 0.3).abs() < 1e-3, "{gap}");
    }

    #[test]
    fn overlapping_rectangles_report_the_shallow_axis() {
        // 1.9 wide each, centres 1.55 apart, so they interpenetrate 0.35 in x.
        let left = rectangle(Point::new(0.0, 0.0), 1.9, 1.9);
        let right = rectangle(Point::new(1.55, 0.0), 1.9, 1.9);
        // The two reasons the old plan's metric was wrong, recorded as assertions:
        // filled_separation collapses to zero, and so does boundary_gap, because
        // the boundaries cross.
        assert_eq!(filled_separation(&left, &right).distance, 0.0);
        assert!(boundary_gap(&left, &right).distance < 1e-9);
        let depth = overlap_depth(&left, &right);
        assert!((depth - 0.35).abs() < 1e-6, "{depth}");
    }

    #[test]
    fn outlines_that_stay_apart_have_no_overlap() {
        let left = rectangle(Point::new(0.0, 0.0), 1.0, 1.0);
        let right = rectangle(Point::new(1.4, 0.0), 1.0, 1.0);
        assert_eq!(overlap_depth(&left, &right), 0.0);
    }

    #[test]
    fn a_contained_outline_reports_its_escape_distance() {
        let board = rectangle(Point::new(0.0, 0.0), 10.0, 10.0);
        let pad = Outline::Circle {
            center: Point::new(0.0, 0.0),
            radius: 0.5,
        };
        // From the centre, the pad must travel half the board plus its own radius
        // to clear the outline.
        let depth = overlap_depth(&board, &pad);
        assert!((depth - 5.5).abs() < 0.05, "{depth}");
    }

    #[test]
    fn a_rotated_pair_is_measured_on_its_own_edges() {
        // Two unit squares turned 45 degrees, centres 1.2 apart along x. Their
        // own edge normals are the diagonals, so the depth is measured there and
        // is strictly shallower than the axis-aligned bounding boxes suggest.
        let half = 2.0_f64.sqrt() / 2.0;
        let diamond = |cx: f64| {
            polygon(&[
                Point::new(cx, -half),
                Point::new(cx + half, 0.0),
                Point::new(cx, half),
                Point::new(cx - half, 0.0),
            ])
        };
        let left = diamond(0.0);
        let right = diamond(1.2);
        let depth = overlap_depth(&left, &right);
        let bbox_overlap = 2.0 * half - 1.2;
        assert!(depth > 0.0, "{depth}");
        assert!(depth < bbox_overlap, "{depth} vs {bbox_overlap}");
        // On a diagonal axis the penetration is the gap scaled by cos(45).
        assert!((depth - bbox_overlap * half).abs() < 1e-6, "{depth}");
    }

    #[test]
    fn an_arc_corner_is_closer_than_the_bounding_box() {
        let left = polygon(&[
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(1.0, 1.0),
            Point::new(0.0, 1.0),
        ]);
        let right = round_rect(Point::new(1.2, 1.2), 0.4, 0.4, 0.1, 0.0);
        let gap = filled_separation(&left, &right).distance;
        let fillet = (2.0_f64.sqrt() - 1.0) * 0.1;
        assert!((gap - fillet).abs() < 1e-6, "{gap}");
    }

    fn on_circle(center: Point, radius: f64, angle: f64) -> Point {
        Point::new(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        )
    }

    /// Start, mid and end of an arc centred on `angle` with half-sweep `half`.
    fn arc(center: Point, radius: f64, angle: f64, half: f64) -> (Point, Point, Point) {
        (
            on_circle(center, radius, angle - half),
            on_circle(center, radius, angle),
            on_circle(center, radius, angle + half),
        )
    }

    fn arc_gap(a: (Point, Point, Point), b: (Point, Point, Point)) -> (f64, Point) {
        arc_arc(a.0, a.1, a.2, b.0, b.1, b.2)
    }

    #[test]
    fn arcs_on_overlapping_circles_that_do_not_touch_keep_their_gap() {
        // r=2 circles with centres 3 apart overlap, but these 0.3 rad arcs sit
        // 1.0 apart on the centre line and bend towards each other, so their
        // endpoints are the closest pair.
        let left = arc(Point::new(0.0, 0.0), 2.0, 0.0, 0.15);
        let right = arc(Point::new(3.0, 0.0), 2.0, std::f64::consts::PI, 0.15);
        let expected = 4.0 * 0.15_f64.cos() - 3.0;
        let (gap, at) = arc_gap(left, right);
        assert!((gap - expected).abs() < 1e-9, "{gap} vs {expected}");
        assert!((at.x - 1.5).abs() < 1e-9, "{at:?}");
        assert!(gap > 0.95, "{gap}");
        let (swapped, _) = arc_gap(right, left);
        assert!((swapped - expected).abs() < 1e-9, "{swapped}");
    }

    #[test]
    fn nested_arcs_are_measured_on_the_line_through_both_centres() {
        // Circle (1,0) r=3 sits inside circle (0,0) r=5. Facing arcs around
        // angle 0 are exactly 1.0 apart at (4,0) and (5,0).
        let outer = arc(Point::new(0.0, 0.0), 5.0, 0.0, 0.15);
        let inner = arc(Point::new(1.0, 0.0), 3.0, 0.0, 0.15);
        for (gap, at) in [arc_gap(outer, inner), arc_gap(inner, outer)] {
            assert!((gap - 1.0).abs() < 1e-9, "{gap}");
            assert!((at.x - 4.5).abs() < 1e-9 && at.y.abs() < 1e-9, "{at:?}");
        }
    }

    #[test]
    fn crossing_arcs_are_zero_apart_at_the_crossing() {
        let crossing_angle = (1.5_f64 / 2.0).acos();
        let left = arc(Point::new(0.0, 0.0), 2.0, crossing_angle, 0.3);
        let right = arc(
            Point::new(3.0, 0.0),
            2.0,
            std::f64::consts::PI - crossing_angle,
            0.3,
        );
        let (gap, at) = arc_gap(left, right);
        assert_eq!(gap, 0.0);
        let height = (4.0_f64 - 1.5 * 1.5).sqrt();
        assert!(
            (at.x - 1.5).abs() < 1e-9 && (at.y - height).abs() < 1e-9,
            "{at:?}"
        );
    }

    #[test]
    fn a_segment_crossing_an_arc_is_zero_apart() {
        let (start, mid, end) = arc(Point::new(0.0, 0.0), 2.0, std::f64::consts::FRAC_PI_2, 0.5);
        let (gap, at) = segment_arc(Point::new(0.0, 1.0), Point::new(0.0, 3.0), start, mid, end);
        assert_eq!(gap, 0.0);
        assert!(at.x.abs() < 1e-9 && (at.y - 2.0).abs() < 1e-9, "{at:?}");
    }

    #[test]
    fn circle_gap_point_is_the_midpoint_between_the_edges() {
        let big = Outline::Circle {
            center: Point::new(0.0, 0.0),
            radius: 3.0,
        };
        let small = Outline::Circle {
            center: Point::new(10.0, 0.0),
            radius: 1.0,
        };
        let gap = boundary_gap(&big, &small);
        assert!((gap.distance - 6.0).abs() < 1e-9, "{}", gap.distance);
        assert!(
            (gap.at.x - 6.0).abs() < 1e-9 && gap.at.y.abs() < 1e-9,
            "{:?}",
            gap.at
        );
    }

    #[test]
    fn nested_circle_gap_point_is_on_the_narrow_side() {
        let outer = Outline::Circle {
            center: Point::new(0.0, 0.0),
            radius: 5.0,
        };
        let inner = Outline::Circle {
            center: Point::new(2.0, 0.0),
            radius: 1.0,
        };
        for gap in [boundary_gap(&outer, &inner), boundary_gap(&inner, &outer)] {
            assert!((gap.distance - 2.0).abs() < 1e-9, "{}", gap.distance);
            assert!(
                (gap.at.x - 4.0).abs() < 1e-9 && gap.at.y.abs() < 1e-9,
                "{:?}",
                gap.at
            );
        }
    }

    #[test]
    fn circle_to_edge_gap_point_is_the_midpoint_between_the_edges() {
        let pad = Outline::Circle {
            center: Point::new(0.0, 0.0),
            radius: 1.0,
        };
        let block = rectangle(Point::new(3.0, 0.0), 2.0, 2.0);
        let gap = boundary_gap(&pad, &block);
        assert!((gap.distance - 1.0).abs() < 1e-9, "{}", gap.distance);
        assert!(
            (gap.at.x - 1.5).abs() < 1e-9 && gap.at.y.abs() < 1e-9,
            "{:?}",
            gap.at
        );
    }

    #[test]
    fn circle_to_arc_gap_point_is_the_midpoint_between_the_edges() {
        let pad = Outline::Circle {
            center: Point::new(0.0, 0.0),
            radius: 1.0,
        };
        // A half-disc of radius 1 around (3,0), bulging towards the pad.
        let bulge = Outline::Path(PathOutline {
            start: Point::new(3.0, -1.0),
            segments: vec![
                Curve::Arc {
                    to: Point::new(3.0, 1.0),
                    mid: Point::new(2.0, 0.0),
                },
                Curve::Line {
                    to: Point::new(3.0, -1.0),
                },
            ],
        });
        let gap = boundary_gap(&pad, &bulge);
        assert!((gap.distance - 1.0).abs() < 1e-9, "{}", gap.distance);
        assert!(
            (gap.at.x - 1.5).abs() < 1e-9 && gap.at.y.abs() < 1e-9,
            "{:?}",
            gap.at
        );
    }

    #[test]
    fn filled_separation_matches_measuring_each_containment_separately() {
        fn reference(a: &Outline, b: &Outline) -> Separation {
            let contained = |outer: &Outline, inner: &Outline| {
                contains_other(outer, inner, boundary_gap(outer, inner).distance)
            };
            if contained(a, b) {
                return Separation {
                    distance: 0.0,
                    at: middle(b),
                };
            }
            if contained(b, a) {
                return Separation {
                    distance: 0.0,
                    at: middle(a),
                };
            }
            boundary_gap(a, b)
        }
        let pad = |x: f64, y: f64, r: f64| Outline::Circle {
            center: Point::new(x, y),
            radius: r,
        };
        let shapes = [
            rectangle(Point::new(0.0, 0.0), 10.0, 10.0),
            rectangle(Point::new(1.4, 0.0), 1.0, 1.0),
            rectangle(Point::new(1.55, 0.0), 1.9, 1.9),
            round_rect(Point::new(0.3, -0.2), 1.0, 0.4, 0.1, 30.0),
            round_rect(Point::new(6.0, 0.0), 2.0, 1.0, 0.3, 0.0),
            stadium(Point::new(-2.0, 1.0), Point::new(2.0, 1.5), 0.4),
            stadium(Point::new(-20.0, 0.0), Point::new(20.0, 0.0), 30.0),
            pad(0.0, 0.0, 0.5),
            pad(0.2, 0.1, 8.0),
            pad(9.0, 9.0, 0.3),
        ];
        for a in &shapes {
            for b in &shapes {
                assert_eq!(filled_separation(a, b), reference(a, b), "{a:?} vs {b:?}");
            }
        }
    }

    /// Every edge against every edge, with nothing skipped.
    fn every_pair(a: &Outline, b: &Outline) -> Separation {
        let (Outline::Path(left), Outline::Path(right)) = (a, b) else {
            panic!("two paths");
        };
        let mut best = Separation {
            distance: f64::MAX,
            at: left.start,
        };
        for (a0, a_curve) in curves(left) {
            for (b0, b_curve) in curves(right) {
                let (distance, at) = curve_curve(a0, a_curve, b0, b_curve);
                if distance < best.distance {
                    best = Separation { distance, at };
                }
            }
        }
        best
    }

    /// Repeatable numbers from 0 to 1.
    fn numbers(mut seed: u64) -> impl FnMut() -> f64 {
        move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 1_000_000) as f64 / 1e6
        }
    }

    /// A pour of 400 short edges with a wavy border and, grown, rounded corners.
    fn pour(next: &mut impl FnMut() -> f64) -> Outline {
        let points: Vec<Point> = (0..400)
            .map(|index| {
                let angle = std::f64::consts::TAU * f64::from(index) / 400.0;
                let radius = 8.0 + next();
                Point::new(radius * angle.cos(), radius * angle.sin())
            })
            .collect();
        polygon(&points)
    }

    #[test]
    fn skipping_far_edges_changes_no_answer() {
        let mut next = numbers(11);
        let pours: Vec<Outline> = (0..3)
            .flat_map(|_| {
                let pour = pour(&mut next);
                let grown = crate::geometry::offset_outline(&pour, 0.2);
                [pour, grown]
            })
            .collect();
        let mut apart = 0;
        for _ in 0..40 {
            let at = Point::new(next() * 30.0 - 15.0, next() * 30.0 - 15.0);
            let to = Point::new(at.x + next() * 6.0 - 3.0, at.y + next() * 6.0 - 3.0);
            let track = stadium(at, to, 0.2);
            let pad = round_rect(at, 1.0 + next(), 0.6, 0.15, next() * 90.0);
            for other in pours.iter().chain([&pad]) {
                assert_eq!(boundary_gap(&track, other), every_pair(&track, other));
                assert_eq!(boundary_gap(other, &pad), every_pair(other, &pad));
                apart += usize::from(boundary_gap(&track, other).distance > 0.0);
            }
        }
        assert!(apart > 30, "{apart}");
    }

    #[test]
    fn a_circle_against_a_pour_is_measured_to_its_nearest_edge() {
        let mut next = numbers(5);
        let pour = crate::geometry::offset_outline(&pour(&mut next), 0.2);
        let Outline::Path(path) = &pour else {
            panic!("a path");
        };
        for _ in 0..200 {
            let center = Point::new(next() * 30.0 - 15.0, next() * 30.0 - 15.0);
            let nearest = curves(path)
                .map(|(start, curve)| match curve {
                    Curve::Line { to } => point_segment(center, start, *to, 0.3).0,
                    Curve::Arc { to, mid } => point_arc(center, start, *mid, *to, 0.3).0,
                })
                .fold(f64::MAX, f64::min);
            let circle = Outline::Circle {
                center,
                radius: 0.3,
            };
            assert_eq!(boundary_gap(&circle, &pour).distance, nearest);
        }
    }
}
