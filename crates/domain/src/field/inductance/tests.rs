use super::super::copper::tests::{board, shape};
use super::*;
use crate::geometry::{outline_window, rectangle, stadium, BoardFacts, Outline, Shape};

const LAYERS: [&str; 4] = ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"];
/// The speed of light, in mm/ns.
const LIGHT: f64 = 299.79;

fn at(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn pad(net: &str, x: f64, y: f64, side: f64) -> Shape {
    shape(Source::Pad, "F.Cu", net, rectangle(at(x, y), side, side))
}

fn track(net: &str, from: Point, to: Point, width: f64) -> Shape {
    let mut own = shape(Source::Track, "F.Cu", net, stadium(from, to, width));
    own.width = Some(width);
    own
}

/// From the first layer to the last one.
fn via(net: &str, x: f64, y: f64) -> Vec<Shape> {
    let circle = |source, layer: &str, radius| {
        let center = at(x, y);
        shape(source, layer, net, Outline::Circle { center, radius })
    };
    let rings = LAYERS.map(|layer| circle(Source::Via, layer, 0.2));
    let hole = [circle(Source::Hole, "drill", 0.15)];
    rings.into_iter().chain(hole).collect()
}

/// A pour of 60 mm × 60 mm.
fn plane(layer: &str) -> Shape {
    shape(
        Source::Zone,
        layer,
        "GND",
        rectangle(at(0.0, 0.0), 60.0, 60.0),
    )
}

struct Asked<'q> {
    nets: &'q [&'q str],
    planes: &'q [usize],
    bridges: Vec<Bridge>,
    goal: Goal<'q>,
}

impl Asked<'_> {
    /// From the first shape.
    fn way(&self, shapes: Vec<Shape>) -> Option<Way> {
        let own = board(&LAYERS, shapes);
        let close = outline_window(&own.shapes[0].occupied);
        let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
        let nets: Vec<String> = self.nets.iter().map(|own| own.to_string()).collect();
        let area = WayArea {
            nets: &nets,
            planes: self.planes,
            bridges: &self.bridges,
            joined: &[],
            window: Window::square(0.0, 0.0, 60.0),
            close,
        };
        Ways::new(&own, &stack, &area).to(self.goal, &[0])?.from(0)
    }
}

fn to_plane(shapes: Vec<Shape>) -> Option<Way> {
    let asked = Asked {
        nets: &["GND"],
        planes: &[1],
        bridges: Vec::new(),
        goal: Goal::Plane,
    };
    asked.way(shapes)
}

fn stack() -> Stack {
    Stack::of(&board(&LAYERS, Vec::new()), &BoardFacts::default()).unwrap()
}

/// From the front down to the plane below it.
fn height() -> f64 {
    let own = stack();
    own.copper[0].bottom - own.copper[1].top
}

/// Hammerstad and Jensen for a line over a plane, without a dielectric.
fn of_a_line(width: f64, height: f64) -> f64 {
    let u = width / height;
    let ohms = if u < 1.0 {
        60.0 * (8.0 / u + u / 4.0).ln()
    } else {
        120.0 * std::f64::consts::PI / (u + 1.393 + 0.667 * (u + 1.444).ln())
    };
    ohms / LIGHT
}

fn assert_near(own: f64, wanted: f64, share: f64) {
    assert!(
        (own - wanted).abs() <= wanted.abs() * share,
        "{own} instead of {wanted}"
    );
}

#[test]
fn a_track_over_a_plane_has_the_inductance_of_its_impedance() {
    for width in [0.15, 0.3, 0.8] {
        let of = |length: f64| {
            let (from, to) = (at(-20.0, 0.0), at(length - 20.0, 0.0));
            let mut shapes = vec![pad("GND", from.x, 0.0, 0.1), track("GND", from, to, width)];
            shapes.extend(via("GND", to.x, 0.0));
            shapes.push(plane("In1.Cu"));
            to_plane(shapes).unwrap()
        };
        let (short, long) = (of(10.0), of(20.0));
        // The ends of both are the same.
        let per_mm = (long.nh - short.nh) / 10.0;
        let thick = stack().copper[0].thickness();
        assert_near(per_mm, of_a_line(width + thick, height()), 0.06);
        assert!(long.tracks > long.vias && long.uncovered == 0.0);
        assert_eq!(long.into_plane.len(), 1);
    }
}

#[test]
fn a_via_to_a_plane_has_the_inductance_of_the_wall_with_its_mirror() {
    let mut shapes = vec![pad("GND", 0.0, 0.0, 0.5)];
    shapes.extend(via("GND", 0.0, 0.0));
    shapes.push(plane("In2.Cu"));
    let asked = Asked {
        nets: &["GND"],
        planes: &[2],
        bridges: Vec::new(),
        goal: Goal::Plane,
    };
    let own = asked.way(shapes).unwrap();
    let stack = stack();
    let high = stack.copper[0].bottom - stack.copper[2].top;
    // The rule 0.2 · h · (ln(4h / d) + 1) has no way back in it and is too much.
    // The wall with its mirror is half of a wire of twice the height.
    let ratio = (4.0 * high / 0.3).ln();
    assert!(own.nh < 0.2 * high * (ratio + 1.0));
    assert_near(own.nh, 0.2 * high * (ratio + 2_f64.ln() - 1.0), 0.06);
    assert_near(own.vias, own.nh, 1e-9);
    // Two of them side by side are better, but not twice as good.
    let mut two = vec![pad("GND", 0.0, 0.0, 1.4)];
    two.extend(via("GND", -0.5, 0.0));
    two.extend(via("GND", 0.5, 0.0));
    two.push(plane("In2.Cu"));
    let both = asked.way(two).unwrap();
    assert!(both.nh > own.nh * 0.5 && both.nh < own.nh * 0.75);
    assert_near(both.into_plane[0].1, 0.5, 1e-6);
}

#[test]
fn a_wide_pour_has_as_much_for_each_square_as_the_field_under_it() {
    let mut shapes = vec![shape(
        Source::Pad,
        "F.Cu",
        "GND",
        rectangle(at(-8.0, 0.0), 1.0, 10.0),
    )];
    shapes.push(shape(
        Source::Zone,
        "F.Cu",
        "GND",
        rectangle(at(0.0, 0.0), 17.0, 10.0),
    ));
    for row in -12..=12 {
        shapes.extend(via("GND", 8.2, f64::from(row) * 0.4));
    }
    shapes.push(plane("In1.Cu"));
    let own = to_plane(shapes).unwrap();
    // µ0 · h for a square, from the edge of the pad to the vias.
    let wanted = 1.2566 * height() * (8.2 + 7.5) / 10.0;
    assert_near(own.pours, wanted, 0.1);
    assert!(own.vias < own.pours / 4.0);
}

/// Two pads of a capacitor, each with a via beside it, 0.5 mm long tracks, and the
/// plane of the net under them.
fn capacitor(apart: f64) -> (Vec<Shape>, Vec<Bridge>) {
    let ends = [at(-apart / 2.0, 0.0), at(apart / 2.0, 0.0)];
    let mut shapes = vec![
        pad("VCC", ends[0].x, 0.0, 0.5),
        pad("GND", ends[1].x, 0.0, 0.5),
        track("GND", ends[1], at(ends[1].x + 0.6, 0.0), 0.3),
    ];
    shapes.extend(via("GND", ends[1].x + 0.6, 0.0));
    shapes.push(plane("In1.Cu"));
    let part = Bridge {
        part: "C1".into(),
        pads: [0, 1],
    };
    (shapes, vec![part])
}

#[test]
fn a_capacitor_has_the_inductance_that_makers_give() {
    // The distance between the pads of 0402, 0603, and 0805.
    for (apart, wanted) in [(0.96, 0.3..0.6), (1.55, 0.4..0.9), (1.9, 0.5..1.0)] {
        let (shapes, bridges) = capacitor(apart);
        let asked = Asked {
            nets: &["GND", "VCC"],
            planes: &[1],
            bridges,
            goal: Goal::Plane,
        };
        let own = asked.way(shapes).unwrap();
        assert!(wanted.contains(&own.parts), "{} at {apart}", own.parts);
        assert_near(own.nh, own.parts + own.tracks + own.vias + own.pours, 1e-9);
        assert_eq!(own.through, [("C1".to_string(), 1.0)]);
    }
}

#[test]
fn copper_of_another_net_or_a_gap_leads_nowhere() {
    let mut shapes = vec![
        pad("GND", 0.0, 0.0, 0.5),
        track("GND", at(0.0, 0.0), at(2.0, 0.0), 0.2),
    ];
    shapes.extend(via("GND", 5.0, 0.0));
    shapes.extend(via("VCC", 2.0, 0.0));
    shapes.push(plane("In1.Cu"));
    assert_eq!(to_plane(shapes.clone()), None);
    shapes.push(track("GND", at(2.0, 0.0), at(5.0, 0.0), 0.2));
    assert!(to_plane(shapes).is_some());
}

#[test]
fn a_track_without_a_plane_under_it_is_named() {
    let mut shapes = vec![
        pad("GND", 40.0, 0.0, 0.5),
        track("GND", at(40.0, 0.0), at(29.0, 0.0), 0.3),
    ];
    shapes.extend(via("GND", 29.0, 0.0));
    shapes.push(plane("In1.Cu"));
    let own = board(&LAYERS, shapes);
    let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
    let area = WayArea {
        nets: &["GND".to_string()],
        planes: &[1],
        bridges: &[],
        joined: &[],
        window: Window::square(35.0, 0.0, 30.0),
        close: Window::square(35.0, 0.0, 30.0),
    };
    let ways = Ways::new(&own, &stack, &area);
    let way = ways.to(Goal::Plane, &[0]).unwrap().from(0).unwrap();
    assert!(way.uncovered > 0.9, "{}", way.uncovered);
}

#[test]
fn from_pad_to_pad_without_a_plane_it_is_the_loop_in_air() {
    // A square of four tracks with a gap.
    let side = 10.0;
    let corners = [at(0.0, 0.0), at(side, 0.0), at(side, side), at(0.0, side)];
    let mut shapes = vec![
        pad("GND", 0.0, 0.0, 0.1),
        pad("GND", 0.0, 0.8, 0.1),
        track("GND", at(0.0, 0.8), corners[3], 0.5),
    ];
    for ends in corners.windows(2) {
        shapes.push(track("GND", ends[0], ends[1], 0.5));
    }
    let asked = Asked {
        nets: &["GND"],
        planes: &[],
        bridges: Vec::new(),
        goal: Goal::Pads(&[1]),
    };
    let own = asked.way(shapes).unwrap();
    // Grover: 0.8 · s · (ln(2s / width) + 0.226 · width / s - 0.274) for a flat
    // conductor without thickness, from its geometric mean distance.
    let wide = 0.5 + stack().copper[0].thickness();
    let wanted = 0.8 * side * ((side / (0.2235 * wide)).ln() - 0.774);
    assert_near(own.nh, wanted, 0.05);
}
