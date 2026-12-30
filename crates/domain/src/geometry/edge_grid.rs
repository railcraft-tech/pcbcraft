//! One outline with very many edges, and very many small circles beside it.

use std::collections::HashMap;

use super::separation::{circle_curve, curves};
use super::{contains, curve_box, outline_window, Curve, Outline, Point, Window};

const CELL_MM: f64 = 1.0;

/// The edges of an outline by the cells of a grid, so that a circle is measured
/// against those beside it only. A pour of a large board has hundreds of
/// thousands.
pub struct EdgeGrid<'a> {
    outline: &'a Outline,
    window: Window,
    cells: HashMap<(i64, i64), Vec<(Point, &'a Curve)>>,
}

impl<'a> EdgeGrid<'a> {
    /// None for a circle, which has no edges to sort.
    pub fn of(outline: &'a Outline) -> Option<Self> {
        let Outline::Path(path) = outline else {
            return None;
        };
        let mut cells: HashMap<(i64, i64), Vec<(Point, &Curve)>> = HashMap::new();
        for (start, curve) in curves(path) {
            for cell in cells_of(curve_box(start, curve)) {
                cells.entry(cell).or_default().push((start, curve));
            }
        }
        Some(Self {
            outline,
            window: outline_window(outline),
            cells,
        })
    }

    /// The gap that [`filled_separation`](super::filled_separation) measures from
    /// a circle, or None when it is more than `reach`.
    pub fn gap(&self, center: Point, radius: f64, reach: f64) -> Option<f64> {
        let around = Window::square(center.x, center.y, 2.0 * (radius + reach));
        let near = cells_of(around).filter_map(|cell| self.cells.get(&cell));
        let gaps = near
            .flatten()
            .map(|(start, curve)| circle_curve(center, radius, *start, curve).0);
        let gap = gaps.fold(f64::INFINITY, f64::min);
        let is_inside = || {
            let window = self.window;
            window.contains_x(center.x)
                && window.contains_y(center.y)
                && contains(self.outline, center)
        };
        if gap > 0.0 && is_inside() {
            return Some(0.0);
        }
        (gap <= reach).then_some(gap)
    }
}

fn cells_of(window: Window) -> impl Iterator<Item = (i64, i64)> {
    let cell = |mm: f64| (mm / CELL_MM).floor() as i64;
    let rows = cell(window.y_min)..=cell(window.y_max);
    rows.flat_map(move |row| {
        (cell(window.x_min)..=cell(window.x_max)).map(move |column| (column, row))
    })
}

#[cfg(test)]
mod tests {
    use super::super::{filled_separation, polygon, round_rect};
    use super::*;

    #[test]
    fn a_circle_has_the_same_gap_with_and_without_the_grid() {
        // Teeth of 0.7 mm, and a rectangle with round corners.
        let teeth = (0..40).flat_map(|index| {
            let x = f64::from(index) * 0.7;
            [Point::new(x, 0.0), Point::new(x + 0.35, 1.3)]
        });
        let ends = [Point::new(28.0, 9.0), Point::new(-1.0, 9.0)];
        let teeth = polygon(&teeth.chain(ends).collect::<Vec<_>>());
        let round = round_rect(Point::new(6.0, 5.0), 9.0, 7.0, 2.0, 0.0);
        for outline in [teeth, round] {
            let grid = EdgeGrid::of(&outline).unwrap();
            for index in 0..2000 {
                let center = Point::new(
                    f64::from(index % 50) * 0.63 - 2.0,
                    f64::from(index / 50) * 0.31 - 2.0,
                );
                let circle = Outline::Circle {
                    center,
                    radius: 0.3,
                };
                let exact = filled_separation(&circle, &outline).distance;
                let own = grid.gap(center, 0.3, 0.8);
                match own {
                    Some(own) => assert!((own - exact).abs() < 1e-9, "{center:?} {own} {exact}"),
                    None => assert!(exact > 0.8, "{center:?} {exact}"),
                }
            }
        }
        let circle = Outline::Circle {
            center: Point::new(0.0, 0.0),
            radius: 1.0,
        };
        assert!(EdgeGrid::of(&circle).is_none());
    }
}
