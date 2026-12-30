//! Places and turns in space.

use std::ops::{Add, Mul, Sub};

use crate::footprint::Placed;
use crate::geometry::Point;

/// A place in space, or the way from one to another, in millimetres.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vector {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vector {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);

    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    /// Seen from above.
    pub fn flat(self) -> Point {
        Point::new(self.x, self.y)
    }

    pub(super) fn least(self, other: Self) -> Self {
        Self::new(
            self.x.min(other.x),
            self.y.min(other.y),
            self.z.min(other.z),
        )
    }

    pub(super) fn most(self, other: Self) -> Self {
        Self::new(
            self.x.max(other.x),
            self.y.max(other.y),
            self.z.max(other.z),
        )
    }
}

impl Add for Vector {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}

impl Sub for Vector {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

impl Mul<f64> for Vector {
    type Output = Self;

    fn mul(self, by: f64) -> Self {
        Self::new(self.x * by, self.y * by, self.z * by)
    }
}

/// How something lies in space: where its three axes lead, and where its zero is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    axes: [Vector; 3],
    at: Vector,
}

impl Pose {
    pub(super) fn new(axes: [Vector; 3], at: Vector) -> Self {
        Self { axes, at }
    }

    pub fn moved(by: Vector) -> Self {
        let axes = [
            Vector::new(1.0, 0.0, 0.0),
            Vector::new(0.0, 1.0, 0.0),
            Vector::new(0.0, 0.0, 1.0),
        ];
        Self { axes, at: by }
    }

    /// From the frame of a part to that of the board. The parts on the back
    /// hang under a board of this thickness.
    pub fn of_part(place: &Placed, thickness_mm: f64) -> Self {
        Self::at_height(place, if place.on_back { -thickness_mm } else { 0.0 })
    }

    /// Of something that lies flat at this height, face down when it is `on_back`:
    /// a part, or a whole board that is plugged into this one.
    pub fn at_height(place: &Placed, height_mm: f64) -> Self {
        let zero = place.on_board(Point::new(0.0, 0.0));
        let axis = |x: f64, y: f64| {
            let end = place.on_board(Point::new(x, y));
            Vector::new(end.x - zero.x, end.y - zero.y, 0.0)
        };
        let up = if place.on_back { -1.0 } else { 1.0 };
        Self {
            axes: [axis(1.0, 0.0), axis(0.0, 1.0), Vector::new(0.0, 0.0, up)],
            at: Vector::new(zero.x, zero.y, height_mm),
        }
    }

    /// Of a file with solids that somebody puts beside the board. The file is
    /// turned about its own x, then y, then z axis, in degrees and
    /// counter-clockwise when the axis points at you. Then its zero goes to `at`.
    pub fn of_file(at: Vector, turn_deg: [f64; 3]) -> Self {
        let [x, y, z] = turn_deg.map(|angle| angle.to_radians().sin_cos());
        let turned = |own: Vector| {
            let own = Vector::new(own.x, own.y * x.1 - own.z * x.0, own.y * x.0 + own.z * x.1);
            let own = Vector::new(own.x * y.1 + own.z * y.0, own.y, own.z * y.1 - own.x * y.0);
            Vector::new(own.x * z.1 - own.y * z.0, own.x * z.0 + own.y * z.1, own.z)
        };
        // The y of a drawing in CAD points up, that of a board down.
        let mirrored = |own: Vector| Vector::new(own.x, -own.y, own.z);
        let axis = |own: Vector| mirrored(turned(mirrored(own)));
        Self {
            axes: Self::moved(Vector::ZERO).axes.map(axis),
            at,
        }
    }

    pub fn place(&self, own: Vector) -> Vector {
        self.at + self.along(own)
    }

    /// The same way, turned but not moved.
    pub(super) fn along(&self, own: Vector) -> Vector {
        let [x, y, z] = self.axes;
        x * own.x + y * own.y + z * own.z
    }

    /// This pose inside of another one.
    pub fn within(&self, outer: &Self) -> Self {
        Self {
            axes: self.axes.map(|axis| outer.along(axis)),
            at: outer.place(self.at),
        }
    }
}

/// An upright box in space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extent {
    pub min: Vector,
    pub max: Vector,
}

impl Extent {
    pub fn around(points: impl IntoIterator<Item = Vector>) -> Option<Self> {
        let mut points = points.into_iter();
        let first = points.next()?;
        let one = Self {
            min: first,
            max: first,
        };
        Some(points.fold(one, |own, point| Self {
            min: own.min.least(point),
            max: own.max.most(point),
        }))
    }

    pub fn with(&self, other: &Self) -> Self {
        Self {
            min: self.min.least(other.min),
            max: self.max.most(other.max),
        }
    }

    pub fn grown(&self, by: f64) -> Self {
        let by = Vector::new(by, by, by);
        Self {
            min: self.min - by,
            max: self.max + by,
        }
    }

    pub fn middle(&self) -> Vector {
        (self.min + self.max) * 0.5
    }

    pub fn size(&self) -> Vector {
        self.max - self.min
    }

    pub fn contains(&self, point: Vector) -> bool {
        let one = Self {
            min: point,
            max: point,
        };
        self.gap(&one) <= 0.0
    }

    /// How far two boxes are apart, 0 when they meet.
    pub fn gap(&self, other: &Self) -> f64 {
        (self.min - other.max)
            .most(other.min - self.max)
            .most(Vector::ZERO)
            .length()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vector, b: Vector) -> bool {
        (a - b).length() < 1e-9
    }

    #[test]
    fn a_part_on_the_back_hangs_under_the_board() {
        let mut place = Placed {
            at: Point::new(100.0, 50.0),
            turn: 90.0,
            on_back: false,
        };
        let own = Vector::new(2.0, 1.0, 3.0);
        // Turned to the left: its x points up on the screen.
        let front = Pose::of_part(&place, 1.6).place(own);
        assert!(close(front, Vector::new(101.0, 48.0, 3.0)), "{front:?}");
        place.on_back = true;
        let back = Pose::of_part(&place, 1.6).place(own);
        assert!(close(back, Vector::new(99.0, 48.0, -4.6)), "{back:?}");
    }

    #[test]
    fn a_file_is_turned_about_its_own_axes_with_y_up() {
        let at = Vector::new(10.0, 20.0, 1.0);
        // As a file with y up has it at (3, 1, 2), read with y down.
        let own = Vector::new(3.0, -1.0, 2.0);
        let plain = Pose::of_file(at, [0.0; 3]).place(own);
        assert!(close(plain, Vector::new(13.0, 19.0, 3.0)), "{plain:?}");
        // To the left as seen from above: (-1, 3).
        let left = Pose::of_file(at, [0.0, 0.0, 90.0]).place(own);
        assert!(close(left, Vector::new(9.0, 17.0, 3.0)), "{left:?}");
        // Upside down about x: (3, -1, -2).
        let over = Pose::of_file(at, [180.0, 0.0, 0.0]).place(own);
        assert!(close(over, Vector::new(13.0, 21.0, -1.0)), "{over:?}");
        // y up in the file becomes z up on the board: (3, -2, 1).
        let raised = Pose::of_file(at, [90.0, 0.0, 0.0]).place(own);
        assert!(close(raised, Vector::new(13.0, 22.0, 2.0)), "{raised:?}");
    }

    #[test]
    fn a_pose_inside_another_is_both_after_each_other() {
        let inner = Pose::of_file(Vector::new(1.0, 2.0, 3.0), [10.0, 20.0, 30.0]);
        let outer = Pose::of_file(Vector::new(-4.0, 5.0, 0.5), [0.0, 50.0, 70.0]);
        let own = Vector::new(0.3, -0.7, 1.9);
        assert!(close(
            inner.within(&outer).place(own),
            outer.place(inner.place(own))
        ));
    }
}
