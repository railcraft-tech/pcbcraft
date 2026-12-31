use super::super::copper::tests::{board, shape};
use super::super::{Flow, Terminal};
use super::*;
use crate::geometry::{rectangle, stadium, BoardFacts, Curve, PathOutline};

const LAYERS: [&str; 2] = ["F.Cu", "B.Cu"];
/// Of a square of 35 µm copper.
const SQUARE_OHMS: f64 = 1.0 / (COPPER_SIEMENS * 35e-6);

fn pad(layer: &str, x: f64, y: f64) -> Shape {
    let own = rectangle(Point::new(x, y), 1.0, 1.0);
    shape(Source::Pad, layer, "A", own)
}

fn track(layer: &str, from: (f64, f64), to: (f64, f64), width: f64) -> Shape {
    let ends = [from, to].map(|own| Point::new(own.0, own.1));
    let mut own = shape(Source::Track, layer, "A", stadium(ends[0], ends[1], width));
    own.width = Some(width);
    own
}

/// A via with its rings and its hole.
fn via(x: f64, y: f64) -> Vec<Shape> {
    let ring = |radius| Outline::Circle {
        center: Point::new(x, y),
        radius,
    };
    vec![
        shape(Source::Via, "F.Cu", "A", ring(0.3)),
        shape(Source::Via, "B.Cu", "A", ring(0.3)),
        shape(Source::Hole, "drill", "A", ring(0.15)),
    ]
}

fn terminal(name: &str, shape: usize, amps: f64) -> Terminal {
    Terminal {
        name: name.into(),
        shapes: vec![shape],
        amps,
        at: None,
    }
}

/// Between the first shape and the second, with 2 A.
fn with_carried(own: &BoardGeometry, each: impl FnOnce(&Carried, &[Terminal])) {
    let stack = Stack::of(own, &BoardFacts::default()).unwrap();
    let wires = Wires::new(own, &stack, "A");
    let to = [terminal("J2", 1, 2.0)];
    let carried = wires.carried(&terminal("J1", 0, 0.0), &to);
    each(&carried.expect("copper joins them"), &to);
}

fn milliohms(own: &BoardGeometry) -> f64 {
    let mut found = 0.0;
    with_carried(own, |carried, to| {
        found = carried.answer(to).volts[0] / 2.0 * 1e3;
    });
    found
}

fn count(own: &BoardGeometry, source: Source) -> usize {
    let mut own = own.shapes.iter().map(|shape| shape.source);
    let mut count = 0;
    while own.any(|other| other == source) {
        count += 1;
    }
    count
}

/// A supply track of 20 mm with a sense line of 60 mm to a pad of its own, which
/// begins in the middle.
fn with_branch() -> BoardGeometry {
    let mut shapes = vec![
        pad("F.Cu", 0.0, 0.0),
        pad("F.Cu", 20.0, 0.0),
        track("F.Cu", (0.0, 0.0), (20.0, 0.0), 0.7),
        track("F.Cu", (10.0, 0.0), (10.0, 2.0), 0.2),
        track("B.Cu", (10.0, 2.0), (70.0, 2.0), 0.2),
        pad("B.Cu", 70.0, 2.0),
    ];
    shapes.extend(via(10.0, 2.0));
    board(&LAYERS, shapes)
}

#[test]
fn a_track_has_the_resistance_of_its_squares() {
    let own = with_branch();
    let wanted = SQUARE_OHMS * 20.0 / 0.7 * 1e3;
    // The pads are half a millimetre of wider copper at each end.
    let found = milliohms(&own);
    assert!((found / wanted - 1.0).abs() < 0.06, "{found} {wanted}");
    with_carried(&own, |carried, to| {
        let answer = carried.answer(to);
        assert!((answer.watts - 4.0 * found * 1e-3).abs() < 1e-9);
        let (_, layer, density) = answer.densest.unwrap();
        assert_eq!(layer, 0);
        assert!((density - 2.0 / (0.7 * 0.035)).abs() < 0.1, "{density}");
        assert_eq!((answer.hole, answer.holes), (None, 0));
    });
}

#[test]
fn a_branch_without_a_current_is_left_out_and_changes_nothing() {
    let own = with_branch();
    with_carried(&own, |carried, to| {
        let from = terminal("J1", 0, 0.0);
        let (less, ends) = carried.board(&[&from, &to[0]]);
        assert_eq!(count(&less, Source::Track), 1);
        assert_eq!(count(&less, Source::Pad), 2);
        assert_eq!(count(&less, Source::Via), 0);
        for (end, wanted) in ends.iter().zip([0, 1]) {
            assert_eq!(less.shapes[end.shapes[0]], own.shapes[wanted]);
        }
        // The grid is then as coarse as the track that carries the current allows.
        let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
        let bricks = |board: &BoardGeometry, from: &Terminal, to: &Terminal| {
            let flow = Flow::new(board, &stack, "A", from, std::slice::from_ref(to), 100_000);
            flow.unwrap().question.bricks.filled().count()
        };
        let (all, few) = (
            bricks(&own, &from, &to[0]),
            bricks(&less, &ends[0], &ends[1]),
        );
        assert!(few * 5 < all, "{few} {all}");
        let narrow = carried.narrowest().unwrap();
        assert_eq!((narrow.layer, narrow.width), (0, 0.7));
    });
}

#[test]
fn a_track_is_cut_where_its_current_ends() {
    let own = board(
        &LAYERS,
        vec![
            pad("F.Cu", 0.0, 0.0),
            pad("F.Cu", 10.0, 5.0),
            // It goes on for 20 mm after the other one leaves it.
            track("F.Cu", (0.0, 0.0), (30.0, 0.0), 0.5),
            track("F.Cu", (10.0, 0.0), (10.0, 5.0), 0.5),
        ],
    );
    with_carried(&own, |carried, to| {
        let (less, _) = carried.board(&[&terminal("J1", 0, 0.0), &to[0]]);
        let ends = less
            .shapes
            .iter()
            .map(|own| outline_window(&own.occupied).x_max);
        let most = ends.fold(0.0, f64::max);
        assert!((most - 10.5).abs() < 0.01, "{most}");
    });
}

#[test]
fn copper_that_shares_the_current_stays() {
    // A second track on the other side, a wider one on top of the first, and a
    // pour that touches the track only.
    let mut shapes = vec![
        pad("F.Cu", 0.0, 0.0),
        pad("F.Cu", 20.0, 0.0),
        track("F.Cu", (0.0, 0.0), (20.0, 0.0), 0.5),
        track("F.Cu", (6.0, 0.0), (9.0, 0.0), 0.9),
        track("B.Cu", (2.0, 0.0), (18.0, 0.0), 0.5),
        shape(
            Source::Zone,
            "F.Cu",
            "A",
            rectangle(Point::new(14.0, 0.5), 3.0, 1.0),
        ),
    ];
    shapes.extend(via(2.0, 0.0));
    shapes.extend(via(18.0, 0.0));
    let own = board(&LAYERS, shapes);
    with_carried(&own, |carried, to| {
        let (less, _) = carried.board(&[&terminal("J1", 0, 0.0), &to[0]]);
        assert_eq!(less.shapes.len(), own.shapes.len());
        let answer = carried.answer(to);
        assert_eq!(answer.holes, 2);
        // The way over the back is as wide and has two walls more.
        let (_, amps) = answer.hole.unwrap();
        assert!((0.6..1.0).contains(&amps), "{amps}");
    });
}

#[test]
fn a_pour_has_the_resistance_of_its_form() {
    let strip = |y: f64| {
        let own = rectangle(Point::new(20.0, y), 40.0, 4.0);
        shape(Source::Zone, "F.Cu", "A", own)
    };
    let mut own = board(
        &LAYERS,
        vec![pad("F.Cu", 1.0, 0.0), pad("F.Cu", 39.0, 0.0), strip(0.0)],
    );
    // 37 mm between the pads, and some more where the current spreads.
    let squares = milliohms(&own) / SQUARE_OHMS / 1e3;
    assert!((9.3..10.6).contains(&squares), "{squares}");
    // Another pour that touches it, or lies on it, carries a half.
    for y in [4.0, 3.9] {
        own.shapes.push(strip(y));
        let both = milliohms(&own) / SQUARE_OHMS / 1e3;
        assert!((0.5..0.75).contains(&(both / squares)), "{both} {squares}");
        own.shapes.pop();
    }
}

#[test]
fn an_arc_is_as_long_as_it_is() {
    let turn = |radius: f64, degrees: f64| {
        let (sin, cos) = f64::to_radians(degrees).sin_cos();
        Point::new(radius * cos, radius * sin)
    };
    let side = |radius: f64, from: f64, to: f64| Curve::Arc {
        to: turn(radius, to),
        mid: turn(radius, (from + to) / 2.0),
    };
    let end = |degrees: f64, to: f64, beyond: f64| {
        let at = turn(10.0, degrees);
        let away = turn(0.25, degrees + beyond);
        Curve::Arc {
            to: turn(to, degrees),
            mid: Point::new(at.x + away.x, at.y + away.y),
        }
    };
    // A half circle of 10 mm around the origin, 0.5 mm wide, with round ends.
    let arc = Outline::Path(PathOutline {
        start: turn(10.25, 0.0),
        segments: vec![
            side(10.25, 0.0, 180.0),
            end(180.0, 9.75, 90.0),
            side(9.75, 180.0, 0.0),
            end(0.0, 10.25, -90.0),
        ],
    });
    let line = Line::new(centre_line(&arc).unwrap());
    let half = std::f64::consts::PI * 10.0;
    assert!((line.length() - half).abs() < 0.02, "{}", line.length());
    let at = line.at(half / 2.0);
    assert!(away(at, Point::new(0.0, 10.0)) < 0.02, "{at:?}");
    let mut track = shape(Source::Track, "F.Cu", "A", arc);
    track.width = Some(0.5);
    let own = board(
        &LAYERS,
        vec![pad("F.Cu", 10.0, 0.0), pad("F.Cu", -10.0, 0.0), track],
    );
    let wanted = SQUARE_OHMS * half / 0.5 * 1e3;
    let found = milliohms(&own);
    assert!((found / wanted - 1.0).abs() < 0.04, "{found} {wanted}");
    // A cut on it is at the end of the piece that stays, from either side.
    for (along, end) in [([0.0, 10.0], 1), ([10.0, 99.0], 0)] {
        let own = part(&own, along).unwrap();
        let at = own.ends[end].at.unwrap();
        let shape = &own.board.shapes[own.ends[end].shapes[0]];
        let points = centre_line(&shape.occupied).unwrap();
        let nearest = points.iter().map(|own| away(*own, at));
        let nearest = nearest.fold(f64::INFINITY, f64::min);
        assert!(nearest < 1e-6, "{along:?}: {nearest} from {at:?}");
    }
}

/// Two pads with one number, and a track that leads to one of them.
#[test]
fn a_pad_without_copper_takes_no_share() {
    let mut shapes = vec![
        pad("F.Cu", 0.0, 0.0),
        pad("F.Cu", 20.0, 0.0),
        track("F.Cu", (0.0, 0.0), (20.0, 0.0), 1.0),
    ];
    let alone = milliohms(&board(&LAYERS, shapes.clone()));
    shapes.push(pad("F.Cu", 20.0, 8.0));
    let own = board(&LAYERS, shapes);
    let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
    let wires = Wires::new(&own, &stack, "A");
    let mut to = terminal("J1", 1, 2.0);
    to.shapes.push(3);
    let carried = wires.carried(&terminal("J2", 0, 0.0), std::slice::from_ref(&to));
    let answer = carried.unwrap().answer(&[to]);
    assert!((answer.volts[0] / 2.0 * 1e3 - alone).abs() < 1e-9);
}

#[test]
fn a_track_without_a_width_joins_nothing() {
    let shapes = vec![
        pad("F.Cu", 0.0, 0.0),
        pad("F.Cu", 5.0, 0.0),
        track("F.Cu", (0.0, 0.0), (5.0, 0.0), 0.0),
    ];
    let own = board(&LAYERS, shapes);
    let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
    let wires = Wires::new(&own, &stack, "A");
    let to = [terminal("J2", 1, 1.0)];
    assert!(wires.carried(&terminal("J1", 0, 0.0), &to).is_none());
}

#[test]
fn what_nothing_joins_has_no_current() {
    let own = board(&LAYERS, vec![pad("F.Cu", 0.0, 0.0), pad("F.Cu", 5.0, 0.0)]);
    let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
    let wires = Wires::new(&own, &stack, "A");
    let ends = [terminal("J1", 0, 0.0), terminal("J2", 1, 1.0)];
    assert!(wires.carried(&ends[0], &ends[1..]).is_none());
    assert!(wires.part(&ends[0], &ends[1], [0.0, 1.0]).is_none());
}

/// A line of 30 mm with a corner, a stub at 5 mm, and another net beside it.
fn line() -> BoardGeometry {
    let mut own = vec![
        pad("F.Cu", 0.0, 0.0),
        pad("F.Cu", 20.0, 10.0),
        track("F.Cu", (0.0, 0.0), (20.0, 0.0), 0.3),
        track("F.Cu", (20.0, 10.0), (20.0, 0.0), 0.3),
        track("F.Cu", (5.0, 0.0), (5.0, 3.0), 0.3),
        track("F.Cu", (0.0, 8.0), (10.0, 8.0), 0.3),
    ];
    own[5].net = Some("B".into());
    board(&LAYERS, own)
}

fn part(own: &BoardGeometry, along: [f64; 2]) -> Result<Part, AlongError> {
    let stack = Stack::of(own, &BoardFacts::default()).unwrap();
    let wires = Wires::new(own, &stack, "A");
    let ends = [terminal("J1", 0, 0.0), terminal("J2", 1, 0.0)];
    wires.part(&ends[0], &ends[1], along).unwrap()
}

fn tracks(own: &BoardGeometry) -> Vec<(f64, f64, f64, f64)> {
    let own = own
        .shapes
        .iter()
        .filter(|own| own.net.as_deref() == Some("A"));
    let own = own.filter(|own| own.source == Source::Track).map(|own| {
        let points = centre_line(&own.occupied).unwrap();
        (points[0].x, points[0].y, points[1].x, points[1].y)
    });
    own.collect()
}

fn near(own: Option<Point>, x: f64, y: f64) -> bool {
    own.is_some_and(|own| away(own, Point::new(x, y)) < 1e-6)
}

#[test]
fn the_first_part_of_a_line_keeps_its_stub() {
    let own = part(&line(), [0.0, 8.0]).unwrap();
    assert!((own.whole - 30.0).abs() < 1e-6, "{}", own.whole);
    assert_eq!(own.along, [0.0, 8.0]);
    assert_eq!(
        tracks(&own.board),
        [(0.0, 0.0, 8.0, 0.0), (5.0, 0.0, 5.0, 3.0)]
    );
    // The pad behind the cut is gone, and the other net is there.
    assert_eq!(count(&own.board, Source::Pad), 1);
    assert!(own
        .board
        .shapes
        .iter()
        .any(|own| own.net.as_deref() == Some("B")));
    assert_eq!((own.ends[0].at, &*own.ends[0].shapes), (None, &[0][..]));
    assert!(near(own.ends[1].at, 8.0, 0.0), "{:?}", own.ends[1]);
    assert_eq!(own.ends[1].name, "8.00 mm from J1");
}

#[test]
fn a_part_can_begin_and_end_on_a_track() {
    let own = part(&line(), [10.0, 25.0]).unwrap();
    assert_eq!(
        tracks(&own.board),
        [(10.0, 0.0, 20.0, 0.0), (20.0, 5.0, 20.0, 0.0)]
    );
    assert!(near(own.ends[0].at, 10.0, 0.0) && near(own.ends[1].at, 20.0, 5.0));
    let one = part(&line(), [10.0, 12.0]).unwrap();
    assert_eq!(tracks(&one.board), [(10.0, 0.0, 12.0, 0.0)]);
    // To the end of the line and beyond is the pad.
    let last = part(&line(), [22.0, 99.0]).unwrap();
    assert_eq!(tracks(&last.board), [(20.0, 10.0, 20.0, 2.0)]);
    assert!(last.ends[1].at.is_none() && (last.along[1] - 30.0).abs() < 1e-6);
}

#[test]
fn a_cut_that_leaves_another_way_is_no_cut() {
    let mut own = line();
    own.shapes.push(track("F.Cu", (6.0, 0.0), (6.0, 1.0), 0.3));
    own.shapes.push(track("F.Cu", (6.0, 1.0), (16.0, 1.0), 0.3));
    own.shapes
        .push(track("F.Cu", (16.0, 1.0), (16.0, 0.0), 0.3));
    let err = part(&own, [0.0, 10.0]).unwrap_err().to_string();
    assert!(
        err.starts_with("at 10 mm from J1 the line cannot be cut"),
        "{err}"
    );
    // Close to the end of the loop it moves there.
    let near = part(&own, [15.0, 30.0]).unwrap();
    assert!((near.along[0] - 16.0).abs() < 0.01, "{:?}", near.along);
    let pad = part(&line(), [0.2, 10.0]).unwrap();
    assert!((pad.along[0] - 0.5).abs() < 0.01, "{:?}", pad.along);
}

#[test]
fn a_part_that_is_none_says_what_to_write() {
    for along in [[5.0, 5.0], [-1.0, 3.0], [0.0, f64::NAN]] {
        let err = part(&line(), along).unwrap_err().to_string();
        assert!(err.contains("[a, b] in millimetres from J1"), "{err}");
    }
    let err = part(&line(), [40.0, 50.0]).unwrap_err().to_string();
    assert_eq!(
        err,
        "along begins at 40 mm, and the line ends after 30.00 mm"
    );
}

/// A line of 20 mm to a second pad, and a third pad at the end of a track that
/// leaves it at `x`.
fn with_a_third_pad(x: f64) -> BoardGeometry {
    let shapes = vec![
        pad("F.Cu", 0.0, 0.0),
        pad("F.Cu", 20.0, 0.0),
        pad("F.Cu", x, 10.0),
        track("F.Cu", (0.0, 0.0), (20.0, 0.0), 0.2),
        track("F.Cu", (x, 0.0), (x, 10.0), 0.2),
    ];
    board(&LAYERS, shapes)
}

#[test]
fn a_branch_is_measured_from_the_end_of_the_line() {
    let branch = |x: f64| {
        let own = with_a_third_pad(x);
        let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
        let [from, to, other] = [0, 1, 2].map(|shape| terminal("J", shape, 0.0));
        let found = Wires::new(&own, &stack, "A").branch(&from, &to, &other);
        found.unwrap()
    };
    let before = branch(13.0);
    assert!((before.before_end - 7.0).abs() < 0.01, "{before:?}");
    let at = before.at.unwrap();
    assert!((at.x - 13.0).abs() < 0.01 && at.y.abs() < 0.01, "{at:?}");
    assert!(branch(20.0).before_end < 0.01);
}

#[test]
fn nothing_branches_off_where_no_copper_leads() {
    let mut own = with_a_third_pad(13.0);
    own.shapes.pop();
    let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
    let [from, to, other] = [0, 1, 2].map(|shape| terminal("J", shape, 0.0));
    let wires = Wires::new(&own, &stack, "A");
    assert_eq!(wires.branch(&from, &to, &other), None);
}

#[test]
fn two_ways_side_by_side_are_half_as_long_and_a_shared_one_is_not() {
    // From a pad of 1 mm to pads 3.5 mm to its left and right: 2.5 mm of track.
    let shapes = vec![
        pad("F.Cu", 0.0, 0.0),
        pad("F.Cu", -3.5, 0.0),
        pad("F.Cu", 3.5, 0.0),
        track("F.Cu", (0.0, 0.0), (-3.5, 0.0), 0.2),
        track("F.Cu", (0.0, 0.0), (3.5, 0.0), 0.2),
    ];
    let own = board(&LAYERS, shapes);
    let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
    let wires = Wires::new(&own, &stack, "A");
    let far = |links: &[_], ends: &[_]| wires.millimetres(0, links, ends);
    let one = far(&[], &[(1, 0.5)]).unwrap();
    assert!((one - 3.0).abs() < 0.02, "{one}");
    let two = far(&[], &[(1, 0.5), (2, 0.5)]).unwrap();
    assert!((two - 1.5).abs() < 0.02, "{two}");
    // The two tracks meet again, and two ways go on from there.
    let shared = far(&[([1, 2], 0.0)], &[(1, 1.0), (1, 1.0)]).unwrap();
    assert!((shared - 1.75).abs() < 0.02, "{shared}");
    assert_eq!(far(&[], &[]), None);
}

#[test]
fn the_time_of_a_line_has_its_vias_and_not_what_hangs_on_it() {
    let mut shapes = vec![pad("F.Cu", 0.0, 0.0), pad("F.Cu", 20.0, 0.0)];
    shapes.push(track("F.Cu", (0.0, 0.0), (5.0, 0.0), 0.2));
    shapes.extend(via(5.0, 0.0));
    shapes.push(track("B.Cu", (5.0, 0.0), (15.0, 0.0), 0.2));
    shapes.extend(via(15.0, 0.0));
    shapes.push(track("F.Cu", (15.0, 0.0), (20.0, 0.0), 0.2));
    // To a test point.
    shapes.push(track("F.Cu", (2.0, 0.0), (2.0, 6.0), 0.2));
    let own = board(&LAYERS, shapes);
    let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
    let wires = Wires::new(&own, &stack, "A");
    let ends = [terminal("J1", 0, 0.0), terminal("U1", 1, 0.0)];
    let pace = Pace {
        outer: 5.0,
        inner: 7.0,
    };
    let height = stack.copper[0].bottom - stack.copper[1].top;
    let found = wires.picoseconds(&ends[0], &ends[1], pace).unwrap();
    let expected = 20.0 * 5.0 + 2.0 * height * 7.0;
    assert!((found - expected).abs() < 0.01, "{found} {expected}");
}

#[test]
fn a_way_across_two_tracks_that_touch_has_the_gap_between_their_middles() {
    let mut shapes = vec![pad("F.Cu", 0.0, 0.0), pad("F.Cu", 0.0, 10.0)];
    // Two lines 0.1 mm apart, 0.2 mm wide, that touch all along.
    for (from, to) in [
        ((0.0, 0.0), (5.0, 0.0)),
        ((5.0, 0.0), (5.0, 3.0)),
        ((5.0, 3.0), (5.1, 3.0)),
        ((5.1, 3.0), (5.1, 0.0)),
        ((5.1, 0.0), (9.0, 0.0)),
        ((9.0, 0.0), (0.0, 10.0)),
    ] {
        shapes.push(track("F.Cu", from, to, 0.2));
    }
    let own = board(&LAYERS, shapes);
    let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
    let wires = Wires::new(&own, &stack, "A");
    let ends = [terminal("J1", 0, 0.0), terminal("U1", 1, 0.0)];
    let (_, found) = wires.way(&ends[0], &ends[1]).unwrap();
    // The copper is one piece there, so the way goes across and not around.
    let expected = 5.0 + 0.1 + 3.9 + 9.0_f64.hypot(10.0);
    assert!((found - expected).abs() < 0.01, "{found} {expected}");
}
