//! Places where copper is narrower than it should be.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::islands::Joined;
use super::{distance, Cells, Grid, Point, Window};

/// So many cells lie side by side in the least width, at the first look and at
/// the second.
const ROUGH: f64 = 8.0;
const FINE: f64 = 24.0;
/// How many times finer the narrowest place is measured.
const FINER: f64 = 4.0;
/// Lengths as shares of the least width: how far around a point is looked at,
/// how far from it a narrow place can be, and how far the copper has to go on
/// behind one. Less than that is only a bump.
const AROUND: f64 = 2.7;
const NEAR: f64 = 1.5;
const BEHIND: f64 = 1.2;

/// Where copper is narrower than on both sides of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Neck {
    pub at: Point,
    pub width: f64,
}

/// The necks near any of the points that are narrower than `least`, the
/// narrowest first. `copper` names the cells of any grid that are copper. A
/// long narrow place is one neck.
pub fn necks(near: &[Point], least: f64, copper: Cells<'_>) -> Vec<Neck> {
    // Most places are wide, and few cells are enough to see that.
    let rough = near.iter().flat_map(|&at| {
        let look = Look::at(at, least, least / ROUGH, copper);
        look.suspects(at, least + 2.0 * look.grid.step)
    });
    let suspects = thinned(rough, least / 3.0).into_iter();
    apart(suspects.flat_map(|at| fine_necks(at, least, copper)), least)
}

/// Of points in the same square of a grid the first.
fn thinned(points: impl Iterator<Item = Point>, square: f64) -> Vec<Point> {
    let mut found: BTreeMap<[i64; 2], Point> = BTreeMap::new();
    for at in points {
        let square = [at.x, at.y].map(|mm| (mm / square).floor() as i64);
        found.entry(square).or_insert(at);
    }
    found.into_values().collect()
}

/// Of necks that are closer to each other than `least` the narrowest.
fn apart(found: impl Iterator<Item = Neck>, least: f64) -> Vec<Neck> {
    let mut found: Vec<Neck> = found.collect();
    found.sort_by(|one, other| one.width.total_cmp(&other.width));
    let mut joined = Joined::new(found.len());
    for (index, neck) in found.iter().enumerate() {
        for (other, beside) in found.iter().enumerate().skip(index + 1) {
            if distance(neck.at, beside.at) < least {
                joined.join(index as u32, other as u32);
            }
        }
    }
    let mut taken = BTreeSet::new();
    let found = found.into_iter().enumerate();
    let found = found.filter(|(index, _)| taken.insert(joined.root(*index as u32)));
    found.map(|(_, neck)| neck).collect()
}

fn fine_necks(near: Point, least: f64, copper: Cells<'_>) -> Vec<Neck> {
    let look = Look::at(near, least, least / FINE, copper);
    let fine = look.grid.step / FINER;
    let found = look.necks(near, least, look.grid.step).0.into_iter();
    let found = found.filter_map(|cell| {
        let sides = nearest(look.sides(cell)?, look.grid.step, fine, copper);
        let width = distance(sides[0], sides[1]) - fine;
        // A gap that is narrower than a cell only looks like copper.
        if !(fine / 2.0..least).contains(&width) {
            return None;
        }
        // So far beside the narrowest place the copper is still too narrow.
        let beside = (least * least - width * width).sqrt();
        let [one, other] = sides;
        let is_neck = sides.iter().all(|side| bends(*side, beside, fine, copper));
        is_neck.then(|| Neck {
            at: Point::new((one.x + other.x) / 2.0, (one.y + other.y) / 2.0),
            width,
        })
    });
    found.collect()
}

/// The copper around a point, by the cells of a grid.
struct Look {
    grid: Grid,
    is_free: Vec<bool>,
}

impl Look {
    fn at(near: Point, least: f64, step: f64, copper: Cells<'_>) -> Self {
        let window = Window::square(near.x, near.y, 2.0 * AROUND * least);
        let grid = Grid::over(window, step);
        let is_free = free(&grid, copper);
        Self { grid, is_free }
    }

    /// Where a closer look can find a neck, or a way that is narrower than a
    /// cell between two parts.
    fn suspects(&self, near: Point, least: f64) -> Vec<Point> {
        if !self.is_free.contains(&true) {
            return Vec::new();
        }
        let (necks, parts) = self.necks(near, least, 0.0);
        let necks = necks.into_iter().map(|cell| self.grid.point(cell));
        necks.chain((parts > 1).then_some(near)).collect()
    }

    /// The cells in the middle of necks near a point, and how many parts the
    /// copper has. On both sides of a neck it is wider by more than `wider`.
    fn necks(&self, near: Point, least: f64, wider: f64) -> (Vec<usize>, usize) {
        let step = self.grid.step;
        // What is behind a neck has to be seen to be wider.
        let most = least + 4.0 * step;
        let widths = distances(&self.grid, &self.is_free, (most + step) / 2.0);
        let widths = widths.into_iter().map(|own| (2.0 * own - step).min(most));
        let mut widths: Vec<f64> = widths.collect();
        // Nobody knows how the copper goes on outside, so it is wide there.
        for (cell, width) in widths.iter_mut().enumerate() {
            let (row, column) = (cell / self.grid.columns, cell % self.grid.columns);
            let is_rim = row.min(column) == 0
                || row + 1 == self.grid.rows
                || column + 1 == self.grid.columns;
            if is_rim && *width > 0.0 {
                *width = f64::INFINITY;
            }
        }
        let (mut necks, parts) = Flood::over(&self.grid, &widths, least, wider).necks();
        necks.retain(|&cell| distance(self.grid.point(cell), near) <= NEAR * least);
        (necks, parts)
    }

    /// The free cells on both sides of the middle of a neck, those that are
    /// nearest.
    fn sides(&self, cell: usize) -> Option<[Point; 2]> {
        let at = self.grid.point(cell);
        let free = (0..self.grid.len()).filter(|&cell| self.is_free[cell]);
        let mut free: Vec<Point> = free.map(|cell| self.grid.point(cell)).collect();
        free.sort_by(|one, other| distance(*one, at).total_cmp(&distance(*other, at)));
        let one = *free.first()?;
        let reach = distance(one, at) + 2.0 * self.grid.step;
        let mut near = free.iter().take_while(|own| distance(**own, at) <= reach);
        let other = near.find(|other| {
            let along = (one.x - at.x) * (other.x - at.x) + (one.y - at.y) * (other.y - at.y);
            along < -0.5 * distance(one, at) * distance(**other, at)
        });
        Some([one, *other?])
    }
}

fn free(grid: &Grid, copper: Cells<'_>) -> Vec<bool> {
    let mut is_free = vec![true; grid.len()];
    copper(grid, &mut |span| is_free[span].fill(false));
    is_free
}

/// How far each cell is from the nearest marked one, up to `most`. What is
/// farther has an infinite distance.
pub fn distances(grid: &Grid, is_marked: &[bool], most: f64) -> Vec<f64> {
    let far = (most / grid.step).floor() as usize;
    let none = far + 1;
    // First only in the rows.
    let mut beside = vec![none; grid.len()];
    for row in (0..grid.len()).step_by(grid.columns.max(1)) {
        let mut take = |cell: usize, last: &mut usize| {
            *last = if is_marked[cell] {
                0
            } else {
                none.min(*last + 1)
            };
            beside[cell] = beside[cell].min(*last);
        };
        let (mut left, mut right) = (none, none);
        (row..row + grid.columns).for_each(|cell| take(cell, &mut left));
        (row..row + grid.columns)
            .rev()
            .for_each(|cell| take(cell, &mut right));
    }
    let square = |cells: usize| (cells * cells) as f64;
    let within = (most / grid.step).powi(2);
    let nearest = |cell: usize| {
        let (row, column) = (cell / grid.columns, cell % grid.columns);
        let rows = row.saturating_sub(far)..(row + far + 1).min(grid.rows);
        let rows = rows.map(|other| {
            square(beside[other * grid.columns + column]) + square(row.abs_diff(other))
        });
        let least = rows.fold(f64::INFINITY, f64::min);
        if least <= within {
            least.sqrt() * grid.step
        } else {
            f64::INFINITY
        }
    };
    (0..grid.len()).map(nearest).collect()
}

/// The free places nearest to each other within a step of two others.
fn nearest(sides: [Point; 2], step: f64, fine: f64, copper: Cells<'_>) -> [Point; 2] {
    let free = sides.map(|side| {
        let grid = Grid::over(Window::square(side.x, side.y, 3.0 * step), fine);
        let is_free = free(&grid, copper);
        let cells = (0..grid.len()).filter(|&cell| is_free[cell]);
        cells.map(|cell| grid.point(cell)).collect::<Vec<_>>()
    });
    let pairs = free[0]
        .iter()
        .flat_map(|one| free[1].iter().map(move |other| [*one, *other]));
    let nearest = pairs
        .min_by(|one, other| distance(one[0], one[1]).total_cmp(&distance(other[0], other[1])));
    nearest.unwrap_or(sides)
}

/// Whether the edge of the copper has a corner or a curve closer to a place on
/// it than `reach`. KiCad measures from corner to corner, and an arc has many.
fn bends(edge: Point, reach: f64, step: f64, copper: Cells<'_>) -> bool {
    let window = Window::square(edge.x, edge.y, 2.0 * reach);
    let grid = Grid::over(window.grown(2.0 * step), step);
    let is_free = free(&grid, copper);
    let is_edge = |cell: usize| {
        let mut is_edge = false;
        grid.around(cell, &mut |beside, _| is_edge |= !is_free[beside]);
        is_free[cell] && is_edge && distance(grid.point(cell), edge) <= reach
    };
    // Only the edge it is on, not one across from it.
    let mut is_new = vec![true; grid.len()];
    let enters = |cell: usize| std::mem::take(&mut is_new[cell]) && is_edge(cell);
    let cells = grid.reached(grid.cell(edge), enters).into_iter();
    let cells: Vec<Point> = cells.map(|cell| grid.point(cell)).collect();
    // How far they are from the straight line that fits them best.
    let count = cells.len().max(1) as f64;
    let middle = |of: fn(&Point) -> f64| cells.iter().map(of).sum::<f64>() / count;
    let (x, y) = (middle(|at| at.x), middle(|at| at.y));
    let sum = |of: &dyn Fn(f64, f64) -> f64| -> f64 {
        cells.iter().map(|at| of(at.x - x, at.y - y)).sum()
    };
    let turned = 2.0 * sum(&|x, y| x * y);
    let along = 0.5 * turned.atan2(sum(&|x, y| x * x - y * y));
    let (sine, cosine) = along.sin_cos();
    let aside = |at: &Point| ((at.y - y) * cosine - (at.x - x) * sine).abs();
    cells.iter().any(|at| aside(at) > 1.1 * step)
}

/// Copper that fills up from its widest places to the narrow ones. Where two
/// parts of it meet, or one part comes back to itself around a hole, is a neck.
struct Flood<'a> {
    grid: &'a Grid,
    widths: &'a [f64],
    least: f64,
    wider: f64,
    is_full: Vec<bool>,
    joined: Joined,
    /// By the cell that stands for all cells of the part.
    parts: Vec<Part>,
}

#[derive(Clone)]
struct Part {
    widest: f64,
    columns: Range<usize>,
    rows: Range<usize>,
}

impl Part {
    fn join(&mut self, other: &Self) {
        let both = |one: &Range<usize>, other: &Range<usize>| {
            one.start.min(other.start)..one.end.max(other.end)
        };
        self.widest = self.widest.max(other.widest);
        self.columns = both(&self.columns, &other.columns);
        self.rows = both(&self.rows, &other.rows);
    }
}

impl<'a> Flood<'a> {
    fn over(grid: &'a Grid, widths: &'a [f64], least: f64, wider: f64) -> Self {
        let parts = (0..grid.len()).map(|cell| {
            let (row, column) = (cell / grid.columns, cell % grid.columns);
            Part {
                widest: widths[cell],
                columns: column..column + 1,
                rows: row..row + 1,
            }
        });
        Self {
            grid,
            widths,
            least,
            wider,
            is_full: vec![false; grid.len()],
            joined: Joined::new(grid.len()),
            parts: parts.collect(),
        }
    }

    /// The cells where necks are, and how many parts are left in the end.
    fn necks(mut self) -> (Vec<usize>, usize) {
        // What is wide comes first, in any order.
        let copper = (0..self.grid.len()).filter(|&cell| self.widths[cell] > 0.0);
        let (wide, narrow): (Vec<usize>, Vec<usize>) =
            copper.partition(|&cell| self.widths[cell] >= self.least);
        for cell in wide {
            let (row, column) = (cell / self.grid.columns, cell % self.grid.columns);
            let above = row > 0;
            let before = [
                (column > 0).then(|| cell - 1),
                above.then(|| cell - self.grid.columns),
                (above && column > 0).then(|| cell - self.grid.columns - 1),
                (above && column + 1 < self.grid.columns).then(|| cell - self.grid.columns + 1),
            ];
            for other in before.into_iter().flatten() {
                if self.is_full[other] {
                    self.join(cell as u32, other as u32);
                }
            }
            self.is_full[cell] = true;
        }
        // Of a place that is as narrow all along, the middle of the grid is last.
        let middle = self.grid.window().center();
        let key = |cell: usize| {
            let far = distance(self.grid.point(cell), middle);
            ((self.widths[cell] / self.grid.step).round(), far)
        };
        let narrow = narrow.into_iter().map(|cell| (key(cell), cell));
        let mut order: Vec<((f64, f64), usize)> = narrow.collect();
        order.sort_unstable_by(|(one, _), (other, _)| {
            other.0.total_cmp(&one.0).then(other.1.total_cmp(&one.1))
        });
        let mut found = Vec::new();
        for (_, cell) in order {
            let beside: Vec<u32> = self.beside(cell);
            if self.is_neck(cell, &beside) {
                found.push(cell);
            }
            for part in beside {
                self.join(cell as u32, part);
            }
            self.is_full[cell] = true;
        }
        let stands =
            |cell: &usize| self.is_full[*cell] && self.joined.root(*cell as u32) == *cell as u32;
        let parts = (0..self.grid.len()).filter(stands).count();
        (found, parts)
    }

    /// The parts around a cell, one more than once when it comes from several
    /// sides.
    fn beside(&mut self, cell: usize) -> Vec<u32> {
        // Once around, each second one shares a side with the cell.
        const AROUND: [(isize, isize); 8] = [
            (1, 0),
            (1, 1),
            (0, 1),
            (-1, 1),
            (-1, 0),
            (-1, -1),
            (0, -1),
            (1, -1),
        ];
        let (row, column) = (cell / self.grid.columns, cell % self.grid.columns);
        let around = AROUND.map(|(right, down)| {
            let column = column.checked_add_signed(right);
            let column = column.filter(|column| *column < self.grid.columns)?;
            let row = row.checked_add_signed(down);
            let row = row.filter(|row| *row < self.grid.rows)?;
            Some(row * self.grid.columns + column).filter(|&other| self.is_full[other])
        });
        let gaps = (0..8).step_by(2).filter(|&side| around[side].is_none());
        let after = gaps.filter_map(|side| around[side + 1].or(around[(side + 2) % 8]));
        let mut parts: Vec<usize> = after.collect();
        // No gap at all: the cell is in the middle of one part.
        parts.extend(around[0].filter(|_| parts.is_empty()));
        let roots = parts.into_iter();
        roots.map(|other| self.joined.root(other as u32)).collect()
    }

    fn is_neck(&self, cell: usize, beside: &[u32]) -> bool {
        let goes_on = |part: &u32| self.goes_on(cell, &self.parts[*part as usize]);
        beside.len() > 1 && beside.iter().filter(|part| goes_on(part)).count() > 1
    }

    /// Whether a part gets wider behind a cell.
    fn goes_on(&self, cell: usize, part: &Part) -> bool {
        let (row, column) = (cell / self.grid.columns, cell % self.grid.columns);
        let far = |at: usize, cells: &Range<usize>| {
            at.abs_diff(cells.start).max(at.abs_diff(cells.end - 1))
        };
        let far = far(row, &part.rows).max(far(column, &part.columns));
        far as f64 * self.grid.step >= BEHIND * self.least
            && part.widest > self.widths[cell] + self.wider
    }

    fn join(&mut self, one: u32, other: u32) {
        let (one, other) = (self.joined.root(one), self.joined.root(other));
        if one != other {
            self.joined.join(one, other);
            let gone = self.parts[one as usize].clone();
            self.parts[other as usize].join(&gone);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{stadium, Outline};
    use super::*;

    const LEAST: f64 = 0.15;

    fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn found(near: Point, copper: &[Outline]) -> Vec<(f64, f64, f64)> {
        let found = necks(&[near], LEAST, &|grid, each| {
            for own in copper {
                grid.near(own, 0.0, &mut |span| each(span));
            }
        });
        let round = |mm: f64| (mm * 100.0).round() / 100.0;
        let found = found.into_iter();
        found
            .map(|own| (round(own.at.x), round(own.at.y), round(own.width)))
            .collect()
    }

    #[test]
    fn copper_that_only_meets_at_its_ends_has_a_neck() {
        // Two round ends of 0.4 mm that overlap by 0.02 mm.
        let left = stadium(at(-3.0, 0.0), at(-0.19, 0.0), 0.4);
        let right = stadium(at(0.19, 0.0), at(3.0, 0.0), 0.4);
        // 2 * sqrt(0.2² - 0.19²)
        let copper = [left, right.clone()];
        assert_eq!(found(at(0.05, 0.05), &copper), [(0.0, 0.0, 0.12)]);
        assert_eq!(found(at(1.0, 0.0), &copper), []);
        let longer = stadium(at(-3.0, 0.0), at(-0.1, 0.0), 0.4);
        assert_eq!(found(at(0.05, 0.05), &[longer, right]), []);
    }

    #[test]
    fn a_track_that_is_narrow_all_the_way_is_one() {
        let ends = [at(-2.0, 0.0), at(2.0, 0.0)];
        let pad = |center| Outline::Circle {
            center,
            radius: 1.95,
        };
        let copper = [pad(ends[0]), pad(ends[1]), stadium(ends[0], ends[1], 0.1)];
        let found = found(at(0.0, 0.0), &copper);
        assert!(
            !found.is_empty() && found.iter().all(|own| own.2 == 0.1),
            "{found:?}"
        );
    }

    #[test]
    fn copper_that_ends_behind_the_place_has_none() {
        let copper = [
            Outline::Circle {
                center: at(0.0, 0.0),
                radius: 0.5,
            },
            stadium(at(0.0, 0.0), at(0.6, 0.0), 0.1),
        ];
        assert_eq!(found(at(0.5, 0.0), &copper), []);
    }
}
