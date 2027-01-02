use super::super::validator::compiled;
use super::*;
use pcbcraft_domain::geometry::{
    rectangle, stadium, ClearanceClass, FootprintName, Outline, PadForm, Point, Shape, Source,
};

fn shape(source: Source, layer: &str, net: Option<&str>, occupied: Outline) -> Shape {
    Shape {
        source,
        layer: layer.into(),
        reference: None,
        pad: None,
        net: net.map(Into::into),
        width: None,
        blocks: true,
        clearance_class: ClearanceClass::Copper {
            net: net.map(Into::into),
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
        clearance: occupied.clone(),
        occupied,
    }
}

fn pad(reference: &str, number: &str, net: &str, center: Point) -> Shape {
    Shape {
        reference: Some(reference.into()),
        pad: Some(number.into()),
        pad_form: Some(PadForm::Smd),
        ..shape(Source::Pad, "F.Cu", Some(net), rectangle(center, 0.5, 0.4))
    }
}

fn track(layer: &str, net: &str, start: Point, end: Point) -> Shape {
    Shape {
        width: Some(0.2),
        ..shape(Source::Track, layer, Some(net), stadium(start, end, 0.2))
    }
}

/// A plated pad of one copper circle and its drill.
fn tht(reference: &str, copper: Point, radius: f64, hole: Point, drill: f64) -> [Shape; 2] {
    let pad = Shape {
        reference: Some(reference.into()),
        pad: Some("1".into()),
        pad_form: Some(PadForm::Through),
        ..shape(
            Source::Pad,
            "F.Cu",
            Some("SIG"),
            Outline::Circle {
                center: copper,
                radius,
            },
        )
    };
    let drill = Shape {
        reference: Some(reference.into()),
        pad: Some("1".into()),
        pad_form: Some(PadForm::Through),
        width: Some(drill),
        clearance_class: ClearanceClass::Hole,
        ..shape(
            Source::Hole,
            "drill",
            Some("SIG"),
            Outline::Circle {
                center: hole,
                radius: drill / 2.0,
            },
        )
    };
    [pad, drill]
}

fn edge(center: Point, width: f64, height: f64) -> Shape {
    Shape {
        inset: true,
        clearance_class: ClearanceClass::Edge,
        ..shape(
            Source::Edge,
            "Edge.Cuts",
            None,
            rectangle(center, width, height),
        )
    }
}

fn board(layers: &[&str], shapes: Vec<Shape>) -> BoardGeometry {
    BoardGeometry {
        copper: Vec::new(),
        pours: Vec::new(),
        areas: Vec::new(),
        prints: Vec::new(),
        windows: Default::default(),
        copper_layers: layers.iter().map(|layer| (*layer).to_string()).collect(),
        outer_copper_mm: Some(0.035),
        inner_copper_mm: None,
        footprints: Vec::new(),
        shapes,
    }
}

fn two_layer(shapes: Vec<Shape>) -> BoardGeometry {
    board(&["F.Cu", "B.Cu"], shapes)
}

fn spec() -> Spec {
    Spec {
        project: "board.kicad_pro".into(),
        mask_color: "green".into(),
        rails: Vec::new(),
        allow_overhang: Vec::new(),
        outer_copper_oz: None,
        inner_copper_oz: None,
        v_cut: false,
        same_net_spacing_mm: None,
        same_net_via_spacing_mm: None,
        checks: BTreeMap::new(),
    }
}

fn line(board: &BoardGeometry, spec: &Spec, name: &str) -> Line {
    line_with(board, &[], spec, name)
}

fn line_with(board: &BoardGeometry, parts: &[Footprint], spec: &Spec, name: &str) -> Line {
    report(board, parts, spec)
        .unwrap()
        .into_iter()
        .find(|line| line.name == name)
        .unwrap_or_else(|| panic!("no line {name}"))
}

#[test]
fn smd_pads_closer_than_0_15_mm_fail() {
    let left = pad("U4", "1", "+3V3", Point::new(0.0, 0.0));
    let right = pad("U4", "5", "GND", Point::new(0.63, 0.0));
    let mut board = board(&["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"], vec![left, right]);
    board.inner_copper_mm = Some(0.015);
    board.footprints = vec![FootprintName::named("U4", "XDFN")];
    let lines = report(&board, &[], &spec()).unwrap();
    let spacing = lines
        .iter()
        .find(|line| line.name == "smd-pad-spacing")
        .unwrap();
    assert_eq!(spacing.status, TestStatus::Failed, "{spacing:?}");
    assert!(spacing.printed().iter().any(|detail| detail.contains("U4")));
    let slots = lines
        .iter()
        .find(|line| line.name == "plated-slot")
        .unwrap();
    assert_eq!(slots.status, TestStatus::Passed);
}

#[test]
fn a_gap_at_a_limit_is_judged_alike_everywhere_on_the_board() {
    let findings = |x: f64, gap: f64| {
        let middle = Point::new(x, 50.0);
        let beside = Point::new(x + 0.25 + gap + 0.3, 50.0);
        let via = Outline::Circle {
            center: beside,
            radius: 0.3,
        };
        let board = two_layer(vec![
            pad("R1", "1", "SIG", middle),
            shape(Source::Via, "F.Cu", Some("GND"), via),
        ]);
        line(&board, &spec(), "different-net-spacing").details.len()
    };
    for step in 0..200 {
        let x = 100.0 + 0.73 * f64::from(step);
        // What is nearer touches, and a short is for the DRC.
        assert_eq!(findings(x, 0.004_998), 0, "{x}");
        assert_eq!(findings(x, 0.005), 1, "{x}");
        assert_eq!(findings(x, 0.099_998), 1, "{x}");
        assert_eq!(findings(x, 0.1), 0, "{x}");
    }
}

#[test]
fn a_two_layer_one_ounce_board_uses_a_0_10_mm_track_floor() {
    let floors = floors(&two_layer(Vec::new()), &spec()).unwrap();
    assert!((floors.track_width_mm - 0.10).abs() < 1e-9);
    assert!((floors.track_space_mm - 0.10).abs() < 1e-9);
}

#[test]
fn a_pad_inside_the_board_is_not_on_the_edge() {
    use pcbcraft_domain::geometry::boundary_gap;
    let board = rectangle(Point::new(70.0, 40.0), 140.0, 30.0);
    let pad = rectangle(Point::new(61.0, 39.0), 1.0, 0.5);
    let gap = boundary_gap(&board, &pad);
    assert!(gap.distance > 1.0, "{gap:?}");
    let rounded = pcbcraft_domain::geometry::round_rect(Point::new(61.0, 39.0), 1.0, 0.5, 0.1, 0.0);
    let gap = boundary_gap(&board, &rounded);
    assert!(gap.distance > 1.0, "round {gap:?}");
}

fn slot(width: f64, length: f64) -> Shape {
    let [_, mut drill] = tht("J1", Point::new(5.0, 5.0), 1.0, Point::new(5.0, 5.0), width);
    drill.drill_length_mm = Some(length);
    drill.occupied = stadium(
        Point::new(5.0 - (length - width) / 2.0, 5.0),
        Point::new(5.0 + (length - width) / 2.0, 5.0),
        width,
    );
    drill
}

#[test]
fn a_slot_shorter_than_twice_its_width_fails() {
    let short = two_layer(vec![slot(0.6, 1.0)]);
    let length = line(&short, &spec(), "slot-length");
    assert_eq!(length.status, TestStatus::Failed, "{length:?}");
    assert!(length.printed()[0].contains("2.000×"), "{length:?}");
    assert!(length
        .printed()
        .iter()
        .any(|detail| detail.contains("J1.1")));
    let width = line(&short, &spec(), "plated-slot");
    assert_eq!(width.status, TestStatus::Passed, "{width:?}");

    let long = two_layer(vec![slot(0.6, 1.5)]);
    assert_eq!(
        line(&long, &spec(), "slot-length").status,
        TestStatus::Passed
    );
}

#[test]
fn a_0_4_mm_plated_slot_fails_on_two_layers_and_passes_on_four() {
    let two = two_layer(vec![slot(0.4, 1.2)]);
    assert_eq!(
        line(&two, &spec(), "plated-slot").status,
        TestStatus::Failed
    );
    let four = board(&["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"], vec![slot(0.4, 1.2)]);
    assert_eq!(
        line(&four, &spec(), "plated-slot").status,
        TestStatus::Passed
    );
}

#[test]
fn two_adjacent_large_zones_of_different_nets_are_compared() {
    let gnd = shape(
        Source::Zone,
        "F.Cu",
        Some("GND"),
        rectangle(Point::new(10.0, 10.0), 20.0, 20.0),
    );
    let power = shape(
        Source::Zone,
        "F.Cu",
        Some("+5V"),
        rectangle(Point::new(30.05, 10.0), 20.0, 20.0),
    );
    let board = two_layer(vec![gnd, power]);
    let spacing = line(&board, &spec(), "different-net-spacing");
    assert_eq!(spacing.status, TestStatus::Failed, "{spacing:?}");
    assert!(
        spacing
            .printed()
            .iter()
            .any(|detail| detail.contains("0.050 mm")),
        "{spacing:?}"
    );
}

#[test]
fn two_large_zones_on_different_layers_are_not_compared() {
    let gnd = shape(
        Source::Zone,
        "F.Cu",
        Some("GND"),
        rectangle(Point::new(10.0, 10.0), 20.0, 20.0),
    );
    let power = shape(
        Source::Zone,
        "B.Cu",
        Some("+5V"),
        rectangle(Point::new(10.0, 10.0), 20.0, 20.0),
    );
    let board = two_layer(vec![gnd, power]);
    let spacing = line(&board, &spec(), "different-net-spacing");
    assert_eq!(spacing.status, TestStatus::Passed, "{spacing:?}");
}

#[test]
fn side_by_side_parallel_tracks_of_different_nets_report_their_true_gap() {
    let left = track("F.Cu", "A", Point::new(0.0, 0.0), Point::new(10.0, 0.0));
    let right = track("F.Cu", "B", Point::new(0.0, 0.28), Point::new(10.0, 0.28));
    let spacing = line(
        &two_layer(vec![left, right]),
        &spec(),
        "different-net-spacing",
    );
    assert_eq!(spacing.status, TestStatus::Failed, "{spacing:?}");
    assert!(
        spacing
            .printed()
            .iter()
            .any(|detail| detail.contains("0.080 mm")),
        "{spacing:?}"
    );
}

#[test]
fn a_track_parallel_to_a_large_zone_edge_reports_its_true_gap() {
    let zone = shape(
        Source::Zone,
        "F.Cu",
        Some("GND"),
        rectangle(Point::new(10.0, 10.0), 20.0, 20.0),
    );
    // Zone edge at y = 20. The track runs past both zone corners.
    let signal = track(
        "F.Cu",
        "SIG",
        Point::new(-5.0, 20.18),
        Point::new(25.0, 20.18),
    );
    let spacing = line(
        &two_layer(vec![zone, signal]),
        &spec(),
        "different-net-spacing",
    );
    assert_eq!(spacing.status, TestStatus::Failed, "{spacing:?}");
    assert!(
        spacing
            .printed()
            .iter()
            .any(|detail| detail.contains("0.080 mm")),
        "{spacing:?}"
    );
}

#[test]
fn inner_two_ounce_copper_raises_the_inner_spacing_floor() {
    let shapes = |layer: &str| {
        vec![
            track(layer, "A", Point::new(0.0, 0.0), Point::new(10.0, 0.0)),
            track(layer, "B", Point::new(0.0, 0.32), Point::new(10.0, 0.32)),
        ]
    };
    let layers = ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"];
    let heavy = Spec {
        inner_copper_oz: Some(2.0),
        ..spec()
    };
    let inner = line(
        &board(&layers, shapes("In1.Cu")),
        &heavy,
        "different-net-spacing",
    );
    assert_eq!(inner.status, TestStatus::Failed, "{inner:?}");
    assert!(inner.printed()[0].contains("inner"), "{inner:?}");
    let outer = line(
        &board(&layers, shapes("F.Cu")),
        &heavy,
        "different-net-spacing",
    );
    assert_eq!(outer.status, TestStatus::Passed, "{outer:?}");
    let light = line(
        &board(&layers, shapes("In1.Cu")),
        &spec(),
        "different-net-spacing",
    );
    assert_eq!(light.status, TestStatus::Passed, "{light:?}");
}

#[test]
fn a_circle_pad_offset_from_its_hole_has_a_thinner_ring() {
    let shapes = tht("J1", Point::new(0.3, 0.0), 0.6, Point::new(0.0, 0.0), 0.3);
    let ring = line(&two_layer(shapes.to_vec()), &spec(), "annular-ring");
    assert_eq!(ring.status, TestStatus::Failed, "{ring:?}");
    assert!(
        ring.printed()
            .iter()
            .any(|detail| detail.contains("0.150 mm annular")),
        "{ring:?}"
    );
}

#[test]
fn a_hole_outside_its_circle_pad_has_no_ring() {
    let shapes = tht("J1", Point::new(1.0, 0.0), 0.5, Point::new(0.0, 0.0), 0.3);
    let ring = line(&two_layer(shapes.to_vec()), &spec(), "annular-ring");
    assert_eq!(ring.status, TestStatus::Failed, "{ring:?}");
    assert!(
        ring.printed()
            .iter()
            .any(|detail| detail.contains("0.000 mm annular")),
        "{ring:?}"
    );
}

#[test]
fn pads_with_the_same_number_have_a_ring_each() {
    let numbered = |nth: u16, shapes: [Shape; 2]| {
        shapes.map(|shape| Shape {
            pad_nth: nth,
            ..shape
        })
    };
    let at = |x: f64| Point::new(x, 0.0);
    let rings = |shapes: Vec<Shape>| line(&two_layer(shapes), &spec(), "annular-ring");
    // Two tabs of a shield, 8 mm apart.
    let tabs = |drill: f64| {
        let first = numbered(0, tht("J1", at(0.0), 0.6, at(0.0), 0.6));
        let other = numbered(1, tht("J1", at(8.0), 0.6, at(8.0), drill));
        [first, other].concat()
    };
    let good = rings(tabs(0.6));
    assert_eq!(good.status, TestStatus::Passed, "{good:?}");
    let thin = rings(tabs(1.0));
    assert_eq!(
        thin.printed()[1..],
        ["J1.1 0.100 mm annular at 8.00,0.00"],
        "{thin:?}"
    );
    // A via of 0.4 mm in a thermal pad that has its number. On the back the pad
    // is not there, so the via is alone.
    let thermal = Shape {
        pad: Some("1".into()),
        ..pad("U1", "1", "SIG", at(0.0))
    };
    let via = numbered(1, tht("U1", at(0.0), 0.2, at(0.0), 0.2));
    let front = rings([vec![thermal.clone()], via.to_vec()].concat());
    // The pad is 0.4 mm high.
    assert!(front.printed()[1].contains("0.100 mm"), "{front:?}");
    let large = Shape {
        occupied: rectangle(at(0.0), 4.0, 4.0),
        ..thermal
    };
    let covered = rings([vec![large.clone()], via.to_vec()].concat());
    assert_eq!(covered.status, TestStatus::Passed, "{covered:?}");
    let mut both = [vec![large], via.to_vec()].concat();
    both.push(Shape {
        layer: "B.Cu".into(),
        ..via[0].clone()
    });
    assert!(rings(both).printed()[1].contains("0.100 mm"));
}

#[test]
fn the_ring_of_a_slot_is_measured_at_its_ends_too() {
    let [copper, drill] = tht("J1", Point::new(0.0, 0.0), 1.0, Point::new(0.0, 0.0), 0.6);
    let copper = Shape {
        occupied: stadium(Point::new(-0.6, 0.0), Point::new(0.6, 0.0), 1.4),
        ..copper
    };
    // 1.8 mm long: 0.4 mm of copper beside it, and 0.1 mm at an end.
    let drill = Shape {
        drill_length_mm: Some(1.8),
        occupied: stadium(Point::new(-0.6, 0.0), Point::new(0.6, 0.0), 0.6),
        ..drill
    };
    let longer = Shape {
        drill_length_mm: Some(2.4),
        occupied: stadium(Point::new(-0.9, 0.0), Point::new(0.9, 0.0), 0.6),
        ..drill.clone()
    };
    let ring = |drill: Shape| {
        let shapes = vec![copper.clone(), drill];
        line(&two_layer(shapes), &spec(), "annular-ring")
    };
    assert_eq!(ring(drill).status, TestStatus::Passed);
    let thin = ring(longer);
    assert!(thin.printed()[1].contains("0.100 mm annular"), "{thin:?}");
}

#[test]
fn a_via_hole_near_another_net_fails_in_one_pass() {
    let via_copper = shape(
        Source::Via,
        "F.Cu",
        Some("GND"),
        Outline::Circle {
            center: Point::new(0.0, 0.0),
            radius: 0.3,
        },
    );
    let via_hole = Shape {
        width: Some(0.3),
        clearance_class: ClearanceClass::Hole,
        ..shape(
            Source::Hole,
            "drill",
            Some("GND"),
            Outline::Circle {
                center: Point::new(0.0, 0.0),
                radius: 0.15,
            },
        )
    };
    let near = track("F.Cu", "SIG", Point::new(-2.0, 0.4), Point::new(2.0, 0.4));
    let inner = track("In1.Cu", "SIG", Point::new(-2.0, 0.4), Point::new(2.0, 0.4));
    let board = board(
        &["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"],
        vec![via_copper, via_hole, near, inner],
    );
    let lines = report(&board, &[], &spec()).unwrap();
    let find = |name: &str| lines.iter().find(|line| line.name == name).unwrap();
    let outer = find("via-hole-to-copper");
    assert_eq!(outer.status, TestStatus::Failed, "{outer:?}");
    assert_eq!(outer.assertions, 2, "{outer:?}");
    assert!(outer.printed().iter().any(|detail| detail.contains("F.Cu")));
    let inner = find("inner-via-hole-to-copper");
    assert_eq!(inner.status, TestStatus::Failed, "{inner:?}");
    assert!(inner
        .printed()
        .iter()
        .any(|detail| detail.contains("In1.Cu")));
    assert_eq!(find("via-diameter").status, TestStatus::Passed);
}

#[test]
fn drawn_copper_with_a_net_is_copper_of_that_net() {
    let hole = Shape {
        width: Some(0.3),
        clearance_class: ClearanceClass::Hole,
        ..shape(
            Source::Hole,
            "drill",
            Some("GND"),
            Outline::Circle {
                center: Point::new(0.0, 0.0),
                radius: 0.15,
            },
        )
    };
    let of = |net: Option<&str>| {
        let area = rectangle(Point::new(0.0, 0.0), 20.0, 20.0);
        let area = shape(Source::Graphic, "F.Cu", net, area);
        // 0.05 mm beside it.
        let beside = track(
            "F.Cu",
            "SIG",
            Point::new(-5.0, 10.15),
            Point::new(5.0, 10.15),
        );
        let board = two_layer(vec![hole.clone(), area, beside]);
        ["via-hole-to-copper", "different-net-spacing"]
            .map(|name| line(&board, &spec(), name).status)
    };
    let (passed, failed) = (TestStatus::Passed, TestStatus::Failed);
    assert_eq!(of(Some("GND")), [passed, failed]);
    assert_eq!(of(Some("VCC")), [failed, failed]);
    // A logo has none, and nothing is said about the gap beside it.
    assert_eq!(of(None), [failed, passed]);
}

#[test]
fn a_v_cut_edge_needs_0_4_mm_of_copper_clearance() {
    let board = two_layer(vec![
        edge(Point::new(10.0, 10.0), 20.0, 20.0),
        track("F.Cu", "SIG", Point::new(2.0, 0.4), Point::new(18.0, 0.4)),
    ]);
    let routed = line(&board, &spec(), "copper-to-edge");
    assert_eq!(routed.status, TestStatus::Passed, "{routed:?}");
    let v_cut = Spec {
        v_cut: true,
        ..spec()
    };
    let scored = line(&board, &v_cut, "copper-to-edge");
    assert_eq!(scored.status, TestStatus::Failed, "{scored:?}");
    assert!(scored.printed()[0].contains("V-cut"), "{scored:?}");
}

#[test]
fn copper_keeps_away_from_a_cut_out_as_from_the_outline() {
    let cutout = Shape {
        inset: false,
        ..edge(Point::new(10.0, 10.0), 4.0, 4.0)
    };
    // The cut-out begins at y = 8, and the track is 0.2 mm wide.
    let beside = |gap: f64| {
        let y = 8.0 - gap - 0.1;
        track("F.Cu", "SIG", Point::new(6.0, y), Point::new(14.0, y))
    };
    let check = |copper: Shape, v_cut: bool| {
        let outline = edge(Point::new(10.0, 10.0), 20.0, 20.0);
        let board = two_layer(vec![outline, cutout.clone(), copper]);
        line(&board, &Spec { v_cut, ..spec() }, "copper-to-edge")
    };
    assert_eq!(check(beside(0.25), false).status, TestStatus::Passed);
    let near = check(beside(0.1), false);
    assert_eq!(near.status, TestStatus::Failed, "{near:?}");
    assert!(
        near.printed()[1].starts_with("track 0.100 mm from a cut-out at"),
        "{near:?}"
    );
    // The sides of the board are scored, and the cut-out is milled.
    let milled = check(beside(0.25), true);
    assert_eq!(milled.status, TestStatus::Passed, "{milled:?}");

    let told = |copper: Shape| check(copper, false).printed()[1].clone();
    let across = track("F.Cu", "SIG", Point::new(6.0, 9.0), Point::new(14.5, 9.0));
    assert!(told(across).contains("cut-out"));
    let inside = track("F.Cu", "SIG", Point::new(9.0, 9.0), Point::new(11.0, 9.0));
    assert!(told(inside).contains("lies in a cut-out"));
    let pour = |outline| shape(Source::Zone, "F.Cu", Some("GND"), outline);
    let stale = pour(rectangle(Point::new(10.0, 10.0), 12.0, 12.0));
    assert!(told(stale).contains("covers a cut-out"));
}

#[test]
fn each_board_of_a_panel_has_its_own_outline() {
    let board = |copper: Shape| {
        two_layer(vec![
            edge(Point::new(10.0, 10.0), 20.0, 20.0),
            edge(Point::new(35.0, 10.0), 10.0, 10.0),
            copper,
        ])
    };
    let on_the_small_one = track(
        "F.Cu",
        "SIG",
        Point::new(33.0, 10.0),
        Point::new(36.0, 10.0),
    );
    let found = line(&board(on_the_small_one), &spec(), "copper-to-edge");
    assert_eq!(found.status, TestStatus::Passed, "{found:?}");
    let between = track(
        "F.Cu",
        "SIG",
        Point::new(22.0, 10.0),
        Point::new(28.0, 10.0),
    );
    let found = line(&board(between), &spec(), "copper-to-edge");
    assert!(found.printed()[1].contains("crosses the board edge"));
}

#[test]
fn a_keepout_at_the_edge_is_no_copper() {
    let outline = edge(Point::new(10.0, 10.0), 20.0, 20.0);
    let mut area = track("F.Cu", "SIG", Point::new(-1.0, 10.0), Point::new(5.0, 10.0));
    let status = |own: &Shape| {
        let board = two_layer(vec![outline.clone(), own.clone()]);
        line(&board, &spec(), "copper-to-edge").status
    };
    assert_eq!(status(&area), TestStatus::Failed);
    area.source = Source::Keepout;
    assert_eq!(status(&area), TestStatus::Passed);
}

#[test]
fn a_small_castellated_hole_on_a_small_board_fails_and_skips_copper_to_edge() {
    let shapes = tht("U1", Point::new(0.0, 4.0), 0.5, Point::new(0.0, 4.0), 0.4);
    let mut all = vec![edge(Point::new(4.0, 10.0), 8.0, 20.0)];
    all.extend(shapes);
    let board = two_layer(all);
    let castellated = line(&board, &spec(), "castellated-hole");
    assert_eq!(castellated.status, TestStatus::Failed, "{castellated:?}");
    assert!(castellated
        .printed()
        .iter()
        .any(|detail| detail.contains("U1.1")));
    assert!(castellated
        .printed()
        .iter()
        .any(|detail| detail.contains("8.00×20.00")));
    let edge = line(&board, &spec(), "copper-to-edge");
    assert_eq!(edge.status, TestStatus::Passed, "{edge:?}");
}

#[test]
fn a_castellated_hole_of_0_5_mm_on_a_large_board_passes() {
    let shapes = tht("U1", Point::new(0.0, 4.0), 0.6, Point::new(0.0, 4.0), 0.5);
    let mut all = vec![edge(Point::new(10.0, 10.0), 20.0, 20.0)];
    all.extend(shapes);
    let board = two_layer(all);
    let castellated = line(&board, &spec(), "castellated-hole");
    assert_eq!(castellated.status, TestStatus::Passed, "{castellated:?}");
}

#[test]
fn a_one_layer_board_fails_a_0_2_mm_hole() {
    let shapes = tht("J1", Point::new(5.0, 5.0), 0.6, Point::new(5.0, 5.0), 0.2);
    let one = board(&["F.Cu"], shapes.to_vec());
    let hole = line(&one, &spec(), "plated-hole");
    assert_eq!(hole.status, TestStatus::Failed, "{hole:?}");
    assert!(hole.printed()[0].contains("0.300 mm"), "{hole:?}");
    let two = line(&two_layer(shapes.to_vec()), &spec(), "plated-hole");
    assert_eq!(two.status, TestStatus::Passed, "{two:?}");
}

#[test]
fn a_nan_distance_does_not_panic_the_report() {
    let band = Band::fail("x", 1.0);
    let sites = vec![
        Site {
            distance: f64::NAN,
            status: TestStatus::Failed,
            band,
            label: "nan".into(),
            at: None,
            parts: Vec::new(),
            body: None,
        },
        Site {
            distance: 0.5,
            status: TestStatus::Failed,
            band,
            label: "half".into(),
            at: None,
            parts: Vec::new(),
            body: None,
        },
    ];
    let line = line_from_sites("x", sites);
    assert_eq!(line.status, TestStatus::Failed);
    assert_eq!(line.printed()[0], "x minimum is 1.000 mm");
}

fn body(reference: &str, layer: &str, center: Point) -> Shape {
    Shape {
        reference: Some(reference.into()),
        clearance_class: ClearanceClass::None,
        ..shape(Source::Graphic, layer, None, rectangle(center, 2.0, 1.0))
    }
}

#[test]
fn bodies_on_opposite_faces_do_not_overlap() {
    let board = two_layer(vec![
        body("C1", "F.Fab", Point::new(10.0, 10.0)),
        body("D1", "B.Fab", Point::new(10.0, 10.0)),
        body("C2", "F.Fab", Point::new(10.5, 10.0)),
    ]);
    let spacing = line(&board, &spec(), "body-spacing");
    assert_eq!(
        spacing.printed(),
        vec!["C1 overlaps C2".to_string()],
        "{spacing:?}"
    );
}

#[test]
fn a_same_net_gap_filled_by_a_third_track_is_not_a_gap() {
    let at = Point::new;
    let mut shapes = vec![
        track("F.Cu", "SIG", at(0.0, 0.0), at(5.0, 0.0)),
        track("F.Cu", "SIG", at(5.25, 0.0), at(5.25, 5.0)),
    ];
    let open = line(&two_layer(shapes.clone()), &spec(), "same-net-spacing");
    assert_eq!(open.status, TestStatus::Failed, "{open:?}");
    shapes.push(track("F.Cu", "SIG", at(5.0, 0.0), at(5.25, 0.0)));
    let joined = line(&two_layer(shapes), &spec(), "same-net-spacing");
    assert_eq!(joined.status, TestStatus::Passed, "{joined:?}");
}

/// A board of 40 x 30 mm with a notch in its bottom edge, from 18 to 22 mm and
/// 10 mm deep, round corners at the top, and a cut-out in the middle.
fn notched_board() -> Vec<Shape> {
    use pcbcraft_domain::geometry::{Curve, PathOutline};
    let at = Point::new;
    let arc = |to: Point, mid: Point| Curve::Arc { to, mid };
    let line = |x: f64, y: f64| Curve::Line { to: at(x, y) };
    let bow = 5.0 - 5.0 * std::f64::consts::FRAC_1_SQRT_2;
    let outline = Outline::Path(PathOutline {
        start: at(5.0, 0.0),
        segments: vec![
            line(35.0, 0.0),
            arc(at(40.0, 5.0), at(40.0 - bow, bow)),
            line(40.0, 30.0),
            line(22.0, 30.0),
            line(22.0, 20.0),
            line(18.0, 20.0),
            line(18.0, 30.0),
            line(0.0, 30.0),
            line(0.0, 5.0),
            arc(at(5.0, 0.0), at(bow, bow)),
        ],
    });
    let mut outer = edge(at(0.0, 0.0), 1.0, 1.0);
    outer.occupied = outline;
    let mut hole = edge(at(20.0, 10.0), 4.0, 4.0);
    hole.inset = false;
    vec![outer, hole]
}

/// What `body-to-edge` says of one part of 2 x 1 mm.
fn to_edge(center: Point, spec: &Spec) -> Line {
    let mut shapes = notched_board();
    shapes.push(body("Q7", "F.Fab", center));
    line(&two_layer(shapes), spec, "body-to-edge")
}

#[test]
fn a_part_is_measured_to_the_real_outline() {
    let far = to_edge(Point::new(10.0, 15.0), &spec());
    assert_eq!(far.status, TestStatus::Passed, "{far:?}");
    // Beside the cut-out: no machine holds the board there.
    let hole = to_edge(Point::new(16.0, 10.0), &spec());
    assert_eq!(hole.status, TestStatus::Passed, "{hole:?}");
    // 1 mm beside the notch, 13 mm from the box around the board.
    let notch = to_edge(Point::new(24.0, 25.0), &spec());
    assert_eq!(notch.status, TestStatus::Failed, "{notch:?}");
    assert_eq!(notch.details.len(), 1, "{notch:?}");
    let found = &notch.details[0];
    assert_eq!(
        found.text,
        "Q7 1.000 mm from the left edge at 22.00,24.50, body 23.00-25.00 x 24.50-25.50 on F.Fab"
    );
    assert_eq!(found.reference.as_deref(), Some("Q7"));
    assert_eq!(found.at, Some([22.0, 24.5]));
    assert_eq!(found.body.unwrap().x_min, 23.0);
    assert_eq!((found.value, found.limit), (Some(1.0), Some(2.5)));
}

#[test]
fn a_round_corner_is_nearer_than_the_box_around_the_board() {
    // Its corner at 2.6,2.6 is 2.6 mm from both sides of the box.
    let round = to_edge(Point::new(3.6, 3.1), &spec());
    assert_eq!(round.status, TestStatus::Failed, "{round:?}");
    let gap = 5.0 - 2.4 * std::f64::consts::SQRT_2;
    let nearest = round.details[0].value.unwrap();
    assert!((nearest - gap).abs() < 0.02, "{nearest} for {gap}");
}

#[test]
fn a_part_past_the_edge_says_by_how_much() {
    let past = to_edge(Point::new(10.0, 30.4), &spec());
    let found = &past.details[0];
    assert!(
        found
            .text
            .starts_with("Q7 reaches 0.900 mm past the bottom edge at "),
        "{found:?}"
    );
    assert_eq!(found.value, Some(-0.9));
    // One that is not on the board at all.
    let away = to_edge(Point::new(10.0, 50.5), &spec());
    assert_eq!(away.details[0].value, Some(-21.0), "{away:?}");
}

#[test]
fn a_rail_holds_its_side_but_not_a_notch() {
    let railed = Spec {
        rails: vec!["bottom".into(), "left".into()],
        ..spec()
    };
    let bottom = to_edge(Point::new(10.0, 28.5), &railed);
    assert_eq!(bottom.status, TestStatus::Warning, "{bottom:?}");
    assert!(
        bottom.texts()[0].contains("(rail on that edge)"),
        "{bottom:?}"
    );
    let notch = to_edge(Point::new(24.0, 25.0), &railed);
    assert_eq!(notch.status, TestStatus::Failed, "{notch:?}");
}

#[test]
fn a_text_is_no_part_of_the_body() {
    let mut shapes = notched_board();
    shapes.push(body("Q7", "F.Fab", Point::new(10.0, 25.0)));
    let mut text = body("Q7", "F.Fab", Point::new(10.0, 25.0));
    text.occupied = rectangle(Point::new(10.0, 25.0), 1.0, 12.0);
    text.text_height_mm = Some(1.0);
    shapes.push(text.clone());
    let mut other = text;
    other.reference = Some("Q8".into());
    shapes.push(other);
    let board = two_layer(shapes);
    let edge = line(&board, &spec(), "body-to-edge");
    assert_eq!(edge.status, TestStatus::Passed, "{edge:?}");
    let spacing = line(&board, &spec(), "body-spacing");
    assert_eq!(spacing.status, TestStatus::Passed, "{spacing:?}");
}

#[test]
fn vias_of_one_net_have_a_line_and_a_limit_of_their_own() {
    let via = |x: f64| {
        let ring = Outline::Circle {
            center: Point::new(x, 0.0),
            radius: 0.3,
        };
        shape(Source::Via, "F.Cu", Some("GND"), ring)
    };
    let at = Point::new;
    let board = two_layer(vec![
        via(0.0),
        via(0.65),
        track("F.Cu", "GND", at(5.0, 0.0), at(9.0, 0.0)),
        track("F.Cu", "GND", at(5.0, 0.25), at(9.0, 0.25)),
    ]);
    let vias = line(&board, &spec(), "same-net-via-spacing");
    assert_eq!(vias.status, TestStatus::Warning, "{vias:?}");
    assert_eq!(vias.details.len(), 1, "{vias:?}");
    assert_eq!(vias.details[0].at, Some([0.325, 0.0]));
    let copper = line(&board, &spec(), "same-net-spacing");
    assert_eq!(copper.status, TestStatus::Failed, "{copper:?}");
    assert_eq!(copper.details.len(), 1, "{copper:?}");

    let own = Spec {
        same_net_spacing_mm: Some(0.04),
        same_net_via_spacing_mm: Some(0.06),
        ..spec()
    };
    let status = |name: &str| line(&board, &own, name).status;
    assert_eq!(status("same-net-via-spacing"), TestStatus::Failed);
    assert_eq!(status("same-net-spacing"), TestStatus::Warning);
}

#[test]
fn the_names_of_the_checks_are_those_of_the_report() {
    let lines = report(&two_layer(Vec::new()), &[], &spec()).unwrap();
    let names: Vec<&str> = lines.iter().map(|line| line.name.as_str()).collect();
    assert_eq!(names, CHECKS);
}

#[test]
fn the_ring_of_a_via_is_no_ring_of_a_pad() {
    // A via of 0.30 mm with a hole of 0.20 mm: right for JLCPCB, although its
    // ring of 0.05 mm is too thin for a pad.
    let via = |diameter: f64| {
        let [ring, hole] = tht(
            "",
            Point::new(0.0, 0.0),
            diameter / 2.0,
            Point::new(0.0, 0.0),
            0.2,
        );
        let bare = |shape: Shape| Shape {
            reference: None,
            pad: None,
            pad_form: None,
            ..shape
        };
        vec![
            Shape {
                source: Source::Via,
                ..bare(ring)
            },
            bare(hole),
        ]
    };
    let status = |shapes: Vec<Shape>, name| line(&two_layer(shapes), &spec(), name).status;
    assert_eq!(status(via(0.30), "annular-ring"), TestStatus::Passed);
    assert_eq!(status(via(0.30), "via-diameter"), TestStatus::Warning);
    assert_eq!(status(via(0.25), "via-diameter"), TestStatus::Failed);
    let pad = tht("J1", Point::new(0.0, 0.0), 0.15, Point::new(0.0, 0.0), 0.2);
    assert_eq!(status(pad.to_vec(), "annular-ring"), TestStatus::Failed);
}

fn allowing(check: &str, parts: &[&str]) -> Spec {
    let allow = parts.iter().map(|part| part.to_string()).collect();
    Spec {
        checks: BTreeMap::from([(check.to_string(), CheckSettings { allow })]),
        ..spec()
    }
}

#[test]
fn an_allowed_part_is_left_out_of_one_check_and_only_for_itself() {
    let at = Point::new;
    let own = [
        pad("U4", "1", "+3V3", at(0.0, 0.0)),
        pad("U4", "5", "GND", at(0.63, 0.0)),
    ];
    let allowed = allowing("smd-pad-spacing", &["U4"]);
    let quiet = line(&two_layer(own.to_vec()), &allowed, "smd-pad-spacing");
    assert_eq!(quiet.status, TestStatus::Passed, "{quiet:?}");
    assert_eq!(quiet.notes, ["1 allowed for U4"]);
    let other = allowing("mask-bridge", &["U4"]);
    let loud = line(&two_layer(own.to_vec()), &other, "smd-pad-spacing");
    assert_eq!(loud.status, TestStatus::Failed, "{loud:?}");
    // Another part too close to U4 is not what was allowed.
    let mut shapes = own.to_vec();
    shapes.push(pad("R1", "1", "SIG", at(0.0, 0.53)));
    let near = line(&two_layer(shapes.clone()), &allowed, "smd-pad-spacing");
    assert_eq!(near.status, TestStatus::Failed, "{near:?}");
    assert_eq!(near.details.len(), 1, "{near:?}");
    let found = &near.details[0];
    let parts = [found.reference.as_deref(), found.other_ref.as_deref()];
    assert_eq!(parts, [Some("U4"), Some("R1")]);
    let both = allowing("smd-pad-spacing", &["U4", "R1"]);
    let both = line(&two_layer(shapes), &both, "smd-pad-spacing");
    assert_eq!(both.status, TestStatus::Passed, "{both:?}");
}

#[test]
fn an_allowed_part_that_is_not_on_the_board_is_a_mistake() {
    let mut board = two_layer(Vec::new());
    board.footprints = vec![FootprintName::named("U4", "XDFN")];
    let good = allowing("npth-to-copper", &["U4"]);
    assert_eq!(not_on_the_board(&board, &good), Vec::<String>::new());
    let wrong = not_on_the_board(&board, &allowing("npth-to-copper", &["U44"]));
    assert_eq!(wrong.len(), 1, "{wrong:?}");
    assert!(
        wrong[0].starts_with("checks.npth-to-copper.allow: "),
        "{wrong:?}"
    );
    assert!(wrong[0].contains("U44"), "{wrong:?}");
}

#[test]
fn the_schema_knows_the_checks_that_can_allow_a_part() {
    let schema = JLCPCBDFM.schema();
    let validator = compiled(&schema).unwrap();
    let with = |checks: Value| json!({ "project": "board.kicad_pro", "checks": checks });
    let good = with(json!({ "smd-pad-spacing": { "allow": ["U4"] } }));
    assert!(validator.is_valid(&good));
    let typo = with(json!({ "smd-pad-spaces": { "allow": ["U4"] } }));
    assert!(!validator.is_valid(&typo));
}

fn part(reference: &str, on_back: bool) -> Footprint {
    let mut part = Footprint {
        reference: reference.into(),
        is_in_position_file: true,
        ..Footprint::default()
    };
    part.place.on_back = on_back;
    part
}

#[test]
fn a_pad_for_a_wire_has_no_body_at_the_edge() {
    let mut shapes = notched_board();
    shapes.push(body("Q7", "F.Fab", Point::new(10.0, 28.5)));
    let board = two_layer(shapes);
    let status = |parts: &[Footprint]| {
        let found = line_with(&board, parts, &spec(), "body-to-edge");
        found.status
    };
    let with_pad = |layers: &[&str], drill: Option<(f64, f64)>| {
        let pad = pcbcraft_domain::footprint::Pad {
            number: "1".into(),
            kind: pcbcraft_domain::footprint::PadKind::Smd,
            shape: "rect".into(),
            at: Point::new(0.0, 0.0),
            turn: 0.0,
            size: (1.0, 1.0),
            offset: Point::new(0.0, 0.0),
            drill,
            corner: 0.0,
            layers: layers.iter().map(|own| own.to_string()).collect(),
            parts: Vec::new(),
            net: None,
            pin_name: None,
            pin_type: None,
            usage: None,
        };
        Footprint {
            pads: vec![pad],
            ..part("Q7", false)
        }
    };
    let wire = with_pad(&["F.Cu", "F.Mask"], None);
    assert_eq!(status(std::slice::from_ref(&wire)), TestStatus::Passed);
    for soldered in [
        with_pad(&["F.Cu", "F.Mask", "F.Paste"], None),
        with_pad(&["*.Cu", "*.Mask"], Some((1.0, 1.0))),
        // What has no pads at all can still be a part.
        part("Q7", false),
    ] {
        assert_eq!(status(std::slice::from_ref(&soldered)), TestStatus::Failed);
        // Another part with the same reference.
        assert_eq!(status(&[wire.clone(), soldered]), TestStatus::Failed);
    }
}

#[test]
fn a_part_that_no_machine_places_only_warns_at_the_edge() {
    let mut shapes = notched_board();
    shapes.push(body("Q7", "F.Fab", Point::new(10.0, 28.5)));
    let board = two_layer(shapes);
    let edge = |parts: &[Footprint]| line_with(&board, parts, &spec(), "body-to-edge");
    let placed = part("Q7", false);
    assert_eq!(
        edge(std::slice::from_ref(&placed)).status,
        TestStatus::Failed
    );
    let left_out = Footprint {
        is_in_position_file: false,
        ..placed.clone()
    };
    let found = edge(std::slice::from_ref(&left_out));
    assert_eq!(found.status, TestStatus::Warning, "{found:?}");
    assert!(
        found.texts()[0].contains("(not in the position file)"),
        "{found:?}"
    );
    let unfitted = Footprint {
        is_unfitted: true,
        ..placed.clone()
    };
    assert_eq!(edge(&[unfitted]).status, TestStatus::Warning);
    // Another part with the same reference is placed.
    assert_eq!(edge(&[left_out, placed]).status, TestStatus::Failed);
}

#[test]
fn a_small_board_with_parts_on_both_sides_is_too_small_for_its_assembly() {
    let sized = |width: f64, height: f64, layers: &[&str]| {
        let outline = edge(Point::new(50.0, 50.0), width, height);
        board(layers, vec![outline])
    };
    let size = |board: &BoardGeometry, parts: &[Footprint]| {
        line_with(board, parts, &spec(), "assembly-size")
    };
    let two = ["F.Cu", "B.Cu"];
    let both = [part("U1", false), part("C1", true)];
    let small = size(&sized(30.0, 16.0, &two), &both);
    assert_eq!(small.status, TestStatus::Warning, "{small:?}");
    assert!(
        small.texts()[0].starts_with("30.00 x 16.00 mm with parts on both sides (1 front, 1 back)"),
        "{small:?}"
    );
    assert_eq!(small.details[0].limit, Some(70.0));
    let long = size(&sized(100.0, 60.0, &two), &both);
    assert_eq!(long.status, TestStatus::Warning, "{long:?}");
    let large = size(&sized(70.0, 70.0, &two), &both);
    assert_eq!(large.status, TestStatus::Passed, "{large:?}");
    // Economic assembly takes a small board with parts on one side.
    let one_side = size(&sized(30.0, 16.0, &two), &both[..1]);
    assert_eq!(one_side.status, TestStatus::Passed, "{one_side:?}");
    let by_hand = Footprint {
        is_in_position_file: false,
        ..both[1].clone()
    };
    let machine = size(&sized(30.0, 16.0, &two), &[both[0].clone(), by_hand]);
    assert_eq!(machine.status, TestStatus::Passed, "{machine:?}");
    let layers = [
        "F.Cu", "In1.Cu", "In2.Cu", "In3.Cu", "In4.Cu", "In5.Cu", "In6.Cu", "B.Cu",
    ];
    let eight = size(&sized(30.0, 16.0, &layers), &both[..1]);
    assert_eq!(eight.status, TestStatus::Warning, "{eight:?}");
    let bare = size(&sized(30.0, 16.0, &layers), &[]);
    assert_eq!(bare.status, TestStatus::Passed, "{bare:?}");
}

fn silk(occupied: Outline) -> Shape {
    Shape {
        reference: Some("TP1".into()),
        width: Some(0.1),
        clearance_class: ClearanceClass::None,
        ..shape(Source::Graphic, "F.SilkS", None, occupied)
    }
}

#[test]
fn a_thin_line_in_several_pieces_is_one_finding() {
    let at = Point::new;
    let corner = [
        silk(stadium(at(0.0, 0.0), at(5.0, 0.0), 0.1)),
        silk(stadium(at(5.0, 0.0), at(5.0, 5.0), 0.1)),
        silk(stadium(at(9.0, 0.0), at(9.0, 5.0), 0.1)),
    ];
    let thin = line(&two_layer(corner.to_vec()), &spec(), "silk-width");
    assert_eq!(thin.details.len(), 2, "{thin:?}");
    // Both lines of the corner are near this pad, and one of them is nearer.
    let mut shapes = corner.to_vec();
    shapes.push(pad("R1", "1", "SIG", at(4.62, 0.35)));
    let near = line(&two_layer(shapes), &spec(), "silk-to-pad");
    assert_eq!(near.details.len(), 1, "{near:?}");
    assert_eq!(near.details[0].value, Some(0.08), "{near:?}");
}

#[test]
fn a_text_says_that_its_box_was_measured() {
    let mut text = silk(rectangle(Point::new(0.0, 0.4), 3.0, 1.0));
    text.text_height_mm = Some(1.0);
    let pad = pad("R1", "1", "SIG", Point::new(0.0, 0.0));
    let near = line(&two_layer(vec![text, pad]), &spec(), "silk-to-pad");
    assert_eq!(near.status, TestStatus::Warning, "{near:?}");
    assert!(
        near.texts()[0].starts_with("TP1 silk text (the box around it) 0.000 mm from R1.1"),
        "{near:?}"
    );
}
