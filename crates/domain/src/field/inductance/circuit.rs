//! How a fast current spreads over pieces of copper that all induce in each
//! other. It takes the ways with the least energy, which is what makes the
//! voltage around each loop zero.

use std::collections::{BTreeMap, VecDeque};

/// A loop with less than this share of what its pieces have one by one is copper
/// that is there twice. It changes nothing, or it is an error of the formulas,
/// which do not hold for two pieces that cross.
const TWICE: [f64; 5] = [0.01, 0.03, 0.1, 0.3, 1.0];
/// More amperes in one piece come from such an error. The next larger share is
/// taken then, and with the last one the current takes a single way.
const MOST_AMPS: f64 = 3.0;
/// Squares of a pour lie beside each other and not on each other, so a loop of them
/// with little is a real one. It gets this part of the share, for what is left by
/// rounding.
const OF_SQUARES: f64 = 1e-3;

/// Pieces between nodes, and where their currents come out.
pub struct Circuit {
    /// Between each two pieces, row by row, in nH.
    nh: Vec<f64>,
    count: usize,
    /// For each node the piece that leads to the end by the fewest steps, its
    /// direction, and the node behind it.
    next: Vec<Option<(usize, f64, usize)>>,
    /// The other pieces, each with the way back through the first ones.
    loops: Vec<Loop>,
    /// What one ampere in a loop induces in each piece.
    flux: Vec<Vec<f64>>,
    /// What the pieces of each loop have without each other.
    alone: Vec<f64>,
    /// So many loops at the front are closed by squares of pours.
    squares: usize,
    /// The lower triangle of the loops among themselves.
    table: Vec<Vec<f64>>,
}

/// Pieces with the direction in which they are passed.
type Loop = Vec<(usize, f64)>;

/// One ampere from a node to the end.
#[derive(Debug, Clone, PartialEq)]
pub struct Spread {
    pub nh: f64,
    /// In each piece, from its first end to the second.
    pub amps: Vec<f64>,
    /// What each piece has of the whole, with its share of what it has in common
    /// with others.
    pub parts: Vec<f64>,
}

impl Circuit {
    /// `mutual` gives what two pieces have in common, by their places in `ends`, and
    /// `is_square` says which ones are from square to square in a pour.
    pub fn new(
        nodes: usize,
        ends: &[[usize; 2]],
        end: usize,
        is_square: impl Fn(usize) -> bool,
        mutual: impl Fn(usize, usize) -> f64,
    ) -> Self {
        let count = ends.len();
        let mut nh = vec![0.0; count * count];
        for one in 0..count {
            for other in one..count {
                let own = mutual(one, other);
                nh[one * count + other] = own;
                nh[other * count + one] = own;
            }
        }

        let mut near: Vec<Vec<usize>> = vec![Vec::new(); nodes];
        for (piece, [a, b]) in ends.iter().enumerate() {
            near[*a].push(piece);
            near[*b].push(piece);
        }
        let mut next = vec![None; nodes];
        let mut is_reached = vec![false; nodes];
        let mut is_way = vec![false; count];
        is_reached[end] = true;
        let mut open = VecDeque::from([end]);
        while let Some(node) = open.pop_front() {
            for piece in &near[node] {
                let [a, b] = ends[*piece];
                let (other, sign) = if a == node { (b, -1.0) } else { (a, 1.0) };
                if !is_reached[other] {
                    is_reached[other] = true;
                    is_way[*piece] = true;
                    next[other] = Some((*piece, sign, node));
                    open.push_back(other);
                }
            }
        }
        let mut own = Self {
            nh,
            count,
            next,
            loops: Vec::new(),
            flux: Vec::new(),
            alone: Vec::new(),
            squares: 0,
            table: Vec::new(),
        };
        let closing = |piece: &usize| {
            let [a, b] = ends[*piece];
            a != b && !is_way[*piece] && is_reached[a]
        };
        let (squares, others): (Vec<usize>, Vec<usize>) =
            (0..count).filter(closing).partition(|own| is_square(*own));
        own.squares = squares.len();
        for piece in squares.into_iter().chain(others) {
            let [a, b] = &ends[piece];
            let mut around = BTreeMap::from([(piece, 1.0)]);
            for (other, sign) in own.way(*b) {
                *around.entry(other).or_insert(0.0) += sign;
            }
            for (other, sign) in own.way(*a) {
                *around.entry(other).or_insert(0.0) -= sign;
            }
            around.retain(|_, sign| *sign != 0.0);
            own.loops.push(around.into_iter().collect());
        }
        own.flux = own.loops.iter().map(|around| own.induced(around)).collect();
        let all = own.loops.iter().zip(&own.flux).enumerate();
        let table = all.map(|(row, (_, flux))| {
            let before = own.loops[..=row].iter();
            before.map(|other| through(other, flux)).collect()
        });
        let alone = own.loops.iter().map(|around| {
            let own = around.iter().map(|(piece, _)| own.nh[piece * (count + 1)]);
            own.sum()
        });
        (own.table, own.alone) = (table.collect(), alone.collect());

        own
    }

    /// The pieces from a node to the end, each with its direction.
    fn way(&self, from: usize) -> Loop {
        let mut own = Vec::new();
        let mut node = from;
        while let Some((piece, sign, behind)) = self.next[node] {
            own.push((piece, sign));
            node = behind;
        }
        own
    }

    /// What one ampere on a way induces in each piece.
    fn induced(&self, way: &Loop) -> Vec<f64> {
        let mut own = vec![0.0; self.count];
        for (piece, sign) in way {
            let row = &self.nh[piece * self.count..][..self.count];
            own.iter_mut()
                .zip(row)
                .for_each(|(own, nh)| *own += sign * nh);
        }
        own
    }

    /// One ampere from a node to the end. `None` when no copper leads there.
    pub fn spread(&self, from: usize) -> Option<Spread> {
        self.next[from]?;
        let first = self.way(from);
        let flux = self.induced(&first);
        let mut own = TWICE.iter().map(|share| {
            let of_squares = if *share < 1.0 {
                share * OF_SQUARES
            } else {
                *share
            };
            let least = self.alone.iter().enumerate().map(|(place, alone)| {
                let is_square = place < self.squares;
                alone * if is_square { of_squares } else { *share }
            });
            let root = root(self.table.clone(), &least.collect::<Vec<f64>>());
            self.around(&first, &flux, &root)
        });
        own.find(|own| own.amps.iter().all(|amps| amps.abs() <= MOST_AMPS))
    }

    /// The current on a way, and what the loops do against its flux.
    fn around(&self, first: &Loop, flux: &[f64], root: &[Vec<f64>]) -> Spread {
        let against = self.loops.iter().map(|around| -through(around, flux));
        let around = solved(root, against.collect());
        let mut flux = flux.to_vec();
        let mut amps = vec![0.0; self.count];
        for (piece, sign) in first {
            amps[*piece] += sign;
        }
        for ((own, way), induced) in around.iter().zip(&self.loops).zip(&self.flux) {
            for (piece, sign) in way {
                amps[*piece] += own * sign;
            }
            flux.iter_mut()
                .zip(induced)
                .for_each(|(flux, one)| *flux += own * one);
        }
        let parts: Vec<f64> = amps.iter().zip(&flux).map(|(a, b)| a * b).collect();
        Spread {
            nh: parts.iter().sum(),
            amps,
            parts,
        }
    }
}

/// What a flux in the pieces adds up to around a loop.
fn through(around: &Loop, flux: &[f64]) -> f64 {
    around.iter().map(|(piece, sign)| sign * flux[*piece]).sum()
}

/// The Cholesky root of a lower triangle. A loop with less than the `least` becomes
/// so stiff that nothing flows in it.
fn root(mut table: Vec<Vec<f64>>, least: &[f64]) -> Vec<Vec<f64>> {
    for row in 0..table.len() {
        let (above, own) = table.split_at_mut(row);
        let own = &mut own[0];
        for (column, other) in above.iter().enumerate() {
            let sum = dot(&own[..column], &other[..column]);
            own[column] = (own[column] - sum) / other[column];
        }
        let left = own[row] - dot(&own[..row], &own[..row]);
        let is_new = left > least[row];
        own[row] = if is_new { left.sqrt() } else { f64::INFINITY };
    }
    table
}

fn solved(root: &[Vec<f64>], mut own: Vec<f64>) -> Vec<f64> {
    for (row, line) in root.iter().enumerate() {
        own[row] = (own[row] - dot(&line[..row], &own[..row])) / line[row];
    }
    for (row, line) in root.iter().enumerate().rev() {
        own[row] /= line[row];
        let value = own[row];
        own[..row]
            .iter_mut()
            .zip(line)
            .for_each(|(own, factor)| *own -= factor * value);
    }
    own
}

/// In lanes, because this is where all of the time goes.
fn dot(a: &[f64], b: &[f64]) -> f64 {
    let mut lanes = [0.0; 4];
    let ((one, last), (other, end)) = (a.as_chunks::<4>(), b.as_chunks::<4>());
    let rest: f64 = last.iter().zip(end).map(|(a, b)| a * b).sum();
    for (a, b) in one.iter().zip(other) {
        for lane in 0..4 {
            lanes[lane] += a[lane] * b[lane];
        }
    }
    lanes.iter().sum::<f64>() + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(own: f64, wanted: f64) {
        assert!((own - wanted).abs() < 1e-9, "{own} instead of {wanted}");
    }

    /// Without anything in common, inductances join like resistors.
    #[test]
    fn pieces_in_a_row_add_up_and_pieces_side_by_side_share_the_current() {
        let ends = [[0, 1], [1, 2], [2, 1], [2, 3], [4, 5]];
        let own = [1.0, 2.0, 3.0, 4.0, 1.0];
        let circuit = Circuit::new(
            6,
            &ends,
            3,
            |_| false,
            |a, b| if a == b { own[a] } else { 0.0 },
        );
        let found = circuit.spread(0).unwrap();
        near(found.nh, 1.0 + 6.0 / 5.0 + 4.0);
        near(found.amps[1], 0.6);
        near(found.amps[2], -0.4);
        near(found.parts.iter().sum(), found.nh);
        near(circuit.spread(1).unwrap().nh, 6.0 / 5.0 + 4.0);
        assert_eq!(circuit.spread(4), None);
    }

    #[test]
    fn two_vias_close_to_each_other_are_worth_less_than_two() {
        let both = |mutual: f64| {
            let nh = |a, b| if a == b { 1.0 } else { mutual };
            let circuit = Circuit::new(2, &[[0, 1], [0, 1]], 1, |_| false, nh);
            circuit.spread(0).unwrap().nh
        };
        near(both(0.0), 0.5);
        near(both(0.4), 0.7);
    }

    #[test]
    fn the_current_through_a_bridge_is_that_of_the_textbook() {
        // As in the test of the resistors: 1 and 2 above, 3 and 4 below, 5 between.
        let ends = [[0, 1], [1, 3], [0, 2], [2, 3], [1, 2]];
        let circuit = Circuit::new(
            4,
            &ends,
            3,
            |_| false,
            |a, b| match a == b {
                true => (a + 1) as f64,
                false => 0.0,
            },
        );
        near(circuit.spread(0).unwrap().nh, 155.0 / 74.0);
    }

    #[test]
    fn the_same_copper_twice_is_worth_as_much_as_once() {
        let ends = [[0, 1], [0, 1], [1, 2], [1, 2]];
        let nh = |a: usize, b: usize| f64::from(u8::from(a / 2 == b / 2));
        let found = Circuit::new(3, &ends, 2, |_| false, nh).spread(0).unwrap();
        near(found.nh, 2.0);
        // Nor does it matter when the numbers belong to no real copper.
        let nh = |a, b| if a == b { 1.0 } else { 2.0 };
        near(
            Circuit::new(2, &ends[..2], 1, |_| false, nh)
                .spread(0)
                .unwrap()
                .nh,
            1.0,
        );
    }
}
