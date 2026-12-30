//! A tree of boxes over the triangles of a solid. Two solids have up to a million
//! triangles, and nearly all of them are too far away to matter.

use super::{Extent, Solid, Vector};

/// Triangles in a box that is not split any more.
const FEW: usize = 4;
/// Three ways to look that are not parallel to anything somebody would draw.
const LOOKS: [Vector; 3] = [
    Vector::new(0.812_345, 0.123_457, 0.569_871),
    Vector::new(-0.234_567, 0.911_113, 0.338_927),
    Vector::new(0.187_651, -0.437_219, 0.879_567),
];

/// A solid that is asked for distances.
#[derive(Debug, Clone)]
pub struct Tree {
    pub solid: Solid,
    /// The first one is around everything.
    boxes: Vec<Boxed>,
    /// The numbers of the triangles, those of a box side by side.
    order: Vec<u32>,
}

#[derive(Debug, Clone, Copy)]
struct Boxed {
    extent: Extent,
    content: Content,
}

#[derive(Debug, Clone, Copy)]
enum Content {
    /// The numbers of the two boxes inside.
    Split(usize, usize),
    /// The first triangle in the order, and the end.
    Few(usize, usize),
}

/// Where two solids come closest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Near {
    pub distance: f64,
    /// The places on the first and on the second solid.
    pub at: [Vector; 2],
    pub triangles: [usize; 2],
}

impl Tree {
    pub fn new(solid: Solid) -> Self {
        let around = |index: usize| {
            let extent = Extent::around(solid.corners(index));
            extent.expect("a triangle has corners")
        };
        let extents: Vec<Extent> = (0..solid.triangles.len()).map(around).collect();
        let mut order: Vec<u32> = (0..extents.len() as u32).collect();
        let mut boxes = Vec::new();
        if !order.is_empty() {
            split(&extents, &mut order, 0, &mut boxes);
        }
        Self {
            solid,
            boxes,
            order,
        }
    }

    /// The box around it all. None for a solid without triangles.
    pub fn extent(&self) -> Option<Extent> {
        self.boxes.first().map(|own| own.extent)
    }

    /// Where another solid comes closer than `within`, and closest.
    pub(super) fn nearest(&self, other: &Self, within: f64) -> Option<Near> {
        let mut best = None;
        let mut limit = within;
        if !self.boxes.is_empty() && !other.boxes.is_empty() {
            self.approach(other, (0, 0), &mut limit, &mut best);
        }
        best
    }

    fn approach(
        &self,
        other: &Self,
        (own, theirs): (usize, usize),
        limit: &mut f64,
        best: &mut Option<Near>,
    ) {
        let (a, b) = (self.boxes[own], other.boxes[theirs]);
        let pairs = match (a.content, b.content) {
            (Content::Few(a, a_end), Content::Few(b, b_end)) => {
                for &one in &self.order[a..a_end] {
                    let corners = self.solid.corners(one as usize);
                    for &two in &other.order[b..b_end] {
                        let (distance, at) =
                            between(&corners, &other.solid.corners(two as usize), *limit);
                        if distance < *limit {
                            *limit = distance;
                            *best = Some(Near {
                                distance,
                                at,
                                triangles: [one as usize, two as usize],
                            });
                        }
                    }
                }
                return;
            }
            (Content::Split(left, right), Content::Few(..)) => [(left, theirs), (right, theirs)],
            (Content::Few(..), Content::Split(left, right)) => [(own, left), (own, right)],
            // The larger one is split first.
            (Content::Split(left, right), Content::Split(..))
                if a.extent.size().length() >= b.extent.size().length() =>
            {
                [(left, theirs), (right, theirs)]
            }
            (_, Content::Split(left, right)) => [(own, left), (own, right)],
        };
        let gap = |(own, theirs): (usize, usize)| {
            let (a, b) = (&self.boxes[own], &other.boxes[theirs]);
            a.extent.gap(&b.extent)
        };
        let mut pairs = pairs.map(|pair| (gap(pair), pair));
        if pairs[1].0 < pairs[0].0 {
            pairs.swap(0, 1);
        }
        for (gap, pair) in pairs {
            if gap < *limit {
                self.approach(other, pair, limit, best);
            }
        }
    }

    /// The place on the surface that is closest to a point.
    pub(super) fn closest(&self, point: Vector) -> Option<Near> {
        let mut best: Option<Near> = None;
        let here = Extent {
            min: point,
            max: point,
        };
        let mut open: Vec<usize> = (!self.boxes.is_empty()).then_some(0).into_iter().collect();
        while let Some(index) = open.pop() {
            let own = self.boxes[index];
            let limit = best.map_or(f64::INFINITY, |near| near.distance);
            if own.extent.gap(&here) >= limit {
                continue;
            }
            match own.content {
                Content::Split(left, right) => {
                    let gap = |index: usize| self.boxes[index].extent.gap(&here);
                    // The closer one is looked at first.
                    let is_left = gap(left) <= gap(right);
                    open.extend(if is_left {
                        [right, left]
                    } else {
                        [left, right]
                    });
                }
                Content::Few(first, end) => {
                    for &triangle in &self.order[first..end] {
                        let at = on_triangle(point, &self.solid.corners(triangle as usize));
                        let distance = (at - point).length();
                        if best.is_none_or(|near| distance < near.distance) {
                            best = Some(Near {
                                distance,
                                at: [point, at],
                                triangles: [0, triangle as usize],
                            });
                        }
                    }
                }
            }
        }
        best
    }

    /// Whether a point is in the material. The faces that a look from there goes
    /// through are counted with their sides, so that a body in another one, such
    /// as a pin in a housing, does not count as a hole. A face that is missing in
    /// a drawing can deceive one look, but seldom two of three.
    pub fn holds(&self, point: Vector) -> bool {
        if !self.extent().is_some_and(|all| all.contains(point)) {
            return false;
        }
        let looks = LOOKS.iter();
        let inside = looks.filter(|look| {
            let mut sum = 0;
            self.along(point, **look, f64::INFINITY, |_, side| sum += side);
            sum != 0
        });
        inside.count() >= 2
    }

    /// Where the way from one point to another goes through the surface, as parts
    /// of the way.
    pub(super) fn crossings(&self, from: Vector, to: Vector) -> Vec<f64> {
        let mut found = Vec::new();
        self.along(from, to - from, 1.0, |at, _| found.push(at));
        found
    }

    /// Tells `hit` how many times `way` it is to each face on the way, up to
    /// `most`, and whether it is met from its front (1) or its back (-1).
    fn along(&self, from: Vector, way: Vector, most: f64, mut hit: impl FnMut(f64, i32)) {
        let mut open: Vec<usize> = (!self.boxes.is_empty()).then_some(0).into_iter().collect();
        while let Some(index) = open.pop() {
            let own = self.boxes[index];
            if !meets(&own.extent, from, way, most) {
                continue;
            }
            match own.content {
                Content::Split(left, right) => open.extend([left, right]),
                Content::Few(first, end) => {
                    for &triangle in &self.order[first..end] {
                        let corners = self.solid.corners(triangle as usize);
                        if let Some((at, side)) = through(&corners, from, way) {
                            if at <= most {
                                hit(at, side);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Puts the triangles of `order` into boxes and says which one is around all.
fn split(extents: &[Extent], order: &mut [u32], first: usize, boxes: &mut Vec<Boxed>) -> usize {
    let mut extent = extents[order[0] as usize];
    for index in order.iter() {
        extent = extent.with(&extents[*index as usize]);
    }
    let own = boxes.len();
    boxes.push(Boxed {
        extent,
        content: Content::Few(first, first + order.len()),
    });
    if order.len() > FEW {
        let middles = order.iter().map(|index| extents[*index as usize].middle());
        let spread = Extent::around(middles).expect("there are triangles");
        let size = spread.size();
        let along: fn(Vector) -> f64 = if size.x >= size.y && size.x >= size.z {
            |at| at.x
        } else if size.y >= size.z {
            |at| at.y
        } else {
            |at| at.z
        };
        let half = order.len() / 2;
        order.select_nth_unstable_by(half, |one, two| {
            let place = |index: &u32| along(extents[*index as usize].middle());
            place(one).total_cmp(&place(two))
        });
        let (left, right) = order.split_at_mut(half);
        let left = split(extents, left, first, boxes);
        let right = split(extents, right, first + half, boxes);
        boxes[own].content = Content::Split(left, right);
    }
    own
}

/// Whether the way from `from` along `way` meets a box.
fn meets(extent: &Extent, from: Vector, way: Vector, most: f64) -> bool {
    let (mut start, mut end) = (0.0_f64, most);
    let sides = [
        (from.x, way.x, extent.min.x, extent.max.x),
        (from.y, way.y, extent.min.y, extent.max.y),
        (from.z, way.z, extent.min.z, extent.max.z),
    ];
    for (from, way, min, max) in sides {
        if way == 0.0 {
            if from < min || from > max {
                return false;
            }
            continue;
        }
        let (a, b) = ((min - from) / way, (max - from) / way);
        start = start.max(a.min(b));
        end = end.min(a.max(b));
    }
    start <= end
}

/// Where a way goes through a triangle, and from which side.
fn through([a, b, c]: &[Vector; 3], from: Vector, way: Vector) -> Option<(f64, i32)> {
    let (ab, ac) = (*b - *a, *c - *a);
    let across = way.cross(ac);
    let volume = ab.dot(across);
    // The way runs in the plane of the triangle, or the triangle is only a line.
    if volume.abs() <= 1e-12 * way.length() * ab.length() * ac.length() {
        return None;
    }
    let to = from - *a;
    let u = to.dot(across) / volume;
    let side = to.cross(ab);
    let v = way.dot(side) / volume;
    let at = ac.dot(side) / volume;
    let is_inside = u >= 0.0 && v >= 0.0 && u + v <= 1.0 && at >= 0.0;
    is_inside.then_some((at, if volume > 0.0 { 1 } else { -1 }))
}

/// How far two triangles are apart, and where. When they are farther than
/// `limit`, the distance is only some number above it.
fn between(one: &[Vector; 3], two: &[Vector; 3], limit: f64) -> (f64, [Vector; 2]) {
    let around = |own: &[Vector; 3]| Extent::around(*own).expect("three corners");
    let mut best = (around(one).gap(&around(two)), [one[0], two[0]]);
    if best.0 >= limit {
        return best;
    }
    best.0 = f64::INFINITY;
    let sides = [(0, 1), (1, 2), (2, 0)];
    for (from, to) in sides {
        for (corners, side) in [(two, one), (one, two)] {
            let way = side[to] - side[from];
            if let Some((at, _)) = through(corners, side[from], way).filter(|(at, _)| *at <= 1.0) {
                let place = side[from] + way * at;
                return (0.0, [place, place]);
            }
        }
    }
    let mut take = |a: Vector, b: Vector| {
        let distance = (a - b).length();
        if distance < best.0 {
            best = (distance, [a, b]);
        }
    };
    for corner in one {
        take(*corner, on_triangle(*corner, two));
    }
    for corner in two {
        take(on_triangle(*corner, one), *corner);
    }
    for (a, b) in sides {
        for (c, d) in sides {
            let (own, other) = on_lines((one[a], one[b]), (two[c], two[d]));
            take(own, other);
        }
    }
    best
}

/// The place on a triangle that is closest to a point.
fn on_triangle(point: Vector, [a, b, c]: &[Vector; 3]) -> Vector {
    let (ab, ac) = (*b - *a, *c - *a);
    let normal = ab.cross(ac);
    let area = normal.dot(normal);
    if area > 0.0 {
        let from = point - *a;
        let v = from.cross(ac).dot(normal) / area;
        let w = ab.cross(from).dot(normal) / area;
        if v >= 0.0 && w >= 0.0 && v + w <= 1.0 {
            return *a + ab * v + ac * w;
        }
    }
    let sides = [(*a, *b), (*b, *c), (*c, *a)];
    let sides = sides.map(|(from, to)| on_line(point, from, to));
    let nearer = |one: Vector, two: Vector| {
        let is_first = (one - point).length() <= (two - point).length();
        if is_first {
            one
        } else {
            two
        }
    };
    nearer(nearer(sides[0], sides[1]), sides[2])
}

fn on_line(point: Vector, from: Vector, to: Vector) -> Vector {
    let way = to - from;
    let length = way.dot(way);
    if length <= 0.0 {
        return from;
    }
    from + way * ((point - from).dot(way) / length).clamp(0.0, 1.0)
}

/// The places on two lines that are closest to each other.
fn on_lines((a, b): (Vector, Vector), (c, d): (Vector, Vector)) -> (Vector, Vector) {
    let (one, two, between) = (b - a, d - c, a - c);
    let (e, f, g) = (one.dot(one), two.dot(two), one.dot(two));
    let slant = e * f - g * g;
    // Parallel lines are as far apart at the ends as anywhere.
    let start = match slant > 1e-12 * e * f {
        true => ((g * two.dot(between) - f * one.dot(between)) / slant).clamp(0.0, 1.0),
        false => 0.0,
    };
    let other = on_line(a + one * start, c, d);
    let own = on_line(other, a, b);
    (own, on_line(own, c, d))
}

#[cfg(test)]
mod tests {
    use super::super::tests::block;
    use super::*;

    /// A ball of small triangles.
    fn ball(at: Vector, radius: f64) -> Solid {
        let (rows, columns) = (24_u32, 48_u32);
        let mut solid = Solid::default();
        for row in 0..=rows {
            let (up, around) = (std::f64::consts::PI * f64::from(row) / f64::from(rows)).sin_cos();
            for column in 0..columns {
                let turn = std::f64::consts::TAU * f64::from(column) / f64::from(columns);
                let own = Vector::new(up * turn.cos(), up * turn.sin(), around);
                solid.points.push(at + own * radius);
            }
        }
        for row in 0..rows {
            for column in 0..columns {
                let next = (column + 1) % columns;
                let at = |row: u32, column: u32| row * columns + column;
                let (a, b) = (at(row, column), at(row, next));
                let (c, d) = (at(row + 1, column), at(row + 1, next));
                solid.triangles.extend([[a, c, d], [a, d, b]]);
            }
        }
        solid
    }

    #[test]
    fn the_tree_finds_the_same_as_a_look_at_every_pair() {
        let one = Tree::new(ball(Vector::ZERO, 3.0));
        for at in [[8.0, 1.0, 2.0], [4.0, 4.0, 4.0], [-5.0, 0.3, 4.0]] {
            let two = Tree::new(ball(Vector::new(at[0], at[1], at[2]), 2.0));
            let near = one.nearest(&two, f64::INFINITY).unwrap();
            let mut least = f64::INFINITY;
            for a in 0..one.solid.triangles.len() {
                for b in 0..two.solid.triangles.len() {
                    let (a, b) = (one.solid.corners(a), two.solid.corners(b));
                    least = least.min(between(&a, &b, least).0);
                }
            }
            assert!((near.distance - least).abs() < 1e-12);
            let apart = Vector::new(at[0], at[1], at[2]).length() - 5.0;
            assert!((near.distance - apart).abs() < 0.03, "{near:?} {apart}");
            let ends = (near.at[0] - near.at[1]).length();
            assert!((ends - near.distance).abs() < 1e-12);
            assert_eq!(one.nearest(&two, near.distance / 2.0), None);
        }
    }

    #[test]
    fn edges_that_pass_each_other_are_measured_too() {
        // Two bars, one above the other, crossed.
        let one = Tree::new(block([-10.0, -1.0, 0.0], [20.0, 2.0, 2.0]));
        let two = Tree::new(block([-1.0, -10.0, 2.5], [2.0, 20.0, 2.0]));
        assert!((one.nearest(&two, 9.0).unwrap().distance - 0.5).abs() < 1e-12);
        // Edge to edge, with no corner near.
        let turned = super::super::Pose::of_file(Vector::new(0.0, 5.0, 1.0), [45.0, 0.0, 0.0]);
        let bar = block([-1.0, -1.0, -1.0], [2.0, 2.0, 2.0]).placed(&turned);
        let near = Tree::new(bar).nearest(&one, 9.0).unwrap();
        assert!((near.distance - (4.0 - 2.0_f64.sqrt())).abs() < 1e-9);
    }

    #[test]
    fn a_hollow_case_holds_its_walls_and_not_its_inside() {
        let mut case = block([0.0; 3], [10.0; 3]);
        let mut hollow = block([1.0; 3], [8.0; 3]);
        hollow.triangles.iter_mut().for_each(|own| own.swap(0, 1));
        case.add(&hollow);
        let case = Tree::new(case);
        assert!(case.holds(Vector::new(0.5, 5.0, 5.0)));
        assert!(!case.holds(Vector::new(5.0, 5.0, 5.0)));
        assert!(!case.holds(Vector::new(-1.0, 5.0, 5.0)));
        // A pin that is drawn as a body of its own in the housing around it.
        let mut housing = block([0.0; 3], [10.0; 3]);
        housing.add(&block([4.0, 4.0, -3.0], [1.0, 1.0, 20.0]));
        assert!(Tree::new(housing).holds(Vector::new(4.5, 4.5, 5.0)));
    }

    #[test]
    fn the_closest_place_on_the_surface_is_found_from_inside_and_outside() {
        let one = Tree::new(block([0.0; 3], [10.0, 10.0, 4.0]));
        let near = |x, y, z| one.closest(Vector::new(x, y, z)).unwrap().distance;
        assert!((near(5.0, 5.0, 3.0) - 1.0).abs() < 1e-12);
        assert!((near(13.0, 14.0, 2.0) - 5.0).abs() < 1e-12);
        let ways = one.crossings(Vector::new(5.0, 5.0, -4.0), Vector::new(5.1, 5.0, 12.0));
        let mut ways: Vec<f64> = ways.iter().map(|at| at * 16.0).collect();
        ways.sort_by(f64::total_cmp);
        ways.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        assert!(matches!(ways[..], [a, b] if (a - 4.0).abs() < 1e-9 && (b - 8.0).abs() < 1e-9));
    }
}
