//! Bodies in space, made of triangles: what a 3D model, a case, or the bare
//! board takes up.
//!
//! Millimetres. On the board x and y are those of the board file, x to the right
//! and y down, and z goes up from the top of the board, so the bottom is at minus
//! its thickness. A part has a frame of its own, the one that
//! [`Footprint`](crate::footprint::Footprint) has: as if it lay on the front, not
//! turned, with z up from the side of the board that it is on. [`Pose::of_part`]
//! leads from there to the board.

mod fit;
mod glb;
mod stored;
mod touch;
mod tree;
mod vector;

pub use fit::{Fit, Height};
pub use glb::{read_glb, Component};
pub use stored::{from_bytes, to_bytes};
pub use touch::{meet, Meeting, ROUGH_MM};
pub use tree::Tree;
pub use vector::{Extent, Pose, Vector};

use crate::geometry::Point;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Solid {
    pub points: Vec<Vector>,
    /// The numbers of three points each.
    pub triangles: Vec<[u32; 3]>,
    /// What the file calls its pieces, such as `Lid`, with the number of the
    /// first triangle of each.
    pub pieces: Vec<(usize, String)>,
}

impl Solid {
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    /// The box around it, if there is something in it.
    pub fn extent(&self) -> Option<Extent> {
        Extent::around(self.points.iter().copied())
    }

    pub fn corners(&self, triangle: usize) -> [Vector; 3] {
        self.triangles[triangle].map(|index| self.points[index as usize])
    }

    /// The name of the piece that a triangle belongs to. Nobody needs it when
    /// there is only one.
    pub fn piece(&self, triangle: usize) -> Option<&str> {
        let next = self.pieces.partition_point(|(first, _)| *first <= triangle);
        let (_, name) = self.pieces.get(next.checked_sub(1)?)?;
        (self.pieces.len() > 1 && !name.is_empty()).then_some(name)
    }

    pub fn placed(&self, pose: &Pose) -> Self {
        Self {
            points: self.points.iter().map(|own| pose.place(*own)).collect(),
            triangles: self.triangles.clone(),
            pieces: self.pieces.clone(),
        }
    }

    pub fn add(&mut self, other: &Self) {
        let (points, triangles) = (self.points.len() as u32, self.triangles.len());
        self.points.extend(&other.points);
        let moved = other.triangles.iter();
        self.triangles
            .extend(moved.map(|own| own.map(|index| index + points)));
        let named = other.pieces.iter();
        self.pieces
            .extend(named.map(|(first, name)| (first + triangles, name.clone())));
    }

    /// An upright body over an outline without dents, such as a pin.
    pub fn prism(outline: &[Point], bottom: f64, top: f64) -> Self {
        let count = outline.len() as u32;
        if count < 3 {
            return Self::default();
        }
        let level = |z: f64| {
            let points = outline.iter();
            points.map(move |at| Vector::new(at.x, at.y, z))
        };
        let mut triangles = Vec::new();
        for index in 1..count - 1 {
            triangles.push([0, index + 1, index]);
            triangles.push([count, count + index, count + index + 1]);
        }
        for index in 0..count {
            let next = (index + 1) % count;
            triangles.push([index, next, count + next]);
            triangles.push([index, count + next, count + index]);
        }
        Self {
            points: level(bottom).chain(level(top)).collect(),
            triangles,
            pieces: Vec::new(),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A box with its corner at a place.
    pub(crate) fn block(at: [f64; 3], size: [f64; 3]) -> Solid {
        let ([x, y, z], [width, height, up]) = (at, size);
        let outline = [
            Point::new(x, y),
            Point::new(x + width, y),
            Point::new(x + width, y + height),
            Point::new(x, y + height),
        ];
        Solid::prism(&outline, z, z + up)
    }

    #[test]
    fn a_piece_is_named_only_beside_others() {
        let mut one = block([0.0; 3], [1.0; 3]);
        one.pieces = vec![(0, "Lid".into())];
        assert_eq!(one.piece(3), None);
        let mut other = block([5.0, 0.0, 0.0], [1.0; 3]);
        other.pieces = vec![(0, "Wall".into())];
        one.add(&other);
        assert_eq!(one.triangles.len(), 24);
        assert_eq!((one.piece(11), one.piece(12)), (Some("Lid"), Some("Wall")));
        assert_eq!(one.extent().unwrap().max, Vector::new(6.0, 1.0, 1.0));
    }
}
