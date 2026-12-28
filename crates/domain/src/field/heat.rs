//! Heat in a whole board: from parts or from a current, through copper and
//! insulation, into the air.

use std::collections::BTreeMap;

use crate::geometry::{
    board_window, boundary_segments, contains, outline_window, BoardGeometry, Point, Source,
};

use super::flow::Spot;
use super::plate::{area, cell, cells_of, levels, rounded, step_of, wall, Kinds, Level};
use super::{
    cover, is_copper, lines, Barrel, Bricks, Diffusion, Edge, Face, Nodes, Side, Sizes, Stack,
    LINES,
};

/// In watts per metre and kelvin.
const COPPER_WATTS: f64 = 390.0;
/// FR4 from one side to the other. Along it, it is a little more.
const BOARD_WATTS: f64 = 0.3;
/// Insulation thicker than this gets two bricks.
const THICK_MM: f64 = 0.6;
/// Each step of a source is so many times the one below.
const SOURCE_STEP: f64 = 1.25;

/// The question for the solver, and what is needed to read its answer.
#[derive(Debug, Clone)]
pub struct Heat {
    pub question: Diffusion,
    nodes: Nodes,
    levels: Vec<Level>,
    /// The size of the smallest cell in millimetres.
    pub step: f64,
}

/// Where it is how warm, above the air.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Warm {
    pub at: Point,
    pub layer: usize,
    pub kelvin: f64,
}

/// The power of a part, spread over its pads.
pub fn pad_spots(board: &BoardGeometry, stack: &Stack, shapes: &[usize], watts: f64) -> Vec<Spot> {
    const ACROSS: usize = 20;
    let mut own = Vec::new();
    for shape in shapes.iter().map(|index| &board.shapes[*index]) {
        let Some(layer) = stack.layer(&shape.layer) else {
            continue;
        };
        let layer = &stack.copper[layer];
        let window = outline_window(&shape.occupied);
        let (dx, dy) = (
            window.width() / ACROSS as f64,
            window.height() / ACROSS as f64,
        );
        for index in 0..ACROSS * ACROSS {
            let (column, row) = (index % ACROSS, index / ACROSS);
            let x = window.x_min + (column as f64 + 0.5) * dx;
            let y = window.y_min + (row as f64 + 0.5) * dy;
            if contains(&shape.occupied, Point::new(x, y)) {
                own.push(Spot {
                    at: [x, y, (layer.top + layer.bottom) / 2.0],
                    watts: dx * dy,
                });
            }
        }
    }
    let whole: f64 = own.iter().map(|spot| spot.watts).sum();
    for spot in &mut own {
        spot.watts *= watts / whole;
    }
    own
}

impl Heat {
    /// `air` is what each square metre gives away for each kelvin.
    pub fn new(
        board: &BoardGeometry,
        stack: &Stack,
        spots: &[Spot],
        air: f64,
        most: usize,
    ) -> Self {
        let window = board_window(board);
        let (z, levels) = levels(stack, THICK_MM);
        // Fine cells where the heat comes from, and as many as there can be.
        let near = |axis: usize| {
            let mut own: Vec<i64> = spots
                .iter()
                .map(|spot| (spot.at[axis] * 2.0) as i64)
                .collect();
            own.sort_unstable();
            own.dedup();
            let mut spans: Vec<(f64, f64)> = Vec::new();
            for bin in own {
                let (from, to) = (bin as f64 / 2.0, bin as f64 / 2.0 + 0.5);
                match spans.last_mut() {
                    Some(last) if last.1 >= from => last.1 = to,
                    _ => spans.push((from, to)),
                }
            }
            spans
        };
        let features = [near(0), near(1)];
        let edges = [straight_edges(board, 0), straight_edges(board, 1)];
        let mut fine = 0.15;
        let (x, y) = loop {
            let along = |axis: usize, from: f64, to: f64| {
                let sizes = Sizes {
                    fine,
                    // A cell at the edge of copper counts as a poorer conductor of
                    // its whole width, so cells have to be small everywhere.
                    coarse: fine * 2.0,
                    growth: 0.15,
                    features: features[axis].clone(),
                };
                let mut fixed = edges[axis].clone();
                fixed.retain(|at| (from..to).contains(at));
                fixed.extend([from, to]);
                lines(&fixed, &sizes, fine * 0.7)
            };
            let x = along(0, window.x_min, window.x_max);
            let y = along(1, window.y_min, window.y_max);
            if x.len() * y.len() * levels.len() <= most {
                break (x, y);
            }
            fine *= 1.1;
        };
        let mut bricks = Bricks::new(x, y, z);
        let is_board = inside(board, &bricks);
        let [columns, rows, _] = bricks.counts();

        // How well each brick conducts.
        let mut walls: BTreeMap<(usize, usize, usize), f64> = BTreeMap::new();
        for barrel in Barrel::all(board) {
            let cells = cells_of(&barrel, &bricks.x, &bricks.y);
            let whole: f64 = cells
                .iter()
                .map(|own| area(&bricks.x, &bricks.y, *own))
                .sum();
            for slab in barrel.layers.0..barrel.layers.1 {
                for (column, row) in &cells {
                    *walls.entry((*column, *row, slab)).or_default() += wall(&barrel) / whole;
                }
            }
        }
        let mut shares = vec![vec![0.0; columns * rows]; stack.copper.len()];
        for (own, layer) in shares.iter_mut().zip(&stack.copper) {
            let ends = [bricks.x.as_slice(), bricks.y.as_slice()];
            cover(
                board,
                &layer.name,
                ends,
                LINES,
                |_| true,
                |column, row, _, share| {
                    own[row * columns + column] += share;
                },
            );
        }
        // What comes from each brick, in watts per cubic metre.
        let mut watts: BTreeMap<usize, f64> = BTreeMap::new();
        for spot in spots {
            let place = [
                cell(&bricks.x, spot.at[0]),
                cell(&bricks.y, spot.at[1]),
                cell(&bricks.z, spot.at[2]),
            ];
            *watts.entry(bricks.index(place)).or_default() += spot.watts;
        }
        let density = |brick: usize| {
            watts
                .get(&brick)
                .map_or(0.0, |own| own / bricks.volume(brick))
        };
        let most = watts
            .keys()
            .map(|brick| density(*brick))
            .fold(0.0, f64::max);
        let step = |density: f64| match density > most * 1e-5 {
            true => most * SOURCE_STEP.powf((density / most).log(SOURCE_STEP).round()),
            false => 0.0,
        };
        let whole: f64 = watts.values().sum();
        let kept = watts
            .keys()
            .map(|brick| step(density(*brick)) * bricks.volume(*brick));
        let scale = whole / kept.sum::<f64>().max(1e-30);

        let mut kinds = Kinds::default();
        let mut body = vec![0; bricks.body.len()];
        for (brick, own) in body.iter_mut().enumerate() {
            let [column, row, level] = bricks.place(brick);
            let flat = row * columns + column;
            // Heat of a pad at the edge must not get lost.
            if !is_board[flat] && !watts.contains_key(&brick) {
                continue;
            }
            let share = match levels[level] {
                Level::Copper(layer) => step_of(shares[layer][flat].min(1.0)),
                Level::Slab(slab) => {
                    let own = walls.get(&(column, row, slab)).copied();
                    rounded(own.unwrap_or(0.0).min(1.0))
                }
            };
            let conductivity = share * COPPER_WATTS + (1.0 - share) * BOARD_WATTS;
            *own = kinds.body(conductivity, step(density(brick)) * scale);
        }
        bricks.body = body;
        let mut faces = Vec::new();
        for brick in bricks.filled() {
            for side in [Side::Down, Side::Up] {
                let beyond = bricks.beyond(brick, side);
                if beyond.is_none_or(|own| bricks.body[own] == 0) {
                    faces.push(Face {
                        brick,
                        side,
                        edge: 0,
                    });
                }
            }
        }
        Self {
            nodes: bricks.nodes(),
            question: Diffusion {
                bricks,
                bodies: kinds.bodies,
                faces,
                edges: vec![Edge::Air(air)],
            },
            levels,
            step: fine,
        }
    }

    /// The warmest copper.
    pub fn hottest(&self, values: &[f64]) -> Option<Warm> {
        let bricks = &self.question.bricks;
        let copper = bricks.filled().filter_map(|brick| {
            let Level::Copper(layer) = self.levels[bricks.place(brick)[2]] else {
                return None;
            };
            let [x, y, _] = bricks.middle(brick);
            Some(Warm {
                at: Point::new(x, y),
                layer,
                kelvin: self.mean(values, brick),
            })
        });
        copper.max_by(|a, b| a.kelvin.total_cmp(&b.kelvin))
    }

    /// The mean at some spots, and the most.
    pub fn at(&self, values: &[f64], spots: &[Spot]) -> (f64, f64) {
        let bricks = &self.question.bricks;
        let (mut sum, mut whole, mut most) = (0.0, 0.0, 0.0_f64);
        for spot in spots {
            let brick = bricks.index([
                cell(&bricks.x, spot.at[0]),
                cell(&bricks.y, spot.at[1]),
                cell(&bricks.z, spot.at[2]),
            ]);
            let own = self.mean(values, brick);
            sum += own * spot.watts;
            whole += spot.watts;
            most = most.max(own);
        }
        (sum / whole.max(1e-30), most)
    }

    fn mean(&self, values: &[f64], brick: usize) -> f64 {
        let nodes = self.question.bricks.brick_nodes(&self.nodes, brick);
        nodes.iter().map(|node| values[*node as usize]).sum::<f64>() / 8.0
    }
}

/// Where large copper ends in a straight line across an axis. With lines of the
/// grid there no cell is copper only in part.
fn straight_edges(board: &BoardGeometry, axis: usize) -> Vec<f64> {
    const LEAST_MM: f64 = 2.0;
    const MOST: usize = 60;
    let copper = board.shapes.iter().filter(|shape| {
        is_copper(shape) && matches!(shape.source, Source::Zone | Source::Pad | Source::Graphic)
    });
    let mut own: Vec<(f64, f64)> = Vec::new();
    for shape in copper {
        let window = outline_window(&shape.occupied);
        if window.longer_side() < LEAST_MM {
            continue;
        }
        for (a, b) in boundary_segments(&shape.occupied) {
            let (at, off, length) = match axis {
                0 => (a.x, a.x - b.x, a.y - b.y),
                _ => (a.y, a.y - b.y, a.x - b.x),
            };
            if off.abs() < 1e-6 && length.abs() >= LEAST_MM {
                own.push((at, length.abs()));
            }
        }
    }
    own.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut kept: Vec<f64> = Vec::new();
    for (at, _) in own {
        if kept.len() < MOST && kept.iter().all(|other| (at - other).abs() > 0.1) {
            kept.push(at);
        }
    }
    kept
}

/// Which columns of bricks are board: in an outline and not in a cutout.
fn inside(board: &BoardGeometry, bricks: &Bricks) -> Vec<bool> {
    let edges = board
        .shapes
        .iter()
        .filter(|shape| shape.source == Source::Edge);
    let (outlines, cutouts): (Vec<_>, Vec<_>) = edges.partition(|shape| shape.inset);
    let [columns, rows, _] = bricks.counts();
    let mut own = Vec::with_capacity(columns * rows);
    for row in 0..rows {
        for column in 0..columns {
            let [x, y, _] = bricks.middle(bricks.index([column, row, 0]));
            let at = Point::new(x, y);
            let is_in = |shape: &&crate::geometry::Shape| contains(&shape.occupied, at);
            let is_on = outlines.is_empty() || outlines.iter().any(is_in);
            own.push(is_on && !cutouts.iter().any(is_in));
        }
    }
    own
}

#[cfg(test)]
mod tests {
    use super::super::copper::tests::{board, shape};
    use super::*;
    use crate::geometry::{rectangle, BoardFacts};

    fn plate() -> BoardGeometry {
        let square = |side| rectangle(Point::new(20.0, 20.0), side, side);
        let mut outline = shape(Source::Edge, "Edge.Cuts", "", square(40.0));
        outline.inset = true;
        let slot = rectangle(Point::new(35.0, 20.0), 4.0, 20.0);
        board(
            &["F.Cu", "B.Cu"],
            vec![
                outline,
                shape(Source::Edge, "Edge.Cuts", "", slot),
                shape(Source::Pad, "F.Cu", "A", square(2.0)),
                shape(Source::Zone, "B.Cu", "GND", square(38.0)),
            ],
        )
    }

    #[test]
    fn all_the_heat_goes_in_and_there_is_none_in_a_cutout() {
        let own = plate();
        let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
        let spots = pad_spots(&own, &stack, &[2], 1.5);
        assert!((spots.iter().map(|spot| spot.watts).sum::<f64>() - 1.5).abs() < 1e-9);
        let heat = Heat::new(&own, &stack, &spots, 10.0, 20_000);
        let bricks = &heat.question.bricks;
        assert!(bricks.body.len() <= 20_000);
        let watts = bricks.filled().map(|brick| {
            let body = heat.question.bodies[usize::from(bricks.body[brick]) - 1];
            body.source * bricks.volume(brick)
        });
        let watts: f64 = watts.sum();
        assert!((watts - 1.5).abs() < 1e-9, "{watts}");
        // Both sides of the board, without the slot.
        let faces = heat.question.faces.iter();
        let area: f64 = faces.map(|face| bricks.area(face.brick, face.side)).sum();
        let wanted = 2.0 * (1600.0 - 80.0) * 1e-6;
        assert!((area / wanted - 1.0).abs() < 0.05, "{area}");
    }

    #[test]
    fn the_warmest_place_is_found() {
        let own = plate();
        let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
        let spots = pad_spots(&own, &stack, &[2], 1.0);
        let heat = Heat::new(&own, &stack, &spots, 10.0, 20_000);
        let bricks = &heat.question.bricks;
        let values: Vec<f64> = (0..heat.nodes.len())
            .map(|node| {
                let [x, y, z] = bricks.node_place(&heat.nodes, node);
                50.0 - (x - 20.0).hypot(y - 20.0) + z
            })
            .collect();
        let own = heat.hottest(&values).unwrap();
        assert!(own.at.x - 20.0 < 1.0 && own.at.y - 20.0 < 1.0, "{own:?}");
        assert_eq!(own.layer, 0);
        let (mean, most) = heat.at(&values, &spots);
        assert!(
            mean < most && most <= own.kelvin && mean > 49.0,
            "{mean} {most}"
        );
    }
}
