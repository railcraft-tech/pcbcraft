//! How a track runs through the points it was given: with corners of 45
//! degrees as routed by hand in KiCad, with right angles, or exactly as asked.

use super::{distance, Point};

/// The angles a track may take between its points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrackAngle {
    /// Horizontal, vertical, and diagonal pieces, and no right angles.
    #[default]
    Deg45,
    /// Horizontal and vertical pieces.
    Deg90,
    /// Straight from point to point.
    Free,
}

/// A bend this close to one of its ends is rounding, not a bend.
const ROUNDING: f64 = 1e-3;
/// How much of both arms a cut corner takes, at most half of an arm.
const CUTS: [f64; 3] = [1.0, 0.5, 0.25];
/// With more bends than this, not every combination is worth a try.
const COMBINED: usize = 3;

/// The ways to run through `points`, the smoothest first. The ends always
/// stay. A right angle at a point is cut off, unless `held` says that
/// something is connected there.
pub fn track_paths(
    points: &[Point],
    angle: TrackAngle,
    held: impl Fn(Point) -> bool,
) -> Vec<Vec<Point>> {
    if angle == TrackAngle::Free || points.len() < 2 {
        return vec![points.to_vec()];
    }
    let bends: Vec<Option<[Point; 2]>> = points
        .windows(2)
        .map(|leg| bend(leg[0], leg[1], angle))
        .collect();
    let bent = bends.iter().flatten().count();
    // Each bit chooses the bend of one leg.
    let choices: Vec<u64> = if bent <= COMBINED {
        (0..1 << bent).collect()
    } else {
        vec![0, u64::MAX]
    };
    let mut paths: Vec<Vec<Point>> = choices
        .into_iter()
        .map(|choice| {
            let mut path = vec![points[0]];
            let mut nth = 0;
            for (leg, bend) in points.windows(2).zip(&bends) {
                if let Some(ways) = bend {
                    path.push(ways[(choice >> (nth % 64) & 1) as usize]);
                    nth += 1;
                }
                path.push(leg[1]);
            }
            path
        })
        .collect();
    paths.sort_by_key(|path| roughness(path));
    if angle == TrackAngle::Deg90 {
        return paths;
    }
    let mut cut_paths: Vec<Vec<Point>> = Vec::new();
    for cut in CUTS {
        for path in &paths {
            let path = cut_corners(path, cut, &held);
            if !cut_paths.contains(&path) {
                cut_paths.push(path);
            }
        }
    }
    cut_paths
}

/// The bend at the middle one of three points, in degrees: none is 0, back to
/// where it came from is 180. `None` when two of them are the same.
pub fn bend_degrees(before: Point, at: Point, after: Point) -> Option<f64> {
    turn(before, at, after).map(|cosine| cosine.clamp(-1.0, 1.0).acos().to_degrees())
}

/// The ways around a corner with bends of 45 degrees when its arms have the
/// angles for that, and with smaller bends than now in any case. The first one
/// cuts off most. All of them end where the arms do.
pub fn cut_ways(before: Point, at: Point, after: Point) -> Vec<Vec<Point>> {
    let Some(cosine) = turn(before, at, after) else {
        return Vec::new();
    };
    let shorter = distance(before, at).min(distance(at, after));
    let on = |end: Point, mm: f64| {
        let part = mm / distance(at, end);
        Point::new(at.x + (end.x - at.x) * part, at.y + (end.y - at.y) * part)
    };
    let ways = CUTS.iter().filter_map(|cut| {
        let cut = cut.min(shorter / 2.0);
        if cosine > -1e-3 {
            return Some(vec![before, on(before, cut), on(after, cut), after]);
        }
        // Back in a sharp angle: a piece across, at a right angle to one arm,
        // and then that corner is cut too.
        let across = cut / -cosine;
        if across > distance(at, after) || cosine < -0.99 {
            return None;
        }
        let path = [before, on(before, cut), on(after, across), after];
        Some(cut_corners(&path, cut / 3.0, &|_| false))
    });
    let mut ways: Vec<Vec<Point>> = ways.collect();
    ways.dedup();
    ways
}

/// The two places to bend between `from` and `to`: straight first, then the
/// other way round. `None` when the line needs no bend.
fn bend(from: Point, to: Point, angle: TrackAngle) -> Option<[Point; 2]> {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let ways = if angle == TrackAngle::Deg90 {
        [Point::new(to.x, from.y), Point::new(from.x, to.y)]
    } else {
        let reach = dx.abs().min(dy.abs());
        let (x, y) = (reach.copysign(dx), reach.copysign(dy));
        [
            Point::new(to.x - x, to.y - y),
            Point::new(from.x + x, from.y + y),
        ]
    };
    let apart = |way: Point| distance(way, from) > ROUNDING && distance(way, to) > ROUNDING;
    apart(ways[0]).then_some(ways)
}

/// Turns of 45 degrees cost little, right angles more, and going back most.
fn roughness(path: &[Point]) -> u32 {
    path.windows(3)
        .filter_map(|at| turn(at[0], at[1], at[2]))
        .map(|cosine| match cosine {
            c if c > 0.99 => 0,
            c if c > 0.5 => 1,
            c if c > -0.5 => 4,
            c if c > -0.99 => 20,
            _ => 100,
        })
        .sum()
}

/// The cosine of the change of direction at `at`.
fn turn(before: Point, at: Point, after: Point) -> Option<f64> {
    let (a, b) = (distance(before, at), distance(at, after));
    let along = (at.x - before.x) * (after.x - at.x) + (at.y - before.y) * (after.y - at.y);
    (a > 0.0 && b > 0.0).then_some(along / (a * b))
}

fn cut_corners(path: &[Point], cut: f64, held: &impl Fn(Point) -> bool) -> Vec<Point> {
    let mut out = vec![path[0]];
    for corner in path.windows(3) {
        let [before, at, after] = [corner[0], corner[1], corner[2]];
        let right = turn(before, at, after).is_some_and(|cosine| cosine.abs() < 1e-3);
        if !right || held(at) {
            out.push(at);
            continue;
        }
        let shorter = distance(before, at).min(distance(at, after));
        let cut = cut.min(shorter / 2.0);
        for end in [before, after] {
            let part = cut / distance(at, end);
            // Whole nanometres, as in the board file, keep the angle exact.
            let along = |from: f64, to: f64| from + ((to - from) * part * 1e6).round() / 1e6;
            out.push(Point::new(along(at.x, end.x), along(at.y, end.y)));
        }
    }
    out.push(path[path.len() - 1]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(all: &[(f64, f64)]) -> Vec<Point> {
        all.iter().map(|(x, y)| Point::new(*x, *y)).collect()
    }

    fn paths(all: &[(f64, f64)], angle: TrackAngle) -> Vec<Vec<Point>> {
        track_paths(&points(all), angle, |_| false)
    }

    /// Whether every piece is horizontal, vertical, or diagonal.
    fn octilinear(path: &[Point]) -> bool {
        path.windows(2).all(|leg| {
            let (dx, dy) = ((leg[1].x - leg[0].x).abs(), (leg[1].y - leg[0].y).abs());
            dx < 1e-9 || dy < 1e-9 || (dx - dy).abs() < 1e-9
        })
    }

    #[test]
    fn a_corner_is_cut_with_smaller_bends() {
        let bends = |way: &[Point]| -> Vec<f64> {
            let bends = way.windows(3);
            bends
                .filter_map(|at| bend_degrees(at[0], at[1], at[2]))
                .collect()
        };
        let right = points(&[(0.0, 0.0), (5.0, 0.0), (5.0, 5.0)]);
        let back = points(&[(0.0, 0.0), (5.0, 0.0), (1.0, 4.0)]);
        for (corner, sharp) in [(right, 90.0), (back, 135.0)] {
            let now = bend_degrees(corner[0], corner[1], corner[2]).unwrap();
            assert!((now - sharp).abs() < 1e-6, "{now}");
            let ways = cut_ways(corner[0], corner[1], corner[2]);
            assert_eq!(ways.len(), 3);
            for way in &ways {
                assert_eq!((way[0], way[way.len() - 1]), (corner[0], corner[2]));
                assert!(octilinear(way), "{way:?}");
                assert!(bends(way).iter().all(|bend| *bend < 45.01), "{way:?}");
            }
        }
        // Arms at other angles: two bends of half as much.
        let ways = cut_ways(
            Point::new(-3.0, 0.0),
            Point::new(0.0, 0.0),
            Point::new(2.0, 3.0),
        );
        assert!(bends(&ways[0])
            .iter()
            .all(|bend| (bend - 28.15).abs() < 0.01));
        // There is no way around a track that comes back on itself.
        let at = Point::new(5.0, 0.0);
        assert!(cut_ways(Point::new(0.0, 0.0), at, Point::new(1.0, 0.0)).is_empty());
    }

    #[test]
    fn a_slanted_line_bends_once_either_way() {
        let found = paths(&[(0.0, 0.0), (5.0, -2.0)], TrackAngle::Deg45);
        assert_eq!(found[0], points(&[(0.0, 0.0), (3.0, 0.0), (5.0, -2.0)]));
        assert_eq!(found[1], points(&[(0.0, 0.0), (2.0, -2.0), (5.0, -2.0)]));
        assert_eq!(found.len(), 2);
        let square = paths(&[(0.0, 0.0), (5.0, -2.0)], TrackAngle::Deg90);
        assert_eq!(square[0], points(&[(0.0, 0.0), (5.0, 0.0), (5.0, -2.0)]));
        let free = paths(&[(0.0, 0.0), (5.0, -2.0)], TrackAngle::Free);
        assert_eq!(free, [points(&[(0.0, 0.0), (5.0, -2.0)])]);
    }

    #[test]
    fn straight_and_diagonal_lines_stay() {
        for end in [
            (4.0, 0.0),
            (0.0, -4.0),
            (3.0, 3.0),
            (-3.0, 3.0),
            (4.0, 0.0004),
        ] {
            let asked = [(0.0, 0.0), end];
            assert_eq!(paths(&asked, TrackAngle::Deg45), [points(&asked)]);
        }
    }

    #[test]
    fn the_smoothest_way_comes_first() {
        // Up first would turn by 135 degrees at the second point.
        let found = paths(&[(0.0, 0.0), (4.0, 0.0), (8.0, 2.0)], TrackAngle::Deg45);
        assert_eq!(
            found[0],
            points(&[(0.0, 0.0), (4.0, 0.0), (6.0, 0.0), (8.0, 2.0)])
        );
        let many: Vec<(f64, f64)> = (0..9)
            .map(|at| (f64::from(at) * 3.0, f64::from(at % 2)))
            .collect();
        for path in paths(&many, TrackAngle::Deg45) {
            assert!(octilinear(&path), "{path:?}");
        }
    }

    #[test]
    fn a_right_angle_is_cut_unless_something_is_connected_there() {
        let asked = [(0.0, 0.0), (0.0, 4.0), (1.0, 4.0)];
        let found = paths(&asked, TrackAngle::Deg45);
        assert_eq!(
            found[0],
            points(&[(0.0, 0.0), (0.0, 3.5), (0.5, 4.0), (1.0, 4.0)])
        );
        assert_eq!(found.len(), 2, "a smaller cut to fall back on");
        let turned = paths(&[(0.0, 0.0), (4.0, 4.0), (8.0, 0.0)], TrackAngle::Deg45);
        assert!(turned.iter().all(|path| octilinear(path)), "{turned:?}");
        assert!(turned[0].len() == 4, "{turned:?}");
        let held = track_paths(&points(&asked), TrackAngle::Deg45, |_| true);
        assert_eq!(held, [points(&asked)]);
        assert_eq!(paths(&asked, TrackAngle::Deg90), [points(&asked)]);
    }
}
