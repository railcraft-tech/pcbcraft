//! From a way over cells to tracks and vias that keep every rule.

use pcbcraft_domain::geometry::maze::{through, tighten, Leg, Way};
use pcbcraft_domain::geometry::{contains, distance, Change, Point, Shape, Source};

use super::super::check::{Measure, Placed};
use super::router::{axis, nearest, Router, BENDS_MM};

/// A track that ends so close to the middle of a pad, or of a track or via of
/// its net, ends there.
const SNAP_MM: f64 = 0.25;
/// This close to the end of a track it ends there, not beside it.
const END_MM: f64 = 0.1;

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
        let laid = laid.and_then(|()| match self.copper.neck_since(mark) {
            Some((piece, neck)) => Err(self.spot(piece, &neck)),
            None => Ok(()),
        });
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
    pub fn ends_of(&self, net: &str, way: &Way, copper: &[usize]) -> (Point, Point) {
        let first = *way.steps.first().expect("a way has a start");
        let last = *way.steps.last().expect("a way has an end");
        let vias = way.vias();
        let end = |step: (usize, usize)| {
            let covers = if vias.contains(&step.1) {
                self.copper.scene.drill(net).diameter / 2.0
            } else {
                END_MM
            };
            self.anchor(step, covers, copper)
        };
        (end(first), end(last))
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
        let layers = [way.steps[0].0, way.steps[way.steps.len() - 1].0];
        let mut vias = Vec::new();
        for cell in way.vias() {
            let mut via = self.via(net, grid.point(cell));
            let mut at = grid.point(cell);
            let ends = [(first, start), (last, end)].into_iter().zip(layers);
            let ends = ends.filter(|((step, _), _)| *step == cell);
            for ((_, anchor), _) in ends.clone() {
                let anchored = self.via(net, anchor);
                if self.copper.broken_by(&anchored).is_empty() {
                    (via, at) = (anchored, anchor);
                }
            }
            self.add(via)?;
            for ((_, anchor), layer) in ends {
                self.join_end(net, layer, anchor, at);
            }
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

    /// Leads a track that ends beside the middle of a via there, when something
    /// near keeps the via away from the end.
    pub(super) fn join_end(&mut self, net: &str, layer: usize, end: Point, middle: Point) {
        let scene = &self.copper.scene;
        let Some((_, name)) = scene.layers().nth(layer) else {
            return;
        };
        let is_end = |shape: &Shape| {
            let (from, to) = axis(shape);
            shape.source == Source::Track
                && shape.layer == name
                && shape.net.as_deref() == Some(net)
                && [from, to].iter().any(|own| distance(*own, end) < 1e-6)
        };
        if distance(end, middle) < 1e-6 || !self.copper.board().shapes.iter().any(is_end) {
            return;
        }
        let pens = scene.tools[net].pens.iter();
        let tracks = pens.map(|pen| Change::Track {
            net: net.into(),
            layer: name.to_string(),
            width: scene.kit.pens[*pen].width,
            points: vec![end, middle],
        });
        let track = tracks
            .into_iter()
            .find(|track| self.copper.broken_by(track).is_empty());
        if let Some(track) = track {
            self.copper.draft.put(track);
        }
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
                && !self.is_crowded(net, leg, points)
                && self.copper.forbidden_cut(net, layer, points).is_none()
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

    /// Whether a line comes closer to other nets than this run wants.
    fn is_crowded(&self, net: &str, leg: &Leg, points: &[Point]) -> bool {
        let scene = &self.copper.scene;
        if scene.kit.spacing.group(net).is_none() {
            return false;
        }
        let track = self.track(net, leg, points.to_vec());
        let width = scene.kit.pens[scene.tools[net].pens[leg.pen]].width;
        let around = self.copper.around(points, width);
        !self.copper.crowded(&track, &around).is_empty()
    }

    /// In how many places a line goes where tracks are better not.
    fn in_dear(&self, net: &str, layer: usize, line: &[Point]) -> usize {
        let scene = &self.copper.scene;
        let (grid, walls) = (scene.grid(), &scene.field.dear[layer]);
        let owner = scene.nets.number(Some(net));
        let cells = scene.places(line).filter_map(|at| grid.cell(at));
        let dear = cells.filter(|&cell| !walls.is_open(cell, owner)).count();
        dear + self.copper.cuts(net, layer, line).0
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

    /// The middle of the pad or via that a cell is in. Or else the end of a
    /// track, when it is nearer than `covers`, or the nearest point of a track.
    fn anchor(&self, (layer, cell): (usize, usize), covers: f64, copper: &[usize]) -> Point {
        let scene = &self.copper.scene;
        let grid = scene.grid();
        let at = grid.point(cell);
        let Some((_, layer)) = scene.layers().nth(layer) else {
            return at;
        };
        let reach = SNAP_MM.max(grid.step);
        let shapes = copper
            .iter()
            .map(|&index| &self.copper.board().shapes[index]);
        let shapes = shapes.filter(|shape| shape.layer == layer && shape.source != Source::Zone);
        let places = shapes.flat_map(|shape| {
            let (from, to) = axis(shape);
            let is_in = contains(&shape.occupied, at);
            let ends = match shape.source {
                Source::Via if is_in => vec![(0, from, f64::INFINITY)],
                Source::Pad if is_in => vec![(0, from, reach)],
                // An arc has no middle line here.
                Source::Track if from != to => vec![(1, from, covers), (1, to, covers)],
                _ => Vec::new(),
            };
            let beside = (2, nearest(at, (from, to)), reach);
            let places = ends.into_iter().chain([beside]);
            // The middle of an arc or of a bent pad may be beside it.
            places.filter(|(_, middle, _)| contains(&shape.occupied, *middle))
        });
        let near = places.filter(|(_, middle, reach)| distance(*middle, at) < *reach);
        near.map(|(rank, middle, _)| (rank, middle))
            .min_by(|one, other| {
                let away = |own: Point| distance(own, at);
                (one.0.cmp(&other.0)).then(away(one.1).total_cmp(&away(other.1)))
            })
            .map_or(at, |own| own.1)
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
            _ => {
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
