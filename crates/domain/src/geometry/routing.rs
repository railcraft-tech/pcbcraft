//! Centerlines of routed tracks and the bend where two of them meet.

use super::{Outline, Point};

pub const JOIN_MM: f64 = 0.001;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackLayout {
    pub pieces: Vec<TrackPiece>,
    pub vias: Vec<ViaAt>,
    pub pads: Vec<PadAt>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackPiece {
    pub net: String,
    pub layer: String,
    /// Copper width in mm; 0 when the file gives none.
    pub width: f64,
    pub kind: PieceKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PieceKind {
    Segment {
        start: Point,
        end: Point,
    },
    Arc {
        start: Point,
        mid: Point,
        end: Point,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ViaAt {
    pub net: String,
    pub at: Point,
    pub layers: Vec<String>,
    /// Copper diameter in mm; 0 when the file gives none.
    pub size: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PadAt {
    pub net: String,
    pub reference: String,
    /// Pad number in the footprint, matching the netlist pin number.
    pub number: String,
    pub at: Point,
    pub layers: Vec<String>,
    /// The pad's copper on the board. Empty when its shape could not be read;
    /// then only `at` counts.
    pub outlines: Vec<Outline>,
}

/// Bend away from a straight line, in degrees. `0` is straight and `180` doubles back.
pub fn corner_degrees(vertex: Point, left: Point, right: Point) -> Option<f64> {
    let left = (left.x - vertex.x, left.y - vertex.y);
    let right = (right.x - vertex.x, right.y - vertex.y);
    let left_len = (left.0 * left.0 + left.1 * left.1).sqrt();
    let right_len = (right.0 * right.0 + right.1 * right.1).sqrt();
    if left_len < 1e-9 || right_len < 1e-9 {
        return None;
    }
    let dot = ((left.0 * right.0 + left.1 * right.1) / (left_len * right_len)).clamp(-1.0, 1.0);
    Some(180.0 - dot.acos().to_degrees())
}

/// How far the heading turns along the arc that passes through `mid`.
pub fn arc_sweep_degrees(start: Point, mid: Point, end: Point) -> Option<f64> {
    let (center, _) = circle(start, mid, end)?;
    let start_angle = angle_at(center, start);
    let mid_angle = angle_at(center, mid);
    let end_angle = angle_at(center, end);
    let to_end = ccw_delta(start_angle, end_angle);
    let to_mid = ccw_delta(start_angle, mid_angle);
    let sweep = if to_mid <= to_end {
        to_end
    } else {
        std::f64::consts::TAU - to_end
    };
    Some(sweep.to_degrees())
}

/// Unit direction of travel along the arc at `start` (`at_end` is false) or arriving at `end`.
pub fn arc_travel(start: Point, mid: Point, end: Point, at_end: bool) -> Option<Point> {
    let (center, _) = circle(start, mid, end)?;
    let start_angle = angle_at(center, start);
    let mid_angle = angle_at(center, mid);
    let end_angle = angle_at(center, end);
    let ccw = ccw_delta(start_angle, mid_angle) <= ccw_delta(start_angle, end_angle);
    let point = if at_end { end } else { start };
    let dx = point.x - center.x;
    let dy = point.y - center.y;
    let length = (dx * dx + dy * dy).sqrt();
    if length < 1e-9 {
        return None;
    }
    let (tx, ty) = if ccw { (-dy, dx) } else { (dy, -dx) };
    Some(Point::new(tx / length, ty / length))
}

fn circle(a: Point, b: Point, c: Point) -> Option<(Point, f64)> {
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
    let dx = center.x - a.x;
    let dy = center.y - a.y;
    Some((center, (dx * dx + dy * dy).sqrt()))
}

fn angle_at(center: Point, point: Point) -> f64 {
    (point.y - center.y).atan2(point.x - center.x)
}

fn ccw_delta(from: f64, to: f64) -> f64 {
    let mut delta = to - from;
    while delta < 0.0 {
        delta += std::f64::consts::TAU;
    }
    while delta >= std::f64::consts::TAU {
        delta -= std::f64::consts::TAU;
    }
    delta
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_straight_run_is_zero_and_a_right_angle_is_ninety() {
        let straight = corner_degrees(
            Point::new(1.0, 0.0),
            Point::new(0.0, 0.0),
            Point::new(2.0, 0.0),
        )
        .unwrap();
        assert!(straight.abs() < 1e-6, "{straight}");
        let right = corner_degrees(
            Point::new(1.0, 0.0),
            Point::new(0.0, 0.0),
            Point::new(1.0, 1.0),
        )
        .unwrap();
        assert!((right - 90.0).abs() < 1e-6, "{right}");
        let gentle = corner_degrees(
            Point::new(1.0, 0.0),
            Point::new(0.0, 0.0),
            Point::new(2.0, 1.0),
        )
        .unwrap();
        assert!((gentle - 45.0).abs() < 1e-6, "{gentle}");
    }

    #[test]
    fn a_quarter_circle_sweeps_ninety_degrees() {
        let diagonal = std::f64::consts::FRAC_1_SQRT_2;
        let sweep = arc_sweep_degrees(
            Point::new(1.0, 0.0),
            Point::new(diagonal, diagonal),
            Point::new(0.0, 1.0),
        )
        .unwrap();
        assert!((sweep - 90.0).abs() < 1e-4, "{sweep}");
    }
}
