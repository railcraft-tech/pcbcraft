//! Ways for a round pen, such as the end of a track, between things that it
//! has to keep away from. A grid finds them. Where the grid is too coarse to
//! tell whether there is a way through, the place itself is measured.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::f64::consts::FRAC_1_SQRT_2;
use std::ops::Range;

use super::raster::Sector;
use super::separation::curves;
use super::{
    add, boundary_gap, circle_through, contains, distance, distance_to_segment, dot, norm,
    outline_window, scale, sub, window_gap, Curve, Grid, Outline, Point, Window,
};

/// How many tight places are looked at before a way counts as closed.
const PLACES: usize = 48;
/// How far the line through a tight place is followed, in steps of the grid.
const ALONG: usize = 80;
/// How deep in the copper a way ends that only just gets there.
const INSIDE: f64 = 1e-5;
/// The price of a step to the next cell, and of a diagonal one.
const PRICE: [u32; 2] = [5, 7];
/// A cell or a node that nothing leads to.
const NONE: u32 = u32::MAX;

/// Something that the middle of a pen keeps away from.
#[derive(Debug, Clone, Copy)]
pub struct Wall<'a> {
    outline: &'a Outline,
    window: Window,
    /// From its line to the middle of the pen.
    reach: f64,
    /// The pen stays inside of it.
    border: bool,
}

impl<'a> Wall<'a> {
    pub fn around(outline: &'a Outline, reach: f64) -> Self {
        Self {
            outline,
            window: outline_window(outline),
            reach,
            border: false,
        }
    }

    pub fn border(outline: &'a Outline, reach: f64) -> Self {
        Self {
            border: true,
            ..Self::around(outline, reach)
        }
    }

    /// How much farther away a point would have to be. Below zero there is
    /// room to spare.
    pub fn missing(&self, at: Point) -> f64 {
        let gap = boundary_gap(&dot_at(at), self.outline).distance;
        let on_its_side = contains(self.outline, at) == self.border;
        self.reach - if on_its_side { gap } else { -gap }
    }

    /// The point of its line that is nearest to another.
    fn nearest(&self, to: Point) -> Point {
        nearest_point(self.outline, to)
    }

    /// Away from it, for a point on the side where the pen may be.
    fn away(&self, at: Point) -> Point {
        norm(sub(at, self.nearest(at)))
    }

    fn close(&self, grid: &Grid, reach: f64, each: &mut impl FnMut(Range<usize>)) {
        if self.border {
            grid.outside(self.outline, reach, each);
        } else if window_gap(grid.window(), self.window) <= reach {
            grid.near(self.outline, reach, each);
        }
    }
}

/// The point of the line around an outline that is nearest to another point.
pub fn nearest_point(outline: &Outline, to: Point) -> Point {
    // The gap is reported in its middle.
    let half = boundary_gap(&dot_at(to), outline).at;
    sub(scale(half, 2.0), to)
}

fn dot_at(center: Point) -> Outline {
    Outline::Circle {
        center,
        radius: 0.0,
    }
}

/// An outline taken apart, to measure many points against it.
enum Line {
    Circle(Point, f64),
    Pieces(Vec<Piece>),
}

struct Piece {
    from: Point,
    to: Point,
    arc: Option<(Point, f64, Sector)>,
}

impl Line {
    fn of(outline: &Outline) -> Self {
        match outline {
            Outline::Circle { center, radius } => Self::Circle(*center, *radius),
            Outline::Path(path) => {
                let pieces = curves(path).map(|(from, curve)| match curve {
                    Curve::Line { to } => Piece {
                        from,
                        to: *to,
                        arc: None,
                    },
                    Curve::Arc { to, mid } => Piece {
                        from,
                        to: *to,
                        arc: circle_through(from, *mid, *to).map(|(center, radius)| {
                            (center, radius, Sector::new((from, *mid, *to), center))
                        }),
                    },
                });
                Self::Pieces(pieces.collect())
            }
        }
    }

    fn distance(&self, at: Point) -> f64 {
        match self {
            Self::Circle(center, radius) => (distance(*center, at) - radius).abs(),
            Self::Pieces(pieces) => {
                let gaps = pieces.iter().map(|piece| match &piece.arc {
                    Some((center, radius, sector)) if sector.holds(at) => {
                        (distance(*center, at) - radius).abs()
                    }
                    Some(_) => distance(piece.from, at).min(distance(piece.to, at)),
                    None => distance_to_segment(at, piece.from, piece.to),
                });
                gaps.fold(f64::INFINITY, f64::min)
            }
        }
    }
}

/// Everything that one pen keeps away from.
#[derive(Debug, Clone, Default)]
pub struct Walls<'a>(Vec<Wall<'a>>);

impl<'a> FromIterator<Wall<'a>> for Walls<'a> {
    /// A via has the same outline on every layer. It counts once, as far as
    /// the strictest rule reaches.
    fn from_iter<T: IntoIterator<Item = Wall<'a>>>(walls: T) -> Self {
        let mut all: Vec<Wall> = Vec::new();
        for wall in walls {
            let same = |own: &&mut Wall| {
                own.window == wall.window
                    && own.border == wall.border
                    && own.outline == wall.outline
            };
            match all.iter_mut().find(same) {
                Some(own) => own.reach = own.reach.max(wall.reach),
                None => all.push(wall),
            }
        }
        Self(all)
    }
}

/// A place between two walls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pinch {
    /// In the middle, where both miss the same.
    pub at: Point,
    /// The direction of the way through, of length 1.
    along: Point,
    /// How much farther away each wall would have to be.
    pub missing: f64,
}

impl Walls<'_> {
    /// The cells where the pen cannot be, or cannot get to the next one from:
    /// between two open cells side by side or corner to corner is always room.
    fn closed(&self, grid: &Grid) -> Vec<bool> {
        self.closed_at(grid, |reach| strict(grid, reach))
    }

    /// The cells that no way comes near to. What this closes is closed.
    fn surely_closed(&self, grid: &Grid) -> Vec<bool> {
        self.closed_at(grid, |reach| reach - grid.step * FRAC_1_SQRT_2)
    }

    fn closed_at(&self, grid: &Grid, reach: impl Fn(f64) -> f64) -> Vec<bool> {
        let mut closed = vec![false; grid.len()];
        for wall in &self.0 {
            wall.close(grid, reach(wall.reach), &mut |span| closed[span].fill(true));
        }
        closed
    }

    /// The wall that a point is too close to by most, and by how much. `None`
    /// when no wall is near.
    pub fn worst(&self, at: Point) -> Option<(f64, usize)> {
        self.worst_within(at, 0.0)
    }

    /// The same with walls that are up to `spare` farther away than they have
    /// to be.
    fn worst_within(&self, at: Point, spare: f64) -> Option<(f64, usize)> {
        let near = self.0.iter().enumerate().filter(|(_, wall)| {
            // Outside of a border its box says nothing.
            wall.border || window_gap(square(at), wall.window) <= wall.reach + spare
        });
        near.map(|(index, wall)| (wall.missing(at), index))
            .max_by(|one, other| one.0.total_cmp(&other.0))
    }

    /// How much farther away the walls would have to be, for each cell. Zero
    /// where the pen fits and can get to the next cell, so all of it is a hair
    /// more than at the point alone.
    pub fn missing(&self, grid: &Grid) -> Vec<f32> {
        let mut missing = vec![0.0f32; grid.len()];
        let mut seen = vec![NONE; grid.len()];
        let mut within = vec![NONE; grid.len()];
        for (index, wall) in (0..).zip(&self.0) {
            let line = Line::of(wall.outline);
            grid.near(wall.outline, 0.0, &mut |span| within[span].fill(index));
            let reach = strict(grid, wall.reach);
            wall.close(grid, reach, &mut |span| {
                for cell in span {
                    if std::mem::replace(&mut seen[cell], index) == index {
                        continue;
                    }
                    let gap = line.distance(grid.point(cell));
                    let on_its_side = (within[cell] == index) == wall.border;
                    let own = reach - if on_its_side { gap } else { -gap };
                    missing[cell] = missing[cell].max(own as f32);
                }
            });
        }
        missing
    }

    /// The narrowest place near a point: between the wall it is closest to and
    /// one on the other side of it. `None` when there is nothing to pass.
    pub fn pinch(&self, at: Point, within: f64) -> Option<Pinch> {
        let (missing, first) = self.worst_within(at, within)?;
        let one = &self.0[first];
        let away = one.away(at);
        let sideways = Point::new(-away.y, away.x);
        if missing > one.reach {
            // On the wall itself. It is crossed, not passed.
            return Some(Pinch {
                at,
                along: away,
                missing,
            });
        }
        let spare = 2.0 * within;
        let opposite = self.0.iter().enumerate().filter(|(index, wall)| {
            let is_near = || window_gap(square(at), wall.window) <= wall.reach + spare;
            *index != first && (wall.border || is_near())
        });
        let opposite = opposite
            .map(|(_, wall)| (wall.missing(at), wall))
            .filter(|(missing, _)| *missing >= -spare)
            .filter(|(missing, wall)| *missing < wall.reach && dot(wall.away(at), away) < 0.0)
            .max_by(|one, other| one.0.total_cmp(&other.0));
        let Some((_, other)) = opposite else {
            return Some(Pinch {
                at: add(at, scale(away, missing)),
                along: sideways,
                missing: missing.min(0.0),
            });
        };
        // To and fro until the two points are the nearest ones of both.
        let mut here = one.nearest(at);
        let mut there = other.nearest(here);
        for _ in 0..40 {
            let next = one.nearest(there);
            if distance(next, at) > within + one.reach || distance(next, here) < 1e-9 {
                break;
            }
            here = next;
            there = other.nearest(here);
        }
        let across = norm(sub(there, here));
        let missing = (one.reach + other.reach - distance(here, there)) / 2.0;
        Some(Pinch {
            at: add(here, scale(across, one.reach - missing)),
            along: Point::new(-across.y, across.x),
            missing,
        })
    }

    /// A place as it is, to go on from along the nearest wall and across.
    fn both_ways(&self, at: Point) -> [Pinch; 2] {
        let away = self.worst_within(at, f64::INFINITY);
        let away = away.map_or(Point::new(1.0, 0.0), |(_, wall)| self.0[wall].away(at));
        [Point::new(-away.y, away.x), away].map(|along| Pinch {
            at,
            along,
            missing: 0.0,
        })
    }

    /// The place on the copper near a point where least is missing.
    fn on_copper(&self, ends: &Ends, near: Point, step: f64) -> Option<[Pinch; 2]> {
        let place = ends.nearest(near)?;
        Some(self.both_ways(self.eased(place, step, &|at| ends.holds(at))))
    }

    /// The place near a point where least is missing, as far as small steps
    /// downhill lead over places that are `allowed`. It stops where the pen
    /// fits.
    pub fn eased(&self, from: Point, step: f64, allowed: &dyn Fn(Point) -> bool) -> Point {
        let missing = |at: Point| self.worst(at).map_or(0.0, |worst| worst.0);
        let (mut at, mut least, mut step) = (from, missing(from), step);
        let within = 4.0 * step;
        while step > 1e-5 && least > 0.0 {
            let sides = (0..8).map(|side| side as f64 * std::f64::consts::FRAC_PI_4);
            let tries =
                sides.map(|angle| add(at, Point::new(step * angle.cos(), step * angle.sin())));
            let tries = tries.filter(|next| distance(*next, from) <= within && allowed(*next));
            let tries = tries.map(|next| (missing(next), next));
            match tries.min_by(|one, other| one.0.total_cmp(&other.0)) {
                Some((less, next)) if less < least => (least, at) = (less, next),
                _ => step /= 2.0,
            }
        }
        at
    }

    /// Places between the points of the grid where the pen fits although no
    /// cell near them is open, as candidates for an exact check.
    pub fn between(&self, grid: &Grid, wanted: &dyn Fn(usize) -> bool) -> Vec<Point> {
        let closed = self.closed(grid);
        let mut shut = self.surely_closed(grid);
        let mut found = Vec::new();
        for cell in 0..grid.len() {
            if !closed[cell] || shut[cell] || !wanted(cell) {
                continue;
            }
            let at = grid.point(cell);
            let settled = self.settle(at, 2.0 * grid.step);
            let pinched = || {
                let pinch = self.pinch(at, 2.0 * grid.step)?;
                (pinch.missing <= 1e-7).then_some(pinch.at)
            };
            if let Some(place) = settled.or_else(pinched) {
                found.push(rounded(place));
                grid.around_line(at, at, 1.5 * grid.step, &mut |span| shut[span].fill(true));
            }
        }
        found
    }

    /// The nearest place to a point that keeps away from all walls, looked for
    /// by stepping away from the worst one.
    fn settle(&self, from: Point, within: f64) -> Option<Point> {
        let mut at = from;
        for _ in 0..80 {
            let Some((missing, wall)) = self.worst(at).filter(|worst| worst.0 > 1e-7) else {
                return Some(at);
            };
            let wall = &self.0[wall];
            if missing >= wall.reach {
                return None;
            }
            at = add(at, scale(wall.away(at), missing));
            if distance(at, from) > within {
                return None;
            }
        }
        None
    }
}

/// How far a point has to stay away so that a step to the next one does too.
fn strict(grid: &Grid, reach: f64) -> f64 {
    (reach * reach + grid.step * grid.step / 2.0).sqrt()
}

fn square(at: Point) -> Window {
    Window::square(at.x, at.y, 0.0)
}

/// Where ways begin or end.
#[derive(Debug, Clone)]
pub struct Ends<'a> {
    outlines: Vec<&'a Outline>,
    cells: Vec<bool>,
}

impl<'a> Ends<'a> {
    /// The cells whose middle is in one of the outlines.
    pub fn on(grid: &Grid, outlines: impl IntoIterator<Item = &'a Outline>) -> Self {
        let mut ends = Self {
            outlines: Vec::new(),
            cells: vec![false; grid.len()],
        };
        ends.extend(grid, outlines.into_iter());
        ends
    }

    /// Those and the cells that `more` names.
    pub fn and(mut self, more: impl Iterator<Item = usize>) -> Self {
        more.for_each(|cell| self.cells[cell] = true);
        self
    }

    /// Those and the cells of more outlines.
    pub fn extend(&mut self, grid: &Grid, outlines: impl Iterator<Item = &'a Outline>) {
        for outline in outlines {
            grid.near(outline, 0.0, &mut |span| self.cells[span].fill(true));
            self.outlines.push(outline);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.outlines.is_empty() && !self.cells.contains(&true)
    }

    pub fn at(&self, cell: usize) -> bool {
        self.cells[cell]
    }

    /// Whether a point is on one of the outlines.
    pub fn holds(&self, at: Point) -> bool {
        self.outlines.iter().any(|outline| contains(outline, at))
    }

    /// The point itself when an outline holds it, or the nearest one of them,
    /// far enough inside to stay there when it is rounded.
    fn nearest(&self, to: Point) -> Option<Point> {
        if self.holds(to) {
            return Some(to);
        }
        let inside = |edge: Point| {
            let at = add(edge, scale(norm(sub(edge, to)), INSIDE));
            if self.holds(at) {
                at
            } else {
                edge
            }
        };
        let places = self
            .outlines
            .iter()
            .map(|outline| nearest_point(outline, to));
        let nearest =
            places.min_by(|one, other| distance(*one, to).total_cmp(&distance(*other, to)));
        nearest.map(inside)
    }

    /// The cells beside the outlines that are nearest to a point of one, each
    /// with that point.
    pub fn beside(&self, grid: &Grid) -> Vec<(usize, Point)> {
        let near = self.grown(grid);
        let near = (0..grid.len()).filter(|&cell| near[cell] && !self.cells[cell]);
        near.filter_map(|cell| Some((cell, self.nearest(grid.point(cell))?)))
            .collect()
    }

    /// With the cells that are nearest to a point of an outline.
    fn grown(&self, grid: &Grid) -> Vec<bool> {
        let mut cells = self.cells.clone();
        for outline in &self.outlines {
            let reach = grid.step * FRAC_1_SQRT_2 + 1e-5;
            grid.near(outline, reach, &mut |span| cells[span].fill(true));
        }
        cells
    }
}

/// Where a pen can go on one layer: the open cells of a grid, and the tight
/// places that lie between its points.
#[derive(Debug, Clone)]
pub struct Floor {
    pub grid: Grid,
    closed: Vec<bool>,
    joints: Vec<Joint>,
}

/// A point beside the grid, and the open cells it leads to.
#[derive(Debug, Clone)]
struct Joint {
    at: Point,
    /// Each with the point where the way to it turns.
    cells: Vec<(usize, Point)>,
    /// Where the way to it begins, or the one from it ends, on the copper.
    start: Option<Point>,
    goal: Option<Point>,
}

impl Joint {
    fn leads_to(&self) -> Vec<usize> {
        self.cells.iter().map(|link| link.0).collect()
    }
}

/// Whether the pen can go straight from one point to another.
pub type Fits<'f> = &'f dyn Fn(Point, Point) -> bool;

impl Floor {
    pub fn new(grid: Grid, walls: &Walls) -> Self {
        Self {
            grid,
            closed: walls.closed(&grid),
            joints: Vec::new(),
        }
    }

    pub fn is_open(&self, cell: usize) -> bool {
        !self.closed[cell]
    }

    /// Every cell that a way leads to, with the shortest one. With `to` it
    /// stops at the first end.
    pub fn walk(&self, from: &Ends, to: Option<&Ends>) -> Walk {
        let cells = self.grid.len();
        let nodes = cells + self.joints.len();
        let mut walk = Walk {
            price: vec![NONE; nodes],
            from: vec![NONE; nodes],
        };
        let mut waiting: Vec<Vec<usize>> = vec![Vec::new()];
        let starts = (0..cells).filter(|&cell| from.cells[cell] && !self.closed[cell]);
        let joints = (cells..nodes).filter(|&node| self.joints[node - cells].start.is_some());
        for node in starts.chain(joints) {
            walk.price[node] = 0;
            waiting[0].push(node);
        }
        let mut price = 0;
        while price < waiting.len() {
            let Some(node) = waiting[price].pop() else {
                price += 1;
                continue;
            };
            if walk.price[node] != price as u32 {
                continue;
            }
            let is_end = |to: &Ends| match node.checked_sub(cells) {
                Some(joint) => self.joints[joint].goal.is_some(),
                None => to.cells[node],
            };
            if to.is_some_and(is_end) {
                break;
            }
            let before = walk.from[node];
            self.beside(node, &mut |next, more| {
                let sum = price as u32 + more;
                // Of two ways of one length the one that goes straight on.
                let straight = before != NONE
                    && next < cells
                    && node + node == next + before as usize
                    && walk.price[next] == sum;
                if sum < walk.price[next] || straight {
                    if sum < walk.price[next] {
                        waiting.resize_with(waiting.len().max(sum as usize + 1), Vec::new);
                        waiting[sum as usize].push(next);
                    }
                    walk.price[next] = sum;
                    walk.from[next] = node as u32;
                }
            });
        }
        walk
    }

    /// The nodes that can be reached from one in a single step.
    #[inline]
    fn beside(&self, node: usize, each: &mut impl FnMut(usize, u32)) {
        if self.joints.is_empty() {
            return around(&self.grid, node, &mut |next, diagonal| {
                if !self.closed[next] {
                    each(next, PRICE[usize::from(diagonal)]);
                }
            });
        }
        let cells = self.grid.len();
        let price = |joint: &Joint, (cell, turn): (usize, Point)| {
            let length = distance(joint.at, turn) + distance(turn, self.grid.point(cell));
            (length / self.grid.step * PRICE[0] as f64).ceil() as u32
        };
        if let Some(joint) = node.checked_sub(cells) {
            let joint = &self.joints[joint];
            let links = joint.cells.iter();
            return links.for_each(|&link| each(link.0, price(joint, link)));
        }
        around(&self.grid, node, &mut |next, diagonal| {
            if !self.closed[next] {
                each(next, PRICE[usize::from(diagonal)]);
            }
        });
        for (index, joint) in self.joints.iter().enumerate() {
            if let Some(&link) = joint.cells.iter().find(|link| link.0 == node) {
                each(cells + index, price(joint, link));
            }
        }
    }

    fn point(&self, node: usize) -> Point {
        match node.checked_sub(self.grid.len()) {
            Some(joint) => self.joints[joint].at,
            None => self.grid.point(node),
        }
    }

    /// The nearest end that a walk got to, with its price.
    pub fn end(&self, walk: &Walk, to: &Ends) -> Option<(u32, usize)> {
        let cells = (0..self.grid.len()).filter(|&cell| to.cells[cell]);
        let joints = self
            .joints
            .iter()
            .enumerate()
            .filter(|own| own.1.goal.is_some());
        let joints = joints.map(|(index, _)| self.grid.len() + index);
        let ends = cells.chain(joints).map(|node| (walk.price[node], node));
        ends.min().filter(|end| end.0 != NONE)
    }

    /// Where the way from a joint to a cell turns.
    fn turn(&self, joint: usize, cell: usize) -> Option<Point> {
        let joint = &self.joints[joint.checked_sub(self.grid.len())?];
        let mut links = joint.cells.iter();
        links.find(|link| link.0 == cell).map(|link| link.1)
    }

    /// The points of the way to a node, without those in the middle of a
    /// straight piece.
    pub fn path(&self, walk: &Walk, to: usize) -> Vec<Point> {
        let joint = |node: usize| self.joints.get(node.checked_sub(self.grid.len())?);
        let goal = joint(to).and_then(|joint| joint.goal);
        let mut points: Vec<Point> = goal.into_iter().chain([self.point(to)]).collect();
        let mut at = to;
        while walk.from[at] != NONE {
            let next = walk.from[at] as usize;
            points.extend(self.turn(at, next).or_else(|| self.turn(next, at)));
            points.push(self.point(next));
            at = next;
        }
        points.extend(joint(at).and_then(|joint| joint.start));
        points.dedup_by(|one, other| distance(*one, *other) < 1e-6);
        points.reverse();
        let turns = |index: usize| {
            let (before, here, after) = (points[index - 1], points[index], points[index + 1]);
            distance(norm(sub(here, before)), norm(sub(after, here))) > 1e-6
        };
        let last = points.len() - 1;
        let kept = (0..=last).filter(|&index| index == 0 || index == last || turns(index));
        kept.map(|index| points[index]).collect()
    }

    /// Whether there is a way between the ends, also through places that are
    /// narrower than a step of the grid. Those it finds stay open.
    pub fn squeeze(&mut self, walls: &Walls, from: &Ends, to: &Ends, fits: Fits) -> bool {
        let grid = self.grid;
        let mut shut = walls.surely_closed(&grid);
        let (mut starts, mut goals) = (from.grown(&grid), to.grown(&grid));
        let mut missing = vec![f32::NAN; grid.len()];
        for _ in 0..PLACES {
            let links: Vec<Vec<usize>> = self.joints.iter().map(Joint::leads_to).collect();
            let by_joint = |of: fn(&Joint) -> bool| {
                let joints = self.joints.iter().filter(move |joint| of(joint));
                joints.flat_map(Joint::leads_to)
            };
            if self
                .joints
                .iter()
                .any(|joint| joint.start.is_some() && joint.goal.is_some())
            {
                return true;
            }
            let ends: Vec<usize> = by_joint(|joint| joint.goal.is_some()).collect();
            let seeds = (0..grid.len()).filter(|&cell| starts[cell]);
            let seeds: Vec<usize> = seeds
                .chain(by_joint(|joint| joint.start.is_some()))
                .collect();
            let price = &mut |cell: usize| {
                if !self.closed[cell] {
                    return Some(0.0);
                }
                if shut[cell] {
                    return None;
                }
                if missing[cell].is_nan() {
                    let worst = walls.worst(grid.point(cell));
                    // Open by a hair counts as not known yet.
                    missing[cell] = worst.map_or(0.0, |worst| worst.0 as f32).max(1e-6);
                }
                Some(missing[cell])
            };
            // A start or an end counts only where a way really can begin.
            let is_end = |cell: usize| goals[cell] || ends.contains(&cell);
            let spread = Spread::of(&grid, &seeds, &links, price, Some(&is_end));
            let Some(end) = spread.end else {
                return false;
            };
            if spread.worst[end] <= 0.0 {
                if self.reaches(from, to) {
                    return true;
                }
                // All of it is open, but it begins or ends beside the copper.
                let first = spread.way(end).last().expect("a way has a cell");
                let mut tries = Vec::new();
                for (cell, ends, near) in [(first, from, &mut starts), (end, to, &mut goals)] {
                    if near[cell] && !ends.cells[cell] {
                        near[cell] = false;
                        tries.push(walls.on_copper(ends, grid.point(cell), grid.step));
                    }
                }
                if tries.is_empty() {
                    return false;
                }
                for pinch in tries.into_iter().flatten().flatten() {
                    let joint = self.joint(pinch, (from, to), fits);
                    self.joints.extend(joint);
                }
                continue;
            }
            let tight = spread.tightest(end);
            let at = grid.point(tight);
            // Between two round walls the narrowest place can be farther on.
            let mut tries = Vec::from(walls.both_ways(walls.eased(at, grid.step, &|_| true)));
            tries.extend(walls.pinch(at, 4.0 * grid.step));
            // A way that begins or ends here cannot leave the copper for more
            // room.
            for (ends, near) in [(from, &starts), (to, &goals)] {
                let places = near[tight].then(|| walls.on_copper(ends, at, grid.step));
                tries.extend(places.flatten().into_iter().flatten());
            }
            for pinch in tries {
                let joint = self.joint(pinch, (from, to), fits);
                self.joints.extend(joint);
            }
            grid.around_line(at, at, 1.5 * grid.step, &mut |span| shut[span].fill(true));
        }
        false
    }

    /// Whether a way leads from a cell to one of the ends. `known` keeps what
    /// was found out about the cells on the way.
    pub fn leads(&self, from: usize, to: &Ends, known: &mut Vec<Lead>) -> bool {
        let cells = self.grid.len();
        known.resize(cells + self.joints.len(), Lead::Unknown);
        if self.closed[from] {
            return false;
        }
        if known[from] != Lead::Unknown {
            return known[from] == Lead::Out;
        }
        known[from] = Lead::Nowhere;
        let (mut open, mut seen, mut out) = (vec![from], vec![from], false);
        while let Some(node) = open.pop() {
            out = known[node] == Lead::Out
                || match node.checked_sub(cells) {
                    Some(joint) => self.joints[joint].goal.is_some(),
                    None => to.cells[node],
                };
            if out {
                break;
            }
            self.beside(node, &mut |next, _| {
                if known[next] != Lead::Nowhere {
                    open.push(next);
                    if known[next] == Lead::Unknown {
                        known[next] = Lead::Nowhere;
                        seen.push(next);
                    }
                }
            });
        }
        if out {
            seen.into_iter().for_each(|node| known[node] = Lead::Out);
        }
        out
    }

    fn reaches(&self, from: &Ends, to: &Ends) -> bool {
        self.end(&self.walk(from, Some(to)), to).is_some()
    }

    /// The point of a tight place, when the pen fits there and gets on from it.
    fn joint(&self, pinch: Pinch, (from, to): (&Ends, &Ends), fits: Fits) -> Option<Joint> {
        let at = rounded(pinch.at);
        if !fits(at, at) {
            return None;
        }
        let mut joint = Joint {
            at,
            cells: Vec::new(),
            start: from.holds(at).then_some(at),
            goal: to.holds(at).then_some(at),
        };
        for side in [1.0, -1.0] {
            let along = scale(pinch.along, side);
            let ahead = |cell: usize| dot(sub(self.grid.point(cell), at), along) > 0.0;
            for step in 0..=ALONG {
                let length = step as f64 * self.grid.step;
                let tip = rounded(add(at, scale(along, length)));
                if !fits(at, tip) {
                    break;
                }
                joint.start = joint.start.or(from.holds(tip).then_some(tip));
                joint.goal = joint.goal.or(to.holds(tip).then_some(tip));
                if let Some(cell) = self.open_near(tip, &ahead, fits) {
                    if joint.cells.iter().all(|link| link.0 != cell) {
                        joint.cells.push((cell, tip));
                    }
                    break;
                }
            }
        }
        let leads = joint.cells.len()
            + usize::from(joint.start.is_some())
            + usize::from(joint.goal.is_some());
        (leads > 1).then_some(joint)
    }

    /// The nearest cell that is open, and wanted, to which the pen can go from
    /// a point beside it.
    pub fn open_near(
        &self,
        beside: Point,
        wanted: &dyn Fn(usize) -> bool,
        fits: Fits,
    ) -> Option<usize> {
        let mut near = Vec::new();
        let reach = 1.5 * self.grid.step;
        self.grid
            .around_line(beside, beside, reach, &mut |span| near.extend(span));
        near.retain(|&cell| !self.closed[cell] && wanted(cell));
        near.sort_by(|one, other| {
            let away = |cell: usize| distance(self.grid.point(cell), beside);
            away(*one).total_cmp(&away(*other))
        });
        near.into_iter()
            .find(|&cell| fits(beside, self.grid.point(cell)))
    }
}

/// What is known about the ways from a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lead {
    Unknown,
    /// To an end.
    Out,
    Nowhere,
}

/// KiCad keeps places in millionths of a millimetre.
fn rounded(at: Point) -> Point {
    let round = |value: f64| (value * 1e6).round() / 1e6;
    Point::new(round(at.x), round(at.y))
}

/// The shortest ways from the starts.
#[derive(Debug, Clone)]
pub struct Walk {
    price: Vec<u32>,
    from: Vec<u32>,
}

impl Walk {
    /// What the way to a cell costs. `None` when there is none.
    pub fn price(&self, cell: usize) -> Option<u32> {
        Some(self.price[cell]).filter(|price| *price != NONE)
    }
}

/// The ways from some cells on which the worst place is least bad.
#[derive(Debug, Clone)]
pub struct Spread {
    /// The worst place on the way to each cell. Infinite where none leads.
    pub worst: Vec<f32>,
    from: Vec<u32>,
    missing: Vec<f32>,
    end: Option<usize>,
}

impl Spread {
    /// Over all cells, by what is missing at each of them. An infinite one is
    /// not entered.
    pub fn over(grid: &Grid, missing: &[f32], seeds: &[usize]) -> Self {
        let price = &mut |cell: usize| Some(missing[cell]).filter(|own| own.is_finite());
        Self::of(grid, seeds, &[], price, None)
    }

    fn of(
        grid: &Grid,
        seeds: &[usize],
        links: &[Vec<usize>],
        price: &mut dyn FnMut(usize) -> Option<f32>,
        is_end: Option<&dyn Fn(usize) -> bool>,
    ) -> Self {
        let mut spread = Self {
            worst: vec![f32::INFINITY; grid.len()],
            from: vec![NONE; grid.len()],
            missing: vec![0.0; grid.len()],
            end: None,
        };
        // Numbers from zero up are in the order of their bits.
        let key = |worst: f32, length: u32| (u64::from(worst.to_bits()) << 32) | u64::from(length);
        let mut lengths = vec![NONE; grid.len()];
        let mut waiting = BinaryHeap::new();
        for &cell in seeds {
            let Some(own) = price(cell) else { continue };
            if spread.worst[cell].is_infinite() {
                (spread.worst[cell], spread.missing[cell]) = (own, own);
                lengths[cell] = 0;
                waiting.push(Reverse((key(own, 0), cell)));
            }
        }
        while let Some(Reverse((order, cell))) = waiting.pop() {
            let (worst, length) = (spread.worst[cell], lengths[cell]);
            if order != key(worst, length) {
                continue;
            }
            if is_end.is_some_and(|is_end| is_end(cell)) {
                spread.end = Some(cell);
                break;
            }
            let mut visit = |next: usize, more: u32| {
                let Some(own) = price(next) else { return };
                let (sum, longer) = (worst.max(own), length + more);
                if key(sum, longer) < key(spread.worst[next], lengths[next]) {
                    (spread.worst[next], spread.missing[next]) = (sum, own);
                    lengths[next] = longer;
                    spread.from[next] = cell as u32;
                    waiting.push(Reverse((key(sum, longer), next)));
                }
            };
            around(grid, cell, &mut |next, diagonal| {
                visit(next, PRICE[usize::from(diagonal)])
            });
            for link in links.iter().filter(|link| link.contains(&cell)) {
                link.iter().for_each(|&next| visit(next, PRICE[0]));
            }
        }
        spread
    }

    /// The cells of the way that leads to one, from its end.
    fn way(&self, to: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(to), |&at| {
            Some(self.from[at])
                .filter(|from| *from != NONE)
                .map(|from| from as usize)
        })
    }

    /// The worst place on the way to a cell.
    pub fn tightest(&self, to: usize) -> usize {
        self.way(to)
            .max_by(|one, other| self.missing[*one].total_cmp(&self.missing[*other]))
            .expect("a way has a cell")
    }
}

/// The cells beside one, and whether they touch it with a corner only.
#[inline]
fn around(grid: &Grid, cell: usize, each: &mut impl FnMut(usize, bool)) {
    let column = cell % grid.columns;
    let (left, right) = (column > 0, column + 1 < grid.columns);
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
    if cell >= grid.columns {
        row(cell - grid.columns, false);
    }
    if cell + grid.columns < grid.len() {
        row(cell + grid.columns, false);
    }
}

/// The same way with fewer corners, in horizontal, vertical, and diagonal
/// pieces where it does not have others already.
pub fn straightened(points: &[Point], fits: Fits) -> Vec<Point> {
    let mut done = vec![points[0]];
    let mut at = 0;
    while at + 1 < points.len() {
        let from = points[at];
        let shortcut = (at + 2..points.len()).rev().find_map(|next| {
            let bends = bends(from, points[next]);
            let bend = bends
                .into_iter()
                .find(|bend| fits(from, *bend) && fits(*bend, points[next]));
            bend.map(|bend| (next, bend))
        });
        let next = match shortcut {
            Some((next, bend)) => {
                if distance(bend, from) > 1e-6 && distance(bend, points[next]) > 1e-6 {
                    done.push(bend);
                }
                next
            }
            None => at + 1,
        };
        done.push(points[next]);
        at = next;
    }
    done
}

/// Where a diagonal and a straight piece between two points can meet.
fn bends(from: Point, to: Point) -> [Point; 2] {
    let way = sub(to, from);
    let both = way.x.abs().min(way.y.abs());
    let diagonal = Point::new(both * way.x.signum(), both * way.y.signum());
    [rounded(add(from, diagonal)), rounded(sub(to, diagonal))]
}

#[cfg(test)]
mod tests {
    use super::super::{filled_separation, rectangle, stadium};
    use super::*;

    fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn grid() -> Grid {
        Grid::over(Window::square(0.0, 0.0, 4.0), 0.05)
    }

    /// Whether a line keeps away from everything, as the board check asks it.
    fn keeps(walls: &[(Outline, f64)], from: Point, to: Point) -> bool {
        let line = stadium(from, to, 0.0);
        let mut gaps = walls
            .iter()
            .map(|(outline, reach)| filled_separation(&line, outline).distance - reach);
        gaps.all(|room| room > -1e-6)
    }

    fn walls(all: &[(Outline, f64)]) -> Walls<'_> {
        let all = all.iter();
        all.map(|(outline, reach)| Wall::around(outline, *reach))
            .collect()
    }

    /// From the middle to the border of the grid, as points.
    fn way(all: &[(Outline, f64)]) -> Option<Vec<Point>> {
        let grid = grid();
        let walls = walls(all);
        let mut floor = Floor::new(grid, &walls);
        let pad = rectangle(at(0.0, 0.0), 0.3, 0.3);
        let from = Ends::on(&grid, [&pad]);
        let far = (0..grid.len()).filter(|&cell| {
            let point = grid.point(cell);
            point.x.abs().max(point.y.abs()) > 1.9
        });
        let to = Ends::on(&grid, []).and(far);
        let fits = |from: Point, to: Point| keeps(all, from, to);
        let found = floor.reaches(&from, &to);
        assert!(
            found || floor.squeeze(&walls, &from, &to, &fits) == floor.reaches(&from, &to),
            "what is squeezed through is a way"
        );
        let walk = floor.walk(&from, None);
        let path = floor.path(&walk, floor.end(&walk, &to)?.1);
        for path in [path.clone(), straightened(&path, &fits)] {
            for pair in path.windows(2) {
                assert!(keeps(all, pair[0], pair[1]), "{pair:?} of {path:?}");
            }
        }
        Some(path)
    }

    /// Four round posts around the middle and walls between them, with one
    /// opening to the right that is `room` wider than the pen.
    fn cage(room: f64, shift: f64) -> Vec<(Outline, f64)> {
        let reach = 0.17;
        let post = |x: f64, y: f64| {
            (
                Outline::Circle {
                    center: at(x, y),
                    radius: 0.2,
                },
                reach,
            )
        };
        let half = 0.2 + reach + room / 2.0;
        let (x, up, down) = (0.6 + shift / 3.0, shift - half, shift + half);
        let line = |from: Point, to: Point| (stadium(from, to, 0.1), reach);
        vec![
            post(x, up),
            post(x, down),
            line(at(x, up), at(-0.8, up - 0.3)),
            line(at(x, down), at(-0.8, down + 0.3)),
            line(at(-0.8, up - 0.3), at(-0.8, down + 0.3)),
        ]
    }

    #[test]
    fn a_way_is_found_down_to_no_room_to_spare() {
        for shift in [0.0, 0.013, -0.0217, 0.03] {
            for (room, open) in [
                (0.2, true),
                (0.02, true),
                (0.001, true),
                (0.0, true),
                (-0.0001, false),
                (-0.02, false),
                (-0.2, false),
            ] {
                assert_eq!(way(&cage(room, shift)).is_some(), open, "{room} {shift}");
            }
        }
    }

    #[test]
    fn a_long_way_without_room_to_spare_is_followed_from_the_pad() {
        // Beside a pad as wide as the pen, at any place on the grid.
        for shift in [0.0, 0.0171] {
            let (reach, gap) = (0.25, 0.35);
            let bar = |y: f64| (rectangle(at(0.4, y), 1.5, 0.2), reach);
            let mut all = vec![bar(shift - gap), bar(shift + gap)];
            all.push((rectangle(at(-0.65, 0.0), 0.2, 1.5), reach));
            let path = way(&all).expect("there is a way");
            assert!((path[0].y - shift).abs() < 1e-6, "{path:?}");
            all[1].1 += 0.001;
            assert_eq!(way(&all), None);
        }
    }

    #[test]
    fn a_pinch_says_what_is_missing_between_two_walls() {
        for (room, shift) in [(-0.06, 0.013), (-0.2, 0.0), (0.02, 0.01)] {
            let all = cage(room, shift);
            let near = at(0.63, shift + 0.02);
            let pinch = walls(&all).pinch(near, 0.2).unwrap();
            assert!((pinch.missing + room / 2.0).abs() < 1e-6, "{pinch:?}");
            assert!((pinch.at.y - shift).abs() < 1e-6, "{pinch:?}");
            assert!((pinch.at.x - 0.6 - shift / 3.0).abs() < 1e-4, "{pinch:?}");
        }
    }

    #[test]
    fn a_place_between_four_posts_is_settled_on() {
        let post = |x: f64, y: f64| {
            (
                Outline::Circle {
                    center: at(x, y),
                    radius: 0.1,
                },
                0.5f64.hypot(0.5) - 0.1,
            )
        };
        let mut all = vec![
            post(0.51, 0.52),
            post(0.51, -0.48),
            post(-0.49, 0.52),
            post(-0.49, -0.48),
        ];
        let found = walls(&all).settle(at(0.03, 0.0), 0.2).unwrap();
        assert!(distance(found, at(0.01, 0.02)) < 1e-6, "{found:?}");
        all[0].1 += 0.001;
        assert_eq!(walls(&all).settle(at(0.03, 0.0), 0.2), None);
    }

    #[test]
    fn the_least_bad_way_goes_where_least_is_missing() {
        // A ring with a thin place on the right, all of it closed.
        let ring = [
            ((-0.8, -0.8), (0.8, -0.8), 0.4),
            ((0.8, 0.8), (-0.8, 0.8), 0.4),
            ((-0.8, 0.8), (-0.8, -0.8), 0.4),
            ((0.8, -0.8), (0.8, 0.8), 0.12),
        ];
        let all: Vec<(Outline, f64)> = ring
            .iter()
            .map(|(from, to, width)| (stadium(at(from.0, from.1), at(to.0, to.1), *width), 0.17))
            .collect();
        let (grid, walls) = (grid(), walls(&all));
        let missing = walls.missing(&grid);
        let start = grid.cell(at(0.0, 0.0)).unwrap();
        let spread = Spread::over(&grid, &missing, &[start]);
        let end = grid.cell(at(-1.9, 1.9)).unwrap();
        let place = grid.point(spread.tightest(end));
        assert!((place.x - 0.8).abs() < 1e-9, "{place:?}");
        assert!((0.23..0.235).contains(&spread.worst[end]));
    }

    #[test]
    fn what_is_missing_on_the_grid_is_what_each_wall_says() {
        let border = rectangle(at(0.1, 0.0), 3.4, 3.0);
        let pad = rectangle(at(0.4, 0.3), 0.7, 0.4);
        let line = stadium(at(-1.0, -0.9), at(0.8, -0.2), 0.2);
        let grid = grid();
        let walls = |reach: &dyn Fn(f64) -> f64| -> Walls {
            let walls = [
                Wall::border(&border, reach(0.3)),
                Wall::around(&pad, reach(0.21)),
                Wall::around(&line, reach(0.4)),
            ];
            walls.into_iter().collect()
        };
        let missing = walls(&|reach| reach).missing(&grid);
        // With room for a step to the next cell.
        let wider = walls(&|reach| strict(&grid, reach));
        for (cell, missing) in missing.iter().enumerate() {
            let worst = wider.worst(grid.point(cell)).map_or(0.0, |worst| worst.0);
            assert!((worst.max(0.0) - f64::from(*missing)).abs() < 1e-5);
        }
    }
}
