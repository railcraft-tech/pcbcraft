use pcbcraft_application::ports::Origin;
use pcbcraft_domain::geometry::outline_window;
use pcbcraft_domain::panel::{Cut, Edges, Layout, Places, Rails, Side, Wishes};

use super::*;

const TEXT: &str = r#"(kicad_pcb
	(version 20260206)
	(generator "pcbnew")
	(general (thickness 1.6))
	(layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user) (39 "User.1" user "Notes"))
	(setup (pad_to_mask_clearance 0) (pcbplotparams (layerselection 0x00000000_00000000_00000000_000000af)))
	(footprint "R:R_0603"
		(layer "F.Cu")
		(uuid "11111111-0000-4000-8000-000000000001")
		(at 5 5 90)
		(property "Reference" "R1"
			(at 0 -1.4 90)
			(layer "F.SilkS")
			(uuid "11111111-0000-4000-8000-000000000002")
			(effects (font (size 1 1) (thickness 0.15)))
		)
		(fp_text user "${REFERENCE}" (at 0 0 90) (layer "F.Fab") (uuid "11111111-0000-4000-8000-000000000003"))
		(fp_line (start -1 -1) (end 1 -1) (layer "Edge.Cuts") (uuid "11111111-0000-4000-8000-000000000004"))
		(pad "1" smd rect (at 0.8 0 90) (size 0.8 0.9) (layers "F.Cu") (net "/D+") (uuid "11111111-0000-4000-8000-000000000005"))
		(model "${KIPRJMOD}/3d/r.step" (offset (xyz 0 0 0)))
	)
	(segment (start 1 2) (end 3 4.000001) (width 0.2) (layer "F.Cu") (net "/D+") (uuid "22222222-0000-4000-8000-000000000001"))
	(via (at 3 4.000001) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net "") (uuid "22222222-0000-4000-8000-000000000002"))
	(zone (net "GND") (layer "B.Cu") (uuid "33333333-0000-4000-8000-000000000001") (name "POUR")
		(polygon (pts (xy 1 1) (xy 9 1) (xy 9 9)))
		(filled_polygon (layer "B.Cu") (pts (xy 1.5 1.5) (xy 8.5 1.5) (xy 8.5 8.5)))
	)
	(zone (net "") (layer "B.Cu") (uuid "33333333-0000-4000-8000-000000000002") (name "RF")
		(keepout (tracks not_allowed))
		(polygon (pts (xy 1 1) (xy 2 1) (xy 2 2)))
	)
	(gr_rect (start 0 0) (end 10 10) (stroke (width 0.1) (type solid)) (layer "Edge.Cuts") (uuid "44444444-0000-4000-8000-000000000001"))
	(group "G" (uuid "55555555-0000-4000-8000-000000000001") (members "22222222-0000-4000-8000-000000000001"))
	(embedded_fonts no)
)"#;

fn wishes(cut: Cut) -> Wishes {
    Wishes {
        rows: 1,
        columns: 2,
        cut,
        gap_mm: 2.0,
        rails: Rails::TopBottom,
        rail_mm: 5.0,
        tab_mm: 5.0,
        marks: true,
    }
}

/// A panel with a tab in the middle of each side that has one.
fn panel_of_board(geometry: &pcbcraft_domain::geometry::BoardGeometry, wishes: Wishes) -> Panel {
    let edges = Edges::of(geometry).unwrap();
    let layout = Layout::new(&edges.outline, wishes).unwrap();
    let middle = outline_window(&edges.outline).center();
    let mut places = Places::default();
    places.add(Side::Top, middle.x);
    places.add(Side::Bottom, middle.x);
    Panel::build(&layout, &edges, &places, 0.0).unwrap()
}

#[test]
fn each_copy_has_its_own_places_names_and_ids() {
    let geometry = parse_board(TEXT).unwrap();
    let panel = panel_of_board(&geometry, wishes(Cut::Tabs));
    let made = board::panel_text(TEXT, &panel, "../board").unwrap();
    let text = &made.text;
    for own in [
        "(segment (start 1 2) (end 3 4.000001) (width 0.2) (layer \"F.Cu\") (net \"B1//D+\")",
        "(segment (start 13 2) (end 15 4.000001) (width 0.2) (layer \"F.Cu\") (net \"B2//D+\")",
        "(at 17 5 90)",
        "\"Reference\" \"R1_B2\"",
        // What is printed stays.
        "(fp_text user \"R1\"",
        "(net \"\")",
        "(net \"B2/GND\")",
        "(xy 13.5 1.5)",
        "(name \"RF\")",
        "\"${KIPRJMOD}/../board/3d/r.step\"",
        "(aux_axis_origin 0 17)",
    ] {
        assert!(text.contains(own), "{own} is not in {text}");
    }
    for own in [
        "POUR",
        "(group",
        "gr_rect",
        "${REFERENCE}",
        "11111111-",
        "22222222-",
    ] {
        assert!(!text.contains(own), "{own} is in {text}");
    }
    // The reference of each copy, and the names of what only the panel has.
    let own = panel.tabs.len() + panel.fiducials.len() + panel.tooling.len();
    assert_eq!(text.matches("(hide yes)").count(), 2 + 2 * own);
    let nets: Vec<&str> = made.nets.iter().map(String::as_str).collect();
    assert_eq!(nets, ["/D+", "GND"]);
    assert_eq!(made.areas.iter().collect::<Vec<_>>(), ["RF"]);
    // The next one is the same, and what it says about a copper area leads to
    // the zone.
    let again = board::panel_text(TEXT, &panel, "../board").unwrap();
    assert_eq!(&again.text, text);
    let zone = Origin::Copy {
        number: 2,
        id: "33333333-0000-4000-8000-000000000001".into(),
    };
    assert_eq!(made.origins.values().filter(|own| **own == zone).count(), 1);
    // It is a board again, with the parts where they were.
    let read = parse_board(text).unwrap();
    assert_eq!(Edges::of(&read).unwrap().cutouts.len(), 3);
    assert_eq!(read.copper.len(), 4);
}

#[test]
fn v_cuts_get_a_layer_that_is_free() {
    let geometry = parse_board(TEXT).unwrap();
    let panel = panel_of_board(&geometry, wishes(Cut::VCut));
    let made = board::panel_text(TEXT, &panel, ".").unwrap();
    assert!(
        made.text.contains("(41 \"User.2\" user \"V-Cut\")"),
        "{}",
        made.text
    );
    let root = Form::first(&made.text).unwrap();
    assert_eq!(
        own::named_v_cut(&made.text, root).as_deref(),
        Some("User.2")
    );
    // Edge.Cuts has the number 25, and the board does not plot it.
    let plot = "(layerselection 0x00000000_00000000_00000000_020000af)";
    assert!(made.text.contains(plot), "{}", made.text);
    let odd = TEXT.replace("(group \"G\"", "(gizmo \"G\"");
    let error = board::panel_text(&odd, &panel, ".").err().unwrap();
    assert!(error.to_string().contains("'gizmo'"), "{error}");
}

#[test]
fn a_file_of_somebody_else_is_never_written_over() {
    let dir = ScratchDir::new("panel-write");
    let kicad = KiCad::from_env();
    let output = dir.join("own.kicad_pcb");
    let made = MadePanel {
        board: "(kicad_pcb)".into(),
        project: r#"{"text_variables": {"PANEL_OF": "../b.kicad_pcb"}}"#.into(),
        rules: Some("(version 1)".into()),
        violations: Vec::new(),
        origins: Default::default(),
        left_out: Vec::new(),
    };
    assert_eq!(kicad.write(&output, &made).unwrap().len(), 3);
    let without = MadePanel {
        rules: None,
        ..made.clone()
    };
    kicad.write(&output, &without).unwrap();
    assert!(!output.with_extension(RULES).exists());
    std::fs::write(dir.join("~own.kicad_pcb.lck"), "{}").unwrap();
    let error = kicad.write(&output, &made).unwrap_err().to_string();
    assert!(error.contains("open"), "{error}");
    std::fs::remove_file(dir.join("~own.kicad_pcb.lck")).unwrap();
    std::fs::write(output.with_extension(PROJECT), "{}").unwrap();
    let error = kicad.write(&output, &made).unwrap_err().to_string();
    assert!(error.contains("not from a panel"), "{error}");
    let error = kicad.may_write(&dir.join("own.zip")).unwrap_err();
    assert!(error.to_string().contains(".kicad_pcb"), "{error}");
}
