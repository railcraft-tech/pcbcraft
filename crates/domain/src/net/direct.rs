//! Pin-to-pin joins along copper. A third pin on the path splits the join.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::geometry::{PieceKind, Point, TrackLayout, TrackPiece, JOIN_MM};
use crate::net::{Connection, Pin};

/// A track end this close to a pad still lands on that pad.
const PAD_SNAP_MM: f64 = 0.05;

/// Undirected copper joins between pins of `name`. A pour is not a join.
pub fn direct_connections(name: &str, pins: &[Pin], layout: &TrackLayout) -> Vec<Connection> {
    let terminals = terminals(name, pins, layout);
    if terminals.len() < 2 {
        return Vec::new();
    }
    let graph = copper_graph(name, layout);
    let mut attached: Vec<Vec<Key>> = Vec::new();
    let mut pins_at: HashMap<Key, Vec<usize>> = HashMap::new();
    for (index, terminal) in terminals.iter().enumerate() {
        let mut keys = Vec::new();
        for key in &graph.nodes {
            if terminal.layers.iter().any(|layer| layer == &key.layer)
                && distance(terminal.at, key.point()) <= PAD_SNAP_MM
            {
                keys.push(key.clone());
                pins_at.entry(key.clone()).or_default().push(index);
            }
        }
        attached.push(keys);
    }
    let mut pairs = HashSet::new();
    for (index, _) in terminals.iter().enumerate() {
        for other in walk(&graph, &attached, &pins_at, index) {
            let (left, right) = if index < other {
                (index, other)
            } else {
                (other, index)
            };
            pairs.insert((left, right));
        }
    }
    let mut connections: Vec<Connection> = pairs
        .into_iter()
        .map(|(left, right)| Connection {
            name: name.to_string(),
            from: terminals[left].pin.clone(),
            to: terminals[right].pin.clone(),
        })
        .collect();
    connections.sort_by(|left, right| {
        pin_ord(&left.from)
            .cmp(&pin_ord(&right.from))
            .then(pin_ord(&left.to).cmp(&pin_ord(&right.to)))
    });
    connections
}

struct Terminal {
    pin: Pin,
    at: Point,
    layers: Vec<String>,
}

struct Graph {
    nodes: Vec<Key>,
    adjacent: Vec<Vec<usize>>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    x: i64,
    y: i64,
    layer: String,
}

impl Key {
    fn point(&self) -> Point {
        Point::new(self.x as f64 * JOIN_MM, self.y as f64 * JOIN_MM)
    }
}

fn terminals(name: &str, pins: &[Pin], layout: &TrackLayout) -> Vec<Terminal> {
    let mut terminals = Vec::new();
    for pad in layout.pads.iter().filter(|pad| pad.net == name) {
        if let Some(existing) = terminals.iter_mut().find(|terminal: &&mut Terminal| {
            terminal.pin.reference == pad.reference && terminal.pin.number == pad.number
        }) {
            for layer in &pad.layers {
                if !existing.layers.iter().any(|have| have == layer) {
                    existing.layers.push(layer.clone());
                }
            }
            continue;
        }
        let name_on_pin = pins
            .iter()
            .find(|pin| pin.reference == pad.reference && pin.number == pad.number)
            .map(|pin| pin.name.clone())
            .unwrap_or_default();
        terminals.push(Terminal {
            pin: Pin {
                reference: pad.reference.clone(),
                number: pad.number.clone(),
                name: name_on_pin,
            },
            at: pad.at,
            layers: pad.layers.clone(),
        });
    }
    terminals
}

fn copper_graph(name: &str, layout: &TrackLayout) -> Graph {
    let mut index_of: HashMap<Key, usize> = HashMap::new();
    let mut nodes = Vec::new();
    let mut adjacent: Vec<Vec<usize>> = Vec::new();
    for piece in layout.pieces.iter().filter(|piece| piece.net == name) {
        let (start, end, layer) = ends(piece);
        connect(
            key(start, &layer),
            key(end, &layer),
            &mut index_of,
            &mut nodes,
            &mut adjacent,
        );
    }
    for via in layout.vias.iter().filter(|via| via.net == name) {
        let mut previous: Option<Key> = None;
        for layer in &via.layers {
            let here = key(via.at, layer);
            if let Some(before) = previous {
                connect(
                    before,
                    here.clone(),
                    &mut index_of,
                    &mut nodes,
                    &mut adjacent,
                );
            }
            previous = Some(here);
        }
    }
    Graph { nodes, adjacent }
}

fn connect(
    left: Key,
    right: Key,
    index_of: &mut HashMap<Key, usize>,
    nodes: &mut Vec<Key>,
    adjacent: &mut Vec<Vec<usize>>,
) {
    let left = node(left, index_of, nodes, adjacent);
    let right = node(right, index_of, nodes, adjacent);
    if left != right {
        adjacent[left].push(right);
        adjacent[right].push(left);
    }
}

fn node(
    key: Key,
    index_of: &mut HashMap<Key, usize>,
    nodes: &mut Vec<Key>,
    adjacent: &mut Vec<Vec<usize>>,
) -> usize {
    if let Some(index) = index_of.get(&key) {
        return *index;
    }
    let index = nodes.len();
    index_of.insert(key.clone(), index);
    nodes.push(key);
    adjacent.push(Vec::new());
    index
}

fn ends(piece: &TrackPiece) -> (Point, Point, String) {
    match piece.kind {
        PieceKind::Segment { start, end } => (start, end, piece.layer.clone()),
        PieceKind::Arc { start, end, .. } => (start, end, piece.layer.clone()),
    }
}

fn key(point: Point, layer: &str) -> Key {
    Key {
        x: (point.x / JOIN_MM).round() as i64,
        y: (point.y / JOIN_MM).round() as i64,
        layer: layer.to_string(),
    }
}

fn walk(
    graph: &Graph,
    attached: &[Vec<Key>],
    pins_at: &HashMap<Key, Vec<usize>>,
    start: usize,
) -> Vec<usize> {
    let mut seen = HashSet::new();
    let mut queue = VecDeque::new();
    for key in &attached[start] {
        if let Some(index) = graph.nodes.iter().position(|node| node == key) {
            if seen.insert(index) {
                queue.push_back(index);
            }
        }
    }
    let mut found = Vec::new();
    while let Some(index) = queue.pop_front() {
        let here = &graph.nodes[index];
        if let Some(owners) = pins_at.get(here) {
            let mut blocked = false;
            for owner in owners {
                if *owner != start && !found.contains(owner) {
                    found.push(*owner);
                    blocked = true;
                }
            }
            if blocked {
                continue;
            }
        }
        for next in &graph.adjacent[index] {
            if seen.insert(*next) {
                queue.push_back(*next);
            }
        }
    }
    found
}

fn distance(left: Point, right: Point) -> f64 {
    let dx = left.x - right.x;
    let dy = left.y - right.y;
    (dx * dx + dy * dy).sqrt()
}

fn pin_ord(pin: &Pin) -> (String, u8, u64, String) {
    let number = pin.number.trim();
    if let Ok(value) = number.parse::<u64>() {
        (pin.reference.to_ascii_uppercase(), 0, value, String::new())
    } else {
        (
            pin.reference.to_ascii_uppercase(),
            1,
            0,
            number.to_ascii_uppercase(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{PadAt, ViaAt};

    fn pad(reference: &str, at: (f64, f64)) -> PadAt {
        PadAt {
            net: "GND".into(),
            reference: reference.into(),
            number: "1".into(),
            at: Point::new(at.0, at.1),
            layers: vec!["F.Cu".into()],
        }
    }

    fn segment(start: (f64, f64), end: (f64, f64)) -> TrackPiece {
        TrackPiece {
            net: "GND".into(),
            layer: "F.Cu".into(),
            width: 0.25,
            kind: PieceKind::Segment {
                start: Point::new(start.0, start.1),
                end: Point::new(end.0, end.1),
            },
        }
    }

    fn layout(pieces: Vec<TrackPiece>, pads: Vec<PadAt>, vias: Vec<ViaAt>) -> TrackLayout {
        TrackLayout { pieces, pads, vias }
    }

    fn joined(layout: &TrackLayout) -> Vec<(String, String)> {
        direct_connections("GND", &[], layout)
            .into_iter()
            .map(|connection| (connection.from.reference, connection.to.reference))
            .collect()
    }

    #[test]
    fn a_pad_in_the_middle_splits_the_run() {
        let layout = layout(
            vec![
                segment((0.0, 0.0), (1.0, 0.0)),
                segment((1.0, 0.0), (2.0, 0.0)),
            ],
            vec![
                pad("R1", (0.0, 0.0)),
                pad("R2", (1.0, 0.0)),
                pad("R3", (2.0, 0.0)),
            ],
            vec![],
        );
        assert_eq!(
            joined(&layout),
            vec![("R1".into(), "R2".into()), ("R2".into(), "R3".into())]
        );
    }

    #[test]
    fn a_junction_joins_each_pair() {
        let layout = layout(
            vec![
                segment((0.0, 0.0), (1.0, 0.0)),
                segment((1.0, 0.0), (2.0, 0.0)),
                segment((1.0, 0.0), (1.0, 1.0)),
            ],
            vec![
                pad("R1", (0.0, 0.0)),
                pad("R2", (2.0, 0.0)),
                pad("R3", (1.0, 1.0)),
            ],
            vec![],
        );
        let pairs = joined(&layout);
        assert!(pairs.contains(&("R1".into(), "R2".into())), "{pairs:?}");
        assert!(pairs.contains(&("R1".into(), "R3".into())), "{pairs:?}");
        assert!(pairs.contains(&("R2".into(), "R3".into())), "{pairs:?}");
    }

    #[test]
    fn a_via_joins_pads_on_opposite_layers() {
        let layout = layout(
            vec![
                segment((0.0, 0.0), (1.0, 0.0)),
                TrackPiece {
                    net: "GND".into(),
                    layer: "B.Cu".into(),
                    width: 0.25,
                    kind: PieceKind::Segment {
                        start: Point::new(1.0, 0.0),
                        end: Point::new(1.0, 1.0),
                    },
                },
            ],
            vec![
                pad("R1", (0.0, 0.0)),
                PadAt {
                    net: "GND".into(),
                    reference: "R2".into(),
                    number: "1".into(),
                    at: Point::new(1.0, 1.0),
                    layers: vec!["B.Cu".into()],
                },
            ],
            vec![ViaAt {
                net: "GND".into(),
                at: Point::new(1.0, 0.0),
                layers: vec!["F.Cu".into(), "B.Cu".into()],
            }],
        );
        assert_eq!(joined(&layout), vec![("R1".into(), "R2".into())]);
    }
}
