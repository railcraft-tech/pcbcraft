use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use pcbcraft_domain::fab;
use pcbcraft_domain::geometry::{
    polygon, rectangle, whole_nm, BoardGeometry, ClearanceClass, FootprintName, Outline, Shape,
    Source,
};
use pcbcraft_domain::panel::{Make, Places, Side};
use pcbcraft_domain::validate::ViolationItem;

use super::*;
use crate::ports::{MadePanel, Origin, PanelSource, WrittenPanel};

fn shape(source: Source, layer: &str, part: Option<&str>, outline: Outline) -> Shape {
    Shape {
        source,
        layer: layer.into(),
        reference: part.map(str::to_string),
        pad: None,
        pad_nth: 0,
        net: None,
        width: None,
        blocks: true,
        clearance_class: ClearanceClass::None,
        clearance_mm: 0.0,
        mask_expansion_mm: 0.0,
        drill_length_mm: None,
        pad_form: None,
        text_height_mm: None,
        relief: None,
        own_clearance_mm: None,
        inset: source == Source::Edge,
        inward: false,
        clearance: outline.clone(),
        occupied: outline,
    }
}

fn part(name: &str, x: f64, y: f64, size: f64) -> Shape {
    let outline = rectangle(Point::new(x, y), size, size);
    shape(Source::Graphic, "F.Fab", Some(name), outline)
}

fn copper(x: f64, y: f64, size: f64) -> Shape {
    let outline = rectangle(Point::new(x, y), size, size);
    shape(Source::Track, "F.Cu", None, outline)
}

/// 0 to `width`, 0 to `height`.
fn board(width: f64, height: f64, mut shapes: Vec<Shape>) -> BoardGeometry {
    let outline = rectangle(Point::new(width / 2.0, height / 2.0), width, height);
    shapes.push(shape(Source::Edge, "Edge.Cuts", None, outline));
    let parts = shapes.iter().filter_map(|own| own.reference.as_deref());
    let footprints = parts.map(|part| {
        let name = match part.starts_with('C') {
            true => "Capacitor_SMD:C_1206_3216Metric",
            false => "Package_DFN_QFN:QFN-80",
        };
        FootprintName::named(part, name)
    });
    BoardGeometry {
        footprints: footprints.collect(),
        shapes,
        ..empty()
    }
}

fn empty() -> BoardGeometry {
    BoardGeometry {
        copper_layers: vec!["F.Cu".into(), "B.Cu".into()],
        shapes: Vec::new(),
        outer_copper_mm: None,
        inner_copper_mm: None,
        footprints: Vec::new(),
        copper: Vec::new(),
        pours: Vec::new(),
        areas: Vec::new(),
        prints: Vec::new(),
        windows: Default::default(),
    }
}

/// An adapter that has the DRC in memory.
struct Fake {
    board: BoardGeometry,
    on_board: Vec<Violation>,
    on_panel: Vec<Violation>,
    /// Of the board `relay.kicad_pcb`: what is on it, how it is made, and what the
    /// DRC says about the panel with its rules.
    relay: Option<(BoardGeometry, Make, Vec<Violation>)>,
    origins: HashMap<String, Origin>,
    written: AtomicUsize,
}

fn usual() -> Make {
    Make {
        copper_layers: 2,
        thickness_mm: Some(1.6),
        choices: vec![("solder mask", "Green".into())],
        ..Make::default()
    }
}

impl PanelFiles for Fake {
    fn source(&self, board: &Path) -> Result<PanelSource> {
        let relay = self.relay.as_ref();
        let relay = relay.filter(|_| board == Path::new("relay.kicad_pcb"));
        let (geometry, make) = match relay {
            Some((geometry, make, _)) => (geometry, make.clone()),
            None => (&self.board, usual()),
        };
        Ok(PanelSource {
            board: board.into(),
            file: String::new(),
            text: String::new(),
            geometry: Arc::new(geometry.clone()),
            rules: None,
            make,
            violations: self.on_board.clone(),
            edges: HashSet::from(["edge".to_string()]),
            nets: ["n1", "n2", "n3"]
                .map(|id| (id.into(), "GND".into()))
                .into(),
        })
    }

    fn may_write(&self, _: &Path) -> Result<()> {
        Ok(())
    }

    fn make(&self, _: &[PanelSource], _: &Panel, _: &Path) -> Result<MadePanel> {
        let relay = self.relay.iter().map(|own| own.2.clone());
        Ok(MadePanel {
            board: String::new(),
            project: String::new(),
            rules: None,
            violations: [self.on_panel.clone()].into_iter().chain(relay).collect(),
            origins: self.origins.clone(),
            left_out: Vec::new(),
        })
    }

    fn write(&self, output: &Path, _: &MadePanel) -> Result<WrittenPanel> {
        let before = self.written.fetch_add(1, Ordering::Relaxed);
        Ok(WrittenPanel {
            files: vec![output.into()],
            was_other: before > 0,
        })
    }
}

fn fake(board: BoardGeometry) -> Fake {
    Fake {
        board,
        on_board: Vec::new(),
        on_panel: Vec::new(),
        relay: None,
        origins: HashMap::new(),
        written: AtomicUsize::new(0),
    }
}

fn wishes(rows: usize, columns: usize, cut: Cut, rails: Rails) -> Wishes {
    Wishes {
        rows,
        columns,
        cut,
        gap_mm: 2.0,
        rails,
        rail_mm: 5.0,
        tab_mm: 5.0,
        marks: true,
        outside: None,
    }
}

fn asked(files: &Fake, wishes: Wishes, sides: TabSides) -> Result<(Value, bool)> {
    asked_of(files, &[("b", wishes, sides)])
}

fn asked_of(files: &Fake, boards: &[(&str, Wishes, TabSides)]) -> Result<(Value, bool)> {
    let fab = fab::jlcpcb();
    let paths = boards.iter().map(|own| format!("{}.kicad_pcb", own.0));
    let paths: Vec<PathBuf> = paths.map(PathBuf::from).collect();
    let boards = boards.iter().zip(&paths);
    let boards = boards.map(|((name, wishes, sides), board)| BoardRequest {
        name,
        board,
        wishes: *wishes,
        sides: sides.clone(),
    });
    make(
        files,
        &Request {
            boards: boards.collect(),
            output: Path::new("panel/b-panel.kicad_pcb"),
            fab: &fab,
            keeps_errors: false,
            is_trial: false,
        },
    )
}

fn on(sides: &[Side]) -> TabSides {
    TabSides::On(sides.iter().copied().collect())
}

fn at(answer: &Value, side: &str) -> Vec<f64> {
    let own = answer["tabs"]["onEachBoard"][side].as_array();
    let own = own.into_iter().flatten();
    own.map(|tab| tab["at"].as_f64().unwrap()).collect()
}

#[test]
fn tabs_keep_away_from_parts_and_most_of_all_from_capacitors() {
    let of = |shapes| {
        let files = fake(board(40.0, 40.0, shapes));
        asked(
            &files,
            wishes(2, 2, Cut::Tabs, Rails::Frame),
            TabSides::Auto,
        )
        .unwrap()
        .0
    };
    let free = of(vec![]);
    assert_eq!(at(&free, "top"), [20.0]);
    assert_eq!(at(&free, "left"), [20.0]);
    assert_eq!(free["tabs"]["holesIntoBoardMm"], 0.3);
    let resistor = of(vec![part("R1", 20.0, 2.0, 2.0)]);
    let capacitor = of(vec![part("C1", 20.0, 2.0, 2.0)]);
    let away = |answer: &Value| (at(answer, "top")[0] - 20.0).abs();
    assert!(away(&resistor) >= 5.0, "{resistor}");
    assert!(away(&capacitor) > away(&resistor), "{capacitor}");
    let near = &capacitor["tabs"]["onEachBoard"]["top"][0]["nearest"];
    assert_eq!(near["part"], "C1");
    // The same place on both sides, so what is at the bottom counts at the top.
    let below = of(vec![part("J1", 20.0, 39.0, 6.0)]);
    assert!(away(&below) > 5.0, "{below}");
    assert_eq!(at(&below, "top"), at(&below, "bottom"));
    assert_eq!(below["fabricator"]["overEdge"][0]["part"], "J1");
    assert_eq!(below["fabricator"]["overEdge"][0]["mm"], 2.0);
    assert_eq!(below["fabricator"]["breaks"], json!([]));
    // A little over the edge is no reach, and a tab is no V-cut.
    let little = of(vec![part("J1", 20.0, 37.02, 6.0)]);
    assert_eq!(little["fabricator"]["overEdge"], Value::Null);
    assert_eq!(little["fabricator"]["breaks"], json!([]));
}

#[test]
fn every_part_that_a_tab_bends_is_named_and_ceramic_ones_first() {
    // C3 has a plus and a minus, so it is no ceramic one.
    let shapes = vec![
        part("J1", 1.5, 3.5, 1.0),
        part("U1", 3.0, 10.0, 4.0),
        part("C1", 4.0, 14.0, 2.0),
        part("C2", 4.0, 7.0, 2.0),
        part("C3", 2.0, 14.5, 2.0),
        part("R9", 18.0, 10.0, 1.0),
    ];
    let mut board = board(20.0, 20.0, shapes);
    for own in &mut board.footprints {
        if own.reference == "C3" {
            own.name = "Capacitor_SMD:CP_Elec_4x5.3".into();
        }
    }
    let files = fake(board);
    let column = wishes(2, 1, Cut::Tabs, Rails::Frame);
    let mut places = Places::default();
    places.add(Side::Left, 10.0);
    let (answer, _) = asked(&files, column, TabSides::At(places)).unwrap();
    let own = &answer["tabs"]["onEachBoard"]["left"][0];
    assert_eq!(own["nearest"]["part"], "U1", "{answer}");
    let named = own["tooNear"].as_array().unwrap().iter();
    let named: Vec<&str> = named.map(|own| own["part"].as_str().unwrap()).collect();
    assert_eq!(named, ["C2", "C1", "U1", "C3"], "{own}");
    let note = &answer["notes"][0].as_str().unwrap();
    assert!(note.contains("the board bends where a tab"), "{note}");
    let at = |part: &str| note.find(part).unwrap_or_else(|| panic!("{part}: {note}"));
    assert!(at("C1 (") < at("U1 (") && at("U1 (") < at("C3 ("), "{note}");
    assert!(!note.contains("R9"), "{note}");
}

#[test]
fn a_plug_along_the_whole_side_does_not_hide_the_capacitor_behind_it() {
    let plug = rectangle(Point::new(2.0, 15.0), 3.0, 30.0);
    let mut shapes = vec![part("C1", 6.0, 15.0, 3.0)];
    shapes.push(shape(Source::Graphic, "F.Fab", Some("J1"), plug));
    let files = fake(board(20.0, 30.0, shapes));
    let column = wishes(2, 1, Cut::Tabs, Rails::Frame);
    let (answer, _) = asked(&files, column, on(&[Side::Left])).unwrap();
    assert!((at(&answer, "left")[0] - 15.0).abs() > 4.0, "{answer}");
}

#[test]
fn holes_go_into_the_board_as_far_as_copper_lets_them() {
    let of = |gap: f64| {
        let track = rectangle(Point::new(20.0, gap + 0.1), 38.0, 0.2);
        let shapes = vec![shape(Source::Track, "F.Cu", None, track)];
        let files = fake(board(40.0, 40.0, shapes));
        asked(
            &files,
            wishes(1, 2, Cut::Tabs, Rails::Frame),
            on(&[Side::Top, Side::Bottom]),
        )
    };
    assert_eq!(of(1.0).unwrap().0["tabs"]["holesIntoBoardMm"], 0.3);
    assert_eq!(of(0.4).unwrap().0["tabs"]["holesIntoBoardMm"], 0.2);
    let error = of(0.15).unwrap_err().to_string();
    assert!(error.contains("a track on F.Cu"), "{error}");
}

#[test]
fn copper_at_the_limit_of_a_hole_closes_no_place_on_any_board() {
    for step in 0..50 {
        let height = whole_nm(40.0 + 0.37 * f64::from(step));
        let holds = |gap: f64| {
            let end = whole_nm(height - gap);
            let track = rectangle(Point::new(20.0, end - 0.1), 38.0, 0.2);
            let track = shape(Source::Track, "F.Cu", None, track);
            let files = fake(board(40.0, height, vec![track]));
            let row = wishes(1, 2, Cut::Tabs, Rails::Frame);
            asked(&files, row, on(&[Side::Top, Side::Bottom]))
        };
        let (answer, _) = holds(0.2).unwrap();
        assert_eq!(answer["tabs"]["holesIntoBoardMm"], 0.0, "{height}");
        assert!(holds(0.199_998).is_err(), "{height}");
    }
}

#[test]
fn an_edge_that_steps_back_is_looked_at_where_it_is() {
    // The left half ends 12 mm before the right one, and has copper up to there.
    let corners = [
        (0.0, 0.0),
        (50.0, 0.0),
        (50.0, 40.0),
        (25.0, 40.0),
        (25.0, 28.0),
        (0.0, 28.0),
    ];
    let outline = polygon(&corners.map(|(x, y)| Point::new(x, y)));
    let pour = rectangle(Point::new(12.0, 14.0), 20.0, 27.9);
    let shapes = vec![
        shape(Source::Edge, "Edge.Cuts", None, outline),
        shape(Source::Zone, "B.Cu", None, pour),
    ];
    let files = fake(BoardGeometry { shapes, ..empty() });
    let row = wishes(1, 2, Cut::Tabs, Rails::Frame);
    let (answer, _) = asked(&files, row, on(&[Side::Top, Side::Bottom])).unwrap();
    assert!(at(&answer, "bottom")[0] > 27.0, "{answer}");
}

#[test]
fn sides_without_room_are_left_out_and_said() {
    // A plug along the whole left side.
    let plug = rectangle(Point::new(0.0, 25.0), 6.0, 50.0);
    let shapes = vec![shape(Source::Graphic, "F.Fab", Some("J1"), plug)];
    let files = fake(board(50.0, 50.0, shapes));
    let all = wishes(2, 1, Cut::Tabs, Rails::Frame);
    let (answer, _) = asked(&files, all, TabSides::Auto).unwrap();
    assert_eq!(at(&answer, "left").len(), 0);
    assert_eq!(at(&answer, "top").len(), 1);
    let notes = answer["notes"].to_string();
    assert!(notes.contains("left") && notes.contains("J1"), "{notes}");
    let error = asked(&files, all, on(&[Side::Left, Side::Right])).unwrap_err();
    assert!(error.to_string().contains("J1"), "{error}");
    // A row without rails is held by the left and right sides alone.
    let row = wishes(1, 2, Cut::Tabs, Rails::None);
    assert!(asked(&files, row, TabSides::Auto).is_err());
}

#[test]
fn boards_may_hang_at_one_side_when_that_is_a_rail() {
    // Parts that must not bend along the right side.
    let shapes = vec![part("C1", 28.0, 15.0, 4.0), part("C2", 28.0, 5.0, 4.0)];
    let files = fake(board(30.0, 20.0, shapes));
    let column = wishes(2, 1, Cut::Tabs, Rails::Frame);
    let (answer, _) = asked(&files, column, on(&[Side::Left])).unwrap();
    assert_eq!(at(&answer, "left"), [10.0]);
    assert_eq!(answer["tabs"]["count"], 2);
    let notes = answer["notes"].to_string();
    assert!(
        notes.contains("held at one side only (left): B1, B2."),
        "{notes}"
    );
    // The second column would hang on nothing: nobody holds it at its left.
    let square = wishes(2, 2, Cut::Tabs, Rails::Frame);
    let error = asked(&files, square, on(&[Side::Left])).unwrap_err();
    let error = error.to_string();
    assert!(
        error.contains("3 pieces: the frame with B1, B3; B2; B4"),
        "{error}"
    );
    // The top holds them, and the bottom of one is no tab for the next.
    let (answer, _) = asked(&files, square, on(&[Side::Left, Side::Top, Side::Bottom])).unwrap();
    assert_eq!(answer["tabs"]["count"], 2 + 6, "{answer}");
    assert!(answer["tabs"]["onEachBoard"].get("right").is_none());
}

#[test]
fn boards_that_can_hang_at_one_side_only_are_turned_to_the_frame() {
    // A module along the left side, and tracks along the top and the bottom.
    let tracks = [0.4, 19.6].map(|y| rectangle(Point::new(15.0, y), 30.0, 1.0));
    let mut shapes: Vec<Shape> = tracks
        .into_iter()
        .map(|own| shape(Source::Track, "F.Cu", None, own))
        .collect();
    shapes.extend([4.0, 10.0, 16.0].map(|y| part("U1", 2.0, y, 6.0)));
    shapes.push(copper(29.0, 9.0, 1.9));
    let files = fake(board(30.0, 20.0, shapes));
    let square = wishes(2, 2, Cut::Tabs, Rails::Frame);
    for (sides, hint) in [
        (
            on(&[Side::Right]),
            "This holds all boards: --outside right (tabs at right=1",
        ),
        (
            TabSides::Auto,
            "This holds all boards: --tab-sides right --outside right (tabs",
        ),
    ] {
        let error = asked(&files, square, sides).unwrap_err().to_string();
        assert!(error.contains(hint), "{error}");
    }
    let turned = Wishes {
        outside: Some(Side::Right),
        ..square
    };
    let (answer, _) = asked(&files, turned, on(&[Side::Right])).unwrap();
    assert_eq!(answer["tabs"]["count"], 4, "{answer}");
    let copies = answer["copies"].as_array().unwrap();
    assert_eq!(copies[0]["by"], json!({"x": 30.0, "y": 20.0}));
    assert_eq!(copies[0]["turn"], 180);
    assert!(copies[1].get("turn").is_none());
    assert_eq!(answer["notes"].as_array().unwrap().len(), 1, "{answer}");
    // Nobody has to say that the tabs go there.
    let (same, _) = asked(&files, turned, TabSides::Auto).unwrap();
    assert_eq!(same["tabs"], answer["tabs"]);
}

#[test]
fn a_side_that_meets_itself_has_its_tabs_in_pairs() {
    // In the middle of the left side is no room.
    let files = fake(board(30.0, 30.0, vec![copper(1.0, 15.0, 1.9)]));
    let turned = Wishes {
        outside: Some(Side::Right),
        ..wishes(1, 2, Cut::Tabs, Rails::LeftRight)
    };
    let upright = on(&[Side::Left, Side::Right]);
    let (answer, _) = asked(&files, turned, upright.clone()).unwrap();
    let left = at(&answer, "left");
    assert_eq!((left.len(), left[0] + left[1]), (2, 30.0), "{answer}");
    assert_eq!(at(&answer, "right"), [15.0]);
    assert_eq!(answer["tabs"]["count"], 2 + 2);
    // With three columns left meets right as well, and then they agree.
    let more = Wishes {
        columns: 3,
        ..turned
    };
    let (answer, _) = asked(&files, more, upright).unwrap();
    assert_eq!(at(&answer, "left"), at(&answer, "right"));
    assert_eq!(answer["tabs"]["count"], 2 * 2 + 2 * 2);
    // A single place there finds no other half.
    let mut places = Places::default();
    places.add(Side::Left, 8.0);
    places.add(Side::Right, 15.0);
    let error = asked(&files, turned, TabSides::At(places)).unwrap_err();
    let error = error.to_string();
    assert!(error.contains("add up to 30.00"), "{error}");
}

#[test]
fn a_side_that_gets_no_tab_is_said() {
    let files = fake(board(30.0, 20.0, Vec::new()));
    let row = wishes(1, 2, Cut::Tabs, Rails::TopBottom);
    let (answer, _) = asked(&files, row, on(&[Side::Left, Side::Top, Side::Bottom])).unwrap();
    let notes = answer["notes"].to_string();
    assert!(notes.contains("no board has a tab at the left"), "{notes}");
    assert!(answer["tabs"]["onEachBoard"].get("left").is_none());
}

#[test]
fn tabs_stand_where_somebody_puts_them() {
    let of = |places: &[(Side, f64)]| {
        let shapes = vec![part("R1", 20.0, 3.0, 2.0), copper(3.0, 20.0, 5.9)];
        let files = fake(board(40.0, 40.0, shapes));
        let mut own = Places::default();
        places
            .iter()
            .for_each(|(side, along)| own.add(*side, *along));
        let square = wishes(2, 2, Cut::Tabs, Rails::Frame);
        asked(&files, square, TabSides::At(own)).map_err(|error| error.to_string())
    };
    // Near a part it is said, and still there.
    let all = [
        (Side::Top, 20.0),
        (Side::Bottom, 20.0),
        (Side::Left, 8.0),
        (Side::Left, 32.0),
        (Side::Right, 32.0),
    ];
    let (answer, _) = of(&all).unwrap();
    assert_eq!(at(&answer, "top"), [20.0]);
    assert_eq!(at(&answer, "left"), [8.0, 32.0]);
    let notes = answer["notes"].to_string();
    assert!(notes.contains("R1"), "{notes}");
    // Six between top and bottom, four at 32, and at 8 only two at the frame.
    assert_eq!(answer["tabs"]["count"], 6 + 6 + 2, "{answer}");
    // On copper there is none, and nothing looks for another place.
    let error = of(&[(Side::Left, 20.0), (Side::Right, 20.0)]).unwrap_err();
    assert!(
        error.contains(
            "no tab of 5 mm fits at the left at 20; in the way: a track on F.Cu 0.15 mm too near"
        ),
        "{error}"
    );
    let error = of(&[(Side::Top, 99.0)]).unwrap_err();
    assert!(error.contains("the board ends there"), "{error}");
    assert!(of(&[(Side::Left, 8.0)]).unwrap_err().contains("fall apart"));
}

#[test]
fn a_small_board_is_held_by_two_sides_and_a_long_one_by_more_tabs() {
    let small = fake(board(20.0, 25.0, Vec::new()));
    let (answer, _) = asked(
        &small,
        wishes(2, 2, Cut::Tabs, Rails::Frame),
        TabSides::Auto,
    )
    .unwrap();
    let sides = answer["tabs"]["onEachBoard"].as_object().unwrap();
    assert_eq!(sides.len(), 2, "{answer}");
    // Without rails two sides leave the rows apart.
    let (answer, _) = asked(&small, wishes(2, 2, Cut::Tabs, Rails::None), TabSides::Auto).unwrap();
    assert_eq!(answer["tabs"]["onEachBoard"].as_object().unwrap().len(), 4);
    let long = fake(board(120.0, 20.0, Vec::new()));
    let (answer, _) = asked(&long, wishes(2, 1, Cut::Tabs, Rails::Frame), TabSides::Auto).unwrap();
    assert_eq!(at(&answer, "top"), [20.0, 60.0, 100.0]);
}

#[test]
fn a_tab_or_a_gap_that_is_too_narrow_for_the_fabricator_is_said() {
    let files = fake(board(40.0, 40.0, Vec::new()));
    let breaks = |tab_mm: f64, gap_mm: f64| {
        let row = Wishes {
            tab_mm,
            gap_mm,
            ..wishes(1, 2, Cut::Tabs, Rails::Frame)
        };
        let (answer, _) = asked(&files, row, TabSides::Auto).unwrap();
        answer["fabricator"]["breaks"].clone()
    };
    assert_eq!(breaks(5.0, 2.0), json!([]));
    let own = breaks(4.0, 1.0);
    assert_eq!(own.as_array().unwrap().len(), 2, "{own}");
    assert!(own[1].as_str().unwrap().contains("4 mm is under 5 mm"));
}

/// Holes of a header along the left and the right side, with room of `free` mm
/// around the middle.
fn header(free: f64) -> BoardGeometry {
    let hole = |x: f64, y: f64, pad: &str| {
        let outline = Outline::Circle {
            center: Point::new(x, y),
            radius: 0.5,
        };
        let mut own = shape(Source::Hole, "drill", Some("J7"), outline);
        own.pad = Some(pad.into());
        own
    };
    let y = |index: i32| {
        15.0 + f64::from(index.signum()) * (free / 2.0 + 0.5)
            + 2.0 * f64::from(index - index.signum())
    };
    let places = (-7..=7).filter(|index| *index != 0);
    let mut shapes: Vec<Shape> = places
        .flat_map(|index| {
            let left = hole(0.7, y(index), &format!("L{index}"));
            [left, hole(19.3, y(index), &format!("R{index}"))]
        })
        .collect();
    // Nothing at the top and the bottom either.
    for at in [1.0, 29.0] {
        let track = rectangle(Point::new(10.0, at), 20.0, 1.9);
        let mut track = shape(Source::Track, "B.Cu", None, track);
        track.net = Some("SDA".into());
        shapes.push(track);
    }
    board(20.0, 30.0, shapes)
}

#[test]
fn a_refusal_names_what_is_in_the_way_and_what_would_fit() {
    let files = fake(header(4.2));
    let square = wishes(2, 2, Cut::Tabs, Rails::Frame);
    let error = asked(&files, square, TabSides::Auto)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("no tab of 5 mm fits at the left and right; in the way at the left: "),
        "{error}"
    );
    // The two holes beside the middle close more places than those at the ends.
    assert!(error.contains("pad L1 of J7 (0.7, 17.6)"), "{error}");
    assert!(error.contains("a track of SDA on B.Cu"), "{error}");
    assert_eq!(error.matches("at the left and right").count(), 1, "{error}");
    assert!(
        error.contains("This holds all boards: --tab-width 4.5 (tabs at left=15, right=15, but jlcpcb asks for 5 mm)"),
        "{error}"
    );
    // And it does.
    let narrow = Wishes {
        tab_mm: 4.5,
        ..square
    };
    let (answer, _) = asked(&files, narrow, TabSides::Auto).unwrap();
    assert_eq!(at(&answer, "left"), [15.0]);
    // Two columns do not hang at the left alone, whatever the width.
    let error = asked(&files, narrow, on(&[Side::Left])).unwrap_err();
    let error = error.to_string();
    assert!(error.contains("fall apart"), "{error}");
    assert!(error.contains("--tab-sides left,right (tabs"), "{error}");
}

#[test]
fn a_refusal_says_when_nothing_helps() {
    let files = fake(header(0.5));
    let square = wishes(2, 2, Cut::Tabs, Rails::Frame);
    let error = asked(&files, square, TabSides::Auto)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("Tabs down to 2 mm do not hold them either"),
        "{error}"
    );
    let mut places = Places::default();
    places.add(Side::Left, 15.0);
    let error = asked(&files, square, TabSides::At(places)).unwrap_err();
    let error = error.to_string();
    assert!(error.contains("Tabs down to 2 mm do not hold"), "{error}");
}

#[test]
fn a_place_that_is_closed_leads_to_the_next_free_one() {
    let shapes = vec![copper(1.0, 15.0, 1.9)];
    let files = fake(board(30.0, 30.0, shapes));
    let column = wishes(2, 1, Cut::Tabs, Rails::Frame);
    let mut places = Places::default();
    places.add(Side::Left, 15.0);
    let error = asked(&files, column, TabSides::At(places)).unwrap_err();
    let error = error.to_string();
    assert!(
        error.contains("--tab-sides left in place of --tab-at (tabs at left="),
        "{error}"
    );
}

#[test]
fn a_hint_for_places_adds_a_side_when_the_boards_need_one() {
    let files = fake(board(30.0, 30.0, Vec::new()));
    let row = wishes(1, 2, Cut::Tabs, Rails::Frame);
    let mut places = Places::default();
    places.add(Side::Left, 15.0);
    let error = asked(&files, row, TabSides::At(places)).unwrap_err();
    let error = error.to_string();
    assert!(error.contains("fall apart"), "{error}");
    assert!(
        error.contains("This holds all boards: --outside left (tabs at left=15); or --tab-sides left,right in place of --tab-at (tabs at left=15, right=15)"),
        "{error}"
    );
}

#[test]
fn a_row_of_holes_passes_between_two_vias() {
    // Holes and vias are 1 mm apart, so all or none are in the way. At no place in
    // steps of half a millimetre are the holes far enough from both neighbours.
    let via = |y: f64| {
        let outline = Outline::Circle {
            center: Point::new(0.3, y),
            radius: 0.25,
        };
        shape(Source::Via, "F.Cu", None, outline)
    };
    let shapes = (0..30).map(|index| via(f64::from(index) + 0.65)).collect();
    let files = fake(board(20.0, 30.0, shapes));
    let column = wishes(2, 1, Cut::Tabs, Rails::Frame);
    let (answer, _) = asked(&files, column, on(&[Side::Left])).unwrap();
    let place = at(&answer, "left")[0];
    assert!((place * 2.0).fract().abs() > 1e-6, "{answer}");
}

/// `b` with 2 copies, and a smaller `relay` with one.
fn two_boards(files: &Fake, sides: [TabSides; 2]) -> Result<(Value, bool)> {
    let [one, other] = sides;
    let own = |rows| wishes(rows, 1, Cut::Tabs, Rails::Frame);
    asked_of(files, &[("b", own(2), one), ("relay", own(1), other)])
}

const AUTO: [TabSides; 2] = [TabSides::Auto, TabSides::Auto];

#[test]
fn a_hint_for_one_of_several_boards_is_for_this_one_only() {
    let files = Fake {
        relay: Some((board(30.0, 30.0, vec![]), usual(), Vec::new())),
        ..fake(board(40.0, 40.0, vec![]))
    };
    let row = wishes(1, 2, Cut::Tabs, Rails::Frame);
    let boards = [
        ("b", wishes(1, 1, Cut::Tabs, Rails::Frame), TabSides::Auto),
        ("relay", row, on(&[Side::Left])),
    ];
    let error = format!("{:#}", asked_of(&files, &boards).unwrap_err());
    assert!(error.starts_with("relay: "), "{error}");
    let hint = "This holds all copies of relay: --outside relay:left (tabs at left=15); or --tab-sides relay:";
    assert!(error.contains(hint), "{error}");
}

#[test]
fn different_boards_get_tabs_of_their_own_in_one_panel() {
    let relay = board(20.0, 20.0, vec![part("C1", 10.0, 2.0, 2.0)]);
    let files = Fake {
        relay: Some((relay, usual(), Vec::new())),
        ..fake(board(40.0, 40.0, vec![]))
    };
    let (answer, is_good) = two_boards(&files, [on(&[Side::Left]), on(&[Side::Top])]).unwrap();
    assert!(is_good, "{answer}");
    let copies = answer["copies"].as_array().unwrap().iter();
    let copies: Vec<Value> = copies
        .map(|own| json!([own["name"], own["board"]]))
        .collect();
    assert_eq!(
        json!(copies),
        json!([["B1", "b"], ["B2", "b"], ["B3", "relay"]])
    );
    let [one, other] = &answer["boards"].as_array().unwrap()[..] else {
        panic!("{answer}");
    };
    assert_eq!(
        (&one["name"], &one["board"]),
        (&"b".into(), &"b.kicad_pcb".into())
    );
    assert_eq!(at(one, "left"), [20.0]);
    assert_eq!(one["tabs"]["count"], 2);
    // As far from the capacitor as it gets.
    assert!((at(other, "top")[0] - 10.0).abs() > 5.0, "{other}");
    assert!(answer.get("tabs").is_none() && answer.get("board").is_none());
    let notes = answer["notes"].to_string();
    for own in [
        "\"b: held at one side only (left): B1, B2",
        "\"relay: held at one side only (top): B3",
    ] {
        assert!(notes.contains(own), "{own} is not in {notes}");
    }
    assert!(answer["fabricator"]["cost"]
        .as_str()
        .unwrap()
        .contains("extra"));
    assert_eq!(answer["fabricator"]["breaks"], json!([]));

    // What does not fit says of which board it speaks.
    let error = two_boards(&files, [TabSides::Auto, TabSides::At(Places::default())]);
    assert!(format!("{:#}", error.unwrap_err()).starts_with("relay: "));
    let many = vec![("b", wishes(1, 1, Cut::Tabs, Rails::Frame), TabSides::Auto); 11];
    let (answer, _) = asked_of(&files, &many).unwrap();
    let breaks = answer["fabricator"]["breaks"].to_string();
    assert!(breaks.contains("11 different boards"), "{breaks}");
}

#[test]
fn boards_that_cannot_be_made_in_one_piece_are_refused() {
    let with = |make: Make| {
        let files = Fake {
            relay: Some((board(20.0, 20.0, vec![]), make, Vec::new())),
            ..fake(board(40.0, 40.0, vec![]))
        };
        two_boards(&files, AUTO).map(|own| own.0["notes"].to_string())
    };
    let error = with(Make {
        thickness_mm: Some(1.0),
        ..usual()
    });
    assert_eq!(
        error.unwrap_err().to_string(),
        "b and relay cannot be made in one piece, because a panel has one of each: the board is 1.6 and 1 mm thick"
    );
    let blue = with(Make {
        choices: vec![("solder mask", "Blue".into())],
        ..usual()
    });
    let note = "solder mask: b says Green, and relay Blue. A panel has only one";
    assert!(blue.unwrap().contains(note));
    let files = fake(board(40.0, 40.0, vec![]));
    let v_cut = |name| {
        (
            name,
            wishes(1, 1, Cut::VCut, Rails::TopBottom),
            TabSides::Auto,
        )
    };
    let error = asked_of(&files, &[v_cut("b"), v_cut("relay")]).unwrap_err();
    assert!(
        error.to_string().contains("different boards need tabs"),
        "{error}"
    );
}

#[test]
fn boards_after_the_first_one_are_compared_as_well() {
    let files = fake(board(40.0, 40.0, vec![]));
    let with = |makes: [Make; 3]| {
        let boards = ["b", "relay", "lamp"].map(|name| BoardRequest {
            name,
            board: Path::new("b.kicad_pcb"),
            wishes: wishes(1, 1, Cut::Tabs, Rails::Frame),
            sides: TabSides::Auto,
        });
        let sources = makes.map(|make| PanelSource {
            make,
            ..files.source(boards[0].board).unwrap()
        });
        in_one_piece(&boards, &sources)
    };
    let silent = || Make {
        thickness_mm: None,
        choices: Vec::new(),
        ..usual()
    };
    let thin = Make {
        thickness_mm: Some(1.0),
        ..silent()
    };
    let error = with([silent(), usual(), thin]).unwrap_err().to_string();
    assert!(error.starts_with("relay and lamp cannot be"), "{error}");
    let colour = |own: &str| Make {
        choices: vec![("solder mask", own.into())],
        ..usual()
    };
    let notes = with([silent(), colour("Green"), colour("Blue")]).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("relay says Green, and lamp Blue"));
    // What the first one says is compared once with each of the others.
    let notes = with([colour("Red"), colour("Green"), colour("Blue")]).unwrap();
    assert_eq!(notes.len(), 2, "{notes:?}");
}

#[test]
fn v_cuts_say_what_is_too_close_to_them() {
    let shapes = vec![
        copper(20.0, 0.3, 0.2),
        copper(20.0, 20.0, 1.0),
        part("R1", 39.0, 20.0, 1.0),
    ];
    let files = fake(board(40.0, 40.0, shapes));
    let (answer, _) = asked(
        &files,
        wishes(1, 2, Cut::VCut, Rails::TopBottom),
        TabSides::Auto,
    )
    .unwrap();
    assert_eq!(answer["vCuts"], 3);
    let breaks = answer["fabricator"]["breaks"].to_string();
    assert!(breaks.contains("1 pieces of copper"), "{breaks}");
    assert!(
        breaks.contains("R1") && breaks.contains("80 x 50"),
        "{breaks}"
    );
}

fn violation(kind: &str, severity: Severity, ids: &[&str], x: f64) -> Violation {
    let items = ids.iter().map(|id| ViolationItem {
        description: format!("Thing {id}"),
        uuid: Some((*id).into()),
        x_mm: Some(x),
        y_mm: Some(1.0),
    });
    Violation {
        check: "drc".into(),
        severity,
        kind: kind.into(),
        description: format!("{kind} is broken"),
        items: items.collect(),
    }
}

#[test]
fn what_has_no_id_is_found_on_a_turned_copy_by_its_place() {
    let mut files = fake(board(20.0, 20.0, Vec::new()));
    let error = Severity::Error;
    let id = "a".to_string();
    files.origins = HashMap::from([("a2".into(), Origin::Copy { number: 2, id })]);
    files.on_board = vec![violation("clearance", error, &["teardrop", "a"], 5.0)];
    // The second board covers 22 to 42 mm, and 1 mm from the top is now 19.
    let mut there = violation("clearance", error, &["new", "a2"], 42.0 - 5.0);
    for own in &mut there.items {
        own.y_mm = Some(20.0 - 1.0);
    }
    files.on_panel = vec![there];
    let row = wishes(1, 2, Cut::Tabs, Rails::Frame);
    let turned = Wishes {
        outside: Some(Side::Left),
        ..row
    };
    for (wishes, errors) in [(turned, 0), (row, 1)] {
        let (answer, _) = asked(&files, wishes, TabSides::Auto).unwrap();
        assert_eq!(answer["drc"]["errors"], errors, "{answer}");
    }
}

#[test]
fn each_board_is_measured_by_its_own_rules() {
    let of = |number| Origin::Copy {
        number,
        id: "a".into(),
    };
    let wide = |id| violation("clearance", Severity::Error, &[id], 5.0);
    let files = |on_panel, on_relay| Fake {
        relay: Some((board(20.0, 20.0, vec![]), usual(), on_relay)),
        origins: HashMap::from([("a1".into(), of(1)), ("a3".into(), of(3))]),
        on_panel,
        ..fake(board(40.0, 40.0, vec![]))
    };
    // What the rules of one board say about the other does not count.
    let (answer, is_good) = two_boards(&files(vec![wide("a3")], vec![wide("a1")]), AUTO).unwrap();
    assert!(is_good, "{answer}");
    assert_eq!(answer["drc"]["onPanel"], 0);
    let all = [wide("a1"), wide("a3"), wide("e")];
    let (answer, _) = two_boards(&files(all.to_vec(), all.to_vec()), AUTO).unwrap();
    let new = answer["drc"]["new"].as_array().unwrap().iter();
    let copies: Vec<&Value> = new.map(|own| &own["copies"]).collect();
    assert_eq!(json!(copies), json!([["B1"], [], ["B3"]]));
}

#[test]
fn only_what_the_board_does_not_have_is_new() {
    let mut files = fake(board(20.0, 20.0, Vec::new()));
    let of = |number, id: &str| Origin::Copy {
        number,
        id: id.into(),
    };
    files.origins = HashMap::from([
        ("a1".into(), of(1, "a")),
        ("a2".into(), of(2, "a")),
        ("b1".into(), of(1, "b")),
        ("b2".into(), of(2, "b")),
        ("e1".into(), Origin::Edge),
        ("e2".into(), Origin::Edge),
    ]);
    let error = Severity::Error;
    files.on_board = vec![
        violation("clearance", error, &["a", "b"], 5.0),
        violation("silk_edge_clearance", error, &["edge", "a"], 5.0),
        violation("shorting", error, &["tear"], 5.0),
    ];
    files.on_panel = vec![
        violation("clearance", error, &["b1", "a1"], 5.0),
        violation("clearance", error, &["a2", "b2"], 27.0),
        violation("silk_edge_clearance", error, &["e1", "a1"], 5.0),
        violation("silk_edge_clearance", error, &["e2", "a1"], 5.0),
        violation("text", Severity::Warning, &["a1"], 5.0),
        violation("text", Severity::Warning, &["a2"], 27.0),
    ];
    let row = wishes(1, 2, Cut::Tabs, Rails::Frame);
    let is_old = |answer: &Value| answer["notes"].to_string().contains("is old");
    let (answer, is_good) = asked(&files, row, TabSides::Auto).unwrap();
    assert!(is_good && answer["written"] == true, "{answer}");
    assert!(!is_old(&answer), "{answer}");
    let new = answer["drc"]["new"].as_array().unwrap();
    assert_eq!(new.len(), 1);
    assert_eq!(new[0]["copies"], json!(["B1", "B2"]));
    assert_eq!(files.written.load(Ordering::Relaxed), 1);
    // Two copies too close, and the same rule twice where the board has it once.
    files.on_panel = vec![
        violation("clearance", error, &["a1", "b2"], 5.0),
        violation("clearance", error, &["a1", "b1"], 5.0),
        violation("clearance", error, &["a1", "b1"], 5.0),
    ];
    let (answer, is_good) = asked(&files, row, TabSides::Auto).unwrap();
    assert!(!is_good && answer["written"] == false, "{answer}");
    assert_eq!(answer["drc"]["errors"], 2);
    assert!(answer["why"].is_string());
    assert_eq!(files.written.load(Ordering::Relaxed), 1);
    // KiCad names other ends of the same missing connection each time.
    files.origins = ["n1", "n2", "n3"].map(|id| (id.into(), of(1, id))).into();
    files.on_board = vec![violation("unconnected_items", error, &["n1", "n2"], 1.0)];
    files.on_panel = vec![violation("unconnected_items", error, &["n3", "n1"], 2.0)];
    let (answer, _) = asked(&files, row, TabSides::Auto).unwrap();
    assert_eq!(answer["drc"]["errors"], 0, "{answer}");
    assert!(is_old(&answer), "{answer}");
    files
        .on_panel
        .push(violation("unconnected_items", error, &["n2", "n3"], 3.0));
    let (answer, _) = asked(&files, row, TabSides::Auto).unwrap();
    assert_eq!(answer["drc"]["errors"], 1, "{answer}");
    files.on_board = vec![violation("invalid_outline", error, &[], 0.0)];
    let refused = asked(&files, row, TabSides::Auto).unwrap_err();
    assert!(refused.to_string().contains("not closed"), "{refused}");
}
