//! The partial inductance of straight pieces of copper, alone and between each
//! two of them, as the textbooks have it (Grover; Hoer and Love). The current is
//! spread evenly over the width of a piece.
//!
//! Millimetres and nanohenries.

use crate::geometry::Point;

/// µ0 / 4π.
const NH_PER_MM: f64 = 0.1;
/// Pieces that are so many widths apart are the same as two thin wires.
const FAR: f64 = 4.0;
/// A strip and its image that are farther away than this, compared with the
/// distance between them, are calculated as one pair.
const IMAGE_IS_CLOSE: f64 = 0.3;
/// Two pieces that run closer to each other's direction than this are parallel.
const PARALLEL: f64 = 1e-6;
/// The mean distance of the points of a line from each other, as a part of its
/// length. A strip has the inductance of a wire with this radius.
const OWN_DISTANCE: f64 = 0.2231;

/// Flat copper between two places, at one height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
    pub from: Point,
    pub to: Point,
    pub width: f64,
    pub z: f64,
}

/// The wall of a hole.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tube {
    pub at: Point,
    pub radius: f64,
    pub bottom: f64,
    pub top: f64,
}

impl Strip {
    pub fn length(&self) -> f64 {
        (self.to.x - self.from.x).hypot(self.to.y - self.from.y)
    }

    fn way(&self) -> Point {
        Point::new(self.to.x - self.from.x, self.to.y - self.from.y)
    }

    fn direction(&self) -> Point {
        let (own, length) = (self.way(), self.length());
        Point::new(own.x / length, own.y / length)
    }

    /// What a current in the one induces in the other. With itself it is the
    /// inductance of the strip. Below 0 when they run against each other.
    pub fn mutual(&self, other: &Self) -> f64 {
        self.induced(other, None)
    }

    /// The same above a plane at a height, or below it. An image of the other one
    /// behind the plane carries its current back.
    pub fn mutual_over(&self, other: &Self, plane: f64) -> f64 {
        self.induced(other, Some(2.0 * plane - other.z))
    }

    fn induced(&self, other: &Self, image: Option<f64>) -> f64 {
        // Half of the squares of a pour lie across the other half.
        if dot(self.way(), other.way()) == 0.0 {
            return 0.0;
        }
        let (a, b) = (self.direction(), other.direction());
        let cosine = dot(a, b);
        let sine = a.x * b.y - a.y * b.x;
        if cosine.abs() < PARALLEL {
            return 0.0;
        }
        if sine.abs() > PARALLEL {
            let own = self.inclined(other, cosine);
            return own - image.map_or(0.0, |z| self.inclined(&Self { z, ..*other }, cosine));
        }
        // In the frame of this strip: how far the other one lies beside it, and
        // where it begins and ends along it.
        let place = |at: Point| {
            let own = Point::new(at.x - self.from.x, at.y - self.from.y);
            (dot(own, a), a.x * own.y - a.y * own.x)
        };
        let ((start, beside), (end, _)) = (place(other.from), place(other.to));
        let ends = Along {
            length: self.length(),
            start: start.min(end),
            end: start.max(end),
        };
        let is_far = |apart: f64| apart > FAR * self.width.max(other.width);
        let at = |z: f64| {
            let high = z - self.z;
            let apart = beside.hypot(high);
            match is_far(apart) {
                true => wires(&ends, apart),
                false => tapes(&ends, [self.width, other.width], beside, high),
            }
        };
        let found = match image {
            None => at(other.z),
            Some(image) => {
                let [near, far] = [other.z, image].map(|z| beside.hypot(z - self.z));
                match is_far(near) && far - near < IMAGE_IS_CLOSE * near {
                    true => wire_and_image(&ends, near, far),
                    false => at(other.z) - at(image),
                }
            }
        };
        found * cosine.signum()
    }

    /// Two that meet at an angle, as wires in their middle: one of them exactly,
    /// the other one in steps.
    fn inclined(&self, other: &Self, cosine: f64) -> f64 {
        // Points and weights of Gauss for an integral from 0 to 1.
        const STEPS: [(f64, f64); 6] = [
            (0.033_765_242_9, 0.085_662_246_2),
            (0.169_395_306_8, 0.180_380_786_5),
            (0.380_690_407_0, 0.233_956_967_3),
            (0.619_309_593_0, 0.233_956_967_3),
            (0.830_604_693_2, 0.180_380_786_5),
            (0.966_234_757_1, 0.085_662_246_2),
        ];
        let along = self.direction();
        let length = self.length();
        // They can touch, and wires have no width.
        let least = OWN_DISTANCE * self.width.hypot(other.width) / 2_f64.sqrt();
        let high = other.z - self.z;
        let sum: f64 = STEPS
            .iter()
            .map(|(share, weight)| {
                let at = Point::new(
                    other.from.x + (other.to.x - other.from.x) * share - self.from.x,
                    other.from.y + (other.to.y - other.from.y) * share - self.from.y,
                );
                let before = dot(at, along);
                let beside = along.x * at.y - along.y * at.x;
                let apart = beside.hypot(high).hypot(least);
                let to_end = |mm: f64| (mm / apart).asinh();
                weight * (to_end(length - before) + to_end(before))
            })
            .sum();
        NH_PER_MM * cosine * other.length() * sum
    }
}

impl Tube {
    /// Between two walls, or of one with itself. The current goes the same way
    /// in both.
    pub fn mutual(&self, other: &Self) -> f64 {
        let apart = (self.at.x - other.at.x).hypot(self.at.y - other.at.y);
        // Around a wall the field is that of a wire in its middle.
        let apart = apart.max(self.radius).max(other.radius);
        let ends = Along {
            length: self.top - self.bottom,
            start: other.bottom - self.bottom,
            end: other.top - self.bottom,
        };
        wires(&ends, apart)
    }
}

/// One piece goes from 0 to its length, the other from `start` to `end`.
struct Along {
    length: f64,
    start: f64,
    end: f64,
}

impl Along {
    /// Adds what stands for each pair of ends.
    fn sum(&self, of: impl Fn(f64) -> f64) -> f64 {
        of(self.end) - of(self.end - self.length) - of(self.start) + of(self.start - self.length)
    }
}

/// Two thin wires side by side (Grover).
fn wires(ends: &Along, apart: f64) -> f64 {
    let own = |mm: f64| mm * (mm / apart).asinh() - mm.hypot(apart);
    NH_PER_MM * ends.sum(own)
}

/// The difference of `wires` at two distances that are about the same: its slope
/// between them. This is most of the work for a pour, and roots are fast.
fn wire_and_image(ends: &Along, near: f64, far: f64) -> f64 {
    let apart = (near + far) / 2.0;
    let slope = |mm: f64| (mm * mm + apart * apart).sqrt();
    NH_PER_MM * ends.sum(slope) * (far - near) / apart
}

/// Two flat strips side by side, one above the other, or one in the other (Hoer
/// and Love).
fn tapes(ends: &Along, [one, other]: [f64; 2], beside: f64, high: f64) -> f64 {
    // The other strip begins here, seen from the edge of the first one.
    let edge = beside + (one - other) / 2.0;
    let own = |mm: f64| {
        corner(edge - one, high, mm) - corner(edge + other - one, high, mm)
            + corner(edge + other, high, mm)
            - corner(edge, high, mm)
    };
    // The sum of `Along` has the signs the other way round here.
    NH_PER_MM / (one * other) * ends.sum(own)
}

fn corner(x: f64, high: f64, z: f64) -> f64 {
    let (xx, hh, zz) = (x * x, high * high, z * z);
    let far = (xx + hh + zz).sqrt();
    // ln(a + far), exact also when a is almost -far.
    let ln = |factor: f64, a: f64, rest: f64| {
        if factor == 0.0 {
            0.0
        } else if a >= 0.0 {
            factor * (a + far).ln()
        } else {
            factor * (rest / (far - a)).ln()
        }
    };
    let turned = match high == 0.0 {
        true => 0.0,
        false => x * high * z * (x * z / (high * far)).atan(),
    };
    ln((xx - hh) / 2.0 * z, z, xx + hh) + ln((zz - hh) / 2.0 * x, x, zz + hh)
        - (xx - 2.0 * hh + zz) * far / 6.0
        - turned
}

fn dot(a: Point, b: Point) -> f64 {
    a.x * b.x + a.y * b.y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_far_strip_and_its_image_are_the_difference_of_both() {
        let one = strip((0.0, 0.0), (1.0, 0.0), 0.2, 0.3);
        for (beside, along) in [(1.0, 0.0), (1.0, 3.0), (5.0, -2.0)] {
            let other = strip((along, beside), (along + 0.7, beside), 0.1, 0.3);
            let image = Strip { z: -0.3, ..other };
            let own = one.mutual_over(&other, 0.0);
            let wanted = one.mutual(&other) - one.mutual(&image);
            assert!((own - wanted).abs() < 0.01 * wanted, "{own} {wanted}");
        }
    }

    fn strip(from: (f64, f64), to: (f64, f64), width: f64, z: f64) -> Strip {
        Strip {
            from: Point::new(from.0, from.1),
            to: Point::new(to.0, to.1),
            width,
            z,
        }
    }

    fn assert_near(own: f64, wanted: f64, share: f64) {
        assert!(
            (own - wanted).abs() <= wanted.abs() * share,
            "{own} instead of {wanted}"
        );
    }

    /// Ruehli, "Inductance calculations in a complex integrated circuit
    /// environment", for a strip without thickness.
    fn ruehli(length: f64, width: f64) -> f64 {
        let u = length / width;
        let root = |own: f64| (own * own + 1.0).sqrt();
        let sum =
            3.0 * (u + root(u)).ln() + u * u + 1.0 / u + 3.0 * u * (1.0 / u + root(1.0 / u)).ln()
                - (u.powf(4.0 / 3.0) + u.powf(-2.0 / 3.0)).powf(1.5);
        0.2 * length * sum / 3.0
    }

    #[test]
    fn a_strip_has_the_inductance_of_the_textbook() {
        for (length, width) in [(1.0, 1.0), (10.0, 0.2), (0.3, 2.0), (50.0, 5.0)] {
            let own = strip((3.0, 1.0), (3.0 + length, 1.0), width, 0.1);
            assert_near(own.mutual(&own), ruehli(length, width), 1e-6);
        }
        // The rule of thumb for a wire in air.
        let long = strip((0.0, 0.0), (0.0, 10.0), 0.25, 0.0);
        assert!((0.8..1.0).contains(&(long.mutual(&long) / 10.0)));
    }

    #[test]
    fn a_strip_in_two_pieces_is_as_much_as_the_whole() {
        let whole = strip((0.0, 0.0), (4.0, 3.0), 0.5, 0.0);
        let one = strip((0.0, 0.0), (1.2, 0.9), 0.5, 0.0);
        let two = strip((1.2, 0.9), (4.0, 3.0), 0.5, 0.0);
        let sum = one.mutual(&one) + two.mutual(&two) + 2.0 * one.mutual(&two);
        assert_near(sum, whole.mutual(&whole), 1e-9);
        // Two halves side by side share the current.
        let left = strip((0.0, 0.0), (5.0, 0.0), 0.25, 0.0);
        let right = strip((0.0, 0.25), (5.0, 0.25), 0.25, 0.0);
        let both = strip((0.0, 0.125), (5.0, 0.125), 0.5, 0.0);
        let sum = (left.mutual(&left) + left.mutual(&right)) / 2.0;
        assert_near(sum, both.mutual(&both), 1e-9);
    }

    #[test]
    fn far_strips_are_wires_and_the_formulas_meet() {
        let own = strip((0.0, 0.0), (3.0, 0.0), 0.5, 0.0);
        let at = |beside: f64, high: f64| strip((1.0, beside), (5.0, beside), 0.5, high);
        for (beside, high) in [(2.0, 0.0), (0.0, 2.0), (1.5, 1.4)] {
            let near = own.mutual(&at(beside * 0.999, high * 0.999));
            let far = own.mutual(&at(beside * 1.001, high * 1.001));
            assert_near(near, far, 0.01);
        }
        let back = strip((5.0, 1.0), (1.0, 1.0), 0.5, 0.0);
        assert_near(own.mutual(&back), -own.mutual(&at(1.0, 0.0)), 1e-9);
        assert_near(back.mutual(&own), own.mutual(&back), 1e-9);
    }

    #[test]
    fn strips_at_an_angle_come_close_to_parallel_ones_and_across_there_is_nothing() {
        let own = strip((0.0, 0.0), (3.0, 0.0), 0.2, 0.0);
        let across = strip((3.0, 0.0), (3.0, 4.0), 0.2, 0.0);
        assert_eq!(own.mutual(&across), 0.0);
        let turned = |by: f64| strip((3.0, 0.0), (3.0 + 4.0 * by.cos(), 4.0 * by.sin()), 0.2, 0.0);
        assert_near(own.mutual(&turned(0.01)), own.mutual(&turned(0.0)), 0.03);
        assert_near(turned(0.8).mutual(&own), own.mutual(&turned(0.8)), 0.03);
    }

    #[test]
    fn a_wall_has_the_inductance_of_the_textbook() {
        let tube = |x: f64, bottom: f64, top: f64| Tube {
            at: Point::new(x, 0.0),
            radius: 0.15,
            bottom,
            top,
        };
        // 2l · (ln(2l / r) - 1), and what a short one has more.
        let own = tube(0.0, 0.0, 1.5);
        let ratio: f64 = 1.5 / 0.15;
        let wanted =
            0.2 * 1.5 * (ratio.asinh() - (1.0 + 1.0 / (ratio * ratio)).sqrt() + 1.0 / ratio);
        assert_near(own.mutual(&own), wanted, 1e-9);
        assert_near(
            own.mutual(&own),
            0.2 * 1.5 * ((2.0 * ratio).ln() - 1.0),
            0.06,
        );
        let halves = [tube(0.0, 0.0, 0.7), tube(0.0, 0.7, 1.5)];
        let sum = halves[0].mutual(&halves[0])
            + halves[1].mutual(&halves[1])
            + 2.0 * halves[0].mutual(&halves[1]);
        assert_near(sum, own.mutual(&own), 1e-9);
        let beside = own.mutual(&tube(1.0, 0.0, 1.5));
        assert!(beside > 0.0 && beside < own.mutual(&own) / 2.0);
    }
}
