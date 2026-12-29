//! Cells of a grid as one outline, to draw them.

use super::{polygon, Grid, Outline, Point};

/// Rows of cells below each other, each one run from the left to the right.
struct Patch {
    /// The first and the last column of each row.
    rows: Vec<(usize, usize)>,
    top: usize,
}

impl Grid {
    /// An outline around the cells that are marked, `None` without any. It goes
    /// around patches that have no holes, one after the other, and from one to
    /// the next on a line that it takes back at the end. So it is one closed
    /// line, and there is no seam between the patches.
    pub fn outline_of(&self, is_marked: &[bool]) -> Option<Outline> {
        let patches = self.patches(is_marked);
        let patches: Vec<Vec<Point>> = patches.iter().map(|own| self.around_patch(own)).collect();
        let starts: Vec<Point> = patches.iter().map(|points| points[0]).collect();
        let mut points = Vec::new();
        for (patch, start) in patches.iter().zip(&starts) {
            points.extend(patch);
            points.push(*start);
        }
        points.extend(starts.iter().rev().skip(1));
        (!points.is_empty()).then(|| polygon(&points))
    }

    fn patches(&self, is_marked: &[bool]) -> Vec<Patch> {
        let mut done = Vec::new();
        let mut open: Vec<Patch> = Vec::new();
        for row in 0..self.len() / self.columns.max(1) {
            let cells = &is_marked[row * self.columns..(row + 1) * self.columns];
            let runs = runs(cells);
            let meets = |patch: &Patch, run: &(usize, usize)| {
                let last = patch.rows[patch.rows.len() - 1];
                last.0 <= run.1 && run.0 <= last.1
            };
            // Only one run below one patch goes on with it.
            let next = |patch: &Patch| {
                let mut below = runs.iter().filter(|run| meets(patch, run));
                let run = *below.next()?;
                let above = open.iter().filter(|other| meets(other, &run)).count();
                (below.next().is_none() && above == 1).then_some(run)
            };
            let goes_on: Vec<_> = open.iter().map(next).collect();
            let new = runs.iter().filter(|run| !goes_on.contains(&Some(**run)));
            let new: Vec<Patch> = new
                .map(|run| Patch {
                    rows: vec![*run],
                    top: row,
                })
                .collect();
            let mut kept = Vec::new();
            for (mut patch, run) in open.into_iter().zip(goes_on) {
                match run {
                    Some(run) => {
                        patch.rows.push(run);
                        kept.push(patch);
                    }
                    None => done.push(patch),
                }
            }
            kept.extend(new);
            open = kept;
        }
        done.extend(open);
        done
    }

    fn around_patch(&self, patch: &Patch) -> Vec<Point> {
        let half = self.step / 2.0;
        let last = patch.rows.len() - 1;
        let side = |which: fn(&(usize, usize)) -> usize, aside: f64| -> Vec<Point> {
            let at = |row: usize| {
                let column = which(&patch.rows[row]);
                let at = self.point((patch.top + row) * self.columns + column);
                Point::new(at.x + aside, at.y)
            };
            let is_corner = |row: usize| {
                let own = at(row).x;
                row == 0 || row == last || at(row - 1).x != own || at(row + 1).x != own
            };
            let (first, end) = (at(0), at(last));
            let above = Point::new(first.x, first.y - half);
            let below = Point::new(end.x, end.y + half);
            let rows = (0..=last).filter(|&row| is_corner(row)).map(at);
            std::iter::once(above).chain(rows).chain([below]).collect()
        };
        let mut points = side(|run| run.1, half);
        points.extend(side(|run| run.0, -half).into_iter().rev());
        points
    }
}

/// The first and the last cell of each run of marked ones.
fn runs(cells: &[bool]) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for column in (0..cells.len()).filter(|&column| cells[column]) {
        match runs.last_mut() {
            Some(run) if run.1 + 1 == column => run.1 = column,
            _ => runs.push((column, column)),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::super::{contains, outline_area, Window};
    use super::*;

    #[test]
    fn an_outline_goes_around_a_ring_and_its_hole() {
        let grid = Grid::over(Window::square(0.0, 0.0, 4.0), 0.1);
        let away = |cell: usize| {
            let at = grid.point(cell);
            at.x.hypot(at.y)
        };
        let ring: Vec<bool> = (0..grid.len())
            .map(|cell| (0.5..1.5).contains(&away(cell)))
            .collect();
        // Above the hole, beside it on both sides, and below.
        assert_eq!(grid.patches(&ring).len(), 4);
        let outline = grid.outline_of(&ring).unwrap();
        for (cell, is_in) in ring.iter().enumerate() {
            let at = grid.point(cell);
            assert_eq!(contains(&outline, at), *is_in, "{at:?}");
        }
        let area = std::f64::consts::PI * (1.5 * 1.5 - 0.5 * 0.5);
        let drawn = outline_area(&outline);
        assert!((drawn - area).abs() < 0.1, "{drawn} is not {area}");
        assert!(grid.outline_of(&vec![false; grid.len()]).is_none());
    }
}
