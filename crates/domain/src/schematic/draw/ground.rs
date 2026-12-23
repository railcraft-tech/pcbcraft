//! Where a wire can go on a page, and the search for the way.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use super::super::drawn::Look;
use super::super::place::{Area, Spot, Way, GRID};
use super::super::rules::{between, FlawKind, Tie, LINE_GAP, WIDE_GAP};

/// The ways out of a point that are taken: by a wire, or by the pin that ends
/// there. In the order of [`Way::ALL`].
pub(super) type Arms = [bool; 4];

/// With a fourth line a point looks like two wires that cross.
const MOST_ARMS: usize = 3;

pub(super) fn count(arms: Arms) -> usize {
    arms.into_iter().filter(|arm| *arm).count()
}

/// What each part of a way costs. The unit is half a step.
pub(super) const STEP: u32 = 2;
pub(super) const BEND: u32 = 6;
pub(super) const BRANCH: u32 = 4;
pub(super) const SIDEWAYS: u32 = 2;

/// The points of a part of the page that wires can go through, one step of
/// the grid apart.
pub(super) struct Ground {
    first: Spot,
    columns: i64,
    rows: i64,
    /// Whether something is in the way of the step to the right of a point,
    /// and of the one down from it.
    blocked: [Vec<bool>; 2],
}

/// The step that the row of a list in [`Ground::blocked`] stands for.
const STEPS: [Way; 2] = [Way::Right, Way::Down];

impl Ground {
    /// Free ground. Its points are whole steps away from `origin`.
    pub fn new(area: Area, origin: Spot) -> Self {
        let before = |value: i64, origin: i64| (value - origin).div_euclid(GRID) * GRID + origin;
        let first = Spot::new(before(area.min.x, origin.x), before(area.min.y, origin.y));
        let columns = (area.max.x - first.x) / GRID + 1;
        let rows = (area.max.y - first.y) / GRID + 1;
        let free = vec![false; (columns * rows) as usize];
        Self {
            first,
            columns,
            rows,
            blocked: [free.clone(), free],
        }
    }

    fn index(&self, spot: Spot) -> Option<usize> {
        let way = spot - self.first;
        let (column, row) = (way.x.div_euclid(GRID), way.y.div_euclid(GRID));
        let is_point = way.x.rem_euclid(GRID) == 0 && way.y.rem_euclid(GRID) == 0;
        let is_inside = (0..self.columns).contains(&column) && (0..self.rows).contains(&row);
        (is_point && is_inside).then_some((row * self.columns + column) as usize)
    }

    /// A list with a value for each point.
    pub fn spread<T: Clone + Default>(&self, values: impl Iterator<Item = (Spot, T)>) -> Vec<T> {
        let mut list = vec![T::default(); self.blocked[0].len()];
        for (spot, value) in values {
            if let Some(index) = self.index(spot) {
                list[index] = value;
            }
        }
        list
    }

    fn spot(&self, index: usize) -> Spot {
        let index = index as i64;
        self.first + Spot::new(index % self.columns, index / self.columns).times(GRID)
    }

    /// Keeps wires away from something that is drawn. `tie` says for a step how it
    /// belongs to the thing.
    pub fn block(&mut self, look: &Look, area: Area, tie: impl Fn(Area) -> Tie) {
        self.check(look, area, |step| {
            between(&Look::Line, step, look, area, tie(step)).is_some()
        });
    }

    /// Wires of the same net may be touched where the way starts and ends. Beside
    /// them there has to be room.
    pub fn block_beside(&mut self, wire: Area) {
        self.check(&Look::Line, wire, |step| {
            let flaw = between(&Look::Line, step, &Look::Line, wire, Tie::None);
            flaw.is_some_and(|flaw| flaw.kind == FlawKind::Near)
        });
    }

    /// Goes through the steps that can be too near to something.
    fn check(&mut self, look: &Look, area: Area, is_blocked: impl Fn(Area) -> bool) {
        let reach = if *look == Look::Line {
            WIDE_GAP
        } else {
            LINE_GAP
        };
        // A step reaches from its point to the next one.
        let near = area.grown(reach);
        let first = near.min - self.first - Spot::new(GRID, GRID);
        let last = near.max - self.first;
        let range = |first: i64, last: i64, count: i64| {
            first.div_euclid(GRID).max(0)..=last.div_euclid(GRID).min(count - 1)
        };
        for row in range(first.y, last.y, self.rows) {
            for column in range(first.x, last.x, self.columns) {
                let index = (row * self.columns + column) as usize;
                let from = self.first + Spot::new(column, row).times(GRID);
                for (axis, way) in STEPS.into_iter().enumerate() {
                    let step = Area::between(from, from + way.step().times(GRID));
                    if !self.blocked[axis][index] && is_blocked(step) {
                        self.blocked[axis][index] = true;
                    }
                }
            }
        }
    }

    fn is_free(&self, from: usize, way: Way) -> Option<usize> {
        let spot = self.spot(from) + way.step().times(GRID);
        let to = self.index(spot)?;
        let (axis, index) = match way {
            Way::Right => (0, from),
            Way::Left => (0, to),
            Way::Down => (1, from),
            Way::Up => (1, to),
        };
        (!self.blocked[axis][index]).then_some(to)
    }
}

/// How long a way can get.
#[derive(Debug, Clone, Copy)]
pub(super) struct Most {
    pub steps: u32,
    pub bends: u32,
}

/// A place that a way has reached.
#[derive(Debug, Clone, Copy)]
pub(super) struct Here {
    pub spot: Spot,
    /// Its place in lists that go with the ground, see [`Ground::spread`].
    pub index: usize,
    /// The direction of the last step. None at the start.
    pub way: Option<Way>,
    pub steps: u32,
    /// What was there before, at the start.
    pub arms: Arms,
}

/// What can be done at a place.
pub(super) enum Reach {
    /// Only go on.
    Nothing,
    /// End here at a cost, or go on.
    End(u32),
    /// End here at a cost. Going on is not possible.
    Stop(Option<u32>),
}

/// The corners of the cheapest way, with its two ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Path {
    pub spots: Vec<Spot>,
    pub cost: u32,
}

/// The search for the cheapest way from one of some points.
pub(super) struct Search<'a> {
    pub ground: &'a Ground,
    pub starts: &'a HashMap<Spot, Arms>,
    pub most: Most,
    /// The way ends somewhere in this area.
    pub toward: Option<Area>,
}

/// What is known of a point, a direction, and a number of bends.
#[derive(Clone, Copy)]
struct State {
    cost: u32,
    steps: u32,
    /// The state before it, or the point where the way started.
    before: Before,
}

#[derive(Clone, Copy)]
enum Before {
    Start(usize),
    State(usize),
}

const UNKNOWN: State = State {
    cost: u32::MAX,
    steps: 0,
    before: Before::Start(0),
};

impl Search<'_> {
    /// `reach` says where the way can end. It can ask for the corners of the
    /// way so far.
    pub fn run(
        &self,
        mut reach: impl FnMut(&Here, &dyn Fn() -> Vec<Spot>) -> Reach,
    ) -> Option<Path> {
        let levels = self.most.bends as usize + 1;
        let mut states = vec![UNKNOWN; self.ground.blocked[0].len() * 4 * levels];
        // What the way costs at least, what it costs so far, and its state.
        let mut open: BinaryHeap<Reverse<(u32, u32, usize)>> = BinaryHeap::new();
        let mut best: Option<Path> = None;
        let mut offer = |cost: u32, spots: &dyn Fn() -> Vec<Spot>| {
            if best.as_ref().is_none_or(|best| cost < best.cost) {
                best = Some(Path {
                    spots: spots(),
                    cost,
                });
            }
            best.as_ref().map_or(u32::MAX, |best| best.cost)
        };
        let mut least = u32::MAX;
        let is_start = self
            .ground
            .spread(self.starts.keys().map(|spot| (*spot, true)));
        let mut starts: Vec<(&Spot, &Arms)> = self.starts.iter().collect();
        starts.sort();
        for (spot, arms) in starts {
            let Some(point) = self.ground.index(*spot) else {
                continue;
            };
            let here = Here {
                spot: *spot,
                index: point,
                way: None,
                steps: 0,
                arms: *arms,
            };
            let trail = || vec![*spot];
            if let Reach::End(cost) | Reach::Stop(Some(cost)) = reach(&here, &trail) {
                least = offer(cost, &trail);
            }
            if count(*arms) >= MOST_ARMS {
                continue;
            }
            // Straight on from a pin or from the end of a wire is best.
            let leaves = |way: Way| match count(*arms) {
                0 => 0,
                1 if arms[way.back() as usize] => 0,
                1 => SIDEWAYS,
                _ => BRANCH,
            };
            for way in Way::ALL.into_iter().filter(|way| !arms[*way as usize]) {
                let next = State {
                    cost: leaves(way) + STEP,
                    steps: 1,
                    before: Before::Start(point),
                };
                let to = self.ground.is_free(point, way).filter(|to| !is_start[*to]);
                open.extend(to.and_then(|to| self.enter(&mut states, to, way, 0, next)));
            }
        }
        while let Some(Reverse((at_least, cost, index))) = open.pop() {
            if at_least >= least {
                break;
            }
            let State { steps, .. } = states[index];
            if cost > states[index].cost {
                continue;
            }
            let (point, way) = (index / levels / 4, Way::ALL[index / levels % 4]);
            let bends = index % levels;
            let here = Here {
                spot: self.ground.spot(point),
                index: point,
                way: Some(way),
                steps,
                arms: [false; 4],
            };
            let trail = || self.trail(&states, index);
            let (end, goes_on) = match reach(&here, &trail) {
                Reach::Nothing => (None, true),
                Reach::End(cost) => (Some(cost), true),
                Reach::Stop(cost) => (cost, false),
            };
            if let Some(end) = end {
                least = offer(cost + end, &trail);
            }
            if !goes_on {
                continue;
            }
            for next in Way::ALL.into_iter().filter(|next| *next != way.back()) {
                let bends = bends + usize::from(next != way);
                let state = State {
                    cost: cost + STEP + if next == way { 0 } else { BEND },
                    steps: steps + 1,
                    before: Before::State(index),
                };
                let to = self.ground.is_free(point, next);
                let to = to.filter(|to| bends < levels && !is_start[*to]);
                open.extend(to.and_then(|to| self.enter(&mut states, to, next, bends, state)));
            }
        }
        best
    }

    /// Keeps a state when it is better than before and can still lead to an end.
    fn enter(
        &self,
        states: &mut [State],
        point: usize,
        way: Way,
        bends: usize,
        state: State,
    ) -> Option<Reverse<(u32, u32, usize)>> {
        let levels = self.most.bends as usize + 1;
        let index = (point * 4 + way as usize) * levels + bends;
        if state.cost >= states[index].cost {
            return None;
        }
        let rest = self.rest(self.ground.spot(point), way, levels - 1 - bends)?;
        if state.steps + rest > self.most.steps {
            return None;
        }
        states[index] = state;
        Some(Reverse((state.cost + rest * STEP, state.cost, index)))
    }

    /// How many steps there are to go at least. None when more bends would be
    /// needed than are left.
    fn rest(&self, spot: Spot, way: Way, bends: usize) -> Option<u32> {
        let Some(toward) = self.toward else {
            return Some(0);
        };
        // How far it is ahead and to the side. Negative when it is behind.
        let ahead = |min: i64, max: i64, at: i64, is_up: bool| {
            if is_up {
                (max - at, min - at)
            } else {
                (at - min, at - max)
            }
        };
        let (far, near) = match way {
            Way::Right | Way::Left => ahead(toward.min.x, toward.max.x, spot.x, way == Way::Right),
            Way::Down | Way::Up => ahead(toward.min.y, toward.max.y, spot.y, way == Way::Down),
        };
        let (min, max, at) = if way.is_horizontal() {
            (toward.min.y, toward.max.y, spot.y)
        } else {
            (toward.min.x, toward.max.x, spot.x)
        };
        let aside = (min - at).max(at - max).max(0);
        let needed = match (far >= 0, aside > 0) {
            (true, false) => 0,
            (true, true) => 1,
            (false, _) => 2,
        };
        let distance = near.max(-far).max(0) + aside;
        (needed <= bends).then_some((distance / GRID) as u32)
    }

    /// The corners of the way that led to a state, with its two ends.
    fn trail(&self, states: &[State], mut index: usize) -> Vec<Spot> {
        let states_per_point = 4 * (self.most.bends as usize + 1);
        let mut spots = Vec::new();
        loop {
            spots.push(self.ground.spot(index / states_per_point));
            match states[index].before {
                Before::State(before) => index = before,
                Before::Start(point) => {
                    spots.push(self.ground.spot(point));
                    break;
                }
            }
        }
        spots.reverse();
        corners(spots)
    }
}

/// Leaves out the points between two others on a line.
fn corners(spots: Vec<Spot>) -> Vec<Spot> {
    let mut found: Vec<Spot> = Vec::new();
    for spot in spots {
        if let [.., one, two] = found[..] {
            if (one.x == two.x && two.x == spot.x) || (one.y == two.y && two.y == spot.y) {
                found.pop();
            }
        }
        found.push(spot);
    }
    found
}
