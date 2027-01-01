//! Changes proposed for a board, and what they do to its model. Nothing here
//! touches the board file.

use std::ops::Range;

use super::*;

/// One proposed change.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Straight pieces through `points`.
    Track {
        net: String,
        layer: String,
        width: f64,
        points: Vec<Point>,
    },
    /// A through via.
    Via {
        net: String,
        at: Point,
        diameter: f64,
        drill: f64,
    },
    /// A footprint somewhere else.
    Move { reference: String, to: Placement },
    /// Tracks and vias of the board file taken away, by their ids in
    /// [`BoardGeometry::copper`].
    Unroute { ids: Vec<String> },
    /// An area that new tracks, vias, and parts stay out of. It is only for
    /// the draft, and never gets on the board.
    Keepout {
        layers: Vec<String>,
        points: Vec<Point>,
    },
    /// A new copper zone. What it is filled with is not known before it is.
    Zone(Box<Pour>),
    /// Something printed: new, different, or gone.
    Print(PrintChange),
}

const NO_ROOM: Forbids = Forbids {
    tracks: true,
    vias: true,
    pads: true,
    pours: false,
    parts: true,
};

/// Where a footprint lies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub at: Point,
    /// The angle pcbnew shows.
    pub rotation: f64,
    /// On the back face.
    pub back: bool,
}

impl Change {
    /// The copper, holes, and areas this change adds, with their clearance
    /// outlines. A moved footprint adds nothing: its shapes are on the board
    /// already. Neither does a zone that is not filled, or a text that changes.
    pub fn shapes(&self, copper_layers: &[String], rules: &ClearanceRules) -> Vec<Shape> {
        let shapes = match self {
            Self::Track {
                net,
                layer,
                width,
                points,
            } => points
                .windows(2)
                .map(|pair| {
                    let outline = stadium(pair[0], pair[1], *width);
                    Shape::copper(Source::Track, layer, net, *width, outline)
                })
                .collect(),
            Self::Via {
                net,
                at,
                diameter,
                drill,
            } => {
                let circle = |size: f64| Outline::Circle {
                    center: *at,
                    radius: size / 2.0,
                };
                let ring = circle(*diameter);
                let mut shapes: Vec<Shape> = copper_layers
                    .iter()
                    .map(|layer| Shape::copper(Source::Via, layer, net, *diameter, ring.clone()))
                    .collect();
                let mut hole = Shape::copper(Source::Hole, "drill", net, *drill, circle(*drill));
                hole.clearance_class = ClearanceClass::Hole;
                hole.drill_length_mm = Some(*drill);
                shapes.push(hole);
                shapes
            }
            Self::Keepout { layers, points } => {
                let layers = layers.iter();
                layers
                    .map(|layer| Shape::area(Source::Keepout, layer, polygon(points)))
                    .collect()
            }
            Self::Print(PrintChange::Add(new)) => new.shapes(),
            Self::Move { .. } | Self::Unroute { .. } | Self::Zone(_) | Self::Print(_) => Vec::new(),
        };
        let mut added = BoardGeometry {
            copper_layers: Vec::new(),
            shapes,
            outer_copper_mm: None,
            inner_copper_mm: None,
            footprints: Vec::new(),
            copper: Vec::new(),
            pours: Vec::new(),
            areas: Vec::new(),
            prints: Vec::new(),
            windows: WindowCache::default(),
        };
        apply_clearance(&mut added, rules);
        added.shapes
    }

    /// The outline of a new zone on each of its layers.
    pub fn zone_outlines(&self) -> Vec<Shape> {
        let Self::Zone(pour) = self else {
            return Vec::new();
        };
        let layers = pour.layers.iter();
        layers
            .map(|layer| {
                let mut shape = Shape::area(Source::Zone, layer, pour.outline.clone());
                shape.net.clone_from(&pour.net);
                shape
            })
            .collect()
    }
}

impl Shape {
    pub fn copper(source: Source, layer: &str, net: &str, width: f64, outline: Outline) -> Self {
        Self {
            source,
            layer: layer.into(),
            reference: None,
            pad: None,
            net: Some(net.into()),
            width: Some(width),
            blocks: true,
            clearance_class: ClearanceClass::Copper {
                net: Some(net.into()),
            },
            clearance_mm: 0.0,
            mask_expansion_mm: 0.0,
            drill_length_mm: None,
            pad_form: None,
            text_height_mm: None,
            relief: None,
            own_clearance_mm: None,
            pad_nth: 0,
            inset: false,
            inward: false,
            clearance: outline.clone(),
            occupied: outline,
        }
    }

    /// An area that is no copper. A keepout forbids what [`NO_ROOM`] says.
    pub(super) fn area(source: Source, layer: &str, outline: Outline) -> Self {
        let mut area = Self::copper(source, layer, "", 0.0, outline);
        (area.net, area.width) = (None, None);
        area.clearance_class = match source {
            Source::Keepout => ClearanceClass::Keepout(NO_ROOM),
            _ => ClearanceClass::None,
        };
        area
    }

    /// What is left of a shape that was taken away while the others keep their
    /// indexes. No rule is about it.
    fn blank(&self) -> Self {
        let mut blank = Self::copper(Source::Graphic, "", "", 0.0, dot(&self.occupied));
        blank.net = None;
        blank.width = None;
        blank.blocks = false;
        blank.clearance_class = ClearanceClass::None;
        blank
    }

    pub fn is_blank(&self) -> bool {
        self.layer.is_empty()
    }
}

/// The middle of an outline.
fn dot(outline: &Outline) -> Outline {
    Outline::Circle {
        center: outline_window(outline).center(),
        radius: 0.0,
    }
}

/// `outline` with every point moved by `map`, which must keep distances: a
/// circle keeps its radius.
pub fn map_outline(outline: &Outline, map: impl Fn(Point) -> Point) -> Outline {
    match outline {
        Outline::Circle { center, radius } => Outline::Circle {
            center: map(*center),
            radius: *radius,
        },
        Outline::Path(path) => Outline::Path(PathOutline {
            start: map(path.start),
            segments: path
                .segments
                .iter()
                .map(|curve| match curve {
                    Curve::Line { to } => Curve::Line { to: map(*to) },
                    Curve::Arc { to, mid } => Curve::Arc {
                        to: map(*to),
                        mid: map(*mid),
                    },
                })
                .collect(),
        }),
    }
}

/// Where a point of a footprint goes when the footprint moves. KiCad turns a
/// part to the other face about its horizontal axis, before it is rotated.
pub fn footprint_motion(
    from: Placement,
    to: Placement,
) -> impl Fn(Point) -> Point + Copy + 'static {
    let centre = Point::new(0.0, 0.0);
    move |point| {
        let local = Point::new(point.x - from.at.x, point.y - from.at.y);
        // KiCad angles grow counterclockwise on a screen whose Y grows downward.
        let mut turned = rotate_point(local, centre, from.rotation);
        if from.back != to.back {
            turned.y = -turned.y;
        }
        let turned = rotate_point(turned, centre, -to.rotation);
        Point::new(turned.x + to.at.x, turned.y + to.at.y)
    }
}

/// The layer that holds what was on `layer` when a part goes to the other face.
pub fn opposite_layer(layer: &str, copper_layers: &[String]) -> String {
    if let Some(depth) = copper_layers.iter().position(|own| own == layer) {
        return copper_layers[copper_layers.len() - 1 - depth].clone();
    }
    match layer.split_once('.') {
        Some(("F", rest)) => format!("B.{rest}"),
        Some(("B", rest)) => format!("F.{rest}"),
        _ => layer.into(),
    }
}

/// Edits that keep the window cache, so a check after each one does not
/// measure every outline of the board again.
impl BoardGeometry {
    pub fn push_shape(&mut self, shape: Shape) {
        let windows = ShapeWindows::of(&shape);
        match self.windows.0.get_mut() {
            Some(cached) if cached.len() == self.shapes.len() => cached.push(windows),
            _ => self.windows = WindowCache::default(),
        }
        self.shapes.push(shape);
    }

    pub fn replace_shape(&mut self, index: usize, shape: Shape) {
        let windows = ShapeWindows::of(&shape);
        match self.windows.0.get_mut() {
            Some(cached) if cached.len() == self.shapes.len() => cached[index] = windows,
            _ => self.windows = WindowCache::default(),
        }
        self.shapes[index] = shape;
    }

    /// Take a shape away and leave its index empty.
    pub fn blank_shape(&mut self, index: usize) {
        let blank = self.shapes[index].blank();
        self.replace_shape(index, blank);
    }

    /// The board without the empty indexes.
    pub fn without_blanks(&self) -> Self {
        self.only(|shape| !shape.is_blank())
    }

    /// The board with these shapes only. They get new indexes, by which its
    /// tracks, vias, texts, and lines are listed then.
    pub fn only(&self, stays: impl Fn(&Shape) -> bool) -> Self {
        let mut shapes = Vec::with_capacity(self.shapes.len());
        // How many shapes stay before each index.
        let mut before = Vec::with_capacity(self.shapes.len() + 1);
        for shape in &self.shapes {
            before.push(shapes.len());
            if stays(shape) {
                shapes.push(shape.clone());
            }
        }
        before.push(shapes.len());
        let now = |old: &Range<usize>| before[old.start]..before[old.end];
        let copper = self.copper.iter().map(|item| CopperItem {
            shapes: now(&item.shapes),
            ..item.clone()
        });
        // A hidden text has no shape either, and is listed.
        let prints = self.prints.iter().map(|print| Print {
            shapes: now(&print.shapes),
            ..print.clone()
        });
        Self {
            copper: copper.filter(|item| !item.shapes.is_empty()).collect(),
            prints: prints.collect(),
            shapes,
            pours: self.pours.clone(),
            areas: self.areas.clone(),
            windows: WindowCache::default(),
            copper_layers: self.copper_layers.clone(),
            outer_copper_mm: self.outer_copper_mm,
            inner_copper_mm: self.inner_copper_mm,
            footprints: self.footprints.clone(),
        }
    }

    pub fn has_blanks(&self) -> bool {
        self.shapes.iter().any(Shape::is_blank)
    }

    pub fn remove_shape(&mut self, index: usize) {
        match self.windows.0.get_mut() {
            Some(cached) if cached.len() == self.shapes.len() => {
                cached.remove(index);
            }
            _ => self.windows = WindowCache::default(),
        }
        self.shapes.remove(index);
    }
}

/// Copper farther from each other than this is not joined.
const TOUCH: f64 = 1e-6;

/// The copper of `net` as groups of shapes that are joined, as indexes into
/// `board.shapes`. A via and a through pad join their layers, and a shape that
/// was drawn with a net joins what touches it. With `pours` the filled areas of
/// the board file join too; they are as KiCad last filled them, so new copper
/// has not changed them yet.
pub fn joined_copper(board: &BoardGeometry, net: &str, pours: bool) -> Vec<Vec<usize>> {
    let mut members: Vec<usize> = (0..board.shapes.len())
        .filter(|&index| {
            let shape = &board.shapes[index];
            shape.net.as_deref() == Some(net)
                && matches!(shape.clearance_class, ClearanceClass::Copper { .. })
                && (pours || shape.source != Source::Zone)
        })
        .collect();
    let window = |index: usize| board.shape_window(index).occupied;
    members.sort_by(|left, right| window(*left).x_min.total_cmp(&window(*right).x_min));
    let mut parent: Vec<usize> = (0..members.len()).collect();
    fn root(parent: &mut [usize], mut at: usize) -> usize {
        while parent[at] != at {
            parent[at] = parent[parent[at]];
            at = parent[at];
        }
        at
    }
    // A pour can have thousands of edges, so it comes last: a via that has joined
    // its layers, and through them the pours, needs only one of them measured.
    for zones in [false, true] {
        for left in 0..members.len() {
            let (a, a_window) = (&board.shapes[members[left]], window(members[left]));
            for (right, &other) in members.iter().enumerate().skip(left + 1) {
                let (b, b_window) = (&board.shapes[other], window(other));
                if b_window.x_min > a_window.x_max + TOUCH {
                    break;
                }
                if zones != (a.is_area_of_net() || b.is_area_of_net())
                    || window_gap(a_window, b_window) > TOUCH
                {
                    continue;
                }
                let (one, other) = (root(&mut parent, left), root(&mut parent, right));
                if one == other {
                    continue;
                }
                let joined = if a.layer == b.layer {
                    is_joined(&a.occupied, &b.occupied)
                } else {
                    same_barrel(a, b)
                };
                if joined {
                    parent[one] = other;
                }
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for (at, index) in members.into_iter().enumerate() {
        groups.entry(root(&mut parent, at)).or_default().push(index);
    }
    let mut groups: Vec<Vec<usize>> = groups.into_values().collect();
    for group in &mut groups {
        group.sort_unstable();
    }
    groups.sort_unstable();
    groups
}

/// Two layers of one via, or of one through pad.
fn same_barrel(a: &Shape, b: &Shape) -> bool {
    let centre = |shape: &Shape| outline_window(&shape.occupied).center();
    match (a.source, b.source) {
        (Source::Via, Source::Via) => distance(centre(a), centre(b)) <= TOUCH,
        (Source::Pad, Source::Pad) => {
            a.reference == b.reference && a.pad == b.pad && a.pad_nth == b.pad_nth
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn layers() -> Vec<String> {
        vec!["F.Cu".into(), "B.Cu".into()]
    }

    fn track(layer: &str, points: &[(f64, f64)]) -> Change {
        Change::Track {
            net: "SIG".into(),
            layer: layer.into(),
            width: 0.2,
            points: points.iter().map(|(x, y)| at(*x, *y)).collect(),
        }
    }

    fn via(x: f64, y: f64) -> Change {
        Change::Via {
            net: "SIG".into(),
            at: at(x, y),
            diameter: 0.6,
            drill: 0.3,
        }
    }

    fn board(changes: &[Change]) -> BoardGeometry {
        let mut board = BoardGeometry {
            copper_layers: layers(),
            shapes: Vec::new(),
            outer_copper_mm: None,
            inner_copper_mm: None,
            footprints: Vec::new(),
            copper: Vec::new(),
            pours: Vec::new(),
            areas: Vec::new(),
            prints: Vec::new(),
            windows: Default::default(),
        };
        let rules = ClearanceRules {
            min_clearance: 0.15,
            min_hole_clearance: 0.25,
            ..Default::default()
        };
        for shape in changes
            .iter()
            .flat_map(|change| change.shapes(&layers(), &rules))
        {
            board.push_shape(shape);
        }
        board
    }

    #[test]
    fn a_track_is_a_piece_per_side_and_a_via_a_ring_per_layer_with_its_hole() {
        let board = board(&[
            track("F.Cu", &[(0.0, 0.0), (1.0, 0.0), (1.0, 2.0)]),
            via(1.0, 2.0),
        ]);
        let sources: Vec<(Source, &str)> = board
            .shapes
            .iter()
            .map(|shape| (shape.source, shape.layer.as_str()))
            .collect();
        assert_eq!(
            sources,
            [
                (Source::Track, "F.Cu"),
                (Source::Track, "F.Cu"),
                (Source::Via, "F.Cu"),
                (Source::Via, "B.Cu"),
                (Source::Hole, "drill"),
            ]
        );
        assert_eq!(board.shapes[0].clearance_mm, 0.15);
        assert_eq!(board.shapes[4].clearance_mm, 0.25);
    }

    #[test]
    fn copper_joins_on_its_layer_and_through_a_via() {
        let front = track("F.Cu", &[(0.0, 0.0), (5.0, 0.0)]);
        let back = track("B.Cu", &[(5.0, 0.0), (5.0, 5.0)]);
        let apart = board(&[front.clone(), back.clone()]);
        assert_eq!(joined_copper(&apart, "SIG", false).len(), 2);
        let joined = board(&[front, back, via(5.0, 0.0)]);
        assert_eq!(joined_copper(&joined, "SIG", false), [[0, 1, 2, 3]]);
        assert!(joined_copper(&joined, "GND", false).is_empty());
    }

    #[test]
    fn two_pads_with_one_number_do_not_join_their_layers() {
        // Round ones aslant of each other: their boxes meet, their copper not.
        let mut board = board(&[]);
        for (nth, place) in [at(0.0, 0.0), at(1.6, 1.6)].into_iter().enumerate() {
            for layer in layers() {
                let round = Outline::Circle {
                    center: place,
                    radius: 1.0,
                };
                let mut pad = Shape::copper(Source::Pad, &layer, "SIG", 2.0, round);
                (pad.reference, pad.pad) = (Some("SW1".into()), Some("1".into()));
                pad.pad_nth = nth as u16;
                board.push_shape(pad);
            }
        }
        assert_eq!(joined_copper(&board, "SIG", false), [[0, 1], [2, 3]]);
    }

    #[test]
    fn edits_keep_the_window_cache_right() {
        let mut board = board(&[track("F.Cu", &[(0.0, 0.0), (1.0, 0.0)]), via(9.0, 9.0)]);
        board.shape_window(0);
        for shape in via(3.0, 3.0).shapes(&layers(), &ClearanceRules::default()) {
            board.push_shape(shape);
        }
        let moved = board.shapes[4].clone();
        board.replace_shape(0, moved);
        board.remove_shape(1);
        for index in 0..board.shapes.len() {
            assert_eq!(
                board.shape_window(index),
                ShapeWindows::of(&board.shapes[index]),
                "{index}"
            );
        }
    }

    #[test]
    fn a_footprint_turns_counterclockwise_on_the_screen() {
        let place = |x: f64, rotation: f64, back: bool| Placement {
            at: at(x, x),
            rotation,
            back,
        };
        let (home, away) = (place(10.0, 0.0, false), place(20.0, 90.0, false));
        let moved = footprint_motion(home, away)(at(11.0, 10.0));
        assert!(distance(moved, at(20.0, 19.0)) < 1e-9, "{moved:?}");
        let back = footprint_motion(away, home)(moved);
        assert!(distance(back, at(11.0, 10.0)) < 1e-9);

        // Turned over in place, a part at 90 degrees is at -90, as in KiCad:
        // what was above its anchor is then below it.
        let under = footprint_motion(away, place(20.0, -90.0, true));
        let turned = under(at(20.0, 19.0));
        assert!(distance(turned, at(20.0, 21.0)) < 1e-9, "{turned:?}");
        let beside = under(at(21.0, 20.0));
        assert!(distance(beside, at(21.0, 20.0)) < 1e-9, "{beside:?}");
    }

    #[test]
    fn the_layers_of_a_part_that_is_turned_over_change_places() {
        let four = ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"].map(String::from);
        for (layer, other) in [
            ("F.Cu", "B.Cu"),
            ("In1.Cu", "In2.Cu"),
            ("F.CrtYd", "B.CrtYd"),
            ("B.SilkS", "F.SilkS"),
            ("Dwgs.User", "Dwgs.User"),
            ("drill", "drill"),
        ] {
            assert_eq!(opposite_layer(layer, &four), other);
            assert_eq!(opposite_layer(other, &four), layer);
        }
    }

    #[test]
    fn a_blank_keeps_the_indexes_and_is_gone_in_the_end() {
        let mut board = board(&[track("F.Cu", &[(0.0, 0.0), (1.0, 0.0)]), via(9.0, 9.0)]);
        board.shape_window(0);
        assert!(!board.has_blanks());
        board.blank_shape(0);
        assert_eq!(board.shapes.len(), 4);
        assert_eq!(joined_copper(&board, "SIG", true), [[1, 2]]);
        assert!(board.has_blanks());
        let left = board.without_blanks();
        assert_eq!(left.shapes, board.shapes[1..]);
    }

    #[test]
    fn what_stays_is_listed_with_its_new_places() {
        let mut board = board(&[
            track("F.Cu", &[(0.0, 0.0), (1.0, 0.0)]),
            via(1.0, 0.0),
            track("B.Cu", &[(1.0, 0.0), (3.0, 0.0)]),
        ]);
        let item = |id: &str, shapes: Range<usize>, ends: [Point; 2]| CopperItem {
            id: id.into(),
            shapes,
            ends,
            length_mm: distance(ends[0], ends[1]),
            hold: None,
        };
        board.copper = vec![
            item("front", 0..1, [at(0.0, 0.0), at(1.0, 0.0)]),
            item("via", 1..4, [at(1.0, 0.0); 2]),
            item("back", 4..5, [at(1.0, 0.0), at(3.0, 0.0)]),
        ];
        board.blank_shape(0);
        let left = board.without_blanks();
        let listed: Vec<(&str, Range<usize>)> = left
            .copper
            .iter()
            .map(|item| (item.id.as_str(), item.shapes.clone()))
            .collect();
        assert_eq!(listed, [("via", 0..3), ("back", 3..4)]);
    }
}
