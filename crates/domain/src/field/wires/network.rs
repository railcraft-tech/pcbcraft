//! The voltages in a net of resistors.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

/// Resistors as conductances between nodes, from 0.
pub struct Network {
    near: Vec<BTreeMap<usize, f64>>,
}

/// A node that is no longer there, with what it was joined to.
struct Gone {
    node: usize,
    near: Vec<(usize, f64)>,
    whole: f64,
    amps: f64,
}

/// From so many neighbours on, a table is faster than a map for each node. The
/// last nodes of a net with planes are all joined to most of the others.
const MANY: usize = 24;
/// A bigger table takes more time than it saves.
const MOST_IN_TABLE: usize = 1500;

impl Network {
    pub fn new(nodes: usize, resistors: impl IntoIterator<Item = ([usize; 2], f64)>) -> Self {
        let mut near = vec![BTreeMap::new(); nodes];
        for ([a, b], siemens) in resistors {
            // A track without a width joins nothing.
            if a != b && siemens > 0.0 {
                *near[a].entry(b).or_default() += siemens;
                *near[b].entry(a).or_default() += siemens;
            }
        }
        Self { near }
    }

    /// The voltage of each node when `amps` go into some of them and come out at
    /// `ground`. `None` when no way leads there. It takes the nodes away one by
    /// one, the ones with the fewest neighbours first, so it needs no luck to
    /// come to an end.
    pub fn volts(mut self, ground: usize, amps: &[(usize, f64)]) -> Option<Vec<f64>> {
        let count = self.near.len();
        let mut into = vec![0.0; count];
        for (node, own) in amps {
            into[*node] += own;
        }
        let mut next: BinaryHeap<_> = (0..count)
            .filter(|node| *node != ground)
            .map(|node| Reverse((self.near[node].len(), node)))
            .collect();
        let mut is_gone = vec![false; count];
        is_gone[ground] = true;
        let mut gone: Vec<Gone> = Vec::with_capacity(count);
        while let Some(Reverse((size, node))) = next.pop() {
            if is_gone[node] {
                continue;
            }
            if size != self.near[node].len() {
                next.push(Reverse((self.near[node].len(), node)));
                continue;
            }
            if size >= MANY && count - 1 - gone.len() <= MOST_IN_TABLE {
                break;
            }
            is_gone[node] = true;
            let own = self.take(node, &mut into);
            if own.near.is_empty() && own.amps != 0.0 {
                return None;
            }
            gone.push(own);
        }
        let mut volts = vec![0.0; count];
        let mut left: Vec<usize> = (0..count).filter(|node| !is_gone[*node]).collect();
        left.push(ground);
        let found = Table::new(&self, &left).volts(left.iter().map(|node| into[*node]))?;
        for (node, own) in left.iter().zip(found) {
            volts[*node] = own;
        }
        for own in gone.iter().rev().filter(|own| own.whole > 0.0) {
            let near = own.near.iter();
            let sum: f64 = near.map(|(other, siemens)| siemens * volts[*other]).sum();
            volts[own.node] = (sum + own.amps) / own.whole;
        }
        Some(volts)
    }

    /// Joins the neighbours of a node to each other as the node did.
    fn take(&mut self, node: usize, into: &mut [f64]) -> Gone {
        let near: Vec<(usize, f64)> = std::mem::take(&mut self.near[node]).into_iter().collect();
        let whole: f64 = near.iter().map(|(_, siemens)| siemens).sum();
        for (index, (a, one)) in near.iter().enumerate() {
            self.near[*a].remove(&node);
            into[*a] += into[node] * one / whole;
            for (b, other) in &near[index + 1..] {
                let siemens = one * other / whole;
                *self.near[*a].entry(*b).or_default() += siemens;
                *self.near[*b].entry(*a).or_default() += siemens;
            }
        }
        Gone {
            node,
            near,
            whole,
            amps: into[node],
        }
    }
}

/// Nodes of which most are joined to most others. The last one is the ground.
struct Table {
    size: usize,
    /// Between each two, row by row. Only the ones right of the diagonal count.
    siemens: Vec<f64>,
}

impl Table {
    fn new(network: &Network, nodes: &[usize]) -> Self {
        let size = nodes.len();
        let mut place = vec![usize::MAX; network.near.len()];
        for (index, node) in nodes.iter().enumerate() {
            place[*node] = index;
        }
        let mut siemens = vec![0.0; size * size];
        for (row, node) in nodes.iter().enumerate() {
            for (other, own) in &network.near[*node] {
                siemens[row * size + place[*other]] = *own;
            }
        }
        Self { size, siemens }
    }

    /// The same as [`Network::volts`], in the order of the table.
    fn volts(mut self, amps: impl Iterator<Item = f64>) -> Option<Vec<f64>> {
        let size = self.size;
        let mut into: Vec<f64> = amps.collect();
        let mut wholes = vec![0.0; size];
        for node in 0..size - 1 {
            let (above, below) = self.siemens.split_at_mut((node + 1) * size);
            let own = &above[node * size..];
            let whole: f64 = own[node + 1..].iter().sum();
            wholes[node] = whole;
            if whole <= 0.0 {
                if into[node] != 0.0 {
                    return None;
                }
                continue;
            }
            for (other, row) in below.chunks_exact_mut(size).enumerate() {
                let other = node + 1 + other;
                let share = own[other] / whole;
                if share > 0.0 {
                    into[other] += into[node] * share;
                    let both = row[other + 1..].iter_mut().zip(&own[other + 1..]);
                    both.for_each(|(siemens, own)| *siemens += share * own);
                }
            }
        }
        let mut volts = vec![0.0; size];
        for node in (0..size - 1).rev().filter(|node| wholes[*node] > 0.0) {
            let own = &self.siemens[node * size..][node + 1..size];
            let near = own.iter().zip(&volts[node + 1..]);
            let sum: f64 = near.map(|(siemens, volts)| siemens * volts).sum();
            volts[node] = (sum + into[node]) / wholes[node];
        }
        Some(volts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Large enough for the table, with a hole and with an island.
    #[test]
    fn a_plane_of_squares_gives_each_node_what_goes_into_it() {
        const SIDE: usize = 60;
        let at = |x: usize, y: usize| y * SIDE + x;
        let mut resistors = Vec::new();
        for y in 0..SIDE {
            for x in 0..SIDE {
                let siemens = 1.0 + (x * 7 + y * 13) as f64 % 5.0;
                if x + 1 < SIDE && x != 30 {
                    resistors.push(([at(x, y), at(x + 1, y)], siemens));
                }
                if y + 1 < SIDE {
                    resistors.push(([at(x, y), at(x, y + 1)], 1.0 / siemens));
                }
            }
        }
        // The one way between the two halves.
        resistors.push(([at(30, 9), at(31, 9)], 1e3));
        let amps = [(at(2, 50), 3.0), (at(55, 40), 1.5)];
        let volts = Network::new(SIDE * SIDE + 1, resistors.clone());
        let volts = volts.volts(at(59, 0), &amps).unwrap();
        let mut into = vec![0.0; SIDE * SIDE];
        for ([a, b], siemens) in resistors {
            let through = (volts[a] - volts[b]) * siemens;
            into[a] += through;
            into[b] -= through;
        }
        into[at(2, 50)] -= 3.0;
        into[at(55, 40)] -= 1.5;
        into[at(59, 0)] += 4.5;
        assert!(into.iter().all(|own| own.abs() < 1e-9));
        // All of the first current goes over the bridge.
        let drop = volts[at(30, 9)] - volts[at(31, 9)];
        assert!((drop - 3e-3).abs() < 1e-9, "{drop}");
    }

    #[test]
    fn a_bridge_of_resistors_has_the_voltages_of_the_textbook() {
        // 1 A from 0 to 3 through 1 and 2 ohms above, 3 and 4 below, and 5
        // between the middles.
        let resistors = [
            ([0, 1], 1.0),
            ([1, 3], 1.0 / 2.0),
            ([0, 2], 1.0 / 3.0),
            ([2, 3], 1.0 / 4.0),
            ([1, 2], 1.0 / 5.0),
        ];
        let volts = Network::new(5, resistors).volts(3, &[(0, 1.0)]).unwrap();
        // By hand: G · v = i for the nodes 0, 1, and 2.
        let into = |node: usize| -> f64 {
            let own = resistors.iter().map(|([a, b], siemens)| match node {
                _ if node == *a => (volts[*b] - volts[*a]) * siemens,
                _ if node == *b => (volts[*a] - volts[*b]) * siemens,
                _ => 0.0,
            });
            own.sum()
        };
        assert!((into(0) + 1.0).abs() < 1e-12, "{volts:?}");
        assert!(into(1).abs() < 1e-12 && into(2).abs() < 1e-12, "{volts:?}");
        assert!((into(3) - 1.0).abs() < 1e-12, "{volts:?}");
        assert!((volts[0] - 155.0 / 74.0).abs() < 1e-12, "{volts:?}");
    }

    #[test]
    fn a_branch_without_an_end_has_one_voltage_and_an_island_has_none() {
        let resistors = [([0, 1], 1.0), ([1, 2], 1e-3), ([2, 3], 1e6), ([4, 5], 1.0)];
        let volts = Network::new(6, resistors);
        let volts = volts.volts(0, &[(1, 2.0)]).unwrap();
        assert!((volts[1] - 2.0).abs() < 1e-12);
        assert!((volts[3] - volts[1]).abs() < 1e-12);
        let none = Network::new(6, resistors).volts(0, &[(4, 1.0)]);
        assert_eq!(none, None);
        // A track without a width joins nothing.
        let thin = Network::new(3, [([0, 1], 0.0), ([1, 2], 1.0)]);
        assert_eq!(thin.volts(0, &[(2, 1.0)]), None);
    }
}
