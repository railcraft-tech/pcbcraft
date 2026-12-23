//! Growing and shrinking outlines by a distance: clearance halos, stroke
//! widths, and the board outline's inset. Straight edges stay exact; arcs
//! are offset as arcs.

use super::*;

pub(super) fn offset_path(path: &PathOutline, distance: f64) -> PathOutline {
    let edges = path_edges(path);
    if edges.is_empty() {
        return path.clone();
    }
    if edges.iter().all(|edge| matches!(edge, Edge::Line { .. })) {
        let mut points: Vec<Point> = Vec::new();
        if let Edge::Line { a, .. } = &edges[0] {
            points.push(*a);
        }
        for edge in &edges {
            if let Edge::Line { b, .. } = edge {
                if super::distance(*points.last().unwrap(), *b) > 1e-7 {
                    points.push(*b);
                }
            }
        }
        if points.len() >= 2 && super::distance(points[0], *points.last().unwrap()) < 1e-7 {
            points.pop();
        }
        if points.len() >= 3 {
            return offset_polygon(&points, distance);
        }
    }
    // The offset helpers assume a counterclockwise outline, so a positive distance grows it.
    let edges = if path_area(path) < 0.0 {
        reverse_edges(edges)
    } else {
        edges
    };
    offset_curved(&edges, distance).unwrap_or_else(|| path.clone())
}

/// In square millimetres. Arcs count as fine chords.
pub fn outline_area(outline: &Outline) -> f64 {
    match outline {
        Outline::Circle { radius, .. } => std::f64::consts::PI * radius * radius,
        Outline::Path(_) => {
            let sides = super::boundary_segments(outline);
            let sides = sides.iter().map(|(a, b)| a.x * b.y - b.x * a.y);
            (sides.sum::<f64>() / 2.0).abs()
        }
    }
}

fn path_area(path: &PathOutline) -> f64 {
    let mut points = vec![path.start];
    for curve in &path.segments {
        match curve {
            Curve::Line { to } => points.push(*to),
            Curve::Arc { to, mid } => {
                points.push(*mid);
                points.push(*to);
            }
        }
    }
    signed_area(&points)
}

fn reverse_edges(edges: Vec<Edge>) -> Vec<Edge> {
    edges
        .into_iter()
        .rev()
        .map(|edge| match edge {
            Edge::Line { a, b } => Edge::Line { a: b, b: a },
            Edge::Arc { a, b, mid } => Edge::Arc { a: b, b: a, mid },
        })
        .collect()
}

enum Edge {
    Line { a: Point, b: Point },
    Arc { a: Point, b: Point, mid: Point },
}

fn path_edges(path: &PathOutline) -> Vec<Edge> {
    let mut cursor = path.start;
    let mut edges = Vec::new();
    for curve in &path.segments {
        match curve {
            Curve::Line { to } => {
                if super::distance(cursor, *to) > 1e-9 {
                    edges.push(Edge::Line { a: cursor, b: *to });
                }
                cursor = *to;
            }
            Curve::Arc { to, mid } => {
                edges.push(Edge::Arc {
                    a: cursor,
                    b: *to,
                    mid: *mid,
                });
                cursor = *to;
            }
        }
    }
    edges
}

struct Corner {
    arrive: Point,
    leave: Point,
    mid: Option<Point>,
}

fn offset_polygon(points: &[Point], distance: f64) -> PathOutline {
    let points = if signed_area(points) < 0.0 {
        let mut reversed = points.to_vec();
        reversed.reverse();
        reversed
    } else {
        points.to_vec()
    };
    let count = points.len();
    let mut corners = Vec::with_capacity(count);
    for index in 0..count {
        let prev = points[(index + count - 1) % count];
        let current = points[index];
        let next = points[(index + 1) % count];
        let inward_dir = norm(sub(current, prev));
        let outward_dir = norm(sub(next, current));
        let n_in = right_normal(inward_dir);
        let n_out = right_normal(outward_dir);
        let arrive = add(current, scale(n_in, distance));
        let leave = add(current, scale(n_out, distance));
        let turn = cross(inward_dir, outward_dir);
        let convex = turn > 1e-8;
        let use_arc = if distance >= 0.0 { convex } else { !convex };
        if use_arc && super::distance(arrive, leave) > 1e-7 {
            let bisector = norm(add(n_in, n_out));
            let mid = add(current, scale(bisector, distance.abs()));
            corners.push(Corner {
                arrive,
                leave,
                mid: Some(mid),
            });
        } else {
            let hit = line_intersect(
                add(prev, scale(n_in, distance)),
                inward_dir,
                add(current, scale(n_out, distance)),
                outward_dir,
            )
            .unwrap_or(arrive);
            corners.push(Corner {
                arrive: hit,
                leave: hit,
                mid: None,
            });
        }
    }
    corners_to_path(&corners)
}

fn corners_to_path(corners: &[Corner]) -> PathOutline {
    let start = corners[0].arrive;
    let mut segments = Vec::new();
    let mut cursor = start;
    for (index, corner) in corners.iter().enumerate() {
        if index > 0 && super::distance(cursor, corner.arrive) > 1e-7 {
            segments.push(Curve::Line { to: corner.arrive });
            cursor = corner.arrive;
        }
        if let Some(mid) = corner.mid {
            if super::distance(cursor, corner.leave) > 1e-7 {
                segments.push(Curve::Arc {
                    to: corner.leave,
                    mid,
                });
                cursor = corner.leave;
            }
        }
    }
    if super::distance(cursor, start) > 1e-7 {
        segments.push(Curve::Line { to: start });
    }
    PathOutline { start, segments }
}

/// One offset edge. `circle` is set for arcs, so corners can be intersected exactly.
struct Offset {
    a: Point,
    b: Point,
    mid: Option<Point>,
    circle: Option<(Point, f64)>,
}

#[allow(clippy::needless_range_loop)]
fn offset_curved(edges: &[Edge], distance: f64) -> Option<PathOutline> {
    let mut offsets = Vec::new();
    for edge in edges {
        offsets.push(offset_edge(edge, distance)?);
    }
    let count = offsets.len();
    // Corners: round on the outer side, intersected on the inner side.
    let mut rounds: Vec<Option<Point>> = vec![None; count];
    for index in 0..count {
        let next = (index + 1) % count;
        let gap = super::distance(offsets[index].b, offsets[next].a);
        if gap <= 1e-6 {
            continue;
        }
        let vertex = edge_end(&edges[index]);
        let turn = cross(
            edge_tangent(&edges[index], true),
            edge_tangent(&edges[next], false),
        );
        let convex = turn > 0.0;
        let outer = if distance >= 0.0 { convex } else { !convex };
        let from = offsets[index].b;
        let to = offsets[next].a;
        if outer {
            let toward = norm(add(sub(from, vertex), sub(to, vertex)));
            rounds[index] = Some(add(vertex, scale(toward, distance.abs())));
            continue;
        }
        let hint = Point::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
        if let Some(hit) = intersect_offsets(&offsets[index], &offsets[next], hint) {
            offsets[index].b = hit;
            offsets[next].a = hit;
        }
    }
    let start = offsets[0].a;
    let mut segments = Vec::new();
    let mut cursor = start;
    for index in 0..count {
        let offset = &offsets[index];
        if super::distance(cursor, offset.a) > 1e-6 {
            match index.checked_sub(1).and_then(|previous| rounds[previous]) {
                Some(mid) => segments.push(Curve::Arc { to: offset.a, mid }),
                None => segments.push(Curve::Line { to: offset.a }),
            }
        }
        match offset.mid {
            Some(mid) => segments.push(Curve::Arc { to: offset.b, mid }),
            None => segments.push(Curve::Line { to: offset.b }),
        }
        cursor = offset.b;
    }
    if super::distance(cursor, start) > 1e-6 {
        match rounds[count - 1] {
            Some(mid) => segments.push(Curve::Arc { to: start, mid }),
            None => segments.push(Curve::Line { to: start }),
        }
    }
    Some(PathOutline { start, segments })
}

fn edge_end(edge: &Edge) -> Point {
    match edge {
        Edge::Line { b, .. } | Edge::Arc { b, .. } => *b,
    }
}

/// Unit direction of travel at the end (`at_end`) or the start of an edge.
fn edge_tangent(edge: &Edge, at_end: bool) -> Point {
    match edge {
        Edge::Line { a, b } => norm(sub(*b, *a)),
        Edge::Arc { a, b, mid } => {
            let Some((center, _)) = circle_through(*a, *mid, *b) else {
                return norm(sub(*b, *a));
            };
            let ccw = cross(sub(*mid, *a), sub(center, *a)) > 0.0;
            let point = if at_end { *b } else { *a };
            let radial = norm(sub(point, center));
            if ccw {
                Point::new(-radial.y, radial.x)
            } else {
                Point::new(radial.y, -radial.x)
            }
        }
    }
}

/// Where two offset edges meet, taken from the candidates nearest to `hint`.
fn intersect_offsets(first: &Offset, second: &Offset, hint: Point) -> Option<Point> {
    let candidates: Vec<Point> = match (first.circle, second.circle) {
        (None, None) => {
            let one = norm(sub(first.b, first.a));
            let two = norm(sub(second.b, second.a));
            line_intersect(first.a, one, second.a, two)
                .into_iter()
                .collect()
        }
        (Some((center, radius)), None) => line_circle(second.a, second.b, center, radius),
        (None, Some((center, radius))) => line_circle(first.a, first.b, center, radius),
        (Some(one), Some(two)) => circle_circle(one, two),
    };
    candidates
        .into_iter()
        .min_by(|left, right| {
            super::distance(*left, hint).total_cmp(&super::distance(*right, hint))
        })
        .filter(|hit| super::distance(*hit, hint) < 1.0 + super::distance(first.b, second.a))
}

fn offset_edge(edge: &Edge, distance: f64) -> Option<Offset> {
    match edge {
        Edge::Line { a, b } => {
            let normal = right_normal(norm(sub(*b, *a)));
            Some(Offset {
                a: add(*a, scale(normal, distance)),
                b: add(*b, scale(normal, distance)),
                mid: None,
                circle: None,
            })
        }
        Edge::Arc { a, b, mid } => {
            let (center, radius) = circle_through(*a, *mid, *b)?;
            let ccw = cross(sub(*mid, *a), sub(center, *a)) > 0.0;
            let grow = if ccw { distance } else { -distance };
            let grown = (radius + grow).max(0.0);
            let place = |point: Point| add(center, scale(norm(sub(point, center)), grown));
            Some(Offset {
                a: place(*a),
                b: place(*b),
                mid: Some(place(*mid)),
                circle: Some((center, grown)),
            })
        }
    }
}
