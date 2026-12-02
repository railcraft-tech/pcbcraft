//! Outline and point indexes so the checks avoid all-pairs loops.

use std::collections::HashMap;

use pcbcraft_domain::geometry::{
    boundary_segments, distance, segment_distance, Outline, Point, Window,
};

/// Boundary segments of one or more closed outlines, bucketed by horizontal
/// band. Answers point-in-outline (even-odd), scanline crossings, and
/// bounded distance queries without walking every segment.
pub(crate) struct Segments {
    segments: Vec<(Point, Point)>,
    window: Window,
    band: f64,
    rows: Vec<Vec<u32>>,
}

impl Segments {
    pub(crate) fn of(outline: &Outline) -> Self {
        Self::new(boundary_segments(outline))
    }

    pub(crate) fn new(segments: Vec<(Point, Point)>) -> Self {
        let mut window = Window {
            x_min: f64::INFINITY,
            x_max: f64::NEG_INFINITY,
            y_min: f64::INFINITY,
            y_max: f64::NEG_INFINITY,
        };
        for (a, b) in &segments {
            for point in [a, b] {
                window.x_min = window.x_min.min(point.x);
                window.x_max = window.x_max.max(point.x);
                window.y_min = window.y_min.min(point.y);
                window.y_max = window.y_max.max(point.y);
            }
        }
        if segments.is_empty() {
            window = Window {
                x_min: 0.0,
                x_max: 0.0,
                y_min: 0.0,
                y_max: 0.0,
            };
        }
        let count = ((segments.len() as f64).sqrt() as usize).clamp(1, 1024);
        let band = (window.height() / count as f64).max(1e-6);
        let mut index = Self {
            segments: Vec::new(),
            window,
            band,
            rows: vec![Vec::new(); count],
        };
        for (number, (a, b)) in segments.iter().enumerate() {
            let (low, high) = index.band_range(a.y.min(b.y), a.y.max(b.y));
            for row in &mut index.rows[low..=high] {
                row.push(number as u32);
            }
        }
        index.segments = segments;
        index
    }

    pub(crate) fn window(&self) -> Window {
        self.window
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    pub(crate) fn all(&self) -> &[(Point, Point)] {
        &self.segments
    }

    fn band_range(&self, y_low: f64, y_high: f64) -> (usize, usize) {
        let last = self.rows.len().max(1) - 1;
        let at =
            |y: f64| (((y - self.window.y_min) / self.band).floor().max(0.0) as usize).min(last);
        (at(y_low), at(y_high))
    }

    /// X coordinates where the horizontal line at `y` crosses the boundary, sorted.
    pub(crate) fn crossings(&self, y: f64) -> Vec<f64> {
        if self.segments.is_empty() || y < self.window.y_min || y > self.window.y_max {
            return Vec::new();
        }
        let (row, _) = self.band_range(y, y);
        let mut out: Vec<f64> = self.rows[row]
            .iter()
            .filter_map(|index| {
                let (a, b) = self.segments[*index as usize];
                if (a.y <= y) == (b.y <= y) {
                    return None;
                }
                Some(a.x + (y - a.y) * (b.x - a.x) / (b.y - a.y))
            })
            .collect();
        out.sort_by(f64::total_cmp);
        out
    }

    pub(crate) fn contains(&self, point: Point) -> bool {
        if point.x < self.window.x_min
            || point.x > self.window.x_max
            || point.y < self.window.y_min
            || point.y > self.window.y_max
        {
            return false;
        }
        let right = self
            .crossings(point.y)
            .into_iter()
            .filter(|x| *x > point.x)
            .count();
        right % 2 == 1
    }

    /// Shortest distance from segment `a`–`b` to the boundary when it is at most
    /// `limit`; `None` when everything is farther.
    pub(crate) fn distance_within(&self, a: Point, b: Point, limit: f64) -> Option<f64> {
        if self.segments.is_empty() {
            return None;
        }
        let query = Window {
            x_min: a.x.min(b.x) - limit,
            x_max: a.x.max(b.x) + limit,
            y_min: a.y.min(b.y) - limit,
            y_max: a.y.max(b.y) + limit,
        };
        if query.x_max < self.window.x_min
            || query.x_min > self.window.x_max
            || query.y_max < self.window.y_min
            || query.y_min > self.window.y_max
        {
            return None;
        }
        let (low, high) = self.band_range(query.y_min, query.y_max);
        let mut best: Option<f64> = None;
        for row in &self.rows[low..=high] {
            for index in row {
                let (c, d) = self.segments[*index as usize];
                if c.x.max(d.x) < query.x_min
                    || c.x.min(d.x) > query.x_max
                    || c.y.max(d.y) < query.y_min
                    || c.y.min(d.y) > query.y_max
                {
                    continue;
                }
                let (gap, _) = segment_distance(a, b, c, d);
                if gap <= limit && best.is_none_or(|so_far| gap < so_far) {
                    best = Some(gap);
                }
            }
        }
        best
    }

    /// The filled areas overlap or their boundaries come within `tolerance`.
    pub(crate) fn meets(&self, other: &Segments, tolerance: f64) -> bool {
        let (a, b) = (self.window, other.window);
        if a.x_min - tolerance > b.x_max
            || b.x_min - tolerance > a.x_max
            || a.y_min - tolerance > b.y_max
            || b.y_min - tolerance > a.y_max
        {
            return false;
        }
        let (Some(first), Some(other_first)) = (self.segments.first(), other.segments.first())
        else {
            return false;
        };
        if other.contains(first.0) || self.contains(other_first.0) {
            return true;
        }
        let (small, large) = if self.segments.len() <= other.segments.len() {
            (self, other)
        } else {
            (other, self)
        };
        small
            .segments
            .iter()
            .any(|(c, d)| large.distance_within(*c, *d, tolerance).is_some())
    }
}

/// Points hashed into square cells for nearest-neighbour and radius queries.
pub(crate) struct PointGrid {
    cell: f64,
    cells: HashMap<(i64, i64), Vec<Point>>,
    bounds: Option<(i64, i64, i64, i64)>,
}

impl PointGrid {
    pub(crate) fn new(points: impl IntoIterator<Item = Point>, cell: f64) -> Self {
        let mut grid = Self {
            cell: cell.max(1e-3),
            cells: HashMap::new(),
            bounds: None,
        };
        for point in points {
            let key = grid.key(point);
            grid.bounds = Some(match grid.bounds {
                None => (key.0, key.0, key.1, key.1),
                Some((x0, x1, y0, y1)) => {
                    (x0.min(key.0), x1.max(key.0), y0.min(key.1), y1.max(key.1))
                }
            });
            grid.cells.entry(key).or_default().push(point);
        }
        grid
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.bounds.is_none()
    }

    fn key(&self, point: Point) -> (i64, i64) {
        (
            (point.x / self.cell).floor() as i64,
            (point.y / self.cell).floor() as i64,
        )
    }

    /// Distance to the closest point, `None` on an empty grid.
    pub(crate) fn nearest(&self, point: Point) -> Option<f64> {
        let (x0, x1, y0, y1) = self.bounds?;
        let (cx, cy) = self.key(point);
        let reach = [cx - x0, x1 - cx, cy - y0, y1 - cy]
            .into_iter()
            .map(i64::abs)
            .max()
            .unwrap_or(0);
        let mut best = f64::INFINITY;
        for ring in 0..=reach {
            let (dy_low, dy_high) = ((-ring).max(y0 - cy), ring.min(y1 - cy));
            for dx in (-ring).max(x0 - cx)..=ring.min(x1 - cx) {
                let rows: Vec<i64> = if dx.abs() == ring {
                    (dy_low..=dy_high).collect()
                } else {
                    [-ring, ring]
                        .into_iter()
                        .filter(|dy| (dy_low..=dy_high).contains(dy))
                        .collect()
                };
                for dy in rows {
                    if let Some(points) = self.cells.get(&(cx + dx, cy + dy)) {
                        for other in points {
                            best = best.min(distance(*other, point));
                        }
                    }
                }
            }
            // Every cell past this ring is at least `ring` cells away.
            if best <= ring as f64 * self.cell {
                break;
            }
        }
        best.is_finite().then_some(best)
    }

    /// How many points lie within `radius` (inclusive, with a small tolerance).
    pub(crate) fn count_within(&self, point: Point, radius: f64) -> usize {
        let span = (radius / self.cell).ceil() as i64;
        let (cx, cy) = self.key(point);
        let mut count = 0;
        for dx in -span..=span {
            for dy in -span..=span {
                if let Some(points) = self.cells.get(&(cx + dx, cy + dy)) {
                    count += points
                        .iter()
                        .filter(|other| distance(**other, point) <= radius + 1e-6)
                        .count();
                }
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::geometry::{polygon, rectangle};

    #[test]
    fn an_l_shaped_outline_answers_inside_and_distance_queries() {
        let outline = polygon(&[
            Point::new(0.0, 0.0),
            Point::new(60.0, 0.0),
            Point::new(60.0, 20.0),
            Point::new(20.0, 20.0),
            Point::new(20.0, 50.0),
            Point::new(0.0, 50.0),
        ]);
        let index = Segments::of(&outline);
        assert!(index.contains(Point::new(10.0, 40.0)));
        assert!(index.contains(Point::new(50.0, 10.0)));
        assert!(!index.contains(Point::new(40.0, 40.0)));
        let gap = index
            .distance_within(Point::new(30.0, 25.0), Point::new(50.0, 25.0), 10.0)
            .unwrap();
        assert!((gap - 5.0).abs() < 1e-9, "{gap}");
        assert_eq!(
            index.distance_within(Point::new(40.0, 40.0), Point::new(45.0, 40.0), 5.0),
            None
        );
        assert_eq!(index.crossings(10.0), vec![0.0, 60.0]);
    }

    #[test]
    fn outlines_meet_when_they_overlap_nest_or_touch() {
        let big = Segments::of(&rectangle(Point::new(0.0, 0.0), 10.0, 10.0));
        let inner = Segments::of(&rectangle(Point::new(0.0, 0.0), 2.0, 2.0));
        let touching = Segments::of(&rectangle(Point::new(10.0, 0.0), 10.0, 4.0));
        let apart = Segments::of(&rectangle(Point::new(20.0, 0.0), 4.0, 4.0));
        assert!(big.meets(&inner, 1e-3));
        assert!(inner.meets(&big, 1e-3));
        assert!(big.meets(&touching, 1e-3));
        assert!(!big.meets(&apart, 1e-3));
    }

    #[test]
    fn the_point_grid_finds_the_nearest_point_across_cells() {
        let grid = PointGrid::new(
            [
                Point::new(0.0, 0.0),
                Point::new(37.0, 4.0),
                Point::new(9.0, 9.0),
            ],
            2.0,
        );
        let found = grid.nearest(Point::new(30.0, 0.0)).unwrap();
        assert!((found - 65.0_f64.sqrt()).abs() < 1e-9, "{found}");
        assert_eq!(grid.count_within(Point::new(0.0, 0.0), 12.8), 2);
        assert_eq!(PointGrid::new([], 2.0).nearest(Point::new(0.0, 0.0)), None);
    }
}
