//! Connected areas of free cells, such as the pieces of a pour.

use std::collections::BTreeMap;
use std::ops::Range;

use super::{Grid, Window};

/// Two areas this many cells apart may still be joined by a way that is
/// narrower than a cell.
const APART: usize = 4;
/// How many times finer such a place is looked at.
const FINER: f64 = 8.0;

/// Takes cells, a row of them at a time.
pub type Each<'a> = &'a mut dyn FnMut(Range<usize>);
/// Names some of the cells of any grid.
pub type Cells<'a> = &'a dyn Fn(&Grid, Each<'_>);

/// Areas in which every point is free, by the cells of a grid.
#[derive(Debug, Clone, PartialEq)]
pub struct Islands {
    pub grid: Grid,
    /// The area of each cell, from 1. A closed cell has 0.
    of: Vec<u32>,
    /// The cells in each area. The area 0 has none.
    cells: Vec<usize>,
}

impl Islands {
    /// `close` names the cells of any grid that are not free. It is asked
    /// again for small places on a finer grid, where the first one cannot
    /// tell whether there is a way through.
    pub fn find(grid: Grid, close: Cells<'_>) -> Self {
        let mut of = labels(&grid, close);
        let mut joined = Joined::new(of.iter().copied().max().unwrap_or(0) as usize + 1);
        for (cell, one, other) in meetings(&grid, &of) {
            if joined.root(one) != joined.root(other) && meets(&grid, &of, close, cell, one, other)
            {
                joined.join(one, other);
            }
        }
        // Numbered anew, so that there are no gaps.
        let mut names: BTreeMap<u32, u32> = BTreeMap::new();
        let mut cells = vec![0];
        for own in of.iter_mut().filter(|own| **own != 0) {
            let next = cells.len() as u32;
            let name = *names.entry(joined.root(*own)).or_insert(next);
            if name == next {
                cells.push(0);
            }
            *own = name;
            cells[name as usize] += 1;
        }
        Self { grid, of, cells }
    }

    pub fn count(&self) -> usize {
        self.cells.len() - 1
    }

    /// The area a cell belongs to.
    pub fn at(&self, cell: usize) -> Option<u32> {
        Some(self.of[cell]).filter(|own| *own != 0)
    }

    /// In square millimetres.
    pub fn area(&self, island: u32) -> f64 {
        self.cells[island as usize] as f64 * self.grid.step * self.grid.step
    }

    /// The cells on the border of any area.
    pub fn border(&self) -> impl Iterator<Item = usize> + '_ {
        self.border_in(self.grid.window())
    }

    /// Those of them in a window.
    pub fn border_in(&self, window: Window) -> impl Iterator<Item = usize> + '_ {
        let on_border = |cell: &usize| {
            let mut beside = beside(&self.grid, *cell);
            self.of[*cell] != 0 && beside.any(|other| self.of[other] == 0)
        };
        self.grid.cells_in(window).filter(on_border)
    }

    /// The areas with everything closer to them than `reach`, in square
    /// millimetres, from the area 1. What two of them reach counts once.
    pub fn grown_areas(&self, reach: f64) -> Vec<f64> {
        let mut of = self.of.clone();
        let mut cells = self.cells.clone();
        // The area ends between its last cell and the next.
        let reach = reach + self.grid.step / 2.0;
        for cell in self.border() {
            let (own, at) = (self.of[cell], self.grid.point(cell));
            self.grid.around_line(at, at, reach, &mut |span| {
                for other in &mut of[span] {
                    if *other == 0 {
                        *other = own;
                        cells[own as usize] += 1;
                    }
                }
            });
        }
        let square = self.grid.step * self.grid.step;
        cells[1..].iter().map(|own| *own as f64 * square).collect()
    }
}

/// The free cells in groups that share a side.
fn labels(grid: &Grid, close: Cells<'_>) -> Vec<u32> {
    const FREE: u32 = u32::MAX;
    let mut of = vec![FREE; grid.len()];
    close(grid, &mut |span| of[span].fill(0));
    let mut next = 0;
    let mut open = Vec::new();
    for start in 0..of.len() {
        if of[start] != FREE {
            continue;
        }
        next += 1;
        of[start] = next;
        open.push(start);
        while let Some(cell) = open.pop() {
            for other in beside(grid, cell) {
                if of[other] == FREE {
                    of[other] = next;
                    open.push(other);
                }
            }
        }
    }
    of
}

/// The cells that share a side with one.
fn beside(grid: &Grid, cell: usize) -> impl Iterator<Item = usize> {
    let column = cell % grid.columns;
    let (columns, len) = (grid.columns, grid.len());
    [
        (column > 0).then(|| cell - 1),
        (column + 1 < columns).then(|| cell + 1),
        cell.checked_sub(columns),
        Some(cell + columns).filter(|below| *below < len),
    ]
    .into_iter()
    .flatten()
}

/// Closed cells where two areas come near each other, with both.
fn meetings(grid: &Grid, of: &[u32]) -> Vec<(usize, u32, u32)> {
    let mut near = of.to_vec();
    let mut edge: Vec<usize> = (0..of.len())
        .filter(|&cell| of[cell] != 0 && beside(grid, cell).any(|other| of[other] == 0))
        .collect();
    let mut found = Vec::new();
    for _ in 0..APART {
        let mut next = Vec::new();
        for cell in edge {
            for other in beside(grid, cell) {
                if near[other] == 0 {
                    near[other] = near[cell];
                    next.push(other);
                } else if near[other] != near[cell] {
                    found.push((other, near[cell], near[other]));
                }
            }
        }
        edge = next;
    }
    found
}

/// Whether there is a way between two areas around a cell, on a finer grid.
fn meets(grid: &Grid, of: &[u32], close: Cells<'_>, cell: usize, one: u32, other: u32) -> bool {
    let middle = grid.point(cell);
    let reach = (APART + 2) as f64 * grid.step;
    let window = Window {
        x_min: middle.x - reach,
        x_max: middle.x + reach,
        y_min: middle.y - reach,
        y_max: middle.y + reach,
    };
    let fine = Grid::over(window, grid.step / FINER);
    let parts = labels(&fine, close);
    let mut of_one = Vec::new();
    let mut of_other = Vec::new();
    for (own, part) in parts.iter().enumerate().filter(|(_, part)| **part != 0) {
        let point = fine.point(own);
        let Some(coarse) = grid.cell(point) else {
            continue;
        };
        // Only where both grids have the same point.
        let there = grid.point(coarse);
        if (there.x - point.x).abs() + (there.y - point.y).abs() > fine.step / 2.0 {
            continue;
        }
        if of[coarse] == one {
            of_one.push(*part);
        } else if of[coarse] == other {
            of_other.push(*part);
        }
    }
    of_one.iter().any(|part| of_other.contains(part))
}

/// Which of several areas are one.
pub(super) struct Joined(Vec<u32>);

impl Joined {
    pub(super) fn new(count: usize) -> Self {
        Self((0..count as u32).collect())
    }

    pub(super) fn root(&mut self, mut at: u32) -> u32 {
        while self.0[at as usize] != at {
            let above = self.0[self.0[at as usize] as usize];
            self.0[at as usize] = above;
            at = above;
        }
        at
    }

    pub(super) fn join(&mut self, one: u32, other: u32) {
        let (one, other) = (self.root(one), self.root(other));
        self.0[one as usize] = other;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{stadium, Outline, Point};
    use super::*;

    /// A square of 4 mm with a wall of round posts across it.
    fn posts(gap: f64, extra: impl Fn(&Grid, &mut dyn FnMut(Range<usize>)) + 'static) -> Islands {
        const RADIUS: f64 = 0.3;
        let pitch = 2.0 * RADIUS + gap;
        let window = Window {
            x_min: 0.0,
            x_max: 4.0,
            y_min: 0.0,
            y_max: 4.0,
        };
        Islands::find(Grid::over(window, 0.05), &move |grid, close| {
            extra(grid, close);
            for index in 0..12 {
                let post = Outline::Circle {
                    center: Point::new(index as f64 * pitch - 0.123, 2.02),
                    radius: RADIUS,
                };
                grid.near(&post, 0.0, &mut |span| close(span));
            }
        })
    }

    #[test]
    fn a_way_narrower_than_a_cell_joins_two_areas() {
        for (gap, count) in [(0.2, 1), (0.02, 1), (-0.01, 2), (-0.1, 2)] {
            let islands = posts(gap, |_, _| {});
            assert_eq!(islands.count(), count, "{gap}");
        }
    }

    #[test]
    fn areas_have_a_size_and_know_their_cells() {
        let wall = |grid: &Grid, close: &mut dyn FnMut(Range<usize>)| {
            let line = stadium(Point::new(1.0, -1.0), Point::new(1.0, 5.0), 0.2);
            grid.near(&line, 0.0, &mut |span| close(span));
        };
        let islands = posts(-0.1, wall);
        assert_eq!(islands.count(), 4);
        let at = |x: f64, y: f64| {
            let cell = islands.grid.cell(Point::new(x, y)).unwrap();
            islands.at(cell)
        };
        assert_eq!(at(1.0, 1.0), None);
        let all = [at(0.5, 0.5), at(3.0, 0.5), at(0.5, 3.5), at(3.0, 3.5)];
        let areas = all.map(|own| islands.area(own.unwrap()));
        assert!((areas[0] - 0.9 * 1.75).abs() < 0.15, "{areas:?}");
        assert!((areas[1] - 2.9 * 1.75).abs() < 0.3, "{areas:?}");
        assert_eq!(at(0.5, 0.5), at(0.2, 1.0));
    }
}
