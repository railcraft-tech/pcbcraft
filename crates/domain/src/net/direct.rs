//! Pin-to-pin joins along copper. A third pin on the path splits the join.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::geometry::{
    contains, distance_to_segment, filled_separation, outline_window, stadium, Outline, PieceKind,
    Point, TrackLayout, TrackPiece, Window, JOIN_MM,
};
use crate::net::connection::pin_ord;
use crate::net::{Connection, Pin};

/// A track end this close to a pad centre still lands on that pad. Ends
/// anywhere on the pad's copper land on it too, which covers a via in the pad
/// and a track that stops at the pad edge.
const PAD_SNAP_MM: f64 = 0.05;

/// Undirected copper joins between pins of `name`. A pour is not a join.
pub fn direct_connections(name: &str, pins: &[Pin], layout: &TrackLayout) -> Vec<Connection> {
    let terminals = terminals(name, pins, layout);
    if terminals.len() < 2 {
        return Vec::new();
    }
    let graph = copper_graph(name, layout, &terminals);
    let node_index = NodeIndex::new(&graph.nodes);
    let reach = graph.reach.iter().copied().fold(JOIN_MM, f64::max);
    let mut attached: Vec<Vec<usize>> = Vec::new();
    let mut pins_at: HashMap<Key, Vec<usize>> = HashMap::new();
    for (index, terminal) in terminals.iter().enumerate() {
        let mut keys = Vec::new();
        let window = terminal.bounds().grown((reach + JOIN_MM).max(PAD_SNAP_MM));
        let mut candidates: Vec<_> = terminal
            .layers
            .iter()
            .flat_map(|layer| node_index.within(layer, window))
            .collect();
        candidates.sort_unstable();
        candidates.dedup();
        for node in candidates {
            let key = &graph.nodes[node];
            if terminal.reaches(key.point(), graph.reach[node]) {
                keys.push(node);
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
    /// Centres of the pads with this number; a part can repeat a number.
    anchors: Vec<Point>,
    outlines: Vec<Outline>,
    layers: Vec<String>,
}

impl Terminal {
    fn bounds(&self) -> Window {
        let corners = self
            .outlines
            .iter()
            .flat_map(|outline| outline_window(outline).corners());
        Window::around(self.anchors.iter().copied().chain(corners))
    }

    /// Whether copper of radius `reach` around `point` (a track end or a via)
    /// touches this pad.
    fn reaches(&self, point: Point, reach: f64) -> bool {
        if self
            .anchors
            .iter()
            .any(|anchor| distance(*anchor, point) <= PAD_SNAP_MM)
        {
            return true;
        }
        let copper = Outline::Circle {
            center: point,
            radius: reach.max(JOIN_MM),
        };
        self.outlines.iter().any(|outline| {
            contains(outline, point) || filled_separation(&copper, outline).distance <= JOIN_MM
        })
    }
}

/// Candidate nodes on each layer, sorted along both axes. Scan the shorter
/// range of the two, then apply the original copper contact test.
struct NodeIndex<'a> {
    nodes: &'a [Key],
    by_layer: HashMap<&'a str, [Vec<usize>; 2]>,
}

impl<'a> NodeIndex<'a> {
    fn new(nodes: &'a [Key]) -> Self {
        let mut by_layer = HashMap::<_, [Vec<usize>; 2]>::new();
        for (index, node) in nodes.iter().enumerate() {
            let [x, y] = by_layer.entry(node.layer.as_str()).or_default();
            x.push(index);
            y.push(index);
        }
        for [x, y] in by_layer.values_mut() {
            x.sort_unstable_by_key(|&index| nodes[index].x);
            y.sort_unstable_by_key(|&index| nodes[index].y);
        }
        Self { nodes, by_layer }
    }

    fn within(&self, layer: &str, window: Window) -> impl Iterator<Item = usize> + '_ {
        let candidates = self.by_layer.get(layer).map_or(&[][..], |[x, y]| {
            let range = |sorted: &[usize], axis: fn(Point) -> f64, min, max| {
                let at = |i: usize| axis(self.nodes[i].point());
                sorted.partition_point(|&i| at(i) < min)..sorted.partition_point(|&i| at(i) <= max)
            };
            let xs = range(x, |p| p.x, window.x_min, window.x_max);
            let ys = range(y, |p| p.y, window.y_min, window.y_max);
            if xs.len() <= ys.len() {
                &x[xs]
            } else {
                &y[ys]
            }
        });
        candidates.iter().copied().filter(move |&i| {
            let point = self.nodes[i].point();
            window.contains_x(point.x) && window.contains_y(point.y)
        })
    }
}

struct Graph {
    nodes: Vec<Key>,
    adjacent: Vec<Vec<usize>>,
    /// Radius of the copper at each node: half the widest track ending there,
    /// or the via radius.
    reach: Vec<f64>,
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
            existing.anchors.push(pad.at);
            existing.outlines.extend(pad.outlines.iter().cloned());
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
            anchors: vec![pad.at],
            outlines: pad.outlines.clone(),
            layers: pad.layers.clone(),
        });
    }
    terminals
}

fn copper_graph(name: &str, layout: &TrackLayout, terminals: &[Terminal]) -> Graph {
    let mut index_of: HashMap<Key, usize> = HashMap::new();
    let mut nodes = Vec::new();
    let mut adjacent: Vec<Vec<usize>> = Vec::new();
    for piece in layout.pieces.iter().filter(|piece| piece.net == name) {
        let (start, end, layer) = ends(piece);
        let (start, end) = (key(start, &layer), key(end, &layer));
        if matches!(piece.kind, PieceKind::Arc { .. }) {
            connect(start, end, &mut index_of, &mut nodes, &mut adjacent);
        } else {
            // Straight tracks are joined below, through what lies on them.
            node(start, &mut index_of, &mut nodes, &mut adjacent);
            node(end, &mut index_of, &mut nodes, &mut adjacent);
        }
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
    // Copper overlaps that are not shared end points: a track end on a via's
    // annulus, and along a straight track, the ends of others (a T) and the
    // pads it runs over. The track is a chain through them in order, so a pad
    // in the middle splits the run.
    let mut extra = Vec::new();
    let index = NodeIndex::new(&nodes);
    let mut via_joins = Vec::new();
    for (order, via) in layout.vias.iter().filter(|via| via.net == name).enumerate() {
        let reach = via.size / 2.0 + JOIN_MM;
        let window = Window::square(via.at.x, via.at.y, 0.0).grown(reach + JOIN_MM);
        for layer in &via.layers {
            let via_key = key(via.at, layer);
            for candidate in index.within(layer, window) {
                let node = &nodes[candidate];
                if distance(node.point(), via.at) <= reach {
                    via_joins.push((candidate, order, via_key.clone()));
                }
            }
        }
    }
    // Keep the walk's original adjacency order (first node, then via).
    via_joins.sort_unstable_by_key(|(node, via, _)| (*node, *via));
    via_joins.dedup_by_key(|(node, via, _)| (*node, *via));
    extra.extend(
        via_joins
            .into_iter()
            .map(|(i, _, key)| (nodes[i].clone(), key)),
    );
    let pad_bounds: Vec<_> = terminals.iter().map(Terminal::bounds).collect();
    for piece in layout.pieces.iter().filter(|piece| piece.net == name) {
        let PieceKind::Segment { start, end } = piece.kind else {
            continue;
        };
        let touches =
            |point: Point| distance_to_segment(point, start, end) <= piece.width / 2.0 + JOIN_MM;
        let window = Window::around([start, end].into_iter())
            .grown(piece.width.max(JOIN_MM) / 2.0 + 2.0 * JOIN_MM);
        let mut candidates: Vec<usize> = index
            .within(&piece.layer, window)
            .filter(|&i| touches(nodes[i].point()))
            .collect();
        // Keep the original node order when two stops project to the same point.
        candidates.sort_unstable();
        let mut stops: Vec<Key> = candidates.into_iter().map(|i| nodes[i].clone()).collect();
        let copper = stadium(start, end, piece.width.max(JOIN_MM));
        for terminal in terminals
            .iter()
            .zip(&pad_bounds)
            .filter_map(|(terminal, bounds)| {
                let meets = bounds.x_max >= window.x_min
                    && bounds.x_min <= window.x_max
                    && bounds.y_max >= window.y_min
                    && bounds.y_min <= window.y_max;
                (meets && terminal.layers.contains(&piece.layer)).then_some(terminal)
            })
        {
            let crossed = terminal
                .outlines
                .iter()
                .any(|outline| filled_separation(&copper, outline).distance <= JOIN_MM);
            for anchor in &terminal.anchors {
                // A repeated pad number has several anchors; only the one the
                // track runs over is on it.
                if touches(*anchor) || (crossed && terminal.anchors.len() == 1) {
                    stops.push(key(*anchor, &piece.layer));
                }
            }
        }
        let along = |stop: &Key| {
            let point = stop.point();
            (point.x - start.x) * (end.x - start.x) + (point.y - start.y) * (end.y - start.y)
        };
        stops.sort_by(|left, right| along(left).total_cmp(&along(right)));
        extra.extend(
            stops
                .windows(2)
                .map(|pair| (pair[0].clone(), pair[1].clone())),
        );
    }
    for (left, right) in extra {
        connect(left, right, &mut index_of, &mut nodes, &mut adjacent);
    }
    let mut reach = vec![0.0_f64; nodes.len()];
    let mut widen = |key: Key, radius: f64| {
        if let Some(index) = index_of.get(&key) {
            reach[*index] = reach[*index].max(radius);
        }
    };
    for piece in layout.pieces.iter().filter(|piece| piece.net == name) {
        let (start, end, layer) = ends(piece);
        widen(key(start, &layer), piece.width / 2.0);
        widen(key(end, &layer), piece.width / 2.0);
    }
    for via in layout.vias.iter().filter(|via| via.net == name) {
        for layer in &via.layers {
            widen(key(via.at, layer), via.size / 2.0);
        }
    }
    Graph {
        nodes,
        adjacent,
        reach,
    }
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
    attached: &[Vec<usize>],
    pins_at: &HashMap<Key, Vec<usize>>,
    start: usize,
) -> Vec<usize> {
    let mut seen = HashSet::new();
    let mut queue = VecDeque::new();
    for &index in &attached[start] {
        if seen.insert(index) {
            queue.push_back(index);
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
            outlines: Vec::new(),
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
                    outlines: Vec::new(),
                },
            ],
            vec![ViaAt {
                net: "GND".into(),
                at: Point::new(1.0, 0.0),
                layers: vec!["F.Cu".into(), "B.Cu".into()],
                size: 0.6,
            }],
        );
        assert_eq!(joined(&layout), vec![("R1".into(), "R2".into())]);
    }

    fn round_pad(reference: &str, at: (f64, f64), radius: f64, layer: &str) -> PadAt {
        let center = Point::new(at.0, at.1);
        PadAt {
            net: "GND".into(),
            reference: reference.into(),
            number: "1".into(),
            at: center,
            layers: vec![layer.into()],
            outlines: vec![Outline::Circle { center, radius }],
        }
    }

    #[test]
    fn a_track_end_on_a_via_annulus_and_a_via_overlapping_a_pad_join() {
        // R1 on F.Cu, a track to x=4.9 ending 0.1 mm off the via centre;
        // the via's copper reaches R2 on B.Cu though its centre is outside it.
        let layout = layout(
            vec![segment((0.0, 0.0), (4.9, 0.0))],
            vec![
                round_pad("R1", (0.0, 0.0), 0.3, "F.Cu"),
                round_pad("R2", (5.5, 0.0), 0.4, "B.Cu"),
            ],
            vec![ViaAt {
                net: "GND".into(),
                at: Point::new(5.0, 0.0),
                layers: vec!["F.Cu".into(), "B.Cu".into()],
                size: 0.35,
            }],
        );
        assert_eq!(joined(&layout), vec![("R1".into(), "R2".into())]);
    }

    #[test]
    fn a_track_running_over_a_pad_joins_it_and_is_split_by_it() {
        let layout = layout(
            vec![segment((0.0, 0.0), (10.0, 0.0))],
            vec![
                round_pad("R1", (0.0, 0.0), 0.4, "F.Cu"),
                // Off the centre line, but its copper is under the track.
                round_pad("R2", (5.0, 0.3), 0.4, "F.Cu"),
                round_pad("R3", (10.0, 0.0), 0.4, "F.Cu"),
                round_pad("R4", (7.0, 0.0), 0.4, "B.Cu"),
            ],
            vec![],
        );
        assert_eq!(
            joined(&layout),
            vec![("R1".into(), "R2".into()), ("R2".into(), "R3".into())]
        );
    }

    #[test]
    fn a_track_ending_on_the_middle_of_another_joins_it() {
        let layout = layout(
            vec![
                segment((0.0, 0.0), (2.0, 0.0)),
                segment((1.0, 1.0), (1.0, 0.05)),
            ],
            vec![pad("R1", (0.0, 0.0)), pad("R2", (1.0, 1.0))],
            vec![],
        );
        assert_eq!(joined(&layout), vec![("R1".into(), "R2".into())]);
    }
}
