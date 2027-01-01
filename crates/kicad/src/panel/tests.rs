use std::collections::BTreeSet;

use pcbcraft_application::ports::Origin;
use pcbcraft_domain::geometry::outline_window;
use pcbcraft_domain::panel::{Block, Cut, Edges, Layout, Places, Rails, Side, Wishes};

use super::*;
use crate::form::Form;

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
        outside: None,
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
    let block = Block {
        layout: &layout,
        edges: &edges,
        places: &places,
        into_mm: 0.0,
    };
    Panel::build(&[block]).unwrap()
}

fn board_text<'a>(text: &'a str, folder: &'a str) -> board::BoardText<'a> {
    board::BoardText {
        name: folder.to_string(),
        text,
        folder,
    }
}

fn panel_text(text: &str, panel: &Panel, folder: &str) -> Result<board::PanelText> {
    board::panel_text(&[board_text(text, folder)], panel)
}

#[test]
fn each_copy_has_its_own_places_names_and_ids() {
    let geometry = parse_board(TEXT).unwrap();
    let panel = panel_of_board(&geometry, wishes(Cut::Tabs));
    let made = panel_text(TEXT, &panel, "../board").unwrap();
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
    let nets: Vec<&str> = made.nets[0].iter().map(String::as_str).collect();
    assert_eq!(nets, ["/D+", "GND"]);
    assert_eq!(made.areas.iter().collect::<Vec<_>>(), ["RF"]);
    // The next one is the same, and what it says about a copper area leads to
    // the zone.
    let again = panel_text(TEXT, &panel, "../board").unwrap();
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
fn a_turned_copy_is_upside_down_with_all_its_texts() {
    let geometry = parse_board(TEXT).unwrap();
    let turned = Wishes {
        outside: Some(Side::Left),
        ..wishes(Cut::Tabs)
    };
    let panel = panel_of_board(&geometry, turned);
    let made = panel_text(TEXT, &panel, "../board").unwrap();
    let text = &made.text;
    // The second board is 12 mm to the right, and turned about its middle.
    for own in [
        "(segment (start 1 2) (end 3 4.000001)",
        "(segment (start 21 8) (end 19 5.999999) (width 0.2) (layer \"F.Cu\") (net \"B2//D+\")",
        "(at 5 5 90)",
        "(at 17 5 270)",
        "(at 0.8 0 90)",
        "(at 0.8 0 270)",
        "(xy 20.5 8.5)",
        "(xy 21 9) (xy 20 9) (xy 20 8)",
    ] {
        assert!(text.contains(own), "{own} is not in {text}");
    }
    // KiCad would turn a text of a part back to where it can be read.
    let shown = text.split("(fp_text user \"R1\"").skip(1);
    let shown = shown.map(|own| own.split("(layer").next().unwrap().trim());
    let shown: Vec<String> = shown
        .map(|own| own.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    let turned = [
        "(at 0 -1.4 270) (unlocked yes)",
        "(at 0 0 270) (unlocked yes)",
    ];
    assert_eq!(shown[..2], ["(at 0 -1.4 90)", "(at 0 0 90)"]);
    assert_eq!(shown[2..], turned);

    // In a text box, a table, and a dimension the angles are elsewhere.
    let more = r#"(gr_text_box "A" (start 1 1) (end 4 3) (layer "F.SilkS"))
	(gr_text_box "B" (start 1 1) (end 4 3) (angle 270) (layer "F.SilkS"))
	(gr_text "C" (at 2 2) (layer "F.SilkS"))
	(target plus (at 6 7) (size 2) (width 0.1) (layer "F.SilkS"))
	(dimension (type orthogonal) (layer "Dwgs.User") (pts (xy 1 1) (xy 2 3)) (height 4)
		(style (text_position_mode 0) (keep_text_aligned yes)) (gr_text "2" (at 1 5 0)))
	(embedded_fonts no)"#;
    let text = TEXT.replace("(embedded_fonts no)", more);
    let made = panel_text(&text, &panel, ".").unwrap();
    for own in [
        "(gr_text_box \"A\" (start 21 9) (end 18 7) (angle 180)",
        "(gr_text_box \"B\" (start 21 9) (end 18 7) (angle 90)",
        "(gr_text \"C\" (at 20 8 180)",
        "(target plus (at 16 3) (size 2)",
        "(pts (xy 21 9) (xy 20 7)) (height -4)",
        "(text_position_mode 2) (keep_text_aligned no)) (gr_text \"2\" (at 21 5 180))",
    ] {
        let words: Vec<&str> = made.text.split_whitespace().collect();
        assert!(
            words.join(" ").contains(own),
            "{own} is not in {}",
            made.text
        );
    }
}

#[test]
fn v_cuts_get_a_layer_that_is_free() {
    let geometry = parse_board(TEXT).unwrap();
    let panel = panel_of_board(&geometry, wishes(Cut::VCut));
    let made = panel_text(TEXT, &panel, ".").unwrap();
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
    let error = panel_text(&odd, &panel, ".").err().unwrap();
    assert!(error.to_string().contains("'gizmo'"), "{error}");
}

#[test]
fn two_boards_in_one_file_keep_what_each_has() {
    let geometry = parse_board(TEXT).unwrap();
    // Another board with the same ids, a layer and a file of its own, and a hole
    // in the list of what is plotted.
    let other = TEXT
        .replace(
            "(39 \"User.1\" user \"Notes\")",
            "(39 \"User.1\" user \"Glue\") (41 \"User.2\" user)",
        )
        .replace("000000af)", "00000050)")
        .replace(
            "(setup ",
            "(setup (stackup (layer \"F.Cu\" (type \"copper\"))) ",
        )
        .replace("\"/D+\"", "\"/D-\"")
        .replace(
            "(embedded_fonts no)",
            "(embedded_files (file (name \"logo\") (checksum \"1\")))",
        );
    let edges = Edges::of(&geometry).unwrap();
    let frame = Wishes {
        rails: Rails::Frame,
        ..wishes(Cut::Tabs)
    };
    let layout = Layout::new(&edges.outline, frame).unwrap();
    let layouts = Layout::together(vec![layout.clone(), layout]).unwrap();
    let mut places = Places::default();
    places.add(Side::Top, 5.0);
    let blocks = layouts.iter().map(|layout| Block {
        layout,
        edges: &edges,
        places: &places,
        into_mm: 0.0,
    });
    let panel = Panel::build(&blocks.collect::<Vec<_>>()).unwrap();
    let of = |other: &str| {
        let boards = [("../a", TEXT), ("../b", other)];
        board::panel_text(
            &boards.map(|(folder, text)| board_text(text, folder)),
            &panel,
        )
    };
    let made = of(&other).unwrap();
    let text = &made.text;
    for own in [
        // The first one names the layers that both have.
        "(39 \"User.1\" user \"Notes\")",
        "(41 \"User.2\" user)",
        "(stackup (layer \"F.Cu\" (type \"copper\")))",
        "(layerselection 0x00000000_00000000_00000000_020000ff)",
        "(embedded_files\n\t\t(file (name \"logo\") (checksum \"1\"))\n\t)",
        "(net \"B2//D+\")",
        "(net \"B3//D-\")",
        "\"Reference\" \"R1_B4\"",
        "${KIPRJMOD}/../a/3d/r.step",
        "${KIPRJMOD}/../b/3d/r.step",
    ] {
        assert!(text.contains(own), "{own} is not in {text}");
    }
    assert!(!text.contains("Glue") && !text.contains("(net \"B1//D-\")"));
    assert_eq!(text.matches("(aux_axis_origin").count(), 1);
    let nets: Vec<Vec<&String>> = made.nets.iter().map(|own| own.iter().collect()).collect();
    assert_eq!(nets, [["/D+", "GND"], ["/D-", "GND"]]);
    // The same thing on both boards has its own id in each copy.
    let ids = text.matches("(uuid ").count();
    let known: std::collections::HashSet<&str> = text
        .split("(uuid \"")
        .skip(1)
        .map(|own| &own[..36])
        .collect();
    assert_eq!(known.len(), ids);
    let logo = |checksum: &str| {
        let file = format!("(embedded_files (file (name \"logo\") (checksum \"{checksum}\")))");
        TEXT.replace("(embedded_fonts no)", &file)
    };
    let boards = [logo("1"), logo("2")];
    let boards = boards.each_ref().map(|text| board_text(text, "."));
    let error = board::panel_text(&boards, &panel).err().unwrap();
    assert!(error.to_string().contains("'logo'"), "{error}");
}

#[test]
fn a_project_knows_the_boards_of_its_panel() {
    let geometry = parse_board(TEXT).unwrap();
    let mut panel = panel_of_board(&geometry, wishes(Cut::Tabs));
    let nets = BTreeSet::new();
    let source = |board: &str| project::Source {
        board: board.into(),
        sha256: digest(board),
        project: Some(r#"{"text_variables": {"MAKER": "me"}}"#),
        rules: None,
        nets: &nets,
    };
    let one = project::panel_project(&[source("a.kicad_pcb")], 0, &panel, "p").unwrap();
    assert!(!one.contains("PANEL_COPIES") && one.contains("MAKER"));
    let own = project::panel_of(&one).unwrap();
    assert_eq!((own.len(), own[0].copies), (1, None));

    panel.copies[1].board = 1;
    panel.copies.push(panel.copies[1]);
    let both = [source("a.kicad_pcb"), source("../b.kicad_pcb")];
    let both = project::panel_project(&both, 0, &panel, "p").unwrap();
    let dir = ScratchDir::new("panel-origin");
    std::fs::create_dir_all(dir.join("")).unwrap();
    std::fs::write(dir.join("p.kicad_pro"), &both).unwrap();
    std::fs::write(dir.join("a.kicad_pcb"), "a.kicad_pcb").unwrap();
    let found = origin(&dir.join("p.kicad_pcb")).unwrap().boards;
    let [one, other] = &found[..] else {
        panic!("{both}");
    };
    assert!(one.has("B1") && !one.has("B2") && !one.is_outdated);
    assert!(other.has("B2") && other.has("B03") && !other.has("B4") && other.is_outdated);

    // Tests of the parts get the names of the boards.
    let error = ensure_schematic(&dir.join("p.kicad_sch")).unwrap_err();
    let error = error.to_string();
    assert!(
        error.contains("a.kicad_pro or ") && error.contains("b.kicad_pro"),
        "{error}"
    );
    assert!(ensure_schematic(&dir.join("other.kicad_sch")).is_ok());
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
    let written = kicad.write(&output, &made).unwrap();
    assert_eq!((written.files.len(), written.was_other), (3, false));
    assert!(!kicad.write(&output, &made).unwrap().was_other);
    let without = MadePanel {
        board: "(kicad_pcb (version 1))".into(),
        rules: None,
        ..made.clone()
    };
    assert!(kicad.write(&output, &without).unwrap().was_other);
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
