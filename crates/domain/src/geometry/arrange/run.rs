//! The annealing itself.

use super::super::window_gap;
use super::{Body, Dice, Gap, Layout, Plan, Point, Spot, Term, Window};

/// How a run goes on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cooling {
    /// A layout that is dearer by this much is often taken at first, and in
    /// the end.
    pub hot: f64,
    pub cold: f64,
    pub moves: usize,
    pub seed: u64,
}

/// The best layout of a run.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub spots: Vec<Spot>,
    /// How deep pieces are in each other and in what does not move, in all.
    /// Nothing in a layout that is legal.
    pub depth: i64,
    pub price: f64,
    pub tried: usize,
}

impl Found {
    /// Whether it is better than another one: legal first, then cheap.
    pub fn beats(&self, other: &Self) -> bool {
        let depth = self.depth.cmp(&other.depth);
        depth.then(self.price.total_cmp(&other.price)).is_lt()
    }
}

/// So many moves with the same temperature.
const TOGETHER: usize = 512;
/// The price of a millimetre of overlap at the start, and what is added until
/// the end. Pieces go through each other while it is hot.
const DEPTH: f64 = 8.0;
const MORE_DEPTH: f64 = 600.0;
/// Depth is counted in millionths of a millimetre, so that sums are exact.
const UNIT: f64 = 1e6;
/// An overlap costs this much more than it is deep.
const TOUCHES: f64 = 0.05;
/// After this share of the moves, a clash that is still there gets so much
/// dearer each `AGAIN` blocks, up to `MOST`, and cheaper again when it is gone.
const PATIENCE: f64 = 0.3;
const AGAIN: usize = 8;
const DEARER: f64 = 1.1;
const MOST: f64 = 100.0;
/// So many of the short moves should be taken. When it is fewer they become
/// shorter.
const TAKEN: f64 = 0.44;
/// Less than this is rounding, not a better layout.
const LESS: f64 = 1e-9;
/// A hint is taken by about this much, in millimetres.
const NEAR: f64 = 1.5;

/// Move the pieces from some spots on until it is cold, or until `go_on` says
/// no.
pub fn run(plan: &Plan, from: Vec<Spot>, cooling: Cooling, go_on: &dyn Fn() -> bool) -> Found {
    let mut run = Run::new(plan, from, cooling.seed);
    let blocks = cooling.moves.div_ceil(TOGETHER).max(1);
    for block in 0..blocks {
        if !go_on() {
            break;
        }
        let share = block as f64 / blocks as f64;
        run.heat = cooling.hot * (cooling.cold / cooling.hot).powf(share);
        run.weight = (DEPTH + MORE_DEPTH * share.powi(3)) / UNIT;
        if share > PATIENCE && block % AGAIN == 0 {
            run.weigh_clashes();
        }
        run.block();
    }
    run.best.tried = run.tried;
    run.best
}

struct Run<'a> {
    plan: &'a Plan<'a>,
    layout: Layout<'a>,
    terms: Vec<Box<dyn Term>>,
    dice: Dice,
    /// Around each piece as it lies, and its layers.
    around: Vec<(Window, u64)>,
    /// The same for each pose at zero.
    poses: Vec<Vec<(Window, u64)>>,
    /// Bodies farther apart than this have nothing to do with each other.
    reach: f64,
    /// How much dearer the clash of two pieces became, by [`Self::pair`]. A
    /// piece with itself stands for what does not move.
    dearer: Vec<f64>,
    /// How deep each piece is in what does not move.
    aground: Vec<i64>,
    depth: i64,
    price: f64,
    heat: f64,
    weight: f64,
    /// How far a short move goes.
    stride: f64,
    longest: f64,
    tried: usize,
    best: Found,
}

/// How deep pieces are in each other, and the price of that.
#[derive(Debug, Clone, Copy, Default)]
struct Clash {
    depth: i64,
    price: f64,
}

impl std::ops::Add for Clash {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            depth: self.depth + other.depth,
            price: self.price + other.price,
        }
    }
}

/// What became of the short moves of a block.
#[derive(Default)]
struct Strides {
    made: usize,
    taken: usize,
}

impl<'a> Run<'a> {
    fn new(plan: &'a Plan<'a>, spots: Vec<Spot>, seed: u64) -> Self {
        let layout = Layout {
            pieces: plan.pieces,
            spots,
        };
        let mut terms: Vec<Box<dyn Term>> = plan.terms.iter().map(|term| term.twin()).collect();
        let price = terms.iter_mut().map(|term| term.price(&layout)).sum();
        let poses = plan.pieces.iter().map(|piece| {
            let poses = piece.poses.iter();
            poses.map(|pose| hull(&pose.bodies)).collect()
        });
        let rooms = plan.pieces.iter().map(|piece| piece.room.window);
        let longest = rooms.map(|room| room.longer_side()).fold(0.0, f64::max);
        let mut run = Self {
            plan,
            terms,
            dice: Dice::new(seed),
            around: Vec::new(),
            poses: poses.collect(),
            reach: plan.gaps.widest(),
            aground: Vec::new(),
            dearer: vec![1.0; plan.pieces.len().pow(2)],
            depth: 0,
            price,
            heat: 0.0,
            weight: 0.0,
            stride: longest / 4.0,
            longest,
            tried: 0,
            best: Found {
                spots: layout.spots.clone(),
                depth: 0,
                price,
                tried: 0,
            },
            layout,
        };
        let pieces = 0..plan.pieces.len();
        run.around = pieces.clone().map(|piece| run.placed(piece)).collect();
        run.aground = pieces.clone().map(|piece| run.ground(piece)).collect();
        let crowds: i64 = pieces
            .clone()
            .map(|piece| run.crowd(piece, None).depth)
            .sum();
        run.depth = crowds / 2 + run.aground.iter().sum::<i64>();
        run.best.depth = run.depth;
        run
    }

    fn block(&mut self) {
        let mut strides = Strides::default();
        for _ in 0..TOGETHER {
            self.step(&mut strides);
        }
        if strides.made > 0 {
            let taken = strides.taken as f64 / strides.made as f64;
            let stride = self.stride * (1.0 - TAKEN + taken);
            self.stride = stride.clamp(1.5 * self.plan.step, self.longest);
        }
    }

    fn step(&mut self, strides: &mut Strides) {
        self.tried += 1;
        let piece = self.dice.of(self.layout.spots.len());
        // Of a hundred moves.
        let kind = self.dice.of(100);
        let to = match kind {
            0..=49 => Some(self.near(piece, self.layout.spots[piece].at, self.stride)),
            50..=64 => self.hinted(piece),
            65..=69 => Some(self.anywhere(piece)),
            70..=81 => Some(self.turned(piece)),
            82..=85 => Some(self.layout.pieces[piece].start),
            _ => {
                let other = self.dice.of(self.layout.spots.len());
                if let Some((one, two)) = self.swapped(piece, other) {
                    self.go(&[(piece, one), (other, two)]);
                }
                return;
            }
        };
        let room = &self.layout.pieces[piece].room;
        let to = to.filter(|to| *to != self.layout.spots[piece] && room.holds(*to));
        let Some(to) = to else { return };
        let taken = self.go(&[(piece, to)]);
        if kind < 50 {
            strides.made += 1;
            strides.taken += usize::from(taken);
        }
    }

    fn near(&mut self, piece: usize, at: Point, stride: f64) -> Spot {
        let x = at.x + stride * self.dice.around();
        let y = at.y + stride * self.dice.around();
        self.on_step(x, y, self.layout.spots[piece].pose)
    }

    fn on_step(&self, x: f64, y: f64, pose: usize) -> Spot {
        let step = self.plan.step;
        let round = |value: f64| (value / step).round() * step;
        let at = Point::new(round(x), round(y));
        Spot { at, pose }
    }

    /// Where one of the terms would rather have it.
    fn hinted(&mut self, piece: usize) -> Option<Spot> {
        let term = self.dice.of(self.terms.len().max(1));
        let hint = self.terms.get(term)?;
        let at = hint.hint(&self.layout, piece, &mut self.dice)?;
        Some(self.near(piece, at, NEAR))
    }

    fn anywhere(&mut self, piece: usize) -> Spot {
        let room = self.layout.pieces[piece].room.window;
        let x = room.x_min + room.width() * self.dice.share();
        let y = room.y_min + room.height() * self.dice.share();
        let pose = self.dice.of(self.layout.pieces[piece].poses.len());
        self.on_step(x, y, pose)
    }

    fn turned(&mut self, piece: usize) -> Spot {
        let pose = self.dice.of(self.layout.pieces[piece].poses.len());
        let at = self.layout.spots[piece].at;
        Spot { at, pose }
    }

    /// Two pieces in each other's place, each in a pose of its own there.
    fn swapped(&mut self, one: usize, other: usize) -> Option<(Spot, Spot)> {
        if one == other {
            return None;
        }
        let (here, there) = (self.layout.spots[one], self.layout.spots[other]);
        let to = self.instead(one, other, there.at)?;
        Some((to, self.instead(other, one, here.at)?))
    }

    fn instead(&mut self, piece: usize, of: usize, at: Point) -> Option<Spot> {
        let own = self.layout.spots[piece].pose;
        let back = self.layout.pose(of).back;
        let poses = &self.layout.pieces[piece].poses;
        let pose = match poses[own].back == back {
            true => own,
            false => {
                let first = self.dice.of(poses.len());
                let mut all = (0..poses.len()).map(|nth| (first + nth) % poses.len());
                all.find(|&pose| poses[pose].back == back)?
            }
        };
        let spot = Spot { at, pose };
        let room = &self.layout.pieces[piece].room;
        room.holds(spot).then_some(spot)
    }

    /// Put some pieces elsewhere, or not. Whether it was done.
    fn go(&mut self, to: &[(usize, Spot)]) -> bool {
        // Drawn first, so that what is too dear already is not measured on.
        let most = -self.heat * self.dice.share().max(f64::MIN_POSITIVE).ln();
        let both = to.get(1).map(|own| own.0);
        let moved = [to[0].0, both.unwrap_or(to[0].0)];
        let moved = &moved[..to.len()];
        let before = moved.iter().map(|&own| (own, self.layout.spots[own]));
        let before: Vec<(usize, Spot)> = before.collect();
        let crowd = |run: &Self| -> Clash {
            let first = run.crowd(moved[0], None);
            both.map_or(first, |other| first + run.crowd(other, Some(moved[0])))
        };
        let aground = moved
            .iter()
            .map(|&own| self.clash(self.aground[own], own, own));
        let clashes = aground.fold(crowd(self), |all, own| all + own);
        self.put(to);
        let now = crowd(self);
        let mut deeper = Clash {
            depth: now.depth - clashes.depth,
            price: now.price - clashes.price,
        };
        let mut dearer = 0.0;
        for term in &mut self.terms {
            dearer += term.change(&self.layout, moved);
        }
        let mut now = [0; 2];
        let mut fits = dearer + self.weight * deeper.price <= most;
        for (nth, &piece) in moved.iter().enumerate() {
            if fits {
                now[nth] = self.ground(piece);
                deeper = deeper + self.clash(now[nth], piece, piece);
                fits = dearer + self.weight * deeper.price <= most;
            }
        }
        if !fits {
            self.terms.iter_mut().for_each(|term| term.undo());
            self.put(&before);
            return false;
        }
        for (nth, &piece) in moved.iter().enumerate() {
            self.aground[piece] = now[nth];
        }
        self.depth += deeper.depth;
        self.price += dearer;
        let deeper = self.depth.cmp(&self.best.depth);
        if deeper
            .then(self.price.total_cmp(&(self.best.price - LESS)))
            .is_lt()
        {
            self.best.spots.clone_from(&self.layout.spots);
            (self.best.depth, self.best.price) = (self.depth, self.price);
        }
        true
    }

    fn put(&mut self, to: &[(usize, Spot)]) {
        for &(piece, spot) in to {
            self.layout.spots[piece] = spot;
            self.around[piece] = self.placed(piece);
        }
    }

    fn placed(&self, piece: usize) -> (Window, u64) {
        let spot = self.layout.spots[piece];
        let (window, layers) = self.poses[piece][spot.pose];
        (window.shifted(spot.at), layers)
    }

    fn ground(&self, piece: usize) -> i64 {
        let spot = self.layout.spots[piece];
        units(self.plan.ground.depth(piece, spot))
    }

    /// How deep a piece is in the others, one of them left out.
    fn crowd(&self, piece: usize, without: Option<usize>) -> Clash {
        let others = (0..self.around.len()).filter(|&own| own != piece && Some(own) != without);
        let near = others.filter(|&other| self.are_near(piece, other));
        let clashes = near.map(|other| self.clash(self.between(piece, other), piece, other));
        clashes.fold(Clash::default(), |all, own| all + own)
    }

    fn clash(&self, depth: i64, one: usize, other: usize) -> Clash {
        Clash {
            depth,
            price: depth as f64 * self.dearer[self.pair(one, other)],
        }
    }

    /// What two pieces cannot agree on gets dearer with time, for them alone,
    /// so that others make room.
    fn weigh_clashes(&mut self) {
        for one in 0..self.layout.spots.len() {
            for other in 0..=one {
                let clashes = match one == other {
                    true => self.aground[one] > 0,
                    false => self.are_near(one, other) && self.between(one, other) > 0,
                };
                let pair = self.pair(one, other);
                let change = if clashes { DEARER } else { 1.0 / DEARER };
                self.dearer[pair] = (self.dearer[pair] * change).clamp(1.0, MOST);
            }
        }
    }

    fn pair(&self, one: usize, other: usize) -> usize {
        one.max(other) * self.layout.spots.len() + one.min(other)
    }

    /// False only where two pieces have nothing to do with each other.
    fn are_near(&self, one: usize, other: usize) -> bool {
        let ((window, layers), (around, on)) = (self.around[one], self.around[other]);
        on & layers != 0 && apart(window, around) < self.reach
    }

    /// How deep two pieces are in each other.
    fn between(&self, one: usize, other: usize) -> i64 {
        let (from, to) = (self.layout.spots[one].at, self.layout.spots[other].at);
        // Everything measured from the first of the two.
        let to = Point::new(to.x - from.x, to.y - from.y);
        let mut depth = 0;
        for body in &self.layout.pose(one).bodies {
            for beside in &self.layout.pose(other).bodies {
                if body.layers & beside.layers != 0 {
                    let gap = self.plan.gaps.between(body.kind, beside.kind);
                    depth += units(missing(gap, body, beside, to));
                }
            }
        }
        depth
    }
}

/// How much two bodies are too close, the second one seen from the first.
fn missing(gap: Gap, body: &Body, beside: &Body, at: Point) -> f64 {
    let short = gap.windows - apart(body.window, beside.window.shifted(at));
    if short <= 0.0 {
        return 0.0;
    }
    if body.boxes.is_empty() && beside.boxes.is_empty() {
        return short + TOUCHES;
    }
    let mut most: f64 = 0.0;
    for one in boxes(body) {
        for other in boxes(beside) {
            most = most.max(gap.boxes - apart(*one, other.shifted(at)));
        }
    }
    match most > 0.0 {
        true => most.min(short) + TOUCHES,
        false => 0.0,
    }
}

fn boxes(body: &Body) -> &[Window] {
    match body.boxes.as_slice() {
        [] => std::slice::from_ref(&body.window),
        boxes => boxes,
    }
}

/// The gap between two windows, or else how far one of them has to move until
/// they touch, as a number below zero.
pub fn apart(a: Window, b: Window) -> f64 {
    let dx = (b.x_min - a.x_max).max(a.x_min - b.x_max);
    let dy = (b.y_min - a.y_max).max(a.y_min - b.y_max);
    match dx > 0.0 && dy > 0.0 {
        true => window_gap(a, b),
        false => dx.max(dy),
    }
}

fn units(mm: f64) -> i64 {
    (mm * UNIT).round() as i64
}

/// Around some bodies, and every layer that one of them is on.
fn hull(bodies: &[Body]) -> (Window, u64) {
    let layers = bodies.iter().fold(0, |all, body| all | body.layers);
    let windows = bodies.iter().map(|body| body.window);
    let around = windows.reduce(|one, other| Window {
        x_min: one.x_min.min(other.x_min),
        x_max: one.x_max.max(other.x_max),
        y_min: one.y_min.min(other.y_min),
        y_max: one.y_max.max(other.y_max),
    });
    (around.unwrap_or(Window::square(0.0, 0.0, 0.0)), layers)
}

#[cfg(test)]
mod tests {
    use super::super::tests::tile;
    use super::super::{Connections, Gaps, Ground, Link, Piece, Stay, Sum};
    use super::*;

    /// Nothing may be left of a line.
    struct Wall(f64);

    impl Ground for Wall {
        fn depth(&self, _piece: usize, spot: Spot) -> f64 {
            (self.0 + 0.5 - spot.at.x).max(0.0)
        }
    }

    const COOLING: Cooling = Cooling {
        hot: 2.0,
        cold: 0.02,
        moves: 20_000,
        seed: 1,
    };

    /// Each piece is connected with the next one.
    fn arranged(pieces: &[Piece], wall: f64, go_on: bool) -> Found {
        let links = (1..pieces.len()).map(|piece| Link {
            weight: 1.0,
            pins: vec![(piece - 1, 0), (piece, 0)],
            still: Vec::new(),
        });
        let links = Connections::new(links.collect(), pieces.len());
        let stay = Stay::new(vec![0.01; pieces.len()]);
        // A tenth of a millimetre between two of them.
        let gap = Gap {
            windows: 0.1,
            boxes: 0.1,
        };
        let plan = Plan {
            pieces,
            gaps: &Gaps::new(1, |_, _| gap),
            ground: &Wall(wall),
            terms: &[Box::new(Sum::new(links)), Box::new(Sum::new(stay))],
            step: 0.05,
        };
        let from = pieces.iter().map(|piece| piece.start).collect();
        run(&plan, from, COOLING, &|| go_on)
    }

    fn are_apart(found: &Found) -> bool {
        let spots = found.spots.iter().enumerate();
        let mut pairs =
            spots.flat_map(|(nth, one)| found.spots[..nth].iter().map(move |two| (one, two)));
        pairs.all(|(one, two)| {
            let (x, y) = ((one.at.x - two.at.x).abs(), (one.at.y - two.at.y).abs());
            x.max(y) >= 1.1 - 1e-6 || x.hypot(y) >= 1.1
        })
    }

    #[test]
    fn connected_pieces_come_together_and_stay_apart_by_their_gap() {
        let pieces = [tile(-15.0, 0.0), tile(0.0, 9.0), tile(12.0, -7.0)];
        let found = arranged(&pieces, -20.0, true);
        assert_eq!(found.depth, 0);
        assert!(are_apart(&found), "{found:?}");
        // Two links of 1.1 mm, and what the way there costs.
        assert!(found.price < 2.2 + 1.2, "{found:?}");
        assert_eq!(found.tried, COOLING.moves.div_ceil(TOGETHER) * TOGETHER);
    }

    #[test]
    fn the_same_plan_gives_the_same_layout() {
        let pieces = [tile(-15.0, 0.0), tile(0.0, 9.0), tile(12.0, -7.0)];
        assert_eq!(arranged(&pieces, 0.0, true), arranged(&pieces, 0.0, true));
    }

    #[test]
    fn pieces_that_lie_on_each_other_and_in_the_ground_get_out() {
        let pieces: Vec<Piece> = (0..12)
            .map(|nth| tile(-0.1 * f64::from(nth), 0.0))
            .collect();
        let found = arranged(&pieces, 1.0, true);
        assert_eq!(found.depth, 0, "{found:?}");
        assert!(are_apart(&found), "{found:?}");
        assert!(found.spots.iter().all(|spot| spot.at.x >= 1.5 - 1e-6));
    }

    #[test]
    fn a_piece_stays_in_its_room_and_a_lone_one_at_its_place() {
        let mut held = tile(5.0, 5.0);
        held.room.around = Some((held.start.at, 1.0));
        let pieces = [tile(-10.0, 0.0), held, tile(-10.0, 3.0)];
        let found = arranged(&pieces, -20.0, true);
        assert!(pieces[1].room.holds(found.spots[1]), "{found:?}");
        let alone = arranged(&pieces[..1], -20.0, true);
        assert_eq!((alone.spots[0], alone.price), (pieces[0].start, 0.0));
    }

    #[test]
    fn without_time_everything_is_where_it_was() {
        let pieces = [tile(-15.0, 0.0), tile(0.0, 9.0)];
        let found = arranged(&pieces, -20.0, false);
        assert_eq!((found.spots[1], found.tried), (pieces[1].start, 0));
    }

    #[test]
    fn boxes_count_where_windows_overlap() {
        let gap = Gap {
            windows: 0.0,
            boxes: 0.0,
        };
        let mut angle = tile(0.0, 0.0).poses[0].bodies[0].clone();
        // The upper left quarter of the window is free.
        angle.boxes = vec![
            Window {
                x_max: 0.5,
                x_min: 0.0,
                ..angle.window
            },
            Window {
                y_min: 0.0,
                ..angle.window
            },
        ];
        let small = Body {
            window: Window::square(0.0, 0.0, 0.4),
            boxes: Vec::new(),
            ..angle
        };
        let deep = |x, y| missing(gap, &angle, &small, Point::new(x, y));
        assert_eq!(deep(-0.3, -0.3), 0.0);
        assert!((deep(-0.1, -0.3) - 0.1 - TOUCHES).abs() < 1e-9);
        assert!(deep(0.3, 0.3) > 0.2);
    }
}
