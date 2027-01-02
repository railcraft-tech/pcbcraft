use pcbcraft_domain::geometry::{
    apply_clearance, contains, filled_separation, outline_window, parse_window, point_blocked,
    shape_meets_window, BarePlate, BoardGeometry, ClearanceClass, ClearanceRules, Curve, Hold,
    IslandRule, Outline, PadForm, PadLink, Point, Relief, Shape, Source,
};

use super::{parse_board, parse_tracks, read_all_rules, read_clearance_rules};

const BOARD: &str = r#"
(kicad_pcb
  (layers
    (0 "F.Cu" signal)
    (2 "B.Cu" signal)
  )
  (net 1 "GND")
  (footprint "R" (layer "F.Cu") (at 10 10)
    (property "Reference" "R1" (at 0 0) (layer "F.SilkS"))
    (fp_rect (start -1 -0.5) (end 1 0.5) (stroke (width 0.05)) (layer "F.CrtYd"))
    (fp_line (start -0.4 0.6) (end 0.4 0.6) (stroke (width 0.1)) (layer "F.SilkS"))
    (pad "1" smd roundrect (at 0 0) (size 1 0.6) (layers "F.Cu") (roundrect_rratio 0.25) (net "GND"))
  )
  (footprint "R" (layer "B.Cu") (at 0 0)
    (property "Reference" "R2" (at 0 0) (layer "B.SilkS"))
    (pad "1" smd circle (at 1 0) (size 0.4 0.4) (layers "B.Cu") (net "GND"))
  )
  (segment (start 0 0) (end 10 0) (width 0.25) (layer "F.Cu") (net "GND"))
  (via (at 5 5) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 1))
  (zone (net "GND") (layer "F.Cu")
    (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1) (xy 0 1)))
    (filled_polygon (layer "F.Cu") (pts (xy 0 0) (xy 4 0) (xy 4 2) (xy 0 2))))
  (zone (layer "F.Cu") (name "ko")
    (keepout (tracks not_allowed) (vias allowed) (pads allowed) (copperpour allowed) (footprints allowed))
    (polygon (pts (xy 20 20) (xy 22 20) (xy 22 22) (xy 20 22))))
  (gr_line (start 0 0) (end 30 0) (stroke (width 0.05)) (layer "Edge.Cuts"))
  (gr_line (start 30 0) (end 30 20) (stroke (width 0.05)) (layer "Edge.Cuts"))
  (gr_line (start 30 20) (end 0 20) (stroke (width 0.05)) (layer "Edge.Cuts"))
  (gr_line (start 0 20) (end 0 0) (stroke (width 0.05)) (layer "Edge.Cuts"))
)
"#;

fn loaded() -> BoardGeometry {
    let mut board = parse_board(BOARD).unwrap();
    apply_clearance(
        &mut board,
        &ClearanceRules {
            min_clearance: 0.15,
            min_hole_clearance: 0.25,
            min_copper_edge_clearance: 0.5,
            classes: vec![pcbcraft_domain::geometry::NetClass {
                name: "Default".into(),
                clearance: Some(0.15),
                priority: 100,
                ..Default::default()
            }],
            patterns: Vec::new(),
            ..Default::default()
        },
    );
    board
}

#[test]
fn back_pad_keeps_the_saved_x_and_silk_does_not_block() {
    let board = loaded();
    let pad = board
        .shapes
        .iter()
        .find(|shape| shape.reference.as_deref() == Some("R2") && shape.source == Source::Pad)
        .unwrap();
    let Outline::Circle { center, .. } = &pad.occupied else {
        panic!("circle");
    };
    // The board file already stores a flipped footprint's pad coordinates.
    assert!((center.x - 1.0).abs() < 1e-6);
    assert!(board.shapes.iter().any(|shape| {
        shape.layer == "F.SilkS" && !shape.blocks && shape.source == Source::Graphic
    }));
}

#[test]
fn track_width_and_keepout_and_zone_fill() {
    let board = loaded();
    let track = board
        .shapes
        .iter()
        .find(|shape| shape.source == Source::Track)
        .unwrap();
    assert!(contains(&track.occupied, Point::new(5.0, 0.0)));
    assert!(!contains(&track.occupied, Point::new(5.0, 0.2)));
    assert!(contains(&track.clearance, Point::new(5.0, 0.2)));
    assert!((track.width.unwrap() - 0.25).abs() < 1e-9);
    let keepout = board
        .shapes
        .iter()
        .find(|shape| shape.source == Source::Keepout)
        .unwrap();
    assert!(keepout.blocks);
    assert!(contains(&keepout.occupied, Point::new(21.0, 21.0)));
    let zone = board
        .shapes
        .iter()
        .find(|shape| shape.source == Source::Zone)
        .unwrap();
    assert!(contains(&zone.occupied, Point::new(3.5, 1.5)));
    let window = parse_window("1-2x2.05-3").unwrap();
    assert!(shape_meets_window(zone, window));
}

#[test]
fn courtyard_hole_and_unknown_pad() {
    let board = loaded();
    let yard = board
        .shapes
        .iter()
        .find(|shape| shape.source == Source::Courtyard)
        .unwrap();
    assert!(contains(&yard.occupied, Point::new(10.0, 10.0)));
    assert_eq!(yard.reference.as_deref(), Some("R1"));
    let hole = board
        .shapes
        .iter()
        .find(|shape| shape.source == Source::Hole)
        .unwrap();
    assert_eq!(hole.layer, "drill");
    assert!((hole.clearance_mm - 0.25).abs() < 1e-9);
    let edge = board
        .shapes
        .iter()
        .find(|shape| shape.source == Source::Edge && shape.inward)
        .unwrap();
    assert!(!point_blocked(edge, Point::new(15.0, 10.0)));
    assert!(point_blocked(edge, Point::new(0.2, 10.0)));
    let err = parse_board(
        r#"(kicad_pcb (layers (0 "F.Cu" signal)) (footprint "R" (layer "F.Cu") (at 0 0) (pad "1" smd star (at 0 0) (size 1 1) (layers "F.Cu"))))"#,
    );
    assert!(err.unwrap_err().to_string().contains("star"));
}

fn parsed(text: &str, edge: f64) -> BoardGeometry {
    let mut board = parse_board(text).unwrap();
    apply_clearance(
        &mut board,
        &ClearanceRules {
            min_clearance: 0.2,
            min_hole_clearance: 0.25,
            min_copper_edge_clearance: edge,
            classes: Vec::new(),
            patterns: Vec::new(),
            ..Default::default()
        },
    );
    board
}

fn blocked(board: &BoardGeometry, x: f64, y: f64) -> bool {
    board
        .shapes
        .iter()
        .any(|shape| point_blocked(shape, Point::new(x, y)))
}

#[test]
fn holes_are_kept_out_of_courtyards_only_where_that_is_an_error() {
    let kept_out = |severities: &str| {
        let project = format!(
            r#"{{"board": {{"design_settings": {{"rules": {{"min_clearance": 0.1}}, "rule_severities": {{{severities}}}}}}}}}"#
        );
        let rules = read_clearance_rules(&project).unwrap();
        (rules.no_plated_hole_in_yard, rules.no_plain_hole_in_yard)
    };
    assert_eq!(kept_out(""), (false, false), "KiCad ignores it then");
    assert_eq!(
        kept_out(r#""pth_inside_courtyard": "error""#),
        (true, false)
    );
    let other = r#""pth_inside_courtyard": "warning", "npth_inside_courtyard": "error""#;
    assert_eq!(kept_out(other), (false, true));
}

#[test]
fn the_least_connection_width_counts_unless_the_project_ignores_it() {
    let project = |severity: &str| {
        format!(
            r#"{{"board": {{"design_settings": {{"rules": {{"min_clearance": 0.1, "min_connection": 0.12, "min_silk_clearance": 0.15}}, "rule_severities": {{"connection_width": "{severity}"}}}}}}}}"#
        )
    };
    let least = |severity: &str| {
        let rules = read_clearance_rules(&project(severity)).unwrap();
        assert_eq!(rules.min_silk_clearance, 0.15);
        rules.min_connection
    };
    assert_eq!(least("warning"), 0.12);
    assert_eq!(least("ignore"), 0.0);
    // Nor do the custom rules about it.
    let custom = "(version 1)(rule neck (constraint connection_width (min 0.3)))(rule gap (constraint clearance (min 0.3)))";
    let names = |severity: &str| -> Vec<String> {
        let rules = read_all_rules(&project(severity), Some(custom)).unwrap();
        let rules = rules.custom.rules.into_iter();
        rules.map(|rule| rule.name).collect()
    };
    assert_eq!(names("error"), ["neck", "gap"]);
    assert_eq!(names("ignore"), ["gap"]);
}

#[test]
fn an_inner_cutout_is_an_obstacle_not_the_whole_board() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (gr_rect (start 0 0) (end 50 50) (stroke (width 0.05)) (layer "Edge.Cuts"))
          (gr_rect (start 40 40) (end 45 45) (stroke (width 0.05)) (layer "Edge.Cuts")))"#,
        0.5,
    );
    assert!(!blocked(&board, 20.0, 20.0));
    assert!(blocked(&board, 42.0, 42.0));
    assert!(blocked(&board, 39.7, 42.0));
    assert!(!blocked(&board, 39.0, 42.0));
    assert!(blocked(&board, 0.2, 20.0));
    assert!(blocked(&board, -1.0, 20.0));
}

#[test]
fn zero_edge_clearance_still_leaves_the_board_free() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (gr_rect (start 0 0) (end 50 50) (stroke (width 0.05)) (layer "Edge.Cuts")))"#,
        0.0,
    );
    assert!(!blocked(&board, 25.0, 25.0));
    assert!(blocked(&board, 60.0, 25.0));
}

#[test]
fn a_rectangle_with_a_radius_has_round_corners() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (gr_rect (start 0 0) (end 50 50) (radius 5) (stroke (width 0.05)) (layer "Edge.Cuts")))"#,
        0.5,
    );
    assert!(blocked(&board, 0.9, 0.9));
    assert!(!blocked(&board, 0.9, 5.0));
    assert!(!blocked(&board, 2.5, 2.5));
}

#[test]
fn an_arc_track_is_a_ring_sector_not_a_disk() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (arc (start 5 0) (mid 0 5) (end -5 0) (width 0.2) (layer "F.Cu") (net "A")))"#,
        0.5,
    );
    assert!(!blocked(&board, 0.0, 1.0));
    assert!(!blocked(&board, 0.0, 0.0));
    assert!(blocked(&board, 0.0, 5.0));
    assert!(blocked(&board, 0.0, 5.25));
    assert!(blocked(&board, 3.5355, 3.5355));
    assert!(!blocked(&board, 0.0, 5.6));
    assert!(!blocked(&board, 0.0, -5.0));
}

#[test]
fn a_pad_angle_in_the_file_is_not_rotated_again_by_the_footprint() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (footprint "X" (layer "F.Cu") (at 10 10 90)
            (property "Reference" "U1" (at 0 0 90) (layer "F.Fab"))
            (pad "1" smd rect (at 0 0 90) (size 2 0.5) (layers "F.Cu") (net "A"))))"#,
        0.5,
    );
    let pad = board
        .shapes
        .iter()
        .find(|shape| shape.source == Source::Pad)
        .unwrap();
    assert!(contains(&pad.occupied, Point::new(10.0, 10.9)));
    assert!(!contains(&pad.occupied, Point::new(10.9, 10.0)));
}

#[test]
fn a_point_on_the_line_arc_joint_of_a_roundrect_is_inside() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (footprint "X" (layer "F.Cu") (at 0 0)
            (property "Reference" "U1" (at 0 0) (layer "F.Fab"))
            (pad "1" smd roundrect (at 0 0) (size 4 2) (layers "F.Cu")
              (roundrect_rratio 0.25) (net "A"))))"#,
        0.5,
    );
    let pad = board
        .shapes
        .iter()
        .find(|shape| shape.source == Source::Pad)
        .unwrap();
    for y in [-0.6, -0.5, -0.4, 0.0, 0.5] {
        assert!(contains(&pad.occupied, Point::new(0.0, y)), "{y}");
    }
}

#[test]
fn copper_graphics_block_and_courtyard_lines_close_into_a_filled_loop() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (footprint "X" (layer "F.Cu") (at 0 0)
            (property "Reference" "U1" (at 0 0) (layer "F.Fab"))
            (fp_line (start -2 -1) (end 2 -1) (stroke (width 0.05)) (layer "F.CrtYd"))
            (fp_line (start 2 -1) (end 2 1) (stroke (width 0.05)) (layer "F.CrtYd"))
            (fp_line (start 2 1) (end -2 1) (stroke (width 0.05)) (layer "F.CrtYd"))
            (fp_line (start -2 1) (end -2 -1) (stroke (width 0.05)) (layer "F.CrtYd"))
            (fp_poly (pts (xy 5 5) (xy 6 5) (xy 6 6) (xy 5 6)) (stroke (width 0)) (layer "F.Cu"))))"#,
        0.5,
    );
    assert!(blocked(&board, 0.0, 0.0));
    assert!(blocked(&board, 5.5, 5.5));
}

#[test]
fn rounded_board_corners_keep_their_arcs_and_inset_follows_them() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (gr_arc (start 0 5) (mid 1.464466 1.464466) (end 5 0) (stroke (width 0.05)) (layer "Edge.Cuts"))
          (gr_line (start 5 0) (end 45 0) (stroke (width 0.05)) (layer "Edge.Cuts"))
          (gr_arc (start 45 0) (mid 48.535534 1.464466) (end 50 5) (stroke (width 0.05)) (layer "Edge.Cuts"))
          (gr_line (start 50 5) (end 50 45) (stroke (width 0.05)) (layer "Edge.Cuts"))
          (gr_arc (start 50 45) (mid 48.535534 48.535534) (end 45 50) (stroke (width 0.05)) (layer "Edge.Cuts"))
          (gr_line (start 45 50) (end 5 50) (stroke (width 0.05)) (layer "Edge.Cuts"))
          (gr_arc (start 5 50) (mid 1.464466 48.535534) (end 0 45) (stroke (width 0.05)) (layer "Edge.Cuts"))
          (gr_line (start 0 45) (end 0 5) (stroke (width 0.05)) (layer "Edge.Cuts")))"#,
        0.5,
    );
    assert_eq!(
        board
            .shapes
            .iter()
            .filter(|shape| shape.source == Source::Edge)
            .count(),
        1
    );
    // Chords would put (2,2) outside the board; the arc keeps it 0.74 mm inside.
    assert!(!blocked(&board, 2.0, 2.0));
    assert!(!blocked(&board, 25.0, 25.0));
    assert!(blocked(&board, 1.5, 1.5));
    assert!(blocked(&board, 0.3, 25.0));
    assert!(blocked(&board, -1.0, 25.0));
    assert!(blocked(&board, 49.8, 25.0));
    assert!(!blocked(&board, 49.0, 25.0));
}

#[test]
fn a_clockwise_arc_track_is_the_same_ring() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (arc (start -5 0) (mid 0 5) (end 5 0) (width 0.2) (layer "F.Cu") (net "A")))"#,
        0.5,
    );
    assert!(!blocked(&board, 0.0, 1.0));
    assert!(blocked(&board, 0.0, 5.0));
    assert!(blocked(&board, 0.0, 5.25));
    assert!(!blocked(&board, 0.0, 5.6));
    assert!(!blocked(&board, 0.0, 4.4));
}

/// KiCad writes `(net 2 "/VBUS")` on a pad: the number first, the name second.
/// Reading only the number leaves a pad on a net nothing can match, and a
/// netclass clearance silently falls back to Default.
#[test]
fn a_pad_resolves_its_net_name_and_netclass_clearance() {
    let mut board = parse_board(
        r#"(kicad_pcb
          (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
          (net 0 "")
          (net 1 "GND")
          (net 2 "/VBUS")
          (footprint "R_0805" (layer "F.Cu") (at 10 10)
            (property "Reference" "R1" (at 0 0) (layer "F.SilkS"))
            (pad "1" smd roundrect (at -0.9 0) (size 1 1.25) (layers "F.Cu" "F.Mask")
              (roundrect_rratio 0.25) (net 2 "/VBUS"))
            (pad "2" thru_hole circle (at 0.9 0) (size 1 1) (drill 0.5) (layers "*.Cu")
              (net 1 "GND")))
          (segment (start 0 0) (end 5 0) (width 0.25) (layer "F.Cu") (net 2)))"#,
    )
    .unwrap();
    apply_clearance(
        &mut board,
        &ClearanceRules {
            min_clearance: 0.15,
            min_hole_clearance: 0.25,
            min_copper_edge_clearance: 0.5,
            classes: vec![
                pcbcraft_domain::geometry::NetClass {
                    name: "Default".into(),
                    clearance: Some(0.2),
                    priority: 100,
                    ..Default::default()
                },
                pcbcraft_domain::geometry::NetClass {
                    name: "Power".into(),
                    clearance: Some(0.5),
                    priority: 1,
                    ..Default::default()
                },
            ],
            patterns: vec![pcbcraft_domain::geometry::NetPattern::new("Power", "/VB*")],
            ..Default::default()
        },
    );
    let named = |source: Source, pad: &str| {
        board
            .shapes
            .iter()
            .find(|shape| shape.source == source && shape.pad.as_deref() == Some(pad))
            .unwrap_or_else(|| panic!("no {source:?} for pad {pad}"))
    };
    let power = named(Source::Pad, "1");
    assert_eq!(power.net.as_deref(), Some("/VBUS"));
    // The Power class, not Default: the same number the track on net 2 gets.
    assert!(
        (power.clearance_mm - 0.5).abs() < 1e-9,
        "{}",
        power.clearance_mm
    );
    let track = board
        .shapes
        .iter()
        .find(|shape| shape.source == Source::Track)
        .unwrap();
    assert_eq!(track.net.as_deref(), Some("/VBUS"));
    assert!((track.clearance_mm - 0.5).abs() < 1e-9);
    let ground = named(Source::Pad, "2");
    assert_eq!(ground.net.as_deref(), Some("GND"));
    assert!((ground.clearance_mm - 0.2).abs() < 1e-9);
    // The drill of a through-hole pad carries the name too.
    assert_eq!(named(Source::Hole, "2").net.as_deref(), Some("GND"));
}

#[test]
fn track_centerlines_keep_the_pad_anchor() {
    let layout = parse_tracks(
        r#"(kicad_pcb
          (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
          (net 1 "GND")
          (footprint "R" (at 0 0) (property "Reference" "R1")
            (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "GND")))
          (segment (start 0 0) (end 1 0) (width 0.2) (layer "F.Cu") (net 1))
          (via (at 1 0) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 1)))"#,
    )
    .unwrap();
    assert_eq!(layout.pieces.len(), 1);
    assert_eq!(layout.pieces[0].net, "GND");
    assert_eq!(layout.pads.len(), 1);
    assert_eq!(layout.pads[0].reference, "R1");
    assert_eq!(layout.vias.len(), 1);
    assert_eq!(
        layout.vias[0].layers,
        vec!["F.Cu".to_string(), "B.Cu".to_string()]
    );
}

fn of(board: &BoardGeometry, source: Source) -> Vec<&pcbcraft_domain::geometry::Shape> {
    board
        .shapes
        .iter()
        .filter(|shape| shape.source == source)
        .collect()
}

#[test]
fn a_courtyard_rectangle_turns_with_a_footprint_at_45_degrees() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (footprint "X" (layer "F.Cu") (at 0 0 45)
            (property "Reference" "U1" (at 0 0) (layer "F.Fab"))
            (fp_rect (start -2 -1) (end 2 1) (stroke (width 0)) (layer "F.CrtYd"))))"#,
        0.5,
    );
    let yard = of(&board, Source::Courtyard)[0];
    // The long axis now runs up and to the right on screen (Y down).
    assert!(contains(&yard.occupied, Point::new(1.343, -1.343)));
    assert!(!contains(&yard.occupied, Point::new(1.9, 0.9)));
    assert!(!contains(&yard.occupied, Point::new(-1.343, -1.343)));
}

#[test]
fn a_d_shaped_outline_of_one_line_and_one_arc_is_a_closed_board() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (gr_line (start 0 0) (end 0 20) (stroke (width 0.05)) (layer "Edge.Cuts"))
          (gr_arc (start 0 20) (mid 10 10) (end 0 0) (stroke (width 0.05)) (layer "Edge.Cuts")))"#,
        0.5,
    );
    let edges = of(&board, Source::Edge);
    assert_eq!(edges.len(), 1);
    assert!(edges[0].inward);
    assert!(blocked(&board, -3.0, 10.0));
    assert!(blocked(&board, 10.5, 10.0));
    assert!(!blocked(&board, 5.0, 10.0));
}

#[test]
fn two_straight_edge_lines_do_not_close_a_board() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (gr_line (start 0 0) (end 0 20) (stroke (width 0.05)) (layer "Edge.Cuts"))
          (gr_line (start 0 20) (end 0 0) (stroke (width 0.05)) (layer "Edge.Cuts")))"#,
        0.5,
    );
    assert!(of(&board, Source::Edge).iter().all(|edge| !edge.inset));
}

#[test]
fn a_line_that_somebody_drew_has_its_ends_and_an_area_has_none() {
    // The bend at 30 is tighter than half its width. The slot at 40 is as round
    // at its ends as a line, and so is the rectangle at 50.
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (gr_line (start 0 0) (end 3 4) (stroke (width 0.1)) (layer "Dwgs.User"))
          (gr_line (start 10 0) (end 10 2) (stroke (width 0)) (layer "Dwgs.User"))
          (gr_arc (start 20 0) (mid 21 1) (end 20 2) (stroke (width 0.2)) (layer "F.SilkS"))
          (gr_arc (start 30 0) (mid 30.05 0.05) (end 30 0.1) (stroke (width 0.2)) (layer "F.SilkS"))
          (gr_line (start 40 0) (end 43 0) (stroke (width 0.1)) (layer "Edge.Cuts"))
          (gr_arc (start 43 0) (mid 44 1) (end 43 2) (stroke (width 0.1)) (layer "Edge.Cuts"))
          (gr_line (start 43 2) (end 40 2) (stroke (width 0.1)) (layer "Edge.Cuts"))
          (gr_arc (start 40 2) (mid 39 1) (end 40 0) (stroke (width 0.1)) (layer "Edge.Cuts"))
          (gr_rect (start 50 0) (end 52 1) (radius 0.5) (stroke (width 0.1)) (fill yes) (layer "F.SilkS"))
          (gr_circle (center 60 0) (end 61 0) (stroke (width 0.1)) (fill yes) (layer "F.SilkS"))
          (gr_line (start 70 0) (end 75 0) (stroke (width 0.1)) (layer "Edge.Cuts"))
          (gr_arc (start 75 0) (mid 76 1) (end 75 2) (stroke (width 0.1)) (layer "Edge.Cuts"))
          (gr_text "A" (at 80 0) (layer "F.SilkS")))"#,
        0.5,
    );
    let rounded = |point: Point| [point.x, point.y].map(|mm| (mm * 1e6).round() / 1e6);
    let ends = |source: Source| -> Vec<_> {
        let shapes = of(&board, source).into_iter();
        shapes
            .map(|shape| shape.line_ends().map(|ends| ends.map(rounded)))
            .collect()
    };
    assert_eq!(
        ends(Source::Graphic),
        [
            Some([[0.0, 0.0], [3.0, 4.0]]),
            Some([[10.0, 0.0], [10.0, 2.0]]),
            Some([[20.0, 0.0], [20.0, 2.0]]),
            Some([[30.0, 0.0], [30.0, 0.1]]),
            None,
            None,
            None,
        ]
    );
    assert_eq!(
        ends(Source::Edge),
        [
            None,
            Some([[70.0, 0.0], [75.0, 0.0]]),
            Some([[75.0, 0.0], [75.0, 2.0]]),
        ]
    );
    let edges = of(&board, Source::Edge);
    let slot = edges[0].edge_pieces().unwrap();
    let slot: Vec<_> = slot
        .iter()
        .map(|piece| {
            (
                rounded(piece.from),
                rounded(piece.to),
                piece.mid.map(rounded),
            )
        })
        .collect();
    assert_eq!(
        slot,
        [
            ([40.0, 0.0], [43.0, 0.0], None),
            ([43.0, 0.0], [43.0, 2.0], Some([44.0, 1.0])),
            ([43.0, 2.0], [40.0, 2.0], None),
            ([40.0, 2.0], [40.0, 0.0], Some([39.0, 1.0])),
        ]
    );
    assert_eq!(edges[1].edge_pieces(), None);
}

#[test]
fn a_keepout_on_several_layers_lands_on_each_of_them() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal) (1 "In1.Cu" signal) (2 "B.Cu" signal))
          (zone (layers "F.Cu" "B.Cu") (name "ko")
            (keepout (tracks not_allowed) (vias allowed) (pads allowed) (copperpour allowed) (footprints allowed))
            (polygon (pts (xy 0 0) (xy 2 0) (xy 2 2) (xy 0 2))))
          (zone (layers "*.Cu") (name "all")
            (keepout (tracks allowed) (vias not_allowed) (pads allowed) (copperpour allowed) (footprints allowed))
            (polygon (pts (xy 10 0) (xy 12 0) (xy 12 2) (xy 10 2)))))"#,
        0.5,
    );
    let layers = |x: f64| {
        let mut layers: Vec<&str> = of(&board, Source::Keepout)
            .into_iter()
            .filter(|shape| contains(&shape.occupied, Point::new(x, 1.0)))
            .map(|shape| shape.layer.as_str())
            .collect();
        layers.sort();
        layers
    };
    assert_eq!(layers(1.0), ["B.Cu", "F.Cu"]);
    assert_eq!(layers(11.0), ["B.Cu", "F.Cu", "In1.Cu"]);
}

#[test]
fn a_keepout_that_allows_everything_is_kept_but_does_not_block() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (zone (layer "F.Cu") (name "note")
            (keepout (tracks allowed) (vias allowed) (pads allowed) (copperpour allowed) (footprints allowed))
            (polygon (pts (xy 0 0) (xy 2 0) (xy 2 2) (xy 0 2)))))"#,
        0.5,
    );
    let keepouts = of(&board, Source::Keepout);
    assert_eq!(keepouts.len(), 1);
    assert!(!keepouts[0].blocks);
    assert!(!blocked(&board, 1.0, 1.0));
}

#[test]
fn a_zone_fill_on_a_silk_layer_is_a_drawing_not_copper() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (zone (net 0) (layer "F.SilkS")
            (polygon (pts (xy 0 0) (xy 2 0) (xy 2 2) (xy 0 2)))
            (filled_polygon (layer "F.SilkS") (pts (xy 0 0) (xy 2 0) (xy 2 2) (xy 0 2)))))"#,
        0.5,
    );
    assert!(of(&board, Source::Zone).is_empty());
    let fill = of(&board, Source::Graphic)[0];
    assert_eq!(fill.layer, "F.SilkS");
    assert!(!fill.blocks);
    assert!(!blocked(&board, 1.0, 1.0));
}

#[test]
fn a_kicad_5_line_keeps_its_width_without_a_stroke() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (gr_line (start 0 0) (end 10 0) (width 0.3) (layer "F.Cu")))"#,
        0.5,
    );
    let line = of(&board, Source::Graphic)[0];
    assert_eq!(line.width, Some(0.3));
    assert!(contains(&line.occupied, Point::new(5.0, 0.12)));
}

#[test]
fn an_arc_inside_polygon_points_stays_an_arc() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (zone (layer "F.Cu") (name "ko")
            (keepout (tracks not_allowed) (vias allowed) (pads allowed) (copperpour allowed) (footprints allowed))
            (polygon (pts (xy 0 0) (xy 10 0) (arc (start 10 0) (mid 15 5) (end 10 10)) (xy 0 10))))
          (gr_poly (pts (xy 20 0) (xy 30 0) (arc (start 30 0) (mid 35 5) (end 30 10)) (xy 20 10))
            (stroke (width 0)) (layer "F.Cu")))"#,
        0.5,
    );
    let keepout = of(&board, Source::Keepout)[0];
    let Outline::Path(path) = &keepout.occupied else {
        panic!("path");
    };
    assert!(path
        .segments
        .iter()
        .any(|curve| matches!(curve, Curve::Arc { .. })));
    // A chord from (10,0) to (10,10) would leave this point outside.
    assert!(contains(&keepout.occupied, Point::new(13.0, 5.0)));
    assert!(!contains(&keepout.occupied, Point::new(15.5, 5.0)));
    assert!(contains(&keepout.occupied, Point::new(1.0, 9.0)));
    let poly = of(&board, Source::Graphic)[0];
    assert!(contains(&poly.occupied, Point::new(34.0, 5.0)));
}

#[test]
fn a_round_board_is_cut_along_the_centreline_of_its_circle() {
    let board = parse_board(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (gr_circle (center 0 0) (end 25 0) (stroke (width 0.1)) (layer "Edge.Cuts")))"#,
    )
    .unwrap();
    let edge = of(&board, Source::Edge)[0];
    let Outline::Circle { radius, .. } = edge.occupied else {
        panic!("circle");
    };
    assert!((radius - 25.0).abs() < 1e-9, "{radius}");
}

#[test]
fn a_drill_offset_moves_the_copper_and_leaves_the_hole_at_the_pad() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (footprint "J" (layer "F.Cu") (at 10 10)
            (property "Reference" "J1" (at 0 0) (layer "F.Fab"))
            (pad "1" thru_hole rect (at 0 0) (size 2 1) (drill 0.8 (offset 0.5 0)) (layers "*.Cu") (net "A")))
          (footprint "J" (layer "F.Cu") (at 20 10 90)
            (property "Reference" "J2" (at 0 0 90) (layer "F.Fab"))
            (pad "1" thru_hole rect (at 0 0 90) (size 2 1) (drill 0.8 (offset 0.5 0)) (layers "*.Cu") (net "A"))))"#,
        0.5,
    );
    let named = |reference: &str, source: Source| {
        board
            .shapes
            .iter()
            .find(|shape| shape.reference.as_deref() == Some(reference) && shape.source == source)
            .unwrap()
    };
    let pad = named("J1", Source::Pad);
    assert!(contains(&pad.occupied, Point::new(11.4, 10.0)));
    assert!(!contains(&pad.occupied, Point::new(9.4, 10.0)));
    let Outline::Circle { center, .. } = named("J1", Source::Hole).occupied else {
        panic!("circle");
    };
    assert!((center.x - 10.0).abs() < 1e-9 && (center.y - 10.0).abs() < 1e-9);
    // The offset turns with the pad: at 90° it points up the screen (-Y).
    let turned = named("J2", Source::Pad);
    assert!(contains(&turned.occupied, Point::new(20.0, 8.6)));
    assert!(!contains(&turned.occupied, Point::new(20.0, 10.6)));
    let Outline::Circle { center, .. } = named("J2", Source::Hole).occupied else {
        panic!("circle");
    };
    assert!((center.x - 20.0).abs() < 1e-9 && (center.y - 10.0).abs() < 1e-9);
}

#[test]
fn the_bare_board_has_its_cutouts_and_holes_but_no_vias() {
    let board = parse_board(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (gr_rect (start 0 0) (end 40 20) (stroke (width 0.1)) (fill no) (layer "Edge.Cuts"))
          (gr_circle (center 10 10) (end 13 10) (stroke (width 0.1)) (fill no) (layer "Edge.Cuts"))
          (gr_line (start -5 5) (end -2 5) (stroke (width 0.1)) (layer "Edge.Cuts"))
          (via (at 30 5) (size 1) (drill 0.6) (layers "F.Cu" "B.Cu") (net 0))
          (footprint "J" (layer "F.Cu") (at 25 10)
            (property "Reference" "J1" (at 0 0) (layer "F.Fab"))
            (pad "" np_thru_hole circle (at 0 0) (size 2 2) (drill 2) (layers "*.Cu"))))"#,
    )
    .unwrap();
    let plate = BarePlate::of(&board, 1.6);
    assert_eq!(plate.edges.boards.len(), 1);
    assert_eq!(plate.edges.cutouts.len(), 1);
    assert_eq!(plate.holes.len(), 1);
    let area = 800.0 - 9.0 * std::f64::consts::PI;
    assert!(
        (plate.edges.area() - area).abs() < 0.1,
        "{}",
        plate.edges.area()
    );
    let has = |x: f64, y: f64| plate.has(Point::new(x, y));
    assert!(has(1.0, 1.0) && has(30.0, 5.0) && has(26.2, 10.0));
    assert!(!has(11.0, 10.0) && !has(25.5, 10.0) && !has(-3.0, 5.0) && !has(41.0, 5.0));
}

#[test]
fn an_oval_drill_keeps_its_narrow_width_and_long_length() {
    let board = parse_board(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (footprint "J" (layer "F.Cu") (at 0 0)
            (property "Reference" "J1" (at 0 0) (layer "F.Fab"))
            (pad "1" thru_hole oval (at 0 0) (size 3 2) (drill oval 2 1) (layers "*.Cu"))))"#,
    )
    .unwrap();
    let hole = of(&board, Source::Hole)[0];
    assert_eq!(hole.width, Some(1.0));
    assert_eq!(hole.drill_length_mm, Some(2.0));
    assert!(contains(&hole.occupied, Point::new(0.9, 0.0)));
    assert!(!contains(&hole.occupied, Point::new(0.0, 0.6)));
}

#[test]
fn a_courtyard_of_lines_and_corner_arcs_closes_into_a_filled_area() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (footprint "X" (layer "F.Cu") (at 0 0)
            (property "Reference" "U1" (at 0 0) (layer "F.Fab"))
            (fp_line (start -1 -2) (end 1 -2) (stroke (width 0.05)) (layer "F.CrtYd"))
            (fp_arc (start 1 -2) (mid 1.707107 -1.707107) (end 2 -1) (stroke (width 0.05)) (layer "F.CrtYd"))
            (fp_line (start 2 -1) (end 2 1) (stroke (width 0.05)) (layer "F.CrtYd"))
            (fp_arc (start 2 1) (mid 1.707107 1.707107) (end 1 2) (stroke (width 0.05)) (layer "F.CrtYd"))
            (fp_line (start 1 2) (end -1 2) (stroke (width 0.05)) (layer "F.CrtYd"))
            (fp_arc (start -1 2) (mid -1.707107 1.707107) (end -2 1) (stroke (width 0.05)) (layer "F.CrtYd"))
            (fp_line (start -2 1) (end -2 -1) (stroke (width 0.05)) (layer "F.CrtYd"))
            (fp_arc (start -2 -1) (mid -1.707107 -1.707107) (end -1 -2) (stroke (width 0.05)) (layer "F.CrtYd"))))"#,
        0.5,
    );
    let yards = of(&board, Source::Courtyard);
    assert_eq!(yards.len(), 1);
    assert!(contains(&yards[0].occupied, Point::new(0.0, 0.0)));
    assert!(contains(&yards[0].occupied, Point::new(1.6, -1.6)));
    assert!(!contains(&yards[0].occupied, Point::new(1.9, -1.9)));
}

#[test]
fn hidden_footprint_text_draws_no_silk_box() {
    let board = parse_board(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (footprint "X" (layer "F.Cu") (at 0 0)
            (property "Reference" "U1" (at 0 -2) (layer "F.SilkS"))
            (property "Value" "LM358" (at 0 2) (layer "F.SilkS") (hide yes))
            (fp_text user "old" (at 5 0) (layer "F.SilkS") hide (effects (font (size 1 1))))
            (fp_text user "older" (at 9 0) (layer "F.SilkS") (effects (font (size 1 1)) hide))))"#,
    )
    .unwrap();
    let silk = of(&board, Source::Graphic);
    assert_eq!(silk.len(), 1);
    assert!(contains(&silk[0].occupied, Point::new(0.0, -2.0)));
}

#[test]
fn the_reference_in_a_text_is_as_long_as_what_is_drawn() {
    let board = parse_board(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (footprint "X" (layer "F.Cu") (at 0 0)
            (property "Reference" "Q7" (at 0 -2) (layer "F.SilkS") (hide yes))
            (fp_text user "${REFERENCE}" (at 0 0 90) (layer "F.Fab") (effects (font (size 0.8 0.8))))
            (fp_line (start 0 0) (end 1 0) (stroke (width 0.1)) (layer "F.Fab"))))"#,
    )
    .unwrap();
    let [text, line] = of(&board, Source::Graphic)[..] else {
        panic!("{:?}", board.shapes);
    };
    assert!(outline_window(&text.occupied).height() < 2.0, "{text:?}");
    // Nobody takes it for a line of the part.
    assert_eq!(text.text_height_mm, Some(0.8));
    assert_eq!(line.text_height_mm, None);
}

#[test]
fn a_text_is_as_high_and_as_wide_as_its_letters() {
    let of = |effects: &str| {
        let board = parse_board(&format!(
            r#"(kicad_pcb (layers (0 "F.Cu" signal))
              (gr_text "1=>>" (at 10 10) (layer "F.Cu") (effects {effects})))"#
        ))
        .unwrap();
        let text = of(&board, Source::Graphic)[0].clone();
        assert_eq!(text.clearance_class, ClearanceClass::Copper { net: None });
        outline_window(&text.occupied)
    };
    // The height comes first. KiCad finds copper of the letters 1.17 above the
    // middle.
    let tall = of("(font (size 2.032 1.524) (thickness 0.3048))");
    assert!((8.6..8.83).contains(&tall.y_min), "{tall:?}");
    assert!((11.0..11.4).contains(&tall.y_max), "{tall:?}");
    assert!((5.8..7.5).contains(&tall.width()), "{tall:?}");
    // Beside the last letter there is a little more room than beside the first.
    assert!(
        (19.9..20.0).contains(&(tall.x_min + tall.x_max)),
        "{tall:?}"
    );
    let left = of("(font (size 1 1)) (justify left bottom)");
    assert!(left.x_min > 9.9 && left.x_max > 12.0, "{left:?}");
    assert!(left.y_max < 10.1, "{left:?}");
    let mirrored = of("(font (size 1 1)) (justify left bottom mirror)");
    assert!(
        mirrored.x_max < 10.1 && mirrored.x_min < 8.0,
        "{mirrored:?}"
    );
}

#[test]
fn rotated_text_turns_its_box() {
    let board = parse_board(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (gr_text "ABCDEFGHIJ" (at 0 0 90) (layer "F.SilkS") (effects (font (size 1 1)))))"#,
    )
    .unwrap();
    let text = of(&board, Source::Graphic)[0];
    assert!(contains(&text.occupied, Point::new(0.0, 2.5)));
    assert!(!contains(&text.occupied, Point::new(2.5, 0.0)));
}

#[test]
fn an_error_about_a_pad_names_the_footprint_and_the_pad() {
    let err = parse_board(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (footprint "Lib:Odd" (layer "F.Cu") (at 0 0)
            (property "Reference" "U7" (at 0 0) (layer "F.Fab"))
            (pad "3" smd star (at 0 0) (size 1 1) (layers "F.Cu"))))"#,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("star"), "{err}");
    assert!(
        err.contains("U7") && err.contains("pad 3") && err.contains("Lib:Odd"),
        "{err}"
    );
}

#[test]
fn a_bezier_is_drawn_as_lines_on_silk_and_closes_an_outline() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal))
          (gr_curve (pts (xy 1 1) (xy 2 1) (xy 3 2) (xy 4 2)) (stroke (width 0.1)) (layer "F.SilkS"))
          (gr_line (start 0 0) (end 20 0) (stroke (width 0.05)) (layer "Edge.Cuts"))
          (gr_curve (pts (xy 20 0) (xy 30 5) (xy 30 15) (xy 20 20)) (stroke (width 0.05)) (layer "Edge.Cuts"))
          (gr_line (start 20 20) (end 0 20) (stroke (width 0.05)) (layer "Edge.Cuts"))
          (gr_line (start 0 20) (end 0 0) (stroke (width 0.05)) (layer "Edge.Cuts")))"#,
        0.5,
    );
    let silk: Vec<_> = board
        .shapes
        .iter()
        .filter(|shape| shape.layer == "F.SilkS")
        .collect();
    assert_eq!(silk.len(), 24);
    let edges = of(&board, Source::Edge);
    assert_eq!(edges.len(), 1);
    assert!(edges[0].inward);
    // Inside the bulge of the curve, and well outside it.
    assert!(!blocked(&board, 25.0, 10.0));
    assert!(blocked(&board, 29.0, 10.0));
}

#[test]
fn a_non_plated_pad_has_copper_only_beyond_its_hole() {
    let board = parsed(
        r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
          (footprint "H" (layer "F.Cu") (at 10 10) (property "Reference" "H1" (at 0 0) (layer "F.SilkS"))
            (pad "" np_thru_hole circle (at 0 0) (size 3 3) (drill 3) (layers "*.Cu" "*.Mask")))
          (footprint "H" (layer "F.Cu") (at 30 10) (property "Reference" "H2" (at 0 0) (layer "F.SilkS"))
            (pad "" np_thru_hole circle (at 0 0) (size 5 5) (drill 3) (layers "*.Cu" "*.Mask"))))"#,
        0.5,
    );
    let copper: Vec<_> = of(&board, Source::Pad)
        .iter()
        .map(|shape| shape.reference.clone().unwrap())
        .collect();
    assert_eq!(copper, ["H2", "H2"]);
    assert_eq!(of(&board, Source::Hole).len(), 2);
}

#[test]
fn tracks_and_vias_have_their_id_and_what_holds_them() {
    let board = parse_board(
        r#"(kicad_pcb
        (layers (0 "F.Cu" signal) (4 "In1.Cu" signal) (2 "B.Cu" signal))
        (footprint "locked" (layer "F.Cu") (uuid "f") (at 5 5) (property "Reference" "R1"))
        (footprint "R" locked (layer "F.Cu") (tstamp "g") (at 5 5) (property "Reference" "R2"))
        (footprint "R" (locked yes) (layer "F.Cu") (at 5 5) (property "Reference" "R3"))
        (segment (start 0 0) (end 3 4) (width 0.2) (layer "F.Cu") (net "A") (uuid "plain"))
        (gr_line (start 0 9) (end 9 9) (stroke (width 0.1)) (layer "F.Cu") (uuid "drawing"))
        (via (at 3 4) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net "A") (tstamp "old"))
        (segment locked (start 3 4) (end 9 4) (width 0.2) (layer "B.Cu") (net "A") (tstamp "word"))
        (arc (start 1 0) (mid 0 1) (end -1 0) (width 0.2) (locked yes) (layer "F.Cu") (uuid "arc"))
        (segment (start 9 4) (end 9 5) (width 0.2) (layer "B.Cu") (net "A") (uuid "member"))
        (segment (start 9 5) (end 9 6) (width 0.2) (layer "B.Cu") (net "A") (uuid "tuned"))
        (segment (start 9 6) (end 9 7) (width 0.2) (layer "B.Cu") (net "A"))
        (group "" (uuid "both") (members "member" "tuned" "pattern"))
        (generated (uuid "pattern") (type tuning_pattern) (members "tuned")))"#,
    )
    .unwrap();
    let locked: Vec<bool> = board.footprints.iter().map(|part| part.locked).collect();
    assert_eq!(locked, [false, true, true], "a name is no mark");
    let found: Vec<(&str, Option<Hold>)> = board
        .copper
        .iter()
        .map(|item| (item.id.as_str(), item.hold))
        .collect();
    assert_eq!(
        found,
        [
            ("plain", None),
            ("old", None),
            ("word", Some(Hold::Locked)),
            ("arc", Some(Hold::Locked)),
            ("member", Some(Hold::Grouped)),
            ("tuned", Some(Hold::Tuned)),
        ],
        "what has no id cannot be named to KiCad"
    );
    let [plain, via, _, arc, ..] = &board.copper[..] else {
        panic!("six items");
    };
    assert_eq!(plain.ends, [Point::new(0.0, 0.0), Point::new(3.0, 4.0)]);
    assert_eq!(plain.length_mm, 5.0);
    assert_eq!(board.shapes[plain.shapes.clone()].len(), 1);
    // Three layers of copper and the hole.
    let via = &board.shapes[via.shapes.clone()];
    let sources: Vec<Source> = via.iter().map(|shape| shape.source).collect();
    assert_eq!(
        sources,
        [Source::Via, Source::Via, Source::Via, Source::Hole]
    );
    assert_eq!(arc.ends[1], Point::new(-1.0, 0.0));
    assert!((arc.length_mm - std::f64::consts::PI).abs() < 1e-9);
}

/// The windows are those of the drawing that KiCad 11 makes of this board.
#[test]
fn ellipses_of_kicad_11_are_drawn_with_arcs() {
    let board = parse_board(
        r#"(kicad_pcb (version 20261031)
          (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
          (gr_ellipse (center 100 100) (major_radius 40) (minor_radius 15) (rotation_angle 30)
            (stroke (width 0.1)) (fill no) (layer "Edge.Cuts"))
          (gr_ellipse (center 110 104) (major_radius 5) (minor_radius 2) (rotation_angle -20)
            (stroke (width 0.2)) (fill yes) (layer "F.Cu"))
          (gr_ellipse_arc (center 95 98) (major_radius 20) (minor_radius 6) (rotation_angle 30)
            (start_angle 20) (end_angle 130) (stroke (width 0.5)) (layer "F.Cu"))
          (gr_ellipse_arc (center 80 90) (major_radius 6) (minor_radius 3)
            (start_angle 300) (end_angle 45) (stroke (width 0.2)) (layer "F.SilkS")))"#,
    )
    .unwrap();
    let edge = board
        .shapes
        .iter()
        .find(|shape| shape.source == Source::Edge);
    assert!(edge.unwrap().inset, "it is the outline of the board");
    let copper = |filled: bool| {
        let shapes = board.shapes.iter().filter(|shape| shape.layer == "F.Cu");
        shapes.filter(move |shape| (shape.width == Some(0.2)) == filled)
    };
    let silk = board.shapes.iter().filter(|shape| shape.layer == "F.SilkS");
    let window = |shapes: Vec<&pcbcraft_domain::geometry::Shape>| {
        let windows = shapes.iter().map(|shape| outline_window(&shape.occupied));
        windows.fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |all, own| {
            [
                all[0].min(own.x_min),
                all[1].max(own.x_max),
                all[2].min(own.y_min),
                all[3].max(own.y_max),
            ]
        })
    };
    for (shapes, kicad) in [
        (vec![edge.unwrap()], [64.557, 135.443, 76.153, 123.847]),
        (copper(true).collect(), [105.152, 114.848, 101.362, 106.638]),
        (copper(false).collect(), [81.319, 110.5, 95.303, 109.519]),
        (silk.collect(), [82.9, 86.099, 87.302, 92.221]),
    ] {
        let own = window(shapes);
        let is_near = own
            .iter()
            .zip(kicad)
            .all(|(own, kicad)| (own - kicad).abs() < 0.003);
        assert!(is_near, "{own:?} is {kicad:?} in KiCad");
    }
}

#[test]
fn a_clearance_of_a_pad_goes_before_that_of_its_footprint() {
    let board = parse_board(
        r#"(kicad_pcb (version 20240108) (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
        (footprint "J" (layer "F.Cu") (at 5 5) (clearance 0.5)
            (property "Reference" "J1" (at 0 0) (layer "F.Fab"))
            (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "A"))
            (pad "2" smd rect (at 3 0) (size 1 1) (layers "F.Cu") (net "B") (clearance 0.1))
            (pad "3" smd rect (at 6 0) (size 1 1) (layers "F.Cu") (net "C") (clearance 0))
            (pad "" np_thru_hole circle (at 9 0) (size 1 1) (drill 1) (layers "*.Cu") (clearance 1.5)))
        (footprint "R" (layer "F.Cu") (at 5 9)
            (property "Reference" "R1" (at 0 0) (layer "F.Fab"))
            (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "A"))))"#,
    )
    .unwrap();
    let own: Vec<_> = board
        .shapes
        .iter()
        .map(|shape| shape.own_clearance_mm)
        .collect();
    // Zero is none, also over the one of the footprint.
    assert_eq!(own, [Some(0.5), Some(0.1), None, Some(1.5), None]);
    let read = super::binary::decode(&super::binary::encode(&board)).unwrap();
    assert_eq!(read, board);
}

/// The numbers are from a plot of these pads by KiCad 10.
#[test]
fn a_trapezoid_pad_is_wider_where_kicad_draws_it_wider() {
    let board = parse_board(
        r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
        (footprint "U" (layer "F.Cu") (at 0 0)
            (property "Reference" "U1" (at 0 0) (layer "F.Fab"))
            (pad "1" smd trapezoid (at 10 10) (size 4 2) (rect_delta 0.6 0) (layers "F.Cu"))
            (pad "2" smd trapezoid (at 20 10) (size 4 2) (rect_delta 0 0.6) (layers "F.Cu"))))"#,
    )
    .unwrap();
    let pads = of(&board, Source::Pad);
    let has = |pad: usize, x, y| contains(&pads[pad].occupied, Point::new(x, y));
    assert!(has(0, 8.01, 8.75) && has(0, 8.01, 11.25));
    assert!(has(0, 11.99, 9.35) && !has(0, 11.99, 9.25) && !has(0, 11.99, 10.75));
    assert!(has(1, 17.75, 10.99) && has(1, 22.25, 10.99));
    assert!(has(1, 18.35, 9.01) && !has(1, 18.25, 9.01) && !has(1, 21.75, 9.01));
}

#[test]
fn arcs_curves_and_rectangles_in_a_pad_are_copper() {
    let board = parse_board(
        r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
        (footprint "U" (layer "F.Cu") (at 0 0)
            (property "Reference" "U1" (at 0 0) (layer "F.Fab"))
            (pad "1" smd custom (at 30 10) (size 0.2 0.2) (layers "F.Cu") (options (anchor circle))
                (primitives
                    (gr_arc (start 1 0) (mid 1.7071 0.29289) (end 2 1) (width 0.2))
                    (gr_rect (start 0 2) (end 1 3) (width 0.1) (fill none))
                    (gr_curve (pts (xy 0 -1) (xy 1 -2) (xy 2 -2) (xy 3 -1)) (width 0.1))
                    (gr_bbox (start -1 -1) (end 1 1))))))"#,
    )
    .unwrap();
    let pads = of(&board, Source::Pad);
    let has = |x, y| {
        let mut pads = pads.iter();
        pads.any(|pad| contains(&pad.occupied, Point::new(x, y)))
    };
    assert!(has(31.7071, 10.2929) && !has(31.0, 11.0));
    assert!(has(30.5, 11.96) && has(30.5, 13.04) && !has(30.5, 12.5));
    assert!(has(31.5, 8.25) && !has(31.5, 8.4));
    assert!(!has(30.5, 10.5));
}

#[test]
#[ignore = "reads the footprints of the installed KiCad"]
fn every_footprint_of_the_installed_kicad_can_be_read() {
    let folders = std::fs::read_dir("/usr/share/kicad/footprints").expect("KiCad's footprints");
    let files = folders.flat_map(|folder| std::fs::read_dir(folder.unwrap().path()).unwrap());
    let texts = files.map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap());
    let mut wrong = Vec::new();
    let mut count = 0;
    for text in texts {
        let board = format!(r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal)) {text})"#);
        wrong.extend(parse_board(&board).err().map(|err| err.to_string()));
        count += 1;
    }
    assert!(
        wrong.is_empty(),
        "{} of {count}: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
    assert!(count > 10_000, "{count}");
}

#[test]
fn the_line_around_a_custom_pad_is_copper() {
    let board = parse_board(
        r#"(kicad_pcb (version 20240108) (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
        (footprint "U" (layer "F.Cu") (at 5 5)
            (property "Reference" "U1" (at 0 0) (layer "F.Fab"))
            (pad "1" smd custom (at 0 0) (size 0.01 0.01) (layers "F.Cu") (options (anchor circle))
                (primitives
                    (gr_poly (pts (xy 0 0) (xy 1 0) (xy 1 1) (xy 0 1)) (width 0.1) (fill yes))
                    (gr_circle (center 3 0) (end 3.5 0) (width 0.2) (fill yes))))))"#,
    )
    .unwrap();
    let right = |shape: &Shape| outline_window(&shape.occupied).x_max;
    let pads = of(&board, Source::Pad);
    let edges: Vec<f64> = pads.iter().map(|pad| right(pad)).collect();
    // The anchor, half of the line beyond the polygon, and the same for the circle.
    for (found, wanted) in edges.iter().zip([5.005, 6.05, 8.6]) {
        assert!((found - wanted).abs() < 1e-9, "{edges:?}");
    }
}

#[test]
fn a_hole_in_the_opening_of_a_ring_is_beside_the_copper() {
    let board = parse_board(
        r#"(kicad_pcb (version 20240108) (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
        (footprint "Hole" (layer "F.Cu") (at 50 50 90)
            (property "Reference" "H3" (at 0 0) (layer "F.Fab"))
            (pad "" np_thru_hole circle (at 0 0 90) (size 6.5 6.5) (drill 6.5) (layers "*.Cu"))
            (pad "1" smd custom (at 4.575 0 90) (size 1 1) (layers "F.Cu") (options (anchor circle))
                (primitives (gr_circle (center -4.575 0) (end 0 0) (width 1.85) (fill no))))))"#,
    )
    .unwrap();
    let hole = &of(&board, Source::Hole)[0].occupied;
    let pads = of(&board, Source::Pad).into_iter();
    let gaps = pads.map(|pad| filled_separation(hole, &pad.occupied).distance);
    let nearest = gaps.fold(f64::INFINITY, f64::min);
    assert!((nearest - 0.4).abs() < 1e-6, "{nearest}");
}

#[test]
fn a_ring_around_the_drill_of_its_own_pad_is_whole() {
    let board = parse_board(
        r#"(kicad_pcb (version 20240108) (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
        (footprint "U" (layer "F.Cu") (at 5 5)
            (property "Reference" "U1" (at 0 0) (layer "F.Fab"))
            (pad "1" thru_hole custom (at 0 0) (size 1 1) (drill 1) (layers "F.Cu") (options (anchor circle))
                (primitives (gr_circle (center 0 0) (end 0.75 0) (width 0.5) (fill no))))))"#,
    )
    .unwrap();
    let pads = of(&board, Source::Pad);
    assert!(pads.iter().any(|pad| matches!(
        pad.occupied,
        Outline::Circle { radius, .. } if (radius - 1.0).abs() < 1e-9
    )));
}

#[test]
fn a_shape_without_a_fill_is_only_its_line() {
    let middle = Point::new(10.0, 10.0);
    let holds_the_middle = |shape: &str, layer: &str| {
        let text = format!(
            r#"(kicad_pcb (version 20240108) (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
            (footprint "TP" (layer "F.Cu") (at 10 10 45)
                (property "Reference" "TP1" (at 0 0) (layer "F.Fab"))
                ({shape} (layer "{layer}"))))"#
        );
        let board = parse_board(&text).unwrap();
        assert!(!board.shapes.is_empty(), "{shape}");
        let mut shapes = board.shapes.iter();
        shapes.any(|shape| contains(&shape.occupied, middle))
    };
    let line = "(stroke (width 0.15) (type solid))";
    let circle = format!("fp_circle (center 0 0) (end 1 0) {line}");
    let rectangle = format!("fp_rect (start -1 -1) (end 1 1) {line}");
    let polygon = format!("fp_poly (pts (xy -1 -1) (xy 1 -1) (xy 0 2)) {line}");
    let all = [&circle, &rectangle, &polygon];
    for shape in all {
        assert!(!holds_the_middle(&format!("{shape} (fill no)"), "F.SilkS"));
        assert!(holds_the_middle(&format!("{shape} (fill yes)"), "F.SilkS"));
        // It stands for the body and for the place that the part needs.
        assert!(holds_the_middle(&format!("{shape} (fill no)"), "F.Fab"));
    }
    // Files from before KiCad 6 say nothing about it.
    assert!(!holds_the_middle(&circle, "F.SilkS"));
    assert!(holds_the_middle(&polygon, "F.SilkS"));
}

#[test]
fn a_pad_says_what_it_is_for() {
    let pads = ["smd", "connect", "thru_hole", "np_thru_hole"].map(|kind| {
        let drill = if kind.ends_with("hole") {
            "(drill 1)"
        } else {
            ""
        };
        format!(r#"(pad "1" {kind} circle (at 0 0) (size 2 2) {drill} (layers "F.Cu"))"#)
    });
    let board = parse_board(&format!(
        r#"(kicad_pcb (version 20240108) (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
        (footprint "Lib:Probe" (layer "F.Cu") (at 5 5) {}))"#,
        pads.concat()
    ))
    .unwrap();
    let forms = of(&board, Source::Pad).into_iter().map(|pad| pad.pad_form);
    let all = [
        PadForm::Smd,
        PadForm::Contact,
        PadForm::Through,
        PadForm::NonPlated,
    ];
    assert_eq!(forms.collect::<Vec<_>>(), all.map(Some));
    let read = super::binary::decode(&super::binary::encode(&board)).unwrap();
    assert_eq!(read, board);
}

#[test]
fn a_pad_says_how_pours_are_tied_to_it() {
    let board = parse_board(
        r#"(kicad_pcb (version 20240108) (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
        (footprint "Lib:Switch" (layer "F.Cu") (at 5 5 90) (zone_connect 2)
            (property "Reference" "SW1" (at 0 0) (layer "F.Fab"))
            (pad "1" thru_hole circle (at 0 0 90) (size 2 2) (drill 1) (layers "*.Cu") (net "GND"))
            (pad "1" smd rect (at 3 0 120) (size 2 1) (layers "F.Cu") (net "GND")
                (zone_connect 1) (thermal_gap 0.7) (thermal_bridge_width 0.3) (thermal_bridge_angle 45))
            (pad "2" smd roundrect (at 6 0 90) (size 2 1) (layers "F.Cu") (roundrect_rratio 0.2))))"#,
    )
    .unwrap();
    let pads = of(&board, Source::Pad);
    let found: Vec<_> = pads
        .iter()
        .map(|pad| (pad.layer.as_str(), pad.pad_nth, pad.relief.unwrap()))
        .collect();
    let relief = |turn, first, link, gap_mm| Relief {
        turn,
        first: Some(first),
        link: Some(link),
        gap_mm,
        bridge_mm: gap_mm.map(|_| 0.3),
    };
    let round = relief(90.0, 45.0, PadLink::Solid, None);
    let own = relief(120.0, 45.0, PadLink::Thermal, Some(0.7));
    let other = relief(90.0, 90.0, PadLink::Solid, None);
    assert_eq!(
        found,
        [
            ("F.Cu", 0, round),
            ("B.Cu", 0, round),
            ("F.Cu", 1, own),
            ("F.Cu", 0, other)
        ]
    );
    let read = super::binary::decode(&super::binary::encode(&board)).unwrap();
    assert_eq!(read, board);
}

#[test]
fn pads_of_parts_with_one_reference_are_told_apart() {
    let hole = |x: u32| {
        format!(
            r#"(footprint "Lib:Hole" (layer "F.Cu") (at {x} 5)
            (property "Reference" "REF**" (at 0 0) (layer "F.Fab"))
            (pad "1" thru_hole circle (at 0 0) (size 3 3) (drill 2) (layers "*.Cu") (net "GND"))
            (pad "1" smd circle (at 4 0) (size 1 1) (layers "F.Cu") (net "GND")))"#
        )
    };
    let layers = r#"(layers (0 "F.Cu" signal) (2 "B.Cu" signal))"#;
    let board = format!("(kicad_pcb {layers} {} {})", hole(5), hole(15));
    let board = parse_board(&board).unwrap();
    let nths: Vec<u16> = of(&board, Source::Pad)
        .iter()
        .map(|pad| pad.pad_nth)
        .collect();
    assert_eq!(nths, [0, 0, 1, 2, 2, 3]);
}

#[test]
fn a_zone_brings_its_rules_and_a_rule_area_what_it_forbids() {
    let board = parse_board(
        r#"(kicad_pcb (version 20240108)
        (layers (0 "F.Cu" signal) (4 "In1.Cu" power) (2 "B.Cu" signal))
        (zone (net "GND") (layers "F&B.Cu") (uuid "z1") (name "ground") (priority 3)
            (connect_pads yes (clearance 0.15)) (min_thickness 0.12)
            (fill yes (thermal_gap 0.3) (thermal_bridge_width 0.4) (island_removal_mode 2) (island_area_min 1.5))
            (polygon (pts (xy 0 0) (xy 9 0) (xy 9 9) (xy 0 9)))
            (polygon (pts (xy 2 2) (xy 3 2) (xy 3 3))))
        (zone (net "VCC") (layer "In1.Cu") (uuid "z2") (connect_pads (clearance 0.2))
            (fill (thermal_gap 0.5)) (polygon (pts (xy 0 0) (xy 9 0) (xy 9 9))))
        (zone (net "GND") (layer "F.Cu") (attr (teardrop (type padvia)))
            (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1))))
        (zone (layer "F.Cu") (name "area")
            (keepout (tracks allowed) (vias not_allowed) (pads allowed) (copperpour not_allowed) (footprints allowed))
            (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1))))
        (footprint "Module" (layer "F.Cu") (at 5 5) (property "Reference" "U1")
            (zone (layer "F.Cu") (name "under")
                (keepout (tracks allowed) (vias allowed) (pads allowed) (copperpour allowed) (footprints allowed))
                (polygon (pts (xy 4 4) (xy 6 4) (xy 6 6)))))
        )"#,
    )
    .unwrap();
    let [ground, supply] = &board.pours[..] else {
        panic!("{:?}", board.pours);
    };
    assert_eq!((ground.id.as_str(), ground.name.as_str()), ("z1", "ground"));
    assert_eq!(ground.net.as_deref(), Some("GND"));
    assert_eq!(ground.layers, ["F.Cu", "B.Cu"]);
    assert_eq!((ground.priority, ground.holes.len()), (3, 1));
    assert_eq!((ground.gap_mm, ground.min_width_mm), (0.15, 0.12));
    assert_eq!((ground.pads, ground.thermal_gap_mm), (PadLink::Solid, 0.3));
    assert_eq!((ground.bridge_mm, supply.bridge_mm), (0.4, 0.5));
    assert_eq!(ground.islands, IslandRule::RemoveBelow(1.5));
    assert_eq!((supply.pads, supply.priority), (PadLink::Thermal, 0));
    assert_eq!(supply.min_width_mm, 0.25);
    assert_eq!(supply.islands, IslandRule::Remove);
    let area = of(&board, Source::Keepout)[0];
    let ClearanceClass::Keepout(forbids) = area.clearance_class else {
        panic!("{area:?}");
    };
    assert!(forbids.vias && forbids.pours && !forbids.tracks && !forbids.pads);
    let areas = board.areas.iter();
    let areas: Vec<(&str, &[String])> = areas
        .map(|own| (own.name.as_str(), own.layers.as_slice()))
        .collect();
    let front = ["F.Cu".to_string()];
    let both = ["F.Cu".to_string(), "B.Cu".to_string()];
    assert_eq!(board.areas[2].part.as_deref(), Some("U1"));
    // Conditions ask for them by name, so one without a name is not here.
    assert_eq!(
        areas,
        [
            ("ground", &both[..]),
            ("area", &front[..]),
            ("under", &front[..])
        ]
    );
    // All of it survives the cache.
    let read = super::binary::decode(&super::binary::encode(&board)).unwrap();
    assert_eq!(read, board);
}

#[test]
fn a_shape_drawn_on_copper_has_the_net_that_the_file_says() {
    // KiCad 9 numbers its nets, KiCad 10 names them. Copper without solder mask
    // is on two layers.
    for (net, of_shape) in [(r#"(net 1 "GND")"#, "(net 1)"), ("", r#"(net "GND")"#)] {
        let board = parse_board(&format!(
            r#"(kicad_pcb (version 20241229) (layers (0 "F.Cu" signal) (2 "B.Cu" signal)) {net}
              (gr_poly (pts (xy 0 0) (xy 9 0) (xy 9 9)) (stroke (width 0) (type solid)) (fill yes)
                (layer "B.Cu") {of_shape} (uuid "a"))
              (gr_line (start 0 0) (end 9 0) (stroke (width 0.5) (type solid))
                (layers "F.Cu" "F.Mask") {of_shape} (uuid "b"))
              (gr_circle (center 20 0) (end 22 0) (stroke (width 0.2) (type solid)) (fill no)
                (layer "F.Cu") (uuid "c"))
              (gr_text "GND" (at 5 5) (layer "F.Cu") (uuid "d")))"#
        ))
        .unwrap();
        let shapes = of(&board, Source::Graphic).into_iter();
        let nets: Vec<(&str, Option<&str>)> = shapes
            .map(|shape| {
                if let ClearanceClass::Copper { net } = &shape.clearance_class {
                    assert_eq!(*net, shape.net, "{shape:?}");
                }
                (shape.layer.as_str(), shape.net.as_deref())
            })
            .collect();
        // The ring is two arcs, and a text has no net.
        assert_eq!(
            nets,
            [
                ("B.Cu", Some("GND")),
                ("F.Cu", Some("GND")),
                ("F.Mask", None),
                ("F.Cu", None),
                ("F.Cu", None),
                ("F.Cu", None),
            ]
        );
        let areas = board.shapes.iter().filter(|shape| shape.is_area_of_net());
        assert_eq!(areas.count(), 2);
        let read = super::binary::decode(&super::binary::encode(&board)).unwrap();
        assert_eq!(read, board);
    }
}
