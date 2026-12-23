//! From the cells of a way to lines somebody would draw.

use super::super::{distance, Grid, Point};

/// Shorter than this is rounding.
const TINY: f64 = 1e-6;

/// What a search found, as a layer and a cell for each step.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    pub steps: Vec<(usize, usize)>,
    pub cost: u32,
}

/// A part of a way on one layer with one pen.
#[derive(Debug, Clone, PartialEq)]
pub struct Leg {
    pub layer: usize,
    pub pen: usize,
    /// Its ends and corners.
    pub points: Vec<Point>,
}

impl Way {
    /// The legs from via to via. `pen` says which of several pens fits at a
    /// cell, where a higher number is a narrower one. Between two cells the
    /// narrower of both is used.
    pub fn legs(&self, grid: &Grid, pen: impl Fn(usize, usize) -> usize) -> Vec<Leg> {
        let mut legs: Vec<Leg> = Vec::new();
        let mut before: Option<(usize, usize)> = None;
        for pair in self.steps.windows(2) {
            let [(from_layer, from), (layer, to)] = [pair[0], pair[1]];
            if from_layer != layer {
                before = None;
                continue;
            }
            let pen = pen(layer, from).max(pen(layer, to));
            let goes_on = before == Some((layer, pen));
            match legs.last_mut().filter(|_| goes_on) {
                Some(leg) => add(&mut leg.points, grid.point(to)),
                None => legs.push(Leg {
                    layer,
                    pen,
                    points: vec![grid.point(from), grid.point(to)],
                }),
            }
            before = Some((layer, pen));
        }
        legs
    }

    /// The cells where it changes the layer.
    pub fn vias(&self) -> Vec<usize> {
        let changes = self.steps.windows(2).filter(|pair| pair[0].0 != pair[1].0);
        changes.map(|pair| pair[0].1).collect()
    }
}

/// Go on to a point, without a corner when it lies straight ahead.
fn add(points: &mut Vec<Point>, to: Point) {
    if let [.., before, last] = points[..] {
        if bend(before, last, to) < TINY {
            points.pop();
        }
    }
    points.push(to);
}

/// The bend at the middle one of three points, in degrees. None is 0.
fn bend(from: Point, at: Point, to: Point) -> f64 {
    let (one, other) = (sub(at, from), sub(to, at));
    if distance(from, at) < TINY || distance(at, to) < TINY {
        return 0.0;
    }
    let cross = one.x * other.y - one.y * other.x;
    let dot = one.x * other.x + one.y * other.y;
    cross.atan2(dot).abs().to_degrees()
}

fn sub(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}

/// The ways from a point to another with straight and diagonal pieces and one
/// bend at most.
pub fn elbows(from: Point, to: Point) -> Vec<Vec<Point>> {
    let way = sub(to, from);
    let (across, down) = (way.x.abs(), way.y.abs());
    let short = across.min(down);
    if short < TINY || (across - down).abs() < TINY {
        return vec![vec![from, to]];
    }
    let diagonal = Point::new(short * way.x.signum(), short * way.y.signum());
    vec![
        vec![
            from,
            Point::new(from.x + diagonal.x, from.y + diagonal.y),
            to,
        ],
        vec![from, Point::new(to.x - diagonal.x, to.y - diagonal.y), to],
    ]
}

/// The same line with other ends that are a little beside: its pieces keep
/// their directions, and the first and the last of them move aside. `None`
/// when a piece would turn around.
pub fn through(points: &[Point], from: Point, to: Point) -> Option<Vec<Point>> {
    let count = points.len();
    if count == 2 {
        let ways = elbows(from, to);
        return ways.into_iter().next();
    }
    // Of each piece one point on it, and where it goes.
    let on = |piece: usize| match piece {
        0 => from,
        piece if piece == count - 2 => to,
        piece => points[piece],
    };
    let along = |piece: usize| sub(points[piece + 1], points[piece]);
    let mut moved = vec![from];
    for corner in 1..count - 1 {
        let (one, way) = (on(corner - 1), along(corner - 1));
        let (other, next) = (on(corner), along(corner));
        let cross = way.x * next.y - way.y * next.x;
        if cross.abs() < TINY * TINY {
            return None;
        }
        let apart = sub(other, one);
        let share = (apart.x * next.y - apart.y * next.x) / cross;
        moved.push(Point::new(one.x + way.x * share, one.y + way.y * share));
    }
    moved.push(to);
    let keeps = |piece: usize| {
        let (old, new) = (along(piece), sub(moved[piece + 1], moved[piece]));
        old.x * new.x + old.y * new.y > 0.0
    };
    (0..count - 1).all(keeps).then_some(moved)
}

/// What a line costs: its length, and for each bend so many millimetres for
/// every 45 degrees. Bends of more than 90 degrees are not wanted at all.
fn price(points: &[Point], bend_mm: f64) -> f64 {
    let length: f64 = points
        .windows(2)
        .map(|pair| distance(pair[0], pair[1]))
        .sum();
    let bends = points.windows(3).map(|three| {
        let bend = bend(three[0], three[1], three[2]);
        if bend > 91.0 {
            1e6
        } else {
            bend / 45.0 * bend_mm
        }
    });
    length + bends.sum::<f64>()
}

/// Take detours out of a line: where two of its points can be connected more
/// cheaply with one bend at most, and `fits` allows that, they are. It gets the
/// new line and the part that this replaces.
pub fn tighten(
    points: Vec<Point>,
    bend_mm: f64,
    fits: &mut dyn FnMut(&[Point], &[Point]) -> bool,
) -> Vec<Point> {
    let mut points = points;
    let mut own = price(&points, bend_mm);
    'again: loop {
        for from in 0..points.len() {
            for to in (from + 2..points.len()).rev() {
                for way in elbows(points[from], points[to]) {
                    let mut shorter = points[..from].to_vec();
                    let rest = way.iter().chain(&points[to + 1..]);
                    rest.for_each(|point| add(&mut shorter, *point));
                    let cost = price(&shorter, bend_mm);
                    if cost < own - TINY && fits(&way, &points[from..=to]) {
                        (points, own) = (shorter, cost);
                        continue 'again;
                    }
                }
            }
        }
        return points;
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::Window;
    use super::*;

    fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn a_way_is_cut_at_vias_and_where_the_pen_changes() {
        let grid = Grid::over(Window::square(5.0, 5.0, 10.0), 1.0);
        let cell = |x: usize, y: usize| y * 11 + x;
        let steps = vec![
            (0, cell(0, 0)),
            (0, cell(1, 0)),
            (0, cell(2, 0)),
            (0, cell(3, 1)),
            (1, cell(3, 1)),
            (1, cell(4, 1)),
        ];
        let way = Way { steps, cost: 0 };
        let legs = way.legs(&grid, |_, cell| usize::from(cell == 0));
        let leg = |layer, pen, points: &[(f64, f64)]| Leg {
            layer,
            pen,
            points: points.iter().map(|&(x, y)| at(x, y)).collect(),
        };
        assert_eq!(
            legs,
            [
                leg(0, 1, &[(0.0, 0.0), (1.0, 0.0)]),
                leg(0, 0, &[(1.0, 0.0), (2.0, 0.0), (3.0, 1.0)]),
                leg(1, 0, &[(3.0, 1.0), (4.0, 1.0)]),
            ]
        );
        assert_eq!(way.vias(), [cell(3, 1)]);
    }

    #[test]
    fn the_ends_of_a_line_go_through_the_middle_of_a_pad() {
        let line = [at(0.0, 0.0), at(5.0, 0.0), at(8.0, 3.0), at(8.0, 9.0)];
        let moved = through(&line, at(0.1, 0.2), at(7.9, 9.1)).unwrap();
        let wanted = [at(0.1, 0.2), at(5.2, 0.2), at(7.9, 2.9), at(7.9, 9.1)];
        for (one, other) in moved.iter().zip(wanted) {
            assert!(distance(*one, other) < 1e-9, "{moved:?}");
        }
        assert_eq!(
            through(&line[..2], at(0.0, 0.2), at(5.0, 0.0))
                .unwrap()
                .len(),
            3
        );
        // A step too short to keep its direction.
        let step = [at(0.0, 0.0), at(5.0, 0.0), at(5.1, 0.1), at(9.0, 0.1)];
        assert_eq!(through(&step, at(0.0, 0.2), at(9.0, 0.0)), None);
    }

    #[test]
    fn a_detour_goes_when_there_is_room() {
        let detour = vec![at(0.0, 0.0), at(2.0, 2.0), at(4.0, 0.0), at(8.0, 0.0)];
        let short = tighten(detour.clone(), 0.1, &mut |_, _| true);
        assert_eq!(short, [at(0.0, 0.0), at(8.0, 0.0)]);
        // Nothing may go below 1 in the middle.
        let fits = |points: &[Point]| {
            points.windows(2).all(|pair| {
                (0..=20).all(|step| {
                    let share = f64::from(step) / 20.0;
                    let x = pair[0].x + (pair[1].x - pair[0].x) * share;
                    let y = pair[0].y + (pair[1].y - pair[0].y) * share;
                    !(1.5..2.5).contains(&x) || y > 0.99
                })
            })
        };
        let kept = tighten(detour, 0.1, &mut |new, _| fits(new));
        assert!(fits(&kept) && kept.len() >= 4, "{kept:?}");
        assert!(
            price(&kept, 0.1)
                < price(
                    &[at(0.0, 0.0), at(2.0, 2.0), at(4.0, 0.0), at(8.0, 0.0)],
                    0.1
                )
        );
    }
}
