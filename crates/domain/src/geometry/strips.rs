//! How much several outlines cover together, and what several groups of them
//! have in common.

use super::{boundary_segments, outline_window, Outline, Point, Window};

/// An area as rows of equal height, each with the spans that are covered. A span
/// is measured in the middle of its row, so a rectangle along the rows is exact.
pub struct Strips {
    low: f64,
    height: f64,
    /// From left to right, and none touches the next.
    rows: Vec<Vec<Span>>,
}

type Span = (f64, f64);

impl Strips {
    /// What each of the groups covers. A group covers what any of its outlines
    /// does, and copper under other copper counts once.
    pub fn of(groups: &[&[&Outline]], step: f64) -> Self {
        let windows = groups.iter().map(|group| {
            let windows = group.iter().map(|outline| outline_window(outline));
            Window::around(windows.flat_map(|window| window.corners()))
        });
        let (mut low, mut high) = (f64::NEG_INFINITY, f64::INFINITY);
        for window in windows {
            low = low.max(window.y_min);
            high = high.min(window.y_max);
        }
        if !(low.is_finite() && high > low) {
            return Self {
                low: 0.0,
                height: 0.0,
                rows: Vec::new(),
            };
        }
        let count = ((high - low) / step).ceil().max(1.0);
        let mut strips = Self {
            low,
            height: (high - low) / count,
            rows: Vec::new(),
        };
        let mut groups = groups.iter().map(|group| {
            let mut rows = vec![Vec::new(); count as usize];
            for outline in *group {
                strips.fill(outline, &mut rows);
            }
            rows.into_iter().map(joined).collect::<Vec<_>>()
        });
        let first = groups.next().unwrap_or_default();
        let rows = groups.fold(first, |own, other| {
            let rows = own.iter().zip(&other);
            rows.map(|(one, other)| common(one, other)).collect()
        });
        strips.rows = rows;
        strips
    }

    fn y(&self, row: usize) -> f64 {
        self.low + (row as f64 + 0.5) * self.height
    }

    fn fill(&self, outline: &Outline, rows: &mut [Vec<Span>]) {
        let mut crossings = vec![Vec::new(); rows.len()];
        let row = |y: f64| ((y - self.low) / self.height - 0.5).ceil().max(0.0) as usize;
        for (from, to) in boundary_segments(outline) {
            let end = row(from.y.max(to.y)).min(rows.len());
            let first = row(from.y.min(to.y)).min(end);
            for (index, crossed) in crossings[first..end].iter_mut().enumerate() {
                let share = (self.y(first + index) - from.y) / (to.y - from.y);
                crossed.push(from.x + share * (to.x - from.x));
            }
        }
        for (row, mut crossed) in rows.iter_mut().zip(crossings) {
            crossed.sort_by(f64::total_cmp);
            let spans = crossed.as_chunks().0.iter();
            row.extend(spans.map(|[from, to]| (*from, *to)));
        }
    }

    /// In square millimetres.
    pub fn area(&self) -> f64 {
        let spans = self.rows.iter().flatten();
        spans.map(|(from, to)| to - from).sum::<f64>() * self.height
    }

    /// The same with every gap in a row that is not longer than `gap`: a plane
    /// without the holes in it.
    pub fn area_over_gaps(&self, gap: f64) -> f64 {
        let gaps = self.rows.iter().flat_map(|row| row.windows(2));
        let gaps = gaps.map(|pair| pair[1].0 - pair[0].1);
        self.area() + gaps.filter(|own| *own <= gap).sum::<f64>() * self.height
    }

    /// The outermost points of every row.
    pub fn ends(&self) -> Vec<Point> {
        let mut ends = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            let (Some((left, _)), Some((_, right))) = (row.first(), row.last()) else {
                continue;
            };
            for y in [-0.5, 0.5].map(|half| self.y(index) + half * self.height) {
                ends.extend([Point::new(*left, y), Point::new(*right, y)]);
            }
        }
        ends
    }
}

fn joined(mut spans: Vec<Span>) -> Vec<Span> {
    spans.sort_by(|one, other| one.0.total_cmp(&other.0));
    let mut own: Vec<Span> = Vec::new();
    for (from, to) in spans {
        match own.last_mut() {
            Some(last) if from <= last.1 => last.1 = last.1.max(to),
            _ => own.push((from, to)),
        }
    }
    own
}

fn common(one: &[Span], other: &[Span]) -> Vec<Span> {
    let (mut left, mut right) = (0, 0);
    let mut own = Vec::new();
    while let (Some(a), Some(b)) = (one.get(left), other.get(right)) {
        let (from, to) = (a.0.max(b.0), a.1.min(b.1));
        if from < to {
            own.push((from, to));
        }
        match a.1 < b.1 {
            true => left += 1,
            false => right += 1,
        }
    }
    own
}

/// The longer and the shorter side of the smallest rectangle around some points,
/// however it is turned.
pub fn smallest_rectangle(points: &[Point]) -> [f64; 2] {
    let hull = hull(points);
    let next = hull.iter().cycle().skip(1);
    // One side of it lies along a side of the hull.
    let sides = hull.iter().zip(next).filter_map(|(from, to)| {
        let (x, y) = (to.x - from.x, to.y - from.y);
        let length = x.hypot(y);
        if length < 1e-9 {
            return None;
        }
        let (x, y) = (x / length, y / length);
        let turned = hull.iter().map(|at| {
            let along = at.x * x + at.y * y;
            Point::new(along, at.y * x - at.x * y)
        });
        let window = Window::around(turned);
        Some([window.width(), window.height()])
    });
    let area = |own: &[f64; 2]| own[0] * own[1];
    let least = sides.min_by(|one, other| area(one).total_cmp(&area(other)));
    let [one, other] = least.unwrap_or([0.0, 0.0]);
    [one.max(other), one.min(other)]
}

/// The corners of the smallest convex shape around some points, in order.
fn hull(points: &[Point]) -> Vec<Point> {
    let mut points = points.to_vec();
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let half = |points: &mut dyn Iterator<Item = &Point>| {
        let mut own: Vec<Point> = Vec::new();
        for at in points {
            while let [.., a, b] = own.as_slice() {
                let turn = (b.x - a.x) * (at.y - a.y) - (b.y - a.y) * (at.x - a.x);
                if turn > 0.0 {
                    break;
                }
                own.pop();
            }
            own.push(*at);
        }
        own.pop();
        own
    };
    let mut own = half(&mut points.iter());
    own.extend(half(&mut points.iter().rev()));
    own
}

#[cfg(test)]
mod tests {
    use super::super::{map_outline, polygon, rectangle, rotate_point, stadium};
    use super::*;

    fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn area(groups: &[&[&Outline]]) -> f64 {
        Strips::of(groups, 0.01).area()
    }

    #[test]
    fn what_lies_on_other_copper_counts_once() {
        let pour = rectangle(at(0.0, 0.0), 10.0, 8.0);
        let inside = stadium(at(-3.0, 1.0), at(3.0, 1.0), 1.0);
        let across = rectangle(at(5.0, 0.0), 4.0, 2.0);
        let apart = rectangle(at(20.0, 0.0), 1.0, 8.0);
        assert!((area(&[&[&pour, &inside]]) - 80.0).abs() < 1e-6);
        assert!((area(&[&[&pour, &across, &apart]]) - 92.0).abs() < 0.1);
        assert_eq!(area(&[]), 0.0);
    }

    #[test]
    fn two_groups_have_in_common_what_both_cover() {
        let left = rectangle(at(0.0, 0.0), 10.0, 8.0);
        let right = rectangle(at(8.0, 1.0), 10.0, 8.0);
        let small = rectangle(at(-2.0, 0.0), 1.0, 8.0);
        let own = area(&[&[&left], &[&right, &small]]);
        assert!((own - (2.0 * 7.0 + 8.0)).abs() < 0.1, "{own}");
        let apart = rectangle(at(30.0, 0.0), 10.0, 8.0);
        assert_eq!(area(&[&[&left], &[&apart]]), 0.0);
        let below = rectangle(at(0.0, 30.0), 10.0, 8.0);
        assert_eq!(area(&[&[&left], &[&below]]), 0.0);
    }

    #[test]
    fn the_smallest_rectangle_turns_with_its_shape() {
        let corners = [
            (0.0, 0.0),
            (60.0, 0.0),
            (60.0, 10.0),
            (20.0, 40.0),
            (0.0, 40.0),
        ];
        let shape = polygon(&corners.map(|(x, y)| at(x, y)));
        for degrees in [0.0, 30.0, 45.0, 90.0, 201.0] {
            let own = map_outline(&shape, |own| rotate_point(own, at(7.0, 3.0), degrees));
            let ends = Strips::of(&[&[&own]], 0.1).ends();
            let [long, short] = smallest_rectangle(&ends);
            assert!((long - 60.0).abs() < 0.3, "{degrees}: {long}");
            assert!((short - 40.0).abs() < 0.3, "{degrees}: {short}");
        }
        assert_eq!(smallest_rectangle(&[]), [0.0, 0.0]);
        assert_eq!(smallest_rectangle(&[at(1.0, 1.0)]), [0.0, 0.0]);
    }
}
