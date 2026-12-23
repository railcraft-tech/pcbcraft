//! From a way over cells to tracks and vias that keep every rule.

use pcbcraft_domain::geometry::maze::{through, tighten, Leg, Way};
use pcbcraft_domain::geometry::{contains, distance, Change, Point, Shape, Source};

use super::super::check::{Measure, Placed};
use super::router::{axis, nearest, Router, BENDS_MM};

/// A track that ends so close to the middle of a pad, or of a track or via of
/// its net, ends there.
const SNAP_MM: f64 = 0.25;

/// Pieces that would break rules, with those rules.
pub(super) type Broken = Vec<(Change, Vec<Measure>)>;

/// Where a piece breaks a rule. For a via the layer is the one past the last.
#[derive(Debug, Clone, Copy)]
pub(super) struct Spot {
    pub layer: usize,
    pub at: Point,
}

impl Router {
    /// Put a way on the draft. When a piece of it breaks a rule after all,
    /// nothing is added, and the answer is the place.
    pub fn lay(
        &mut self,
        net: &str,
        way: &Way,
        legs: &[Leg],
        ends: (Point, Point),
    ) -> Result<(), Spot> {
        let mark = self.copper.draft.next;
        let first = self.copper.board().shapes.len();
        let laid = self.lay_pieces(net, way, legs, ends);
        if laid.is_err() {
            self.copper.draft.take_back(mark);
        } else {
            let new: Vec<Shape> = self.copper.board().shapes[first..].to_vec();
            self.counts(new, true);
        }
        laid
    }

    /// Where a way really begins and ends: in the middle of the pad, not at
    /// the point of the grid beside it. `copper` is that of its groups.
    pub fn ends_of(&self, way: &Way, copper: &[usize]) -> (Point, Point) {
        let first = *way.steps.first().expect("a way has a start");
        let last = *way.steps.last().expect("a way has an end");
        (self.anchor(first, copper), self.anchor(last, copper))
    }

    fn lay_pieces(
        &mut self,
        net: &str,
        way: &Way,
        legs: &[Leg],
        (start, end): (Point, Point),
    ) -> Result<(), Spot> {
        let grid = *self.copper.scene.grid();
        let first = way.steps[0].1;
        let last = way.steps[way.steps.len() - 1].1;
        let mut vias = Vec::new();
        for cell in way.vias() {
            let mut via = self.via(net, grid.point(cell));
            let mut at = grid.point(cell);
            for (step, anchor) in [(first, start), (last, end)] {
                let anchored = self.via(net, anchor);
                if step == cell && self.copper.broken_by(&anchored).is_empty() {
                    (via, at) = (anchored, anchor);
                }
            }
            self.add(via)?;
            vias.push((grid.point(cell), at));
        }
        let moved = |at: Point| {
            let ends = [(grid.point(first), start), (grid.point(last), end)];
            let mut known = vias.iter().chain(&ends);
            let own = known.find(|(from, _)| distance(*from, at) < 1e-9);
            own.map_or(at, |own| own.1)
        };
        for leg in legs {
            let points = self.drawn(net, leg, &moved);
            let track = self.track(net, leg, points);
            self.add(track)?;
        }
        Ok(())
    }

    /// The line that a leg becomes. Its ends moved a little, so the pieces
    /// there move along, or a short piece makes up for it.
    fn drawn(&self, net: &str, leg: &Leg, moved: &dyn Fn(Point) -> Point) -> Vec<Point> {
        let (from, to) = (leg.points[0], leg.points[leg.points.len() - 1]);
        let (from, to) = (moved(from), moved(to));
        let mut skewed = leg.points.clone();
        skewed.insert(0, from);
        skewed.push(to);
        skewed.dedup_by(|one, other| distance(*one, *other) < 1e-9);
        let scene = &self.copper.scene;
        let pen = scene.kit.pens[scene.tools[net].pens[leg.pen]];
        let layer = &scene.field.layers[leg.layer];
        // All that is tried stays within these corners.
        let around = self.copper.around(&skewed, pen.width);
        let (board, rules) = (self.copper.board(), &self.copper.draft.rules);
        let fits = |points: &[Point]| {
            let track = Placed::track(net, (points, layer, pen.width), pen.clearance);
            track.fits(board, &around, rules, scene.reach)
        };
        let ways = [through(&leg.points, from, to), Some(skewed)];
        let straight = ways.into_iter().flatten().find(|points| fits(points));
        match straight {
            Some(points) => tighten(points, BENDS_MM[0], &mut |new, old| {
                let dear = |line| self.in_dear(net, leg.layer, line);
                dear(new) <= dear(old) && fits(new)
            }),
            None => leg.points.clone(),
        }
    }

    /// In how many places a line goes where tracks are better not.
    fn in_dear(&self, net: &str, layer: usize, line: &[Point]) -> usize {
        let scene = &self.copper.scene;
        let (grid, walls) = (scene.grid(), &scene.field.dear[layer]);
        let owner = scene.nets.number(Some(net));
        let places = line.windows(2).flat_map(|pair| {
            let (from, to) = (pair[0], pair[1]);
            let steps = (distance(from, to) / grid.step).ceil().max(1.0) as usize;
            (0..steps).map(move |step| {
                let share = step as f64 / steps as f64;
                Point::new(
                    from.x + (to.x - from.x) * share,
                    from.y + (to.y - from.y) * share,
                )
            })
        });
        let cells = places.filter_map(|at| grid.cell(at));
        cells.filter(|&cell| !walls.is_open(cell, owner)).count()
    }

    fn track(&self, net: &str, leg: &Leg, points: Vec<Point>) -> Change {
        let scene = &self.copper.scene;
        Change::Track {
            net: net.into(),
            layer: scene.field.layers[leg.layer].clone(),
            width: scene.kit.pens[scene.tools[net].pens[leg.pen]].width,
            points,
        }
    }

    fn via(&self, net: &str, at: Point) -> Change {
        let drill = self.copper.scene.drill(net);
        Change::Via {
            net: net.into(),
            at,
            diameter: drill.diameter,
            drill: drill.drill,
        }
    }

    /// The middle of the pad or track that a cell is in, when the cell is the
    /// one beside it.
    fn anchor(&self, (layer, cell): (usize, usize), copper: &[usize]) -> Point {
        let scene = &self.copper.scene;
        let grid = scene.grid();
        let at = grid.point(cell);
        let Some((_, layer)) = scene.layers().nth(layer) else {
            return at;
        };
        let shapes = copper
            .iter()
            .map(|&index| &self.copper.board().shapes[index]);
        let shapes = shapes.filter(|shape| shape.layer == layer && shape.source != Source::Zone);
        let middles = shapes.map(|shape| (shape, nearest(at, axis(shape))));
        // That of an arc or of a bent pad may be beside it.
        let middles = middles.filter(|(shape, middle)| contains(&shape.occupied, *middle));
        let middles = middles.map(|own| own.1);
        middles
            .filter(|middle| distance(*middle, at) < SNAP_MM.max(grid.step))
            .min_by(|one, other| distance(*one, at).total_cmp(&distance(*other, at)))
            .unwrap_or(at)
    }

    /// Add a piece, or say where it breaks a rule.
    fn add(&mut self, piece: Change) -> Result<(), Spot> {
        if let Some(measure) = self.copper.broken_by(&piece).first() {
            return Err(self.spot(&piece, measure));
        }
        self.copper.draft.put(piece);
        Ok(())
    }

    /// The point of a piece that is nearest to where it breaks a rule.
    pub fn spot(&self, piece: &Change, measure: &Measure) -> Spot {
        let layers = &self.copper.scene.field.layers;
        match piece {
            Change::Track { points, layer, .. } => {
                let at = measure.at.unwrap_or(points[0]);
                let lines = points.windows(2);
                let lines = lines.map(|pair| nearest(at, (pair[0], pair[1])));
                let nearest =
                    lines.min_by(|one, other| distance(*one, at).total_cmp(&distance(*other, at)));
                Spot {
                    layer: layers
                        .iter()
                        .position(|own| own == layer)
                        .unwrap_or_default(),
                    at: nearest.unwrap_or(points[0]),
                }
            }
            Change::Via { at, .. } => Spot {
                layer: layers.len(),
                at: *at,
            },
            Change::Move { .. } | Change::Unroute { .. } => {
                unreachable!("only tracks and vias are laid")
            }
        }
    }

    /// The pieces that would break rules when they are laid just as the grid
    /// has them.
    pub fn broken(&self, net: &str, way: &Way, legs: &[Leg]) -> Broken {
        let grid = self.copper.scene.grid();
        let tracks = legs
            .iter()
            .map(|leg| self.track(net, leg, leg.points.clone()));
        let vias = way.vias().into_iter();
        let vias = vias.map(|cell| self.via(net, grid.point(cell)));
        let pieces = tracks.chain(vias).map(|piece| {
            let broken = self.copper.broken_by(&piece);
            (piece, broken)
        });
        pieces.filter(|(_, broken)| !broken.is_empty()).collect()
    }
}
