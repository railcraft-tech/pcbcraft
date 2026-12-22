//! Changes proposed for a board, and what they do to its model. Nothing here
//! touches the board file.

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
    /// A footprint somewhere else on its own face. `rotation` is the angle
    /// pcbnew shows, not the difference.
    Move {
        reference: String,
        at: Point,
        rotation: f64,
    },
}

impl Change {
    /// The copper and holes this change adds, with their clearance outlines.
    /// A moved footprint adds nothing: its shapes are on the board already.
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
            Self::Move { .. } => Vec::new(),
        };
        let mut added = BoardGeometry {
            copper_layers: Vec::new(),
            shapes,
            outer_copper_mm: None,
            inner_copper_mm: None,
            footprints: Vec::new(),
            windows: WindowCache::default(),
        };
        apply_clearance(&mut added, rules);
        added.shapes
    }
}

impl Shape {
    fn copper(source: Source, layer: &str, net: &str, width: f64, outline: Outline) -> Self {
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
            inset: false,
            inward: false,
            clearance: outline.clone(),
            occupied: outline,
        }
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

/// Where a point of a footprint goes when the footprint moves from one place
/// and angle to another.
pub fn footprint_motion(
    from: (Point, f64),
    to: (Point, f64),
) -> impl Fn(Point) -> Point + Copy + 'static {
    move |point| {
        let local = Point::new(point.x - from.0.x, point.y - from.0.y);
        // KiCad angles grow counterclockwise on a screen whose Y grows downward.
        let turned = rotate_point(local, Point::new(0.0, 0.0), from.1 - to.1);
        Point::new(turned.x + to.0.x, turned.y + to.0.y)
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

/// Copper closer than this is joined.
const TOUCH: f64 = 1e-6;

/// The copper of `net` as groups of shapes that touch, as indexes into
/// `board.shapes`. A via and a through pad join their layers. With `pours`
/// the filled areas of the board file join too; they are as KiCad last filled
/// them, so new copper has not changed them yet.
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
    // A pour has thousands of edges, so it comes last: a via that has joined
    // its layers, and through them the pours, needs only one of them measured.
    for zones in [false, true] {
        for left in 0..members.len() {
            let (a, a_window) = (&board.shapes[members[left]], window(members[left]));
            for (right, &other) in members.iter().enumerate().skip(left + 1) {
                let (b, b_window) = (&board.shapes[other], window(other));
                if b_window.x_min > a_window.x_max + TOUCH {
                    break;
                }
                if zones != (a.source == Source::Zone || b.source == Source::Zone)
                    || window_gap(a_window, b_window) > TOUCH
                {
                    continue;
                }
                let (one, other) = (root(&mut parent, left), root(&mut parent, right));
                if one == other {
                    continue;
                }
                let joined = if a.layer == b.layer {
                    filled_separation(&a.occupied, &b.occupied).distance <= TOUCH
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
        (Source::Pad, Source::Pad) => a.reference == b.reference && a.pad == b.pad,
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
        let motion = footprint_motion((at(10.0, 10.0), 0.0), (at(20.0, 20.0), 90.0));
        let moved = motion(at(11.0, 10.0));
        assert!(distance(moved, at(20.0, 19.0)) < 1e-9, "{moved:?}");
        let back = footprint_motion((at(20.0, 20.0), 90.0), (at(10.0, 10.0), 0.0));
        assert!(distance(back(moved), at(11.0, 10.0)) < 1e-9);
    }
}
