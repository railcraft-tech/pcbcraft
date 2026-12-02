//! The board reduced to what the EMC checks measure: parts with pads, track
//! centrelines, zones, deduplicated vias, and the Edge.Cuts outline.

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap};

use pcbcraft_domain::geometry::{
    boundary_segments, distance, outline_window, BoardGeometry, Curve, Outline, PathOutline, Point,
    Shape, Source, Window,
};

use crate::validate::spatial::Segments;

pub(super) struct Model<'a> {
    pub board: &'a BoardGeometry,
    pub parts: Vec<Part>,
    /// Bounding box of every Edge.Cuts shape.
    pub outline: Option<Window>,
    /// Closed outer board outlines (not cutouts, not loose strokes).
    pub boards: Vec<&'a Outline>,
    /// Every Edge.Cuts boundary, cutouts and loose strokes included.
    pub edges: Segments,
    pub tracks: Vec<Track>,
    pub zones: Vec<Zone<'a>>,
    pub vias: Vec<Via>,
    /// Schematic Value by reference. Empty when the schematic was not read.
    pub values: &'a HashMap<String, String>,
}

pub(super) struct Part {
    pub reference: String,
    pub footprint: String,
    pub center: Point,
    pub pads: Vec<Pad>,
}

pub(super) struct Pad {
    /// Pad number from the footprint; `None` for unnumbered pads.
    pub number: Option<String>,
    pub net: String,
    pub at: Point,
}

pub(super) struct Track {
    pub net: String,
    pub layer: String,
    pub length: f64,
    pub width: f64,
    pub a: Point,
    pub b: Point,
}

pub(super) struct Zone<'a> {
    pub net: String,
    pub layer: String,
    pub window: Window,
    pub area: f64,
    pub outline: &'a Outline,
    segments: OnceCell<Segments>,
}

impl Zone<'_> {
    pub fn segments(&self) -> &Segments {
        self.segments.get_or_init(|| Segments::of(self.outline))
    }

    /// The copper of this zone touches a disk of `radius` around `point`.
    pub fn touches(&self, point: Point, radius: f64) -> bool {
        let segments = self.segments();
        segments.contains(point) || segments.distance_within(point, point, radius).is_some()
    }
}

pub(super) struct Via {
    pub net: String,
    pub at: Point,
    pub radius: f64,
    /// Copper layers the via appears on, in stackup order.
    pub layers: Vec<String>,
}

impl<'a> Model<'a> {
    pub fn new(board: &'a BoardGeometry, values: &'a HashMap<String, String>) -> Self {
        let names: HashMap<&str, &str> = board
            .footprints
            .iter()
            .map(|footprint| (footprint.reference.as_str(), footprint.name.as_str()))
            .collect();
        let mut groups: BTreeMap<&str, Vec<&Shape>> = BTreeMap::new();
        let mut tracks = Vec::new();
        let mut zones = Vec::new();
        let mut vias: Vec<Via> = Vec::new();
        let mut via_index: HashMap<(String, i64, i64), usize> = HashMap::new();
        let mut outline: Option<Window> = None;
        let mut boards = Vec::new();
        let mut edges = Vec::new();
        for shape in &board.shapes {
            match shape.source {
                Source::Edge => {
                    outline = Some(union_window(outline, outline_window(&shape.occupied)));
                    if shape.inset {
                        boards.push(&shape.occupied);
                    }
                    edges.extend(boundary_segments(&shape.occupied));
                }
                Source::Pad => {
                    if let Some(reference) = shape.reference.as_deref() {
                        groups.entry(reference).or_default().push(shape);
                    }
                }
                Source::Track => {
                    if let Some(track) = track_of(shape) {
                        tracks.push(track);
                    }
                }
                Source::Zone => {
                    if let Some(net) = shape.net.clone() {
                        zones.push(Zone {
                            net,
                            layer: shape.layer.clone(),
                            window: outline_window(&shape.occupied),
                            area: outline_area(&shape.occupied),
                            outline: &shape.occupied,
                            segments: OnceCell::new(),
                        });
                    }
                }
                Source::Via => {
                    if let Some(net) = shape.net.clone() {
                        let at = shape_center(shape);
                        let key = (net, nanometres(at.x), nanometres(at.y));
                        match via_index.get(&key) {
                            Some(index) => vias[*index].layers.push(shape.layer.clone()),
                            None => {
                                via_index.insert(key.clone(), vias.len());
                                vias.push(Via {
                                    net: key.0,
                                    at,
                                    radius: shape.width.map(|width| width / 2.0).unwrap_or(0.0),
                                    layers: vec![shape.layer.clone()],
                                });
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for via in &mut vias {
            via.layers
                .sort_by_key(|layer| board.copper_layers.iter().position(|name| name == layer));
            via.layers.dedup();
        }
        let parts = groups
            .into_iter()
            .map(|(reference, shapes)| part_of(reference, &shapes, &names))
            .collect();
        Self {
            board,
            parts,
            outline,
            boards,
            edges: Segments::new(edges),
            tracks,
            zones,
            vias,
            values,
        }
    }

    /// Area inside the closed board outline; the bounding box when the
    /// Edge.Cuts shapes never close.
    pub fn board_area(&self) -> Option<f64> {
        if !self.boards.is_empty() {
            return Some(
                self.boards
                    .iter()
                    .map(|outline| outline_area(outline))
                    .sum(),
            );
        }
        self.outline
            .map(|window| window.width().max(0.0) * window.height().max(0.0))
    }

    pub fn layer_index(&self, layer: &str) -> Option<usize> {
        self.board
            .copper_layers
            .iter()
            .position(|name| name == layer)
    }
}

/// Pads are emitted once per copper layer; a through-hole pad on four layers
/// is still one pad.
fn part_of(reference: &str, shapes: &[&Shape], names: &HashMap<&str, &str>) -> Part {
    let mut seen = std::collections::HashSet::new();
    let mut pads = Vec::new();
    for shape in shapes {
        let Some(net) = shape.net.clone() else {
            continue;
        };
        let at = shape_center(shape);
        if !seen.insert((shape.pad.clone(), nanometres(at.x), nanometres(at.y))) {
            continue;
        }
        pads.push(Pad {
            number: shape.pad.clone(),
            net,
            at,
        });
    }
    let center = if pads.is_empty() {
        shape_center(shapes[0])
    } else {
        let (x, y) = pads
            .iter()
            .fold((0.0, 0.0), |(x, y), pad| (x + pad.at.x, y + pad.at.y));
        Point::new(x / pads.len() as f64, y / pads.len() as f64)
    };
    Part {
        reference: reference.to_string(),
        footprint: names
            .get(reference)
            .copied()
            .unwrap_or_default()
            .to_string(),
        center,
        pads,
    }
}

fn nanometres(mm: f64) -> i64 {
    (mm * 1e6).round() as i64
}

fn union_window(so_far: Option<Window>, next: Window) -> Window {
    match so_far {
        None => next,
        Some(window) => Window {
            x_min: window.x_min.min(next.x_min),
            x_max: window.x_max.max(next.x_max),
            y_min: window.y_min.min(next.y_min),
            y_max: window.y_max.max(next.y_max),
        },
    }
}

fn shape_center(shape: &Shape) -> Point {
    match &shape.occupied {
        Outline::Circle { center, .. } => *center,
        outline => outline_window(outline).center(),
    }
}

pub(super) fn track_of(shape: &Shape) -> Option<Track> {
    let net = shape.net.clone()?;
    let window = outline_window(&shape.occupied);
    let width = shape
        .width
        .unwrap_or_else(|| window.width().min(window.height()));
    let (a, b) = centerline(&shape.occupied, width);
    Some(Track {
        net,
        layer: shape.layer.clone(),
        length: distance(a, b),
        width,
        a,
        b,
    })
}

/// Two longest parallel sides of a stadium or a rectangle. Their mid-line is the route.
fn centerline(outline: &Outline, width: f64) -> (Point, Point) {
    let Outline::Path(path) = outline else {
        let center = outline_window(outline).center();
        return (center, center);
    };
    let mut sides = line_segments(path);
    sides.sort_by(|left, right| right.len.total_cmp(&left.len));
    if sides.len() >= 2 && (sides[0].len - sides[1].len).abs() <= sides[0].len * 0.25 + 0.5 {
        let first = &sides[0];
        let second = &sides[1];
        let cross = {
            let u = unit(first.a, first.b);
            let v = unit(second.a, second.b);
            (u.x * v.y - u.y * v.x).abs()
        };
        if cross < 0.05 {
            let (b0, b1) = if distance(first.a, second.a) + distance(first.b, second.b)
                <= distance(first.a, second.b) + distance(first.b, second.a)
            {
                (second.a, second.b)
            } else {
                (second.b, second.a)
            };
            return (midpoint(first.a, b0), midpoint(first.b, b1));
        }
    }
    let window = outline_window(outline);
    let bw = window.width();
    let bh = window.height();
    let inset = (width / 2.0).max(0.0);
    if bw >= bh {
        let y = (window.y_min + window.y_max) / 2.0;
        let pull = inset.min(bw / 2.0);
        (
            Point::new(window.x_min + pull, y),
            Point::new(window.x_max - pull, y),
        )
    } else {
        let x = (window.x_min + window.x_max) / 2.0;
        let pull = inset.min(bh / 2.0);
        (
            Point::new(x, window.y_min + pull),
            Point::new(x, window.y_max - pull),
        )
    }
}

struct Side {
    a: Point,
    b: Point,
    len: f64,
}

fn line_segments(path: &PathOutline) -> Vec<Side> {
    let mut cursor = path.start;
    let mut sides = Vec::new();
    for curve in &path.segments {
        match curve {
            Curve::Line { to } => {
                let len = distance(cursor, *to);
                if len > 1e-6 {
                    sides.push(Side {
                        a: cursor,
                        b: *to,
                        len,
                    });
                }
                cursor = *to;
            }
            Curve::Arc { to, .. } => cursor = *to,
        }
    }
    sides
}

pub(super) fn unit(a: Point, b: Point) -> Point {
    let len = distance(a, b).max(1e-9);
    Point::new((b.x - a.x) / len, (b.y - a.y) / len)
}

fn midpoint(a: Point, b: Point) -> Point {
    Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

pub(super) fn outline_area(outline: &Outline) -> f64 {
    match outline {
        Outline::Circle { radius, .. } => std::f64::consts::PI * radius * radius,
        Outline::Path(path) => shoelace(&path_points(path)),
    }
}

fn path_points(path: &PathOutline) -> Vec<Point> {
    let mut points = vec![path.start];
    for curve in &path.segments {
        match curve {
            Curve::Line { to } => points.push(*to),
            Curve::Arc { to, mid } => {
                points.push(*mid);
                points.push(*to);
            }
        }
    }
    if points.len() >= 2 && distance(points[0], points[points.len() - 1]) < 1e-7 {
        points.pop();
    }
    points
}

fn shoelace(points: &[Point]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for index in 0..points.len() {
        let a = points[index];
        let b = points[(index + 1) % points.len()];
        sum += a.x * b.y - b.x * a.y;
    }
    (sum / 2.0).abs()
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;

    #[test]
    fn a_diagonal_stadium_keeps_its_length() {
        let occupied =
            pcbcraft_domain::geometry::stadium(Point::new(0.0, 0.0), Point::new(30.0, 30.0), 0.25);
        let track = track_of(&shape(
            Source::Track,
            "F.Cu",
            None,
            Some("SPI_CLK"),
            occupied,
            Some(0.25),
        ))
        .unwrap();
        let expected = 30.0_f64.hypot(30.0);
        assert!((track.length - expected).abs() < 0.05, "{}", track.length);
    }

    #[test]
    fn a_via_copied_per_layer_is_one_via_with_its_layer_span() {
        let mut board = bare();
        board.copper_layers = four_layers();
        board.shapes.extend(through_via(
            "GND",
            Point::new(10.0, 10.0),
            &[
                "B.Cu".into(),
                "In1.Cu".into(),
                "F.Cu".into(),
                "In2.Cu".into(),
            ],
        ));
        board.shapes.push(via("SDA", Point::new(10.0, 10.0)));
        let values = HashMap::new();
        let model = Model::new(&board, &values);
        assert_eq!(model.vias.len(), 2);
        assert_eq!(model.vias[0].layers, four_layers());
        assert!((model.vias[0].radius - 0.3).abs() < 1e-9);
    }

    #[test]
    fn a_through_hole_pad_copied_per_layer_counts_once() {
        let mut board = bare();
        board.shapes.extend(numbered_pad(
            "J1",
            "1",
            "GND",
            Point::new(5.0, 5.0),
            &["F.Cu", "B.Cu"],
        ));
        board.shapes.extend(numbered_pad(
            "J1",
            "2",
            "SDA",
            Point::new(7.54, 5.0),
            &["F.Cu", "B.Cu"],
        ));
        let values = HashMap::new();
        let model = Model::new(&board, &values);
        assert_eq!(model.parts[0].pads.len(), 2);
    }

    #[test]
    fn the_board_area_follows_an_l_shaped_outline() {
        let mut board = bare();
        board.shapes[0] = edge_outline(pcbcraft_domain::geometry::polygon(&[
            Point::new(0.0, 0.0),
            Point::new(60.0, 0.0),
            Point::new(60.0, 20.0),
            Point::new(20.0, 20.0),
            Point::new(20.0, 50.0),
            Point::new(0.0, 50.0),
        ]));
        let values = HashMap::new();
        let model = Model::new(&board, &values);
        assert!((model.board_area().unwrap() - 1800.0).abs() < 1e-6);
    }
}
