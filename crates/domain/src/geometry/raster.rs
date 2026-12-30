//! Areas of the board as cells of a grid. Which cells are too close to an
//! outline is decided by their middle, exactly, not by what the grid covers.

use std::ops::Range;

use super::{
    circle_through, cross, distance, outline_window, signed_sweep, stadium_axis, sub, Curve,
    Outline, PathOutline, Point, Window,
};

/// What is this much closer than allowed is rounding.
const SLACK: f64 = 1e-6;
/// A chord stays this close to its arc.
const CHORD_MM: f64 = 1e-3;

/// Points in rows and columns. The point of a cell is its middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub origin: Point,
    pub step: f64,
    pub columns: usize,
    pub rows: usize,
}

impl Grid {
    /// The points in a window that are whole multiples of `step`.
    pub fn over(window: Window, step: f64) -> Self {
        let first = |low: f64| (low / step - 1e-9).ceil();
        let last = |high: f64| (high / step + 1e-9).floor();
        let count = |low: f64, high: f64| (last(high) - first(low) + 1.0).max(0.0) as usize;
        Self {
            origin: Point::new(first(window.x_min) * step, first(window.y_min) * step),
            step,
            columns: count(window.x_min, window.x_max),
            rows: count(window.y_min, window.y_max),
        }
    }

    pub fn len(&self) -> usize {
        self.columns * self.rows
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn point(&self, cell: usize) -> Point {
        Point::new(
            self.origin.x + (cell % self.columns) as f64 * self.step,
            self.origin.y + (cell / self.columns) as f64 * self.step,
        )
    }

    /// The cell whose middle is nearest, when the point is on the grid.
    pub fn cell(&self, point: Point) -> Option<usize> {
        let place = |value: f64, origin: f64, count: usize| {
            let index = ((value - origin) / self.step).round();
            (index >= 0.0 && index < count as f64).then_some(index as usize)
        };
        let column = place(point.x, self.origin.x, self.columns)?;
        let row = place(point.y, self.origin.y, self.rows)?;
        Some(row * self.columns + column)
    }

    /// The cells beside one, and whether they touch it with a corner only.
    #[inline]
    pub fn around(&self, cell: usize, each: &mut impl FnMut(usize, bool)) {
        let column = cell % self.columns;
        let (left, right) = (column > 0, column + 1 < self.columns);
        let mut row = |cell: usize, middle: bool| {
            if left {
                each(cell - 1, !middle);
            }
            if !middle {
                each(cell, false);
            }
            if right {
                each(cell + 1, !middle);
            }
        };
        row(cell, true);
        if cell >= self.columns {
            row(cell - self.columns, false);
        }
        if cell + self.columns < self.len() {
            row(cell + self.columns, false);
        }
    }

    /// The cells that can be reached from some, those with the fewest steps
    /// first. `enters` says yes to a cell that is open, and only once.
    pub fn reached(
        &self,
        from: impl IntoIterator<Item = usize>,
        mut enters: impl FnMut(usize) -> bool,
    ) -> Vec<usize> {
        let mut cells: Vec<usize> = from.into_iter().filter(|&cell| enters(cell)).collect();
        let mut done = 0;
        while let Some(&cell) = cells.get(done) {
            done += 1;
            self.around(cell, &mut |next, _| {
                if enters(next) {
                    cells.push(next);
                }
            });
        }
        cells
    }

    pub fn window(&self) -> Window {
        // Between two multiples of the step there is no point, but a place.
        let last = |count: usize| count.max(1) as f64 - 1.0;
        Window {
            x_min: self.origin.x,
            x_max: self.origin.x + last(self.columns) * self.step,
            y_min: self.origin.y,
            y_max: self.origin.y + last(self.rows) * self.step,
        }
    }

    /// The rows between two heights.
    fn rows_between(&self, low: f64, high: f64) -> Range<usize> {
        clamped(
            ((low - self.origin.y) / self.step).ceil(),
            ((high - self.origin.y) / self.step).floor(),
            self.rows,
        )
    }

    /// The cells of one row between two places.
    fn span(&self, row: usize, low: f64, high: f64) -> Range<usize> {
        let columns = clamped(
            ((low - self.origin.x) / self.step).ceil(),
            ((high - self.origin.x) / self.step).floor(),
            self.columns,
        );
        let start = row * self.columns;
        start + columns.start..start + columns.end
    }

    fn y(&self, row: usize) -> f64 {
        self.origin.y + row as f64 * self.step
    }

    /// The cells in a filled outline, and those closer to it than `reach`. A
    /// cell can come more than once.
    pub fn near(&self, outline: &Outline, reach: f64, each: &mut impl FnMut(Range<usize>)) {
        match outline {
            Outline::Circle { center, radius } => {
                self.around_line(*center, *center, radius + reach, each);
            }
            Outline::Path(path) => {
                if let Some((from, to, radius)) = stadium_axis(path) {
                    return self.around_line(from, to, radius + reach, each);
                }
                self.along(path, reach, each);
                let lines = self.lines(path);
                for row in self.crossed_rows(outline) {
                    for [from, to] in crossings(&lines, self.y(row)).as_chunks().0 {
                        each(self.span(row, *from, *to));
                    }
                }
            }
        }
    }

    /// The cells outside of an outline, and those in it that are closer to its
    /// line than `reach`.
    pub fn outside(&self, outline: &Outline, reach: f64, each: &mut impl FnMut(Range<usize>)) {
        let crossed = self.crossed_rows(outline);
        let lines = match outline {
            Outline::Circle { .. } => Vec::new(),
            Outline::Path(path) => self.lines(path),
        };
        for row in 0..self.rows {
            let mut from = row * self.columns;
            let end = from + self.columns;
            if crossed.contains(&row) {
                let y = self.y(row);
                let inside = match outline {
                    Outline::Circle { center, radius } => {
                        let half = (radius * radius - (y - center.y).powi(2)).max(0.0).sqrt();
                        vec![center.x - half, center.x + half]
                    }
                    Outline::Path(_) => crossings(&lines, y),
                };
                for [left, right] in inside.as_chunks().0 {
                    let span = self.span(row, *left, *right);
                    if !span.is_empty() {
                        each(from..span.start);
                        from = span.end;
                    }
                }
            }
            each(from..end);
        }
        match outline {
            Outline::Circle { center, radius } => {
                for cell in self.cells_in(outline_window(outline)) {
                    if distance(self.point(cell), *center) > radius - reach + SLACK {
                        each(cell..cell + 1);
                    }
                }
            }
            Outline::Path(path) => self.along(path, reach, each),
        }
    }

    /// The lines of a path that cross the heights of the grid. A pour has
    /// thousands, and a small grid meets few of them.
    fn lines(&self, path: &PathOutline) -> Vec<(Point, Point)> {
        let (low, high) = (self.origin.y, self.y(self.rows.max(1) - 1));
        let mut lines = Vec::new();
        let mut from = path.start;
        let mut line = |from: Point, to: Point| {
            if from.y.min(to.y) <= high && from.y.max(to.y) >= low {
                lines.push((from, to));
            }
        };
        for curve in &path.segments {
            let to = match curve {
                Curve::Line { to } => {
                    line(from, *to);
                    *to
                }
                Curve::Arc { to, mid } => {
                    let mut last = from;
                    for point in chords(from, *mid, *to) {
                        line(last, point);
                        last = point;
                    }
                    *to
                }
            };
            from = to;
        }
        line(from, path.start);
        lines
    }

    fn crossed_rows(&self, outline: &Outline) -> Range<usize> {
        let window = outline_window(outline);
        self.rows_between(window.y_min, window.y_max)
    }

    pub(super) fn cells_in(&self, window: Window) -> impl Iterator<Item = usize> + '_ {
        let rows = self.rows_between(window.y_min, window.y_max);
        rows.flat_map(move |row| self.span(row, window.x_min, window.x_max))
    }

    /// The cells closer to the line of a path than `reach`.
    fn along(&self, path: &PathOutline, reach: f64, each: &mut impl FnMut(Range<usize>)) {
        if reach <= SLACK {
            return;
        }
        let mut from = path.start;
        for curve in &path.segments {
            let to = match curve {
                Curve::Line { to } => {
                    self.around_line(from, *to, reach, each);
                    *to
                }
                Curve::Arc { to, mid } => {
                    self.around_arc((from, *mid, *to), reach, each);
                    *to
                }
            };
            from = to;
        }
        if from != path.start {
            self.around_line(from, path.start, reach, each);
        }
    }

    /// The cells closer to a straight line than `reach`.
    pub fn around_line(
        &self,
        from: Point,
        to: Point,
        reach: f64,
        each: &mut impl FnMut(Range<usize>),
    ) {
        let reach = reach - SLACK;
        if reach <= 0.0 {
            return;
        }
        let length = distance(from, to);
        // Beside the line is a rectangle, and around each end a circle. What
        // is near is convex, so it is one span in each row.
        let aside = if length > 0.0 {
            let scale = reach / length;
            Point::new((to.y - from.y) * scale, (from.x - to.x) * scale)
        } else {
            Point::new(0.0, 0.0)
        };
        let corner =
            |end: Point, sign: f64| Point::new(end.x + sign * aside.x, end.y + sign * aside.y);
        let corners = [
            corner(from, 1.0),
            corner(to, 1.0),
            corner(to, -1.0),
            corner(from, -1.0),
        ];
        for row in self.rows_between(from.y.min(to.y) - reach, from.y.max(to.y) + reach) {
            let y = self.y(row);
            let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
            let mut take = |x: f64| {
                low = low.min(x);
                high = high.max(x);
            };
            for end in [from, to] {
                let square = reach * reach - (y - end.y).powi(2);
                if square >= 0.0 {
                    take(end.x - square.sqrt());
                    take(end.x + square.sqrt());
                }
            }
            for (index, one) in corners.iter().enumerate() {
                let other = corners[(index + 1) % 4];
                if (one.y - y) * (other.y - y) <= 0.0 && one.y != other.y {
                    take(one.x + (other.x - one.x) * (y - one.y) / (other.y - one.y));
                }
            }
            if low <= high {
                each(self.span(row, low, high));
            }
        }
    }

    fn around_arc(
        &self,
        (from, mid, to): (Point, Point, Point),
        reach: f64,
        each: &mut impl FnMut(Range<usize>),
    ) {
        let Some((center, radius)) = circle_through(from, mid, to) else {
            return self.around_line(from, to, reach, each);
        };
        for end in [from, to] {
            self.around_line(end, end, reach, each);
        }
        let sector = Sector::new((from, mid, to), center);
        let reach = reach - SLACK;
        let least = (radius - reach).max(0.0).powi(2);
        let most = (radius + reach).powi(2);
        let arc = Outline::Path(PathOutline {
            start: from,
            segments: vec![Curve::Arc { to, mid }],
        });
        for cell in self.cells_in(outline_window(&arc).grown(reach)) {
            let point = self.point(cell);
            let arm = sub(point, center);
            let square = arm.x * arm.x + arm.y * arm.y;
            if (square <= least && least > 0.0) || square >= most {
                continue;
            }
            if sector.holds(point) {
                each(cell..cell + 1);
            }
        }
    }
}

/// The points that an arc is nearer to than its ends are, seen from its
/// centre. Without angles, because every cell is asked.
#[derive(Debug, Clone, Copy)]
pub(super) struct Sector {
    center: Point,
    from: Point,
    to: Point,
    turn: f64,
}

impl Sector {
    pub fn new((from, mid, to): (Point, Point, Point), center: Point) -> Self {
        Self {
            center,
            from: sub(from, center),
            to: sub(to, center),
            turn: signed_sweep(from, mid, to, center),
        }
    }

    pub fn holds(&self, point: Point) -> bool {
        let own = sub(point, self.center);
        let after = |one: Point, other: Point| cross(one, other) * self.turn.signum() >= 0.0;
        if self.turn.abs() <= std::f64::consts::PI {
            after(self.from, own) && after(own, self.to)
        } else {
            after(self.from, own) || after(own, self.to)
        }
    }
}

fn clamped(low: f64, high: f64, count: usize) -> Range<usize> {
    let start = low.max(0.0).min(count as f64) as usize;
    let end = (high + 1.0).max(0.0).min(count as f64) as usize;
    start..end.max(start)
}

/// Where the line at a height enters and leaves the path that some lines are
/// from, from left to right.
fn crossings(lines: &[(Point, Point)], y: f64) -> Vec<f64> {
    let crossed = lines
        .iter()
        .filter(|(from, to)| (from.y <= y) != (to.y <= y));
    let mut found: Vec<f64> = crossed
        .map(|(from, to)| from.x + (to.x - from.x) * (y - from.y) / (to.y - from.y))
        .collect();
    found.sort_by(f64::total_cmp);
    found
}

/// The points of an arc after its first, 16 or more for a whole circle.
fn chords(from: Point, mid: Point, to: Point) -> Vec<Point> {
    let Some((center, radius)) = circle_through(from, mid, to) else {
        return vec![to];
    };
    let sweep = signed_sweep(from, mid, to, center);
    let start = super::angle_of(sub(from, center));
    let widest = 2.0 * (1.0 - CHORD_MM / radius.max(CHORD_MM)).acos();
    let widest = widest.min(std::f64::consts::FRAC_PI_8);
    let count = (sweep.abs() / widest).ceil().max(1.0) as usize;
    let mut points: Vec<Point> = (1..count)
        .map(|index| {
            let angle = start + sweep * index as f64 / count as f64;
            Point::new(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            )
        })
        .collect();
    points.push(to);
    points
}

#[cfg(test)]
mod tests {
    use super::super::{
        contains, filled_separation, map_outline, rectangle, rotate_point, stadium,
    };
    use super::*;

    fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn window(low: f64, high: f64) -> Window {
        Window {
            x_min: low,
            x_max: high,
            y_min: low,
            y_max: high,
        }
    }

    fn rounded(width: f64, height: f64, radius: f64) -> Outline {
        let (x, y) = (width / 2.0, height / 2.0);
        let tip = radius * (1.0 - std::f64::consts::FRAC_1_SQRT_2);
        let line = |x: f64, y: f64| Curve::Line { to: at(x, y) };
        let arc = |x: f64, y: f64, mid_x: f64, mid_y: f64| Curve::Arc {
            to: at(x, y),
            mid: at(mid_x, mid_y),
        };
        Outline::Path(PathOutline {
            start: at(-x + radius, -y),
            segments: vec![
                line(x - radius, -y),
                arc(x, -y + radius, x - tip, -y + tip),
                line(x, y - radius),
                arc(x - radius, y, x - tip, y - tip),
                line(-x + radius, y),
                arc(-x, y - radius, -x + tip, y - tip),
                line(-x, -y + radius),
                arc(-x + radius, -y, -x + tip, -y + tip),
            ],
        })
    }

    /// An L, whose inner corner is not part of it.
    fn bent() -> Outline {
        let corners = [
            (0.0, 0.0),
            (1.4, 0.0),
            (1.4, 0.5),
            (0.5, 0.5),
            (0.5, 1.3),
            (0.0, 1.3),
        ];
        Outline::Path(PathOutline {
            start: at(-0.4, -0.3),
            segments: corners[1..]
                .iter()
                .chain(&corners[..1])
                .map(|(x, y)| Curve::Line {
                    to: at(x - 0.4, y - 0.3),
                })
                .collect(),
        })
    }

    #[test]
    fn the_cells_near_an_outline_are_those_the_distance_says() {
        let grid = Grid::over(window(-1.6, 1.6), 0.05);
        assert_eq!((grid.columns, grid.rows), (65, 65));
        let shapes = [
            Outline::Circle {
                center: at(0.013, -0.2),
                radius: 0.31,
            },
            stadium(at(-0.7, -0.4), at(0.5, 0.61), 0.25),
            stadium(at(-0.7, 0.2), at(0.5, 0.2), 0.12),
            rounded(1.15, 0.8, 0.25),
            rounded(0.6, 0.6, 0.01),
            rectangle(at(0.1, 0.1), 0.9, 0.35),
            bent(),
        ];
        let centre = at(0.0, 0.0);
        for (index, shape) in shapes.iter().enumerate() {
            for turn in [0.0, 90.0, 33.0, 135.0] {
                let shape = map_outline(shape, |point| rotate_point(point, centre, turn));
                for reach in [0.1, 0.225, 0.5] {
                    let mut near = vec![false; grid.len()];
                    grid.near(&shape, reach, &mut |span| near[span].fill(true));
                    let mut out = vec![false; grid.len()];
                    grid.outside(&shape, reach, &mut |span| out[span].fill(true));
                    for cell in 0..grid.len() {
                        let point = grid.point(cell);
                        let dot = Outline::Circle {
                            center: point,
                            radius: 0.0,
                        };
                        let gap = filled_separation(&dot, &shape).distance;
                        // What lies exactly there can go either way.
                        if (gap - reach).abs() > 1e-5 {
                            assert_eq!(
                                near[cell],
                                gap < reach,
                                "{index} {turn} {reach} {point:?} {gap}"
                            );
                        }
                        let edge = super::super::boundary_gap(&dot, &shape).distance;
                        if (edge - reach).abs() > 1e-5 && edge > 1e-5 {
                            let inside = contains(&shape, point);
                            assert_eq!(
                                out[cell],
                                !inside || edge < reach,
                                "{index} {turn} {reach} {point:?} {edge}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// A track along an arc, and a board with a round side, both large.
    #[test]
    fn a_large_arc_is_as_exact_as_a_small_one() {
        let on = |radius: f64, angle: f64| {
            let (sin, cos) = angle.to_radians().sin_cos();
            at(-30.0 + radius * cos, radius * sin)
        };
        let arc = |radius: f64, to: f64| Curve::Arc {
            to: on(radius, to),
            mid: on(radius, 0.0),
        };
        let line = |to: Point| Curve::Line { to };
        let shapes = [29.9, 0.0].map(|inner| {
            let inner = match inner > 0.0 {
                true => vec![line(on(inner, 20.0)), arc(inner, -20.0)],
                false => vec![line(at(-30.0, 0.0))],
            };
            let mut segments = vec![arc(30.1, 20.0)];
            segments.extend(inner);
            segments.push(line(on(30.1, -20.0)));
            Outline::Path(PathOutline {
                start: on(30.1, -20.0),
                segments,
            })
        });
        let grid = Grid::over(window(-1.6, 1.6), 0.05);
        for (shape, reach) in shapes.iter().flat_map(|shape| [(shape, 0.0), (shape, 0.1)]) {
            let mut near = vec![false; grid.len()];
            grid.near(shape, reach, &mut |span| near[span].fill(true));
            let mut out = vec![false; grid.len()];
            grid.outside(shape, reach, &mut |span| out[span].fill(true));
            for cell in 0..grid.len() {
                let dot = Outline::Circle {
                    center: grid.point(cell),
                    radius: 0.0,
                };
                let edge = super::super::boundary_gap(&dot, shape).distance;
                // The chords leave a hair undecided.
                if edge > 0.002 && (edge - reach).abs() > 0.002 {
                    let inside = contains(shape, grid.point(cell));
                    assert_eq!(near[cell], inside || edge < reach, "{cell} {reach} {edge}");
                    assert_eq!(out[cell], !inside || edge < reach, "{cell} {reach} {edge}");
                }
            }
        }
    }

    #[test]
    fn cells_and_points_belong_together() {
        let grid = Grid::over(
            Window {
                x_min: 0.98,
                x_max: 2.01,
                y_min: 5.0,
                y_max: 5.29,
            },
            0.1,
        );
        assert_eq!((grid.columns, grid.rows), (11, 3));
        assert_eq!(grid.cell(at(1.04, 5.11)), Some(11));
        assert_eq!(grid.cell(grid.point(25)), Some(25));
        assert_eq!(grid.cell(at(0.9, 5.0)), None);
        let last = grid.window();
        assert!((last.x_max - 2.0).abs() < 1e-9 && (last.y_max - 5.2).abs() < 1e-9);
        assert_eq!(grid.cell(at(1.0, 5.3)), None);
        // Nothing of it is a multiple of the step.
        let mut narrow = window(0.0, 1.0);
        (narrow.x_min, narrow.x_max) = (0.02, 0.08);
        let none = Grid::over(narrow, 0.1);
        assert!(none.is_empty() && none.window().x_min <= none.window().x_max);
    }

    #[test]
    fn what_can_be_reached_goes_around_a_wall_and_not_through_the_edge() {
        let grid = Grid::over(window(0.0, 4.0), 1.0);
        // The middle column is closed but for its last row.
        let mut open: Vec<bool> = (0..grid.len())
            .map(|cell| cell % 5 != 2 || cell / 5 == 4)
            .collect();
        let cells = grid.reached([0], |cell| std::mem::take(&mut open[cell]));
        assert_eq!((cells.len(), cells[0]), (21, 0));
        let place = |cell: usize| cells.iter().position(|own| *own == cell).unwrap();
        assert!(place(1) < place(20) && place(20) < place(4));
        assert!(grid.reached([12], |cell| cell == 0).is_empty());
    }
}
