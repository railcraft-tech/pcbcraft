//! Placing outlines on the board and building stroked arcs.

use pcbcraft_domain::geometry::{rotate_point, Curve, Outline, PathOutline, Point};

/// Where a footprint sits: its local points are rotated, then moved.
#[derive(Clone, Copy)]
pub(super) struct Place {
    pub(super) at: Point,
    pub(super) rot: f64,
}

impl Place {
    pub(super) fn identity() -> Self {
        Self {
            at: Point::new(0.0, 0.0),
            rot: 0.0,
        }
    }

    pub(super) fn map_point(&self, local: Point) -> Point {
        // KiCad angles are counterclockwise with Y increasing downward.
        // rotate_point is counterclockwise with Y increasing upward, so the sign flips.
        let rotated = rotate_point(local, Point::new(0.0, 0.0), -self.rot);
        Point::new(rotated.x + self.at.x, rotated.y + self.at.y)
    }

    pub(super) fn map_outline(&self, outline: Outline) -> Outline {
        map_outline(outline, |point| self.map_point(point))
    }
}

pub(super) fn translate_outline(outline: Outline, by: Point) -> Outline {
    map_outline(outline, |point| Point::new(point.x + by.x, point.y + by.y))
}

/// Rotate about the local origin, counterclockwise with Y up.
pub(super) fn rotate_outline(outline: Outline, rotation_deg: f64) -> Outline {
    map_outline(outline, |point| {
        rotate_point(point, Point::new(0.0, 0.0), rotation_deg)
    })
}

/// Move every point of an outline; a circle keeps its radius.
fn map_outline(outline: Outline, map: impl Fn(Point) -> Point) -> Outline {
    match outline {
        Outline::Circle { center, radius } => Outline::Circle {
            center: map(center),
            radius,
        },
        Outline::Path(path) => Outline::Path(PathOutline {
            start: map(path.start),
            segments: path
                .segments
                .into_iter()
                .map(|curve| match curve {
                    Curve::Line { to } => Curve::Line { to: map(to) },
                    Curve::Arc { to, mid } => Curve::Arc {
                        to: map(to),
                        mid: map(mid),
                    },
                })
                .collect(),
        }),
    }
}

/// A stroked arc: a ring sector with round ends. None for a straight or zero-width arc.
pub(super) fn arc_copper(start: Point, mid: Point, end: Point, width: f64) -> Option<Outline> {
    if width <= 0.0 {
        return None;
    }
    let (center, radius) = circle_of(start, mid, end)?;
    let half = width / 2.0;
    let outer = radius + half;
    let inner = (radius - half).max(1e-4);
    let at = |point: Point, r: f64| {
        let dx = point.x - center.x;
        let dy = point.y - center.y;
        let length = (dx * dx + dy * dy).sqrt();
        Point::new(center.x + dx / length * r, center.y + dy / length * r)
    };
    // Counterclockwise in the file's own axes when the turn start -> mid -> end is positive.
    let ccw = (mid.x - start.x) * (end.y - mid.y) - (mid.y - start.y) * (end.x - mid.x) > 0.0;
    let forward = |point: Point| {
        let (dx, dy) = (point.x - center.x, point.y - center.y);
        let length = (dx * dx + dy * dy).sqrt();
        let (tx, ty) = if ccw { (-dy, dx) } else { (dy, -dx) };
        Point::new(tx / length, ty / length)
    };
    let end_tip = {
        let t = forward(end);
        Point::new(end.x + t.x * half, end.y + t.y * half)
    };
    let start_tip = {
        let t = forward(start);
        Point::new(start.x - t.x * half, start.y - t.y * half)
    };
    let start_outer = at(start, outer);
    Some(Outline::Path(PathOutline {
        start: start_outer,
        segments: vec![
            Curve::Arc {
                to: at(end, outer),
                mid: at(mid, outer),
            },
            Curve::Arc {
                to: at(end, inner),
                mid: end_tip,
            },
            Curve::Arc {
                to: at(start, inner),
                mid: at(mid, inner),
            },
            Curve::Arc {
                to: start_outer,
                mid: start_tip,
            },
        ],
    }))
}

fn circle_of(a: Point, b: Point, c: Point) -> Option<(Point, f64)> {
    let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
    if d.abs() < 1e-12 {
        return None;
    }
    let a2 = a.x * a.x + a.y * a.y;
    let b2 = b.x * b.x + b.y * b.y;
    let c2 = c.x * c.x + c.y * c.y;
    let center = Point::new(
        (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d,
        (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d,
    );
    Some((center, dist(center, a)))
}

pub(super) fn dist(a: Point, b: Point) -> f64 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    (dx * dx + dy * dy).sqrt()
}
