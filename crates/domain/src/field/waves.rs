//! The copper around one net as [`Waves`]: a grid that is fine where the net and
//! the plane under it have edges, flat copper on it, and a port at each end.

use std::collections::HashMap;
use std::f64::consts::PI;

use thiserror::Error;

use crate::geometry::{
    outline_window, stadium_axis, BoardGeometry, Outline, Point, Shape, Source, Window,
};

use super::copper::{is_copper, spans};
use super::openems::{nearest, position, Block, WavePort, Waves, ABSORBING};
use super::port::Port;
use super::{cover, length_of, lines, widths, Barrel, Sizes, Stack, Terminal, LINES};

/// Around the net, and above and below the board.
const MARGIN_MM: f64 = 3.0;
/// The field at the edge of flat copper acts as if the copper went on for a third
/// of a cell, so the outer lines of a track are that much inside.
const EDGE: f64 = 1.0 / 3.0;
/// Larger cells would lose the holes in a plane and the vias that join two.
const COARSE_MM: f64 = 0.6;
/// In a vacuum, in millimetres per second.
const LIGHT: f64 = 299_792_458_000.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaveOptions {
    pub hertz: f64,
    pub ohms: f64,
    /// Fill the layers that the ports are measured against, without the slots
    /// that they have.
    pub is_solid: bool,
    /// Cells across the narrowest track, between its two edges.
    pub cells_across: usize,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum WaveError {
    #[error("{0} has no copper on this board")]
    NoPad(String),
    #[error("there is no plane under or over {0}, nor under the first 3 mm of its track, so there is nothing to measure its signal against. Take another pad of the net, or ask for the impedance of its tracks")]
    NoPlane(String),
}

/// The question, and what each port is measured against.
#[derive(Debug, Clone)]
pub struct Scene {
    pub waves: Waves,
    /// The layers under or over the two pads, and the nets of their copper.
    pub planes: [(usize, String); 2],
    /// How far each port is from its pad, along the net: 0 unless the plane has a
    /// hole there.
    pub away: [f64; 2],
    /// Of all tracks of the net.
    pub length_mm: f64,
    /// Whether the copper of the net joins the two ports, and not the planes.
    pub is_whole: bool,
    /// Whether the copper of the planes joins the two ports, for a slow signal.
    pub has_way_back: bool,
}

/// The copper of one layer on the grid.
struct Sheet {
    /// For each cell whose copper it has: 0 for none, [`OWN`], or another net.
    net: Vec<u32>,
    share: Vec<f64>,
}

/// The number of each net on the grid.
type Nets<'a> = HashMap<Option<&'a str>, u32>;

const NONE: u32 = 0;
const OWN: u32 = 1;
/// What fills a plane with [`WaveOptions::is_solid`].
const FILLED: u32 = 2;

impl Scene {
    pub fn new(
        board: &BoardGeometry,
        stack: &Stack,
        net: &str,
        ends: [&Terminal; 2],
        options: WaveOptions,
    ) -> Result<Self, WaveError> {
        let swells = swells(stack);
        let stack = stack.flat();
        let narrow = widths(board, net).map_or(0.3, |(least, _)| least);
        let [first, last] = ends.map(|end| Port::new(board, &stack, net, end, narrow));
        let ends = [first?, last?];
        let own: Vec<&Shape> = board
            .shapes
            .iter()
            .filter(|shape| is_copper(shape) && shape.net.as_deref() == Some(net))
            .collect();
        let window = crate::geometry::union_window(&own).grown(MARGIN_MM);
        let epsilon = stack
            .slabs
            .iter()
            .map(|own| own.epsilon)
            .fold(1.0, f64::max);
        let slow = LIGHT / epsilon.sqrt();

        let fine = narrow / (options.cells_across as f64 + 2.0 * EDGE);
        let [x, y] = Grid::around(board, &stack, net, &own, &ends, (fine, &swells)).lines(
            window,
            fine,
            (slow / options.hertz / 15.0).clamp(fine, COARSE_MM.max(fine)),
        );
        let z = heights(&stack, &own, &ends, narrow);
        let (mut sheets, nets) = sheets(board, &stack, net, [&x, &y]);
        if options.is_solid {
            for end in &ends {
                let own = sheets[end.plane].net.iter_mut();
                own.filter(|own| **own != OWN).for_each(|own| *own = FILLED);
            }
        }
        let barrels: Vec<Barrel> = Barrel::all(board)
            .into_iter()
            .filter(|own| window.contains_x(own.at.x) && window.contains_y(own.at.y))
            .collect();
        let posts = posts(&barrels, board, &stack, &nets, [&x, &y], &mut sheets);
        let mut metal = Vec::new();
        for (sheet, layer) in sheets.iter().zip(&stack.copper) {
            for [across, along] in blocks(&sheet.net, [&x, &y]) {
                metal.push([across, along, (layer.top, layer.top)]);
            }
        }
        metal.extend(posts);
        let mut ports = Vec::new();
        let mut touched = Vec::new();
        for end in &ends {
            let snapped =
                |lines: &[f64], from: f64, to: f64| (nearest(lines, from), nearest(lines, to));
            let across = snapped(&x, end.window.x_min, end.window.x_max);
            let along = snapped(&y, end.window.y_min, end.window.y_max);
            let (pad, plane) = (stack.copper[end.layer].top, stack.copper[end.plane].top);
            // The resistor has to touch copper at both of its ends.
            let both = [pad, plane].map(|z| [across, along, (z, z)]);
            metal.extend(both);
            touched.push(both);
            ports.push(WavePort {
                block: [across, along, (pad.min(plane), pad.max(plane))],
                is_pad_up: pad > plane,
            });
        }
        let [[pad, plane], [other_pad, other_plane]] = [touched[0], touched[1]];
        let is_whole = are_joined(&metal, pad, other_pad) && !are_joined(&metal, pad, plane);
        let has_way_back = are_joined(&metal, plane, other_plane);
        // Copper goes on into the layers that take the waves up.
        let ends_of = |lines: &[f64]| (lines[0], lines[lines.len() - 1]);
        let (old, x, y) = ([ends_of(&x), ends_of(&y)], absorbing(&x), absorbing(&y));
        for block in &mut metal {
            for (axis, lines) in [&x, &y].into_iter().enumerate() {
                let new = ends_of(lines);
                if block[axis].0 == old[axis].0 {
                    block[axis].0 = new.0;
                }
                if block[axis].1 == old[axis].1 {
                    block[axis].1 = new.1;
                }
            }
        }
        let length_mm = length_of(board, net);
        Ok(Self {
            waves: Waves {
                lines: [x, y, z],
                slabs: stack.slabs.clone(),
                metal,
                ports,
                ohms: options.ohms,
                hertz: options.hertz,
                travel_seconds: length_mm.max(window.longer_side()) / slow,
            },
            planes: ends
                .each_ref()
                .map(|end| (end.plane, end.plane_net.clone())),
            away: ends.each_ref().map(|end| end.away),
            length_mm,
            is_whole,
            has_way_back,
        })
    }
}

/// Whether there is a way from one block to the other through those that touch.
fn are_joined(metal: &[Block], from: Block, to: Block) -> bool {
    let touches = |a: &Block, b: &Block| {
        let mut axes = a.iter().zip(b);
        axes.all(|(a, b)| a.0 <= b.1 && b.0 <= a.1)
    };
    let mut left: Vec<&Block> = metal.iter().collect();
    let mut open = vec![from];
    while let Some(own) = open.pop() {
        if touches(&own, &to) {
            return true;
        }
        left.retain(|other| {
            let is_next = touches(&own, other);
            if is_next {
                open.push(**other);
            }
            !is_next
        });
    }
    false
}

/// How much wider a flat track has to be for each layer, to act like one that is
/// as thick as the copper there. After Hammerstad and Jensen, for a track that
/// is not very narrow.
fn swells(stack: &Stack) -> Vec<f64> {
    let last = stack.copper.len() - 1;
    let each = stack.copper.iter().enumerate().map(|(index, layer)| {
        let slabs = [index.checked_sub(1), Some(index)].into_iter().flatten();
        let slabs = slabs.filter_map(|own| stack.slabs.get(own));
        let near = slabs.min_by(|a, b| (a.top - a.bottom).total_cmp(&(b.top - b.bottom)));
        let (Some(near), thick) = (near, layer.thickness()) else {
            return 0.0;
        };
        let height = near.top - near.bottom;
        let whole = thick / PI * (4.0 * std::f64::consts::E * height / thick).ln().max(0.0);
        // On the outside only a part of the field is in the insulation.
        match index == 0 || index == last {
            true => whole * (1.0 + 1.0 / (near.epsilon - 1.0).max(0.0).sqrt().cosh()) / 2.0,
            false => whole,
        }
    });
    each.collect()
}

/// The same lines with [`ABSORBING`] more cells at each end.
fn absorbing(lines: &[f64]) -> Vec<f64> {
    let count = lines.len();
    let (first, last) = (lines[0], lines[count - 1]);
    let (low, high) = (lines[1] - first, last - lines[count - 2]);
    let before = (1..=ABSORBING)
        .rev()
        .map(|index| first - low * index as f64);
    let after = (1..=ABSORBING).map(|index| last + high * index as f64);
    before.chain(lines.iter().copied()).chain(after).collect()
}

/// Where lines have to be, and where they have to be close together.
#[derive(Default)]
struct Grid {
    fixed: [Vec<f64>; 2],
    features: [Vec<(f64, f64)>; 2],
}

impl Grid {
    fn around(
        board: &BoardGeometry,
        stack: &Stack,
        net: &str,
        own: &[&Shape],
        ends: &[Port; 2],
        (fine, swells): (f64, &[f64]),
    ) -> Self {
        let mut grid = Self::default();
        for end in ends {
            let window = end.window;
            grid.span(0, window.x_min, window.x_max);
            grid.span(1, window.y_min, window.y_max);
            let at = window.center();
            grid.fixed[0].push(at.x);
            grid.fixed[1].push(at.y);
        }
        for shape in own {
            match shape.source {
                Source::Track => grid.track(board, stack, net, shape, (fine, swells)),
                Source::Via => {
                    let at = outline_window(&shape.occupied).center();
                    for (axis, at) in [(0, at.x), (1, at.y)] {
                        grid.fixed[axis].push(at);
                        grid.span(axis, at, at);
                    }
                }
                Source::Pad => {
                    let window = outline_window(&shape.occupied);
                    let inside = |from: f64, to: f64| {
                        let edge = (fine * EDGE).min((to - from) / 4.0);
                        [from + edge, to - edge]
                    };
                    grid.fixed[0].extend(inside(window.x_min, window.x_max));
                    grid.fixed[1].extend(inside(window.y_min, window.y_max));
                    grid.span(0, window.x_min, window.x_max);
                    grid.span(1, window.y_min, window.y_max);
                }
                _ => {}
            }
        }
        grid
    }

    fn span(&mut self, axis: usize, from: f64, to: f64) {
        self.features[axis].push((from, to));
    }

    fn track(
        &mut self,
        board: &BoardGeometry,
        stack: &Stack,
        net: &str,
        shape: &Shape,
        (fine, swells): (f64, &[f64]),
    ) {
        let axis = match &shape.occupied {
            Outline::Path(path) => stadium_axis(path),
            Outline::Circle { .. } => None,
        };
        let straight = axis.and_then(|(from, to, radius)| {
            let is_across = (from.y - to.y).abs() < 1e-4;
            let is_along = (from.x - to.x).abs() < 1e-4;
            (is_across || is_along).then_some((from, to, radius, usize::from(is_along)))
        });
        // One that is not along a line of the grid needs small cells all over.
        let Some((from, to, radius, axis)) = straight else {
            let window = outline_window(&shape.occupied);
            self.span(0, window.x_min, window.x_max);
            self.span(1, window.y_min, window.y_max);
            return;
        };
        let place = |own: Point, axis: usize| if axis == 0 { own.x } else { own.y };
        let middle = place(from, 1 - axis);
        let swell = stack.layer(&shape.layer).map_or(0.0, |own| swells[own]);
        let inside = radius - fine * EDGE + swell / 2.0;
        self.fixed[1 - axis].extend([middle - inside, middle + inside]);
        self.span(1 - axis, middle - radius, middle + radius);
        let (low, high) = (
            place(from, axis).min(place(to, axis)),
            place(from, axis).max(place(to, axis)),
        );
        self.fixed[axis].extend([low, high]);
        self.span(axis, low, low);
        self.span(axis, high, high);
        // The edges of the copper over and under it: a slot that it crosses.
        let mut start = from;
        match axis {
            0 => start.x = low,
            _ => start.y = low,
        }
        let along = match axis {
            0 => Point::new(1.0, 0.0),
            _ => Point::new(0.0, 1.0),
        };
        let window = outline_window(&shape.occupied);
        for (index, other) in board.shapes.iter().enumerate() {
            let is_other = is_copper(other)
                && other.layer != shape.layer
                && other.net.as_deref() != Some(net)
                && stack.layer(&other.layer).is_some()
                && board.shape_meets(index, window);
            if !is_other {
                continue;
            }
            for (a, b) in spans(&other.occupied, start, along, high - low) {
                for at in [a, b]
                    .into_iter()
                    .filter(|at| *at > 1e-6 && *at < high - low - 1e-6)
                {
                    self.fixed[axis].push(low + at);
                    self.span(axis, low + at, low + at);
                }
            }
        }
    }

    fn lines(self, window: Window, fine: f64, coarse: f64) -> [Vec<f64>; 2] {
        let ends = [(window.x_min, window.x_max), (window.y_min, window.y_max)];
        let mut own = self.fixed.into_iter().zip(self.features).zip(ends);
        let mut next = || {
            let ((mut fixed, mut features), (from, to)) = own.next().expect("two axes");
            fixed.extend([from, to]);
            features.sort_by(|a, b| a.0.total_cmp(&b.0));
            features.dedup();
            let sizes = Sizes {
                fine,
                coarse,
                growth: 0.5,
                features,
            };
            lines(&fixed, &sizes, fine * 0.7)
        };
        [next(), next()]
    }
}

/// The lines from under the board to over it.
fn heights(stack: &Stack, own: &[&Shape], ends: &[Port; 2], narrow: f64) -> Vec<f64> {
    let mut near: Vec<usize> = own
        .iter()
        .filter_map(|shape| stack.layer(&shape.layer))
        .collect();
    near.extend(ends.iter().map(|end| end.plane));
    near.sort_unstable();
    near.dedup();
    let beside = stack
        .slabs
        .iter()
        .enumerate()
        .filter(|(index, _)| near.contains(index) || near.contains(&(index + 1)));
    let thin = beside
        .map(|(_, own)| own.top - own.bottom)
        .fold(f64::INFINITY, f64::min);
    let mut fixed: Vec<f64> = stack.copper.iter().map(|own| own.top).collect();
    fixed.extend([stack.top() + MARGIN_MM, -MARGIN_MM]);
    let sizes = Sizes {
        fine: (thin / 2.0).min(narrow / 2.0),
        coarse: 1.5,
        growth: 0.3,
        features: near
            .iter()
            .map(|own| (stack.copper[*own].top, stack.copper[*own].top))
            .collect(),
    };
    lines(&fixed, &sizes, 1e-3)
}

/// The copper of each layer on the grid. Copper of different nets never touches,
/// however close it is.
fn sheets<'a>(
    board: &'a BoardGeometry,
    stack: &Stack,
    net: &'a str,
    [x, y]: [&[f64]; 2],
) -> (Vec<Sheet>, Nets<'a>) {
    let (columns, rows) = (x.len() - 1, y.len() - 1);
    let mut nets = Nets::from([(Some(net), OWN)]);
    let mut all = Vec::new();
    for layer in &stack.copper {
        let mut own = Sheet {
            net: vec![NONE; columns * rows],
            share: vec![0.0; columns * rows],
        };
        cover(
            board,
            &layer.name,
            [x, y],
            LINES,
            |_| true,
            |column, row, net, share| {
                let next = FILLED + nets.len() as u32;
                let net = *nets.entry(net).or_insert(next);
                let cell = row * columns + column;
                if share >= 0.5 && (share > own.share[cell] || net == OWN) {
                    own.net[cell] = net;
                    own.share[cell] = share;
                }
            },
        );
        separate(&mut own, columns, rows);
        all.push(own);
    }
    (all, nets)
}

/// Takes away the cells that would join two nets: of two that touch the one with
/// less copper, but never one of the net itself.
fn separate(sheet: &mut Sheet, columns: usize, rows: usize) {
    for row in 0..rows {
        for column in 0..columns {
            let cell = row * columns + column;
            for (dx, dy) in [(1, 0), (0, 1), (1, 1), (-1, 1)] {
                let (Some(x), y) = (column.checked_add_signed(dx), row + dy) else {
                    continue;
                };
                if x >= columns || y >= rows {
                    continue;
                }
                let other = y * columns + x;
                let (a, b) = (sheet.net[cell], sheet.net[other]);
                if a == b || a == NONE || b == NONE {
                    continue;
                }
                let is_first = b == OWN || a != OWN && sheet.share[cell] < sheet.share[other];
                sheet.net[if is_first { cell } else { other }] = NONE;
            }
        }
    }
}

/// The plated holes as posts between the sheets. On a layer where a hole has a
/// ring it gets some copper, and on one that it only goes through a gap.
fn posts(
    barrels: &[Barrel],
    board: &BoardGeometry,
    stack: &Stack,
    nets: &Nets,
    [x, y]: [&[f64]; 2],
    sheets: &mut [Sheet],
) -> Vec<Block> {
    let (columns, rows) = (x.len() - 1, y.len() - 1);
    let mut own = Vec::new();
    for barrel in barrels {
        // One whose net has no copper here joins nothing.
        let Some(net) = nets.get(&barrel.net.as_deref()).copied() else {
            continue;
        };
        // All lines in the hole, or the one that is nearest.
        let within = |lines: &[f64], at: f64| {
            let radius = barrel.diameter / 2.0;
            let (mut first, mut last) = (
                lines.partition_point(|line| *line < at - radius),
                lines.partition_point(|line| *line <= at + radius),
            );
            if first == last {
                first = position(lines, at);
                last = first + 1;
            }
            (first, last - 1)
        };
        let (across, along) = (within(x, barrel.at.x), within(y, barrel.at.y));
        let near = |wider: usize| -> Vec<usize> {
            let reach = |(from, to): (usize, usize), most: usize| {
                from.saturating_sub(1 + wider)..=(to + wider).min(most - 1)
            };
            let own = reach(along, rows).flat_map(|row| {
                let own = reach(across, columns);
                own.map(move |column| row * columns + column)
            });
            own.collect()
        };
        let (near, around) = (near(0), near(1));
        let passed = barrel.layers.0..=barrel.layers.1;
        // On a coarse grid it can be on the track. Then it is better not there.
        let is_on_track = |sheet: &Sheet| near.iter().any(|cell| sheet.net[*cell] == OWN);
        if net != OWN && sheets[passed.clone()].iter().any(is_on_track) {
            continue;
        }
        for layer in passed {
            let name = &stack.copper[layer].name;
            let has_ring = board.shapes.iter().any(|shape| {
                shape.layer == *name
                    && is_copper(shape)
                    && shape.net == barrel.net
                    && crate::geometry::contains(&shape.occupied, barrel.at)
            });
            let sheet = &mut sheets[layer];
            let is_filled = net != OWN && near.iter().any(|cell| sheet.net[*cell] == FILLED);
            if is_filled {
                continue;
            }
            let is_free = |cell: &usize| [NONE, net].contains(&sheet.net[*cell]);
            if has_ring && (net == OWN || around.iter().all(is_free)) {
                for cell in &near {
                    sheet.net[*cell] = net;
                    sheet.share[*cell] = 1.0;
                }
                separate(sheet, columns, rows);
            } else if !has_ring {
                for cell in &near {
                    sheet.net[*cell] = NONE;
                }
            }
        }
        own.push([
            (x[across.0], x[across.1]),
            (y[along.0], y[along.1]),
            (
                stack.copper[barrel.layers.1].top,
                stack.copper[barrel.layers.0].top,
            ),
        ]);
    }
    own
}

/// The cells with copper as few rectangles.
fn blocks(net: &[u32], [x, y]: [&[f64]; 2]) -> Vec<[(f64, f64); 2]> {
    let columns = x.len() - 1;
    let mut own = Vec::new();
    // Runs of the row before that are still open, with the row where they began.
    let mut open: HashMap<(usize, usize), usize> = HashMap::new();
    let mut close = |(from, to): (usize, usize), first: usize, last: usize| {
        own.push([(x[from], x[to]), (y[first], y[last])]);
    };
    for (row, cells) in net.chunks_exact(columns).enumerate() {
        let mut next = HashMap::new();
        let mut column = 0;
        while column < columns {
            if cells[column] == NONE {
                column += 1;
                continue;
            }
            let from = column;
            while column < columns && cells[column] != NONE {
                column += 1;
            }
            let first = open.remove(&(from, column)).unwrap_or(row);
            next.insert((from, column), first);
        }
        for (run, first) in open.drain() {
            close(run, first, row);
        }
        open = next;
    }
    for (run, first) in open {
        close(run, first, y.len() - 1);
    }
    own.sort_by(|a, b| {
        (a[1].0, a[0].0)
            .partial_cmp(&(b[1].0, b[0].0))
            .expect("numbers")
    });
    own
}

/// The copper of a scene on one height, in square millimetres. For tests.
#[cfg(test)]
fn metal_area(waves: &Waves, z: f64) -> f64 {
    let own = waves.metal.iter().filter(|own| own[2] == (z, z));
    own.map(|own| (own[0].1 - own[0].0) * (own[1].1 - own[1].0))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::super::copper::tests::{board, shape};
    use super::*;
    use crate::geometry::{rectangle, stadium, BoardFacts, Dielectric};

    fn parts(slot: f64) -> (BoardGeometry, Stack) {
        let pad = |x: f64| {
            let own = rectangle(Point::new(x, 0.0), 1.0, 0.6);
            shape(Source::Pad, "F.Cu", "A", own)
        };
        let half = |from: f64, to: f64| {
            let own = rectangle(Point::new((from + to) / 2.0, 0.0), to - from, 16.0);
            shape(Source::Zone, "B.Cu", "GND", own)
        };
        let track = stadium(Point::new(0.0, 0.0), Point::new(20.0, 0.0), 0.35);
        let own = board(
            &["F.Cu", "B.Cu"],
            vec![
                pad(0.0),
                pad(20.0),
                shape(Source::Track, "F.Cu", "A", track),
                half(-5.0, 10.0 - slot / 2.0),
                half(10.0 + slot / 2.0, 25.0),
            ],
        );
        let facts = BoardFacts {
            dielectrics: vec![Dielectric {
                thickness_mm: 0.21,
                epsilon_r: Some(4.4),
            }],
            ..BoardFacts::default()
        };
        let stack = Stack::of(&own, &facts).unwrap();
        (own, stack)
    }

    fn ends() -> [Terminal; 2] {
        [0, 1].map(|shape| Terminal {
            name: format!("U{shape}.1"),
            shapes: vec![shape],
            amps: 0.0,
            at: None,
        })
    }

    fn scene(slot: f64, is_solid: bool) -> Scene {
        let (own, stack) = parts(slot);
        let [from, to] = ends();
        let options = WaveOptions {
            hertz: 5e9,
            ohms: 50.0,
            is_solid,
            cells_across: 2,
        };
        Scene::new(&own, &stack, "A", [&from, &to], options).unwrap()
    }

    #[test]
    fn a_slot_under_the_track_has_its_own_lines() {
        let own = scene(0.5, false);
        for wanted in [9.75, 10.25] {
            let x = &own.waves.lines[0];
            assert!((nearest(x, wanted) - wanted).abs() < 1e-6, "{x:?}");
        }
        let plane = metal_area(&own.waves, 0.0);
        let solid = metal_area(&scene(0.5, true).waves, 0.0);
        // The slot goes over the whole window. A piece under each port counts
        // twice.
        let y = &own.waves.lines[1];
        let wide = y[y.len() - 1] - y[0];
        assert!((solid - plane - 0.5 * wide).abs() < 0.5, "{solid} {plane}");
        let cells = own.waves.cells();
        assert!((10_000..150_000).contains(&cells), "{cells}");
        assert_eq!(own.planes, [1, 1].map(|layer| (layer, "GND".to_string())));
        assert!(own.waves.ports.iter().all(|port| port.is_pad_up));
    }

    #[test]
    fn the_outer_lines_of_a_track_are_a_little_inside() {
        let own = scene(0.5, false);
        let y = &own.waves.lines[1];
        // Flat copper has to be some 0.03 mm wider than copper of 0.035 mm.
        let swell = swells(&parts(0.5).1)[0];
        assert!((0.025..0.035).contains(&swell), "{swell}");
        let wanted = 0.175 - 0.35 / (2.0 + 2.0 / 3.0) / 3.0 + swell / 2.0;
        assert!((nearest(y, wanted) - wanted).abs() < 1e-6, "{y:?}");
        let top = metal_area(&own.waves, 0.21);
        assert!((5.0..8.5).contains(&top), "{top}");
        // The plane goes on into the ends that take the waves up.
        let bottom = own
            .waves
            .metal
            .iter()
            .filter(|block| block[2] == (0.0, 0.0));
        let from = bottom.map(|block| block[1].0).fold(0.0, f64::min);
        assert_eq!(from, y[0]);
    }

    #[test]
    fn without_a_plane_there_is_nothing_to_measure_against() {
        let (mut own, stack) = parts(0.5);
        own.shapes.truncate(3);
        let [from, to] = ends();
        let options = WaveOptions {
            hertz: 5e9,
            ohms: 50.0,
            is_solid: false,
            cells_across: 2,
        };
        let err = Scene::new(&own, &stack, "A", [&from, &to], options).unwrap_err();
        assert!(
            err.to_string().contains("no plane under or over U0.1"),
            "{err}"
        );
    }

    #[test]
    fn a_part_of_a_line_has_a_port_where_it_is_cut() {
        let (own, stack) = parts(0.5);
        let [from, to] = ends();
        let wires = super::super::Wires::new(&own, &stack, "A");
        let part = wires.part(&from, &to, [0.0, 6.0]).unwrap().unwrap();
        let options = WaveOptions {
            hertz: 5e9,
            ohms: 50.0,
            is_solid: false,
            cells_across: 2,
        };
        let [first, last] = &part.ends;
        let less = Scene::new(&part.board, &stack, "A", [first, last], options).unwrap();
        let all = scene(0.5, false);
        assert!(less.is_whole && less.has_way_back && less.away == [0.0, 0.0]);
        assert!((less.length_mm - 6.0).abs() < 1e-6, "{}", less.length_mm);
        assert!(less.waves.cells() * 4 < all.waves.cells() * 3);
        let x = less.waves.ports[1].block[0];
        assert!(((x.0 + x.1) / 2.0 - 6.0).abs() < 0.15, "{x:?}");
        // Nothing of the net goes on behind the port.
        let top = less.waves.metal.iter().filter(|own| own[2] == (0.21, 0.21));
        let most = top.map(|own| own[0].1).fold(0.0, f64::max);
        assert!(most < 6.3, "{most}");
    }

    #[test]
    fn nets_that_touch_on_the_grid_are_kept_apart() {
        let mut sheet = Sheet {
            net: vec![OWN, 5, 0, 5, 6, 0],
            share: vec![0.6, 0.9, 0.0, 0.8, 0.7, 0.0],
        };
        separate(&mut sheet, 3, 2);
        assert_eq!(sheet.net, [OWN, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn cells_become_few_rectangles() {
        let lines = [0.0, 1.0, 2.0, 3.0];
        let net = [1, 1, 0, 1, 1, 0, 0, 0, 1];
        let own = blocks(&net, [&lines, &lines]);
        assert_eq!(own, [[(0.0, 2.0), (0.0, 2.0)], [(2.0, 3.0), (2.0, 3.0)]]);
    }
}
