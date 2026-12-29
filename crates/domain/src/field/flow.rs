//! A direct current through the copper of one net.

use std::collections::BTreeMap;

use thiserror::Error;

use crate::geometry::{contains, outline_window, BoardGeometry, Point, Source, Window};

use super::plate::{
    area, cell, cells_of, even, levels, rounded, step_of, wall, Kinds, Level, COPPER_SIEMENS,
};
use super::{
    cover, is_copper, widths, Barrel, Bricks, Diffusion, Edge, Face, Nodes, Side, Stack, LINES,
    MANY_LINES,
};

/// Where a current goes in or out: one or more pads.
#[derive(Debug, Clone, PartialEq)]
pub struct Terminal {
    pub name: String,
    /// Where the copper of the pads is in [`BoardGeometry::shapes`].
    pub shapes: Vec<usize>,
    /// What goes out here. The first terminal gives all of it.
    pub amps: f64,
    /// Where a track is cut, when this is no pad but the end of the cut track.
    pub at: Option<Point>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum FlowError {
    #[error("{net} has no copper on the board")]
    NoCopper { net: String },
    #[error("no copper of {net} joins {from} and {to}{hint}")]
    Apart {
        net: String,
        from: String,
        to: String,
        hint: String,
    },
}

/// The question for the solver, and what is needed to read its answer.
#[derive(Debug, Clone)]
pub struct Flow {
    pub question: Diffusion,
    nodes: Nodes,
    levels: Vec<Level>,
    /// For each terminal that takes a current its faces, as places in
    /// `question.faces`.
    sinks: Vec<Vec<usize>>,
    holes: Vec<Hole>,
    /// The side of a cell in millimetres.
    pub step: f64,
    /// The width of the narrowest track.
    pub narrowest: Option<f64>,
}

/// A plated hole, with the bricks that carry its current.
#[derive(Debug, Clone)]
struct Hole {
    at: Point,
    cells: Vec<(usize, usize)>,
}

/// Something that the current makes hot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// In millimetres, with the height from the back.
    pub at: [f64; 3],
    pub watts: f64,
}

/// What the current does.
#[derive(Debug, Clone, PartialEq)]
pub struct FlowAnswer {
    /// For each terminal that takes a current.
    pub volts: Vec<f64>,
    pub watts: f64,
    pub spots: Vec<Spot>,
    /// Where the most amperes go through a square millimetre: the place, the
    /// layer, and how many, as the mean over some [`AROUND`] bricks.
    pub densest: Option<(Point, usize, f64)>,
    /// The plated hole with the most current, and how many carry some.
    pub hole: Option<(Point, f64)>,
    pub holes: usize,
}

/// So many bricks to each side count for the density at a place. That is about the
/// width of the narrowest track. In a single brick it depends on the direction
/// of the track, because the side of one at an angle is made of steps.
const AROUND: usize = 2;

impl Flow {
    pub fn new(
        board: &BoardGeometry,
        stack: &Stack,
        net: &str,
        from: &Terminal,
        to: &[Terminal],
        most: usize,
    ) -> Result<Self, FlowError> {
        let none = || FlowError::NoCopper { net: net.into() };
        let shapes = board
            .shapes
            .iter()
            .enumerate()
            .filter(|(_, shape)| is_copper(shape) && shape.net.as_deref() == Some(net));
        let windows = shapes.map(|(index, _)| board.shape_window(index).occupied);
        let window = windows.reduce(|a, b| Window {
            x_min: a.x_min.min(b.x_min),
            x_max: a.x_max.max(b.x_max),
            y_min: a.y_min.min(b.y_min),
            y_max: a.y_max.max(b.y_max),
        });
        let window = window.ok_or_else(none)?;
        // Four cells across the narrowest track, unless that is too many.
        let narrowest = widths(board, net).map(|(least, _)| least);
        let wanted = (narrowest.unwrap_or(0.4) / 4.0).clamp(0.04, 0.25);
        let square = copper_area(board, stack, net, window);
        if square <= 0.0 {
            return Err(none());
        }
        let step = wanted.max((square / most as f64).sqrt());
        let terminals = [from].into_iter().chain(to);
        let own = Self::with_step(board, stack, net, terminals, window, step)?;
        Ok(Self { narrowest, ..own })
    }

    fn with_step<'a>(
        board: &BoardGeometry,
        stack: &Stack,
        net: &str,
        terminals: impl Iterator<Item = &'a Terminal>,
        window: Window,
        step: f64,
    ) -> Result<Self, FlowError> {
        let x = even(window.x_min, window.x_max, step);
        let y = even(window.y_min, window.y_max, step);
        let (z, levels) = levels(stack, f64::INFINITY);
        let mut bricks = Bricks::new(x, y, z);
        let mut kinds = Kinds::default();
        let is_own = |own: Option<&str>| own == Some(net);

        // What the wall of each hole adds to a column of bricks.
        let mut walls: BTreeMap<(usize, usize, usize), f64> = BTreeMap::new();
        let mut holes = Vec::new();
        for barrel in Barrel::all(board)
            .iter()
            .filter(|own| is_own(own.net.as_deref()))
        {
            let cells = cells_of(barrel, &bricks.x, &bricks.y);
            let whole: f64 = cells
                .iter()
                .map(|own| area(&bricks.x, &bricks.y, *own))
                .sum();
            let siemens = COPPER_SIEMENS * (wall(barrel) / whole).min(1.0);
            for (index, level) in levels.iter().enumerate() {
                let is_in = match level {
                    Level::Copper(layer) => barrel.layers.0 <= *layer && *layer <= barrel.layers.1,
                    Level::Slab(slab) => barrel.crosses(*slab),
                };
                for (column, row) in cells.iter().filter(|_| is_in) {
                    *walls.entry((*column, *row, index)).or_default() += siemens;
                }
            }
            holes.push(Hole {
                at: barrel.at,
                cells,
            });
        }
        for (index, level) in levels.iter().enumerate() {
            let Level::Copper(layer) = level else {
                continue;
            };
            let lines = [bricks.x.clone(), bricks.y.clone()];
            let lines = [lines[0].as_slice(), lines[1].as_slice()];
            let name = &stack.copper[*layer].name;
            cover(
                board,
                name,
                lines,
                MANY_LINES,
                is_own,
                |column, row, _, share| {
                    let share = step_of(share);
                    if share > 0.0 {
                        let brick = bricks.index([column, row, index]);
                        bricks.body[brick] = kinds.body(COPPER_SIEMENS * share, 0.0);
                    }
                },
            );
        }
        for ((column, row, index), siemens) in walls {
            let brick = bricks.index([column, row, index]);
            let siemens = rounded(siemens.min(COPPER_SIEMENS));
            let is_better = match bricks.body[brick] {
                0 => true,
                own => kinds.bodies[usize::from(own) - 1].conductivity < siemens,
            };
            if is_better {
                bricks.body[brick] = kinds.body(siemens, 0.0);
            }
        }
        let terminals: Vec<&Terminal> = terminals.collect();
        let mut faces: Vec<Vec<(usize, Side)>> = Vec::new();
        for terminal in &terminals {
            faces.push(pad_faces(board, stack, &bricks, &levels, &terminal.shapes));
        }
        bricks.keep_joined(faces[0].iter().map(|(brick, _)| *brick));
        let mut question = Diffusion {
            bricks,
            bodies: kinds.bodies,
            faces: Vec::new(),
            edges: vec![Edge::Fixed(0.0)],
        };
        let mut sinks = Vec::new();
        for (index, own) in faces.iter().enumerate() {
            let bricks = &question.bricks;
            let own: Vec<_> = own
                .iter()
                .filter(|(brick, _)| bricks.body[*brick] > 0)
                .collect();
            let whole: f64 = own
                .iter()
                .map(|(brick, side)| bricks.area(*brick, *side))
                .sum();
            if own.is_empty() {
                return Err(FlowError::Apart {
                    net: net.into(),
                    from: terminals[0].name.clone(),
                    to: terminals[index].name.clone(),
                    hint: String::new(),
                });
            }
            let start = question.faces.len();
            let edge = index as u16;
            question.faces.extend(own.iter().map(|(brick, side)| Face {
                brick: *brick,
                side: *side,
                edge,
            }));
            if index > 0 {
                question
                    .edges
                    .push(Edge::Flux(terminals[index].amps / whole));
                sinks.push((start..question.faces.len()).collect());
            }
        }
        Ok(Self {
            nodes: question.bricks.nodes(),
            question,
            levels,
            sinks,
            holes,
            step,
            narrowest: None,
        })
    }

    /// What the voltages at the nodes mean.
    pub fn answer(&self, values: &[f64]) -> FlowAnswer {
        let bricks = &self.question.bricks;
        let mean = |brick: usize, side: Side| {
            let nodes = bricks.face_nodes(&self.nodes, brick, side);
            nodes.iter().map(|node| values[*node as usize]).sum::<f64>() / 4.0
        };
        let volts = self.sinks.iter().map(|sink| {
            let faces = sink.iter().map(|index| self.question.faces[*index]);
            let (mut sum, mut whole) = (0.0, 0.0);
            for face in faces {
                let area = bricks.area(face.brick, face.side);
                sum += mean(face.brick, face.side) * area;
                whole += area;
            }
            sum / whole
        });
        let mut own = FlowAnswer {
            volts: volts.collect(),
            watts: 0.0,
            spots: Vec::new(),
            densest: None,
            hole: None,
            holes: 0,
        };
        let mut is_terminal = vec![false; bricks.body.len()];
        for face in &self.question.faces {
            is_terminal[face.brick] = true;
        }
        // The heat in the copper of a layer, and how much copper that is.
        let mut warm = vec![(0.0, 0.0); bricks.body.len()];
        for brick in bricks.filled() {
            let watts = self.question.power_in(&self.nodes, values, brick);
            let at = bricks.middle(brick);
            own.watts += watts;
            own.spots.push(Spot { at, watts });
            let body = self.question.bodies[usize::from(bricks.body[brick]) - 1];
            let is_copper = matches!(self.levels[bricks.place(brick)[2]], Level::Copper(_));
            if is_copper && !is_terminal[brick] {
                let share = body.conductivity / COPPER_SIEMENS;
                warm[brick] = (watts, bricks.volume(brick) * share);
            }
        }
        own.densest = self.densest(&warm);
        for hole in &self.holes {
            let through = |level: usize| {
                let own = hole.cells.iter().map(|(column, row)| {
                    let brick = bricks.index([*column, *row, level]);
                    let Some(body) = usize::from(bricks.body[brick]).checked_sub(1) else {
                        return 0.0;
                    };
                    let slope = (mean(brick, Side::Up) - mean(brick, Side::Down))
                        / (bricks.size(brick)[2] * 1e-3);
                    let area = bricks.area(brick, Side::Up);
                    self.question.bodies[body].conductivity * slope * area
                });
                own.sum::<f64>().abs()
            };
            let slabs = self.levels.iter().enumerate();
            let slabs = slabs.filter(|(_, level)| matches!(level, Level::Slab(_)));
            let amps = slabs.map(|(level, _)| through(level)).fold(0.0, f64::max);
            if amps > 1e-9 {
                own.holes += 1;
                if own.hole.is_none_or(|(_, most)| amps > most) {
                    own.hole = Some((hole.at, amps));
                }
            }
        }
        own
    }
}

impl Flow {
    /// `warm` has the watts and the cubic metres of copper of each brick. The
    /// heat of a cubic metre is the square of the density over the conductivity.
    fn densest(&self, warm: &[(f64, f64)]) -> Option<(Point, usize, f64)> {
        let bricks = &self.question.bricks;
        let [columns, rows, _] = bricks.counts();
        let mut own: Option<(usize, f64)> = None;
        for (brick, (_, copper)) in warm.iter().enumerate() {
            if *copper <= 0.0 {
                continue;
            }
            let [column, row, level] = bricks.place(brick);
            let near =
                |at: usize, count: usize| at.saturating_sub(AROUND)..count.min(at + AROUND + 1);
            let (mut watts, mut whole) = (0.0, 0.0);
            for row in near(row, rows) {
                for column in near(column, columns) {
                    let (more, copper) = warm[bricks.index([column, row, level])];
                    watts += more;
                    whole += copper;
                }
            }
            let square = watts / whole;
            if own.is_none_or(|(_, most)| square > most) {
                own = Some((brick, square));
            }
        }
        let (brick, square) = own?;
        let at = bricks.middle(brick);
        let Level::Copper(layer) = self.levels[bricks.place(brick)[2]] else {
            return None;
        };
        let density = (square * COPPER_SIEMENS).sqrt() * 1e-6;
        Some((Point::new(at[0], at[1]), layer, density))
    }
}

/// The copper of a net on all layers, in square millimetres.
fn copper_area(board: &BoardGeometry, stack: &Stack, net: &str, window: Window) -> f64 {
    let step = (window.longer_side() / 100.0).max(0.05);
    let x = even(window.x_min, window.x_max, step);
    let y = even(window.y_min, window.y_max, step);
    let mut sum = 0.0;
    for layer in &stack.copper {
        let is_own = |own: Option<&str>| own == Some(net);
        cover(
            board,
            &layer.name,
            [&x, &y],
            LINES,
            is_own,
            |column, row, _, share| {
                sum += share * area(&x, &y, (column, row));
            },
        );
    }
    sum
}

/// The outside of the bricks under some pads.
fn pad_faces(
    board: &BoardGeometry,
    stack: &Stack,
    bricks: &Bricks,
    levels: &[Level],
    shapes: &[usize],
) -> Vec<(usize, Side)> {
    let mut own = Vec::new();
    for shape in shapes.iter().map(|index| &board.shapes[*index]) {
        let Some(layer) = stack.layer(&shape.layer) else {
            continue;
        };
        let level = levels.iter().position(|own| *own == Level::Copper(layer));
        let level = level.expect("each layer has a level");
        let side = match layer {
            0 => Side::Up,
            _ => Side::Down,
        };
        // The current of a through pad comes from the outside.
        let is_outer = layer == 0 || layer + 1 == stack.copper.len();
        if !is_outer && shape.source == Source::Pad && shapes.len() > 1 {
            continue;
        }
        let window = outline_window(&shape.occupied);
        let rows = cell(&bricks.y, window.y_min)..=cell(&bricks.y, window.y_max);
        let columns = cell(&bricks.x, window.x_min)..=cell(&bricks.x, window.x_max);
        let mut found = Vec::new();
        for row in rows {
            for column in columns.clone() {
                let brick = bricks.index([column, row, level]);
                let [x, y, _] = bricks.middle(brick);
                if bricks.body[brick] > 0 && contains(&shape.occupied, Point::new(x, y)) {
                    found.push((brick, side));
                }
            }
        }
        if found.is_empty() {
            let middle = window.center();
            let place = [cell(&bricks.x, middle.x), cell(&bricks.y, middle.y), level];
            let brick = bricks.index(place);
            if bricks.body[brick] > 0 {
                found.push((brick, side));
            }
        }
        own.extend(found);
    }
    own.sort_by_key(|(brick, _)| *brick);
    own.dedup();
    own
}

#[cfg(test)]
mod tests {
    use super::super::copper::tests::{board, shape};
    use super::*;
    use crate::geometry::{rectangle, stadium, BoardFacts, Outline};

    fn pad(layer: &str, x: f64) -> crate::geometry::Shape {
        shape(
            Source::Pad,
            layer,
            "A",
            rectangle(Point::new(x, 0.0), 1.0, 1.0),
        )
    }

    fn terminal(shapes: &[usize], amps: f64) -> Terminal {
        Terminal {
            name: format!("pad {shapes:?}"),
            shapes: shapes.to_vec(),
            amps,
            at: None,
        }
    }

    /// From a pad on the front through a hole to one on the back.
    fn joined() -> BoardGeometry {
        let ring = |radius| Outline::Circle {
            center: Point::new(5.0, 0.0),
            radius,
        };
        let track = |layer: &str, from: f64, to: f64| {
            let own = stadium(Point::new(from, 0.0), Point::new(to, 0.0), 0.4);
            shape(Source::Track, layer, "A", own)
        };
        board(
            &["F.Cu", "B.Cu"],
            vec![
                pad("F.Cu", 0.0),
                pad("B.Cu", 10.0),
                track("F.Cu", 0.0, 5.0),
                track("B.Cu", 5.0, 10.0),
                shape(Source::Via, "F.Cu", "A", ring(0.4)),
                shape(Source::Via, "B.Cu", "A", ring(0.4)),
                shape(Source::Hole, "drill", "A", ring(0.2)),
            ],
        )
    }

    fn flow(own: &BoardGeometry) -> Result<Flow, FlowError> {
        let stack = Stack::of(own, &BoardFacts::default()).unwrap();
        let (from, to) = (terminal(&[0], 0.0), terminal(&[1], 2.0));
        Flow::new(own, &stack, "A", &from, &[to], 100_000)
    }

    #[test]
    fn the_current_finds_its_way_through_the_hole() {
        let own = flow(&joined()).unwrap();
        assert!((own.step - 0.1).abs() < 0.01, "{}", own.step);
        let count = own.question.bricks.filled().count();
        assert!((400..1500).contains(&count), "{count}");
        assert_eq!(own.question.edges.len(), 2);
        // 2 A through one square millimetre.
        let Edge::Flux(flux) = own.question.edges[1] else {
            panic!("{:?}", own.question.edges);
        };
        assert!((flux * 1e-6 / 2.0 - 1.0).abs() < 0.25, "{flux}");
    }

    #[test]
    fn a_gap_in_the_copper_is_an_error_that_names_the_ends() {
        let mut own = joined();
        own.shapes.retain(|shape| shape.source != Source::Hole);
        let err = flow(&own).unwrap_err().to_string();
        assert_eq!(err, "no copper of A joins pad [0] and pad [1]");
        own.shapes.clear();
        let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
        let none = Flow::new(&own, &stack, "A", &terminal(&[], 0.0), &[], 1000);
        assert!(none
            .unwrap_err()
            .to_string()
            .contains("no copper on the board"));
    }

    /// A pour needs a grid that is as coarse as the track on it is wide. The
    /// track still has to conduct as much as it does.
    #[test]
    fn a_track_keeps_its_copper_on_a_coarse_grid() {
        for (width, step) in [(0.2, 0.173), (0.2, 0.288), (0.3, 0.288), (0.15, 0.173)] {
            let way = stadium(Point::new(0.0, 0.0), Point::new(10.0, 0.0), width);
            let own = board(
                &["F.Cu", "B.Cu"],
                vec![
                    pad("F.Cu", 0.0),
                    pad("F.Cu", 10.0),
                    shape(Source::Track, "F.Cu", "A", way),
                ],
            );
            let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
            let ends = [terminal(&[0], 0.0), terminal(&[1], 1.0)];
            // The track lies elsewhere between the lines each time.
            for shift in [0.0, 0.03, 0.07, 0.11] {
                let window = Window {
                    x_min: -1.0,
                    x_max: 11.0,
                    y_min: -3.0 - shift,
                    y_max: 3.0,
                };
                let flow = Flow::with_step(&own, &stack, "A", ends.iter(), window, step);
                let question = flow.unwrap().question;
                let bricks = &question.bricks;
                let [columns, rows, levels] = bricks.counts();
                let across = (0..rows).map(|row| {
                    let brick = bricks.index([columns / 2, row, levels - 1]);
                    let body = usize::from(bricks.body[brick]).checked_sub(1);
                    let share = body.map_or(0.0, |own| question.bodies[own].conductivity);
                    share / COPPER_SIEMENS * bricks.size(brick)[1]
                });
                let found = across.sum::<f64>();
                assert!(
                    (found / width - 1.0).abs() < 0.02,
                    "{width} mm in steps of {step} mm, {shift}: {found}"
                );
            }
        }
    }

    /// A straight strip whose voltages are known.
    #[test]
    fn an_even_slope_gives_the_drop_and_the_power() {
        let strip = rectangle(Point::new(5.0, 0.0), 10.0, 1.0);
        let mut own = board(
            &["F.Cu", "B.Cu"],
            vec![
                pad("F.Cu", 0.5),
                pad("F.Cu", 9.5),
                shape(Source::Zone, "F.Cu", "A", strip),
            ],
        );
        own.shapes[0].occupied = rectangle(Point::new(0.5, 0.0), 0.2, 1.0);
        own.shapes[1].occupied = rectangle(Point::new(9.5, 0.0), 0.2, 1.0);
        let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
        let ends = (terminal(&[0], 0.0), terminal(&[1], 1.0));
        let own = Flow::new(&own, &stack, "A", &ends.0, &[ends.1], 100_000).unwrap();
        // 1 mV for each millimetre.
        let bricks = &own.question.bricks;
        let values: Vec<f64> = (0..own.nodes.len())
            .map(|node| bricks.node_place(&own.nodes, node)[0] * 1e-3)
            .collect();
        let answer = own.answer(&values);
        assert!((answer.volts[0] - 9.5e-3).abs() < 1e-6, "{answer:?}");
        // U²/R of 10 mm: 1e-4 V² and 1 / (5.8e7 * 0.035e-6) times 10 squares.
        let wanted = 1e-4 * COPPER_SIEMENS * 0.035e-3 * 1e-3 / 10e-3;
        assert!(
            (answer.watts / wanted - 1.0).abs() < 1e-3,
            "{}",
            answer.watts
        );
        let (_, layer, density) = answer.densest.unwrap();
        assert_eq!(layer, 0);
        assert!((density - 58.0).abs() < 0.1, "{density}");
        assert_eq!(answer.holes, 0);
    }
}
