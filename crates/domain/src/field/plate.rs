//! What a current and heat have in common: a board cut into bricks with one of
//! them for the thickness of each copper layer.

use std::collections::HashMap;

use super::{Barrel, Body, Stack};

/// Of copper at 20 °C, in siemens per metre.
pub const COPPER_SIEMENS: f64 = 5.8e7;
/// Copper on the wall of a hole.
const PLATING_MM: f64 = 0.02;
/// The share of copper in a brick is one of so many steps, because each step is
/// a material of its own. A track that is as wide as one brick is right to one
/// step at each of its sides, so eight of them were wrong by up to an eighth.
const SHARES: f64 = 128.0;

/// What a row of bricks is, from the back to the front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Copper(usize),
    /// The insulation under this copper layer.
    Slab(usize),
}

/// The heights of the bricks, and what is between two of them. Insulation that
/// is thicker than `thick` gets two bricks.
pub fn levels(stack: &Stack, thick: f64) -> (Vec<f64>, Vec<Level>) {
    let mut own = Vec::new();
    let mut z = vec![stack.copper[stack.copper.len() - 1].bottom];
    for (index, layer) in stack.copper.iter().enumerate().rev() {
        if let Some(slab) = stack.slabs.get(index) {
            if slab.top - slab.bottom > thick {
                z.push((slab.top + slab.bottom) / 2.0);
                own.push(Level::Slab(index));
            }
            z.push(slab.top);
            own.push(Level::Slab(index));
        }
        z.push(layer.top);
        own.push(Level::Copper(index));
    }
    (z, own)
}

/// Materials, each of them once.
#[derive(Debug, Default)]
pub struct Kinds {
    pub bodies: Vec<Body>,
    known: HashMap<(u64, u64), u16>,
}

impl Kinds {
    /// The number of a body, from 1.
    pub fn body(&mut self, conductivity: f64, source: f64) -> u16 {
        let key = (conductivity.to_bits(), source.to_bits());
        *self.known.entry(key).or_insert_with(|| {
            self.bodies.push(Body {
                conductivity,
                source,
            });
            u16::try_from(self.bodies.len()).expect("the values are rounded")
        })
    }
}

/// A share of copper as one of the steps. Less than half a step is nothing.
pub fn step_of(share: f64) -> f64 {
    (share * SHARES).round() / SHARES
}

/// With two digits, so that holes of one kind are one material.
pub fn rounded(value: f64) -> f64 {
    if value <= 0.0 {
        return 0.0;
    }
    let scale = 10_f64.powf(value.log10().floor() - 1.0);
    (value / scale).round() * scale
}

/// Lines that are evenly spaced, about `step` apart.
pub fn even(from: f64, to: f64, step: f64) -> Vec<f64> {
    let count = ((to - from) / step).ceil().max(1.0) as usize;
    let at = |index: usize| from + (to - from) * index as f64 / count as f64;
    (0..=count).map(at).collect()
}

/// The cell between lines that a place is in, or the nearest one.
pub fn cell(lines: &[f64], at: f64) -> usize {
    let above = lines.partition_point(|line| *line <= at);
    above.clamp(1, lines.len() - 1) - 1
}

/// The cells whose middle is in the hole, or the one that the hole is in.
pub fn cells_of(barrel: &Barrel, x: &[f64], y: &[f64]) -> Vec<(usize, usize)> {
    let radius = barrel.diameter / 2.0;
    let middle = |lines: &[f64], index: usize| (lines[index] + lines[index + 1]) / 2.0;
    let around = |lines: &[f64], at: f64| cell(lines, at - radius)..=cell(lines, at + radius);
    let mut own = Vec::new();
    for row in around(y, barrel.at.y) {
        for column in around(x, barrel.at.x) {
            let (dx, dy) = (
                middle(x, column) - barrel.at.x,
                middle(y, row) - barrel.at.y,
            );
            if dx.hypot(dy) <= radius {
                own.push((column, row));
            }
        }
    }
    if own.is_empty() {
        own.push((cell(x, barrel.at.x), cell(y, barrel.at.y)));
    }
    own
}

/// The copper in the wall of a hole, in square millimetres.
pub fn wall(barrel: &Barrel) -> f64 {
    std::f64::consts::PI * barrel.diameter * PLATING_MM
}

/// Of a cell, in square millimetres.
pub fn area(x: &[f64], y: &[f64], (column, row): (usize, usize)) -> f64 {
    (x[column + 1] - x[column]) * (y[row + 1] - y[row])
}

#[cfg(test)]
mod tests {
    use super::super::copper::tests::board;
    use super::*;
    use crate::geometry::{BoardFacts, Point};

    #[test]
    fn levels_go_from_the_back_to_the_front() {
        let own = board(&["F.Cu", "B.Cu"], Vec::new());
        let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
        let (z, own) = levels(&stack, 0.8);
        assert_eq!(z.len(), 5);
        assert!((z[4] - 1.6).abs() < 1e-9 && z[0].abs() < 1e-9, "{z:?}");
        let slab = Level::Slab(0);
        assert_eq!(own, [Level::Copper(1), slab, slab, Level::Copper(0)]);
    }

    #[test]
    fn a_small_hole_has_the_cell_that_it_is_in() {
        let lines = even(0.0, 10.0, 1.0);
        let mut own = Barrel {
            at: Point::new(2.2, 9.9),
            diameter: 0.3,
            net: None,
            layers: (0, 1),
        };
        assert_eq!(cells_of(&own, &lines, &lines), [(2, 9)]);
        own.diameter = 2.0;
        own.at = Point::new(5.0, 5.0);
        assert_eq!(cells_of(&own, &lines, &lines).len(), 4);
    }

    #[test]
    fn values_round_to_a_few_kinds() {
        assert_eq!(step_of(0.003), 0.0);
        assert_eq!(step_of(0.4), 0.3984375);
        assert!((rounded(123_456.0) - 120_000.0).abs() < 1e-6);
        let mut kinds = Kinds::default();
        assert_eq!(kinds.body(1.0, 0.0), 1);
        assert_eq!(kinds.body(1.0, 2.0), 2);
        assert_eq!(kinds.body(1.0, 0.0), 1);
    }
}
