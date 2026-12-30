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

    /// Each piece as a solid of its own, with its name.
    pub fn split(&self) -> Vec<(&str, Self)> {
        if self.pieces.is_empty() {
            return vec![("", self.clone())];
        }
        let mut new = vec![u32::MAX; self.points.len()];
        let ends = self.pieces.iter().skip(1).map(|(first, _)| *first);
        let ends = ends.chain([self.triangles.len()]);
        let pieces = self.pieces.iter().zip(ends).map(|((first, name), end)| {
            let mut piece = Self::default();
            let own = &self.triangles[*first..end];
            for triangle in own {
                piece.triangles.push(triangle.map(|index| {
                    let known = &mut new[index as usize];
                    if *known == u32::MAX {
                        *known = piece.points.len() as u32;
                        piece.points.push(self.points[index as usize]);
                    }
                    *known
                }));
            }
            for index in own.iter().flatten() {
                new[*index as usize] = u32::MAX;
            }
            (name.as_str(), piece)
        });
        pieces.filter(|(_, piece)| !piece.is_empty()).collect()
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
    fn a_solid_comes_apart_into_its_pieces() {
        let mut one = block([0.0; 3], [1.0; 3]);
        assert_eq!(one.split(), [("", one.clone())]);
        one.pieces = vec![(0, "Lid".into())];
        let mut other = block([5.0, 0.0, 0.0], [1.0; 3]);
        other.pieces = vec![(0, "Wall".into())];
        let mut both = one.clone();
        both.add(&other);
        assert_eq!(both.extent().unwrap().max, Vector::new(6.0, 1.0, 1.0));
        let pieces = both.split();
        assert_eq!(
            pieces.iter().map(|own| own.0).collect::<Vec<_>>(),
            ["Lid", "Wall"]
        );
        for ((_, piece), whole) in pieces.iter().zip([&one, &other]) {
            assert_eq!(piece.points.len(), whole.points.len());
            assert_eq!(piece.extent(), whole.extent());
            assert_eq!(piece.triangles.len(), 12);
        }
    }
}
