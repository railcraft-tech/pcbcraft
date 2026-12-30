use std::path::PathBuf;
use std::sync::Arc;

use pcbcraft_domain::footprint::{Footprint, Pad, PadKind, Placed};
use pcbcraft_domain::geometry::{
    rectangle, BarePlate, BoardGeometry, FootprintName, Point, Shape, Source, TrackLayout,
};
use pcbcraft_domain::solid::Solid;

use super::super::validator::Line;
use super::*;
use crate::ports::{PartModel, PartModels, SolidSource, TestStatus};

/// Boards by their project, without files.
#[derive(Default)]
struct Boards(BTreeMap<PathBuf, (Vec<Footprint>, BoardGeometry)>);

impl Boards {
    /// A board of 60 by 60 mm whose first corner is at `corner`.
    fn with(mut self, project: &str, corner: f64, parts: Vec<Footprint>) -> Self {
        let middle = Point::new(corner + 30.0, corner + 30.0);
        let geometry = BoardGeometry {
            footprints: parts.iter().map(named).collect(),
            shapes: vec![edge(middle)],
            ..BoardGeometry::default()
        };
        self.0.insert(project.into(), (parts, geometry));
        self
    }
}

impl BoardSource for Boards {
    fn load(&self, project: &Path) -> Result<Arc<BoardGeometry>> {
        let found = self.0.get(project).context("no board")?;
        Ok(Arc::new(found.1.clone()))
    }

    fn tracks(&self, _: &Path) -> Result<Arc<TrackLayout>> {
        bail!("nobody asks for tracks")
    }

    fn footprints(&self, project: &Path) -> Result<Arc<Vec<Footprint>>> {
        let found = self.0.get(project).context("no board")?;
        Ok(Arc::new(found.0.clone()))
    }
}

/// Every part whose name begins with `U` is a block of 4 by 4 by 3 mm.
impl SolidSource for Boards {
    fn models(&self, project: &Path, wanted: &dyn Fn(&str) -> bool) -> Result<Vec<PartModels>> {
        let parts = self.footprints(project)?;
        let parts = parts.iter().enumerate();
        let found = parts.filter(|(_, part)| wanted(&part.reference));
        let found = found.map(|(footprint, part)| {
            let corners = [(-2.0, -2.0), (2.0, -2.0), (2.0, 2.0), (-2.0, 2.0)];
            let solid = Solid::prism(&corners.map(|(x, y)| Point::new(x, y)), 0.0, 3.0);
            let model = PartModel {
                file: "block.step".into(),
                solid: Ok(Arc::new(solid)),
            };
            PartModels {
                footprint,
                models: Vec::from_iter(part.reference.starts_with('U').then_some(model)),
            }
        });
        Ok(found.collect())
    }

    fn file(&self, _: &Path) -> Result<Arc<Solid>> {
        bail!("nobody asks for a case")
    }

    fn board(&self, plate: &BarePlate) -> Result<Arc<Solid>> {
        let corner = |x, y| Point::new(x, y);
        let found = (0..1000)
            .map(f64::from)
            .find(|at| plate.has(corner(at + 1.0, at + 1.0)));
        let [from, to] = [0.0, 60.0].map(|by| found.unwrap_or_default() + by);
        let corners = [
            corner(from, from),
            corner(to, from),
            corner(to, to),
            corner(from, to),
        ];
        Ok(Arc::new(Solid::prism(&corners, -plate.thickness_mm, 0.0)))
    }
}

fn named(part: &Footprint) -> FootprintName {
    let mut own = FootprintName::named(&part.reference, &part.id);
    own.at = part.place.at;
    own.rotation = part.place.turn;
    own.back = part.place.on_back;
    own
}

fn edge(middle: Point) -> Shape {
    let mut edge = super::super::emc::test_support::track("", "Edge.Cuts", middle, 1.0, 1.0);
    edge.source = Source::Edge;
    edge.net = None;
    edge.inset = true;
    edge.occupied = rectangle(middle, 60.0, 60.0);
    edge
}

fn part(reference: &str, id: &str, at: (f64, f64), on_back: bool, pads: Vec<Pad>) -> Footprint {
    Footprint {
        reference: reference.into(),
        id: id.into(),
        place: Placed {
            at: Point::new(at.0, at.1),
            // A row on the back that is turned by half goes down like one on the front.
            turn: if on_back { 180.0 } else { 0.0 },
            on_back,
        },
        is_in_bom: true,
        pads,
        ..Footprint::default()
    }
}

/// A row of pins that goes down from `at`.
fn row(reference: &str, at: (f64, f64), on_back: bool, nets: &[&str]) -> Footprint {
    let pads = nets.iter().enumerate().map(|(index, net)| {
        let y = index as f64 * 2.54;
        pad(&(index + 1).to_string(), (0.0, y), 1.0, net)
    });
    part(
        reference,
        "Connector_PinHeader_2.54mm:PinHeader",
        at,
        on_back,
        pads.collect(),
    )
}

fn hole(reference: &str, at: (f64, f64)) -> Footprint {
    let mut hole = pad("", (0.0, 0.0), 3.2, "");
    hole.kind = PadKind::Hole;
    hole.net = None;
    part(
        reference,
        "MountingHole:MountingHole_3.2mm_M3",
        at,
        false,
        vec![hole],
    )
}

fn pad(number: &str, at: (f64, f64), drill: f64, net: &str) -> Pad {
    Pad {
        number: number.into(),
        kind: PadKind::Through,
        shape: "circle".into(),
        at: Point::new(at.0, at.1),
        turn: 0.0,
        size: (drill + 0.7, drill + 0.7),
        offset: Point::new(0.0, 0.0),
        drill: Some((drill, drill)),
        corner: 0.0,
        layers: vec!["*.Cu".into()],
        parts: Vec::new(),
        net: Some(net.into()).filter(|net: &String| !net.is_empty()),
        pin_name: None,
        pin_type: None,
        usage: None,
    }
}

/// The lines of the test, or what is wrong in its file.
fn tried(boards: &Boards, spec: Value) -> Result<Vec<Line>, Vec<String>> {
    let compiled = jsonschema::validator_for(&BoardStack.schema()).unwrap();
    assert!(compiled.is_valid(&spec), "{spec}");
    let spec: Spec = serde_json::from_value(spec).unwrap();
    let (own, joints) = joints(&spec, boards).unwrap()?;
    let lines = joints
        .iter()
        .flat_map(|joint| lines::of(&own, &spec.ignore, joint, boards).unwrap());
    Ok(lines.collect())
}

/// Two boards in the same frame but for 100 mm, the other one over the front of
/// this one.
fn pair(own: Vec<Footprint>, other: Vec<Footprint>) -> Boards {
    let moved = other.into_iter().map(|mut part| {
        part.place.at = Point::new(part.place.at.x + 100.0, part.place.at.y + 100.0);
        part
    });
    let boards = Boards::default().with("own.kicad_pro", 0.0, own);
    boards.with("io.kicad_pro", 100.0, moved.collect())
}

fn told(boards: &Boards, more: Value) -> Vec<Line> {
    tried(boards, spec(more)).unwrap()
}

/// `more` is what the file says about the other board besides its project.
fn spec(more: Value) -> Value {
    let mut board = json!({ "project": "io.kicad_pro" });
    let keys = more.as_object().unwrap().clone();
    board.as_object_mut().unwrap().extend(keys);
    json!({ "project": "own.kicad_pro", "boards": [board] })
}

const NETS: [&str; 5] = ["GND", "+5V", "SDA", "SCL", "INT"];

#[test]
fn two_boards_that_fit_pass_and_say_how_they_lie() {
    let boards = pair(
        vec![row("J1", (10.0, 10.0), false, &NETS)],
        vec![row(
            "J1",
            (10.0, 10.0),
            true,
            &["GND", "+5V", "SDA", "", "I2C_INT"],
        )],
    );
    let lines = told(&boards, json!({}));
    let names: Vec<&str> = lines.iter().map(|line| line.name.as_str()).collect();
    assert_eq!(names, ["io pins", "io position", "io ground"]);
    assert!(lines.iter().all(|line| line.status == TestStatus::Passed));
    assert_eq!(
        lines[0].notes,
        [
            "5 pins meet one of io",
            "connected only on this board: SCL (J1.4)"
        ]
    );
    assert_eq!(lines[1].notes, ["io is moved by x -100.00, y -100.00 mm"]);
    assert_eq!(
        lines[2].notes,
        ["1 pin is ground on both boards; INT (J1.5) is the farthest signal, 10.16 mm away"]
    );
}

#[test]
fn a_connector_that_is_turned_says_so_before_its_nets() {
    // The second connector says how the boards lie.
    let turned: Vec<&str> = NETS.iter().rev().copied().collect();
    let boards = pair(
        vec![
            row("J1", (10.0, 10.0), false, &NETS),
            row("J2", (30.0, 17.0), false, &["A1", "A2", "A3"]),
            row("J3", (40.0, 31.0), false, &["B1", "B2", "B3"]),
        ],
        vec![
            row("J1", (10.0, 10.0), true, &turned),
            row("J2", (30.0, 17.0), true, &["A1", "A2", "A3"]),
            row("J3", (40.0, 31.0), true, &["B1", "B2", "LED"]),
        ],
    );
    let line = told(&boards, json!({})).remove(0);
    assert_eq!(line.status, TestStatus::Failed);
    assert_eq!(
        line.printed()[1..],
        [
            "GND (J1.1) meets INT (J1.1 of io), and this board has that at INT (J1.5)",
            "+5V (J1.2) meets SCL (J1.2 of io), and this board has that at SCL (J1.4)",
            "SCL (J1.4) meets +5V (J1.4 of io), which has SCL at J1.2",
            "INT (J1.5) meets GND (J1.5 of io), which has INT at J1.1",
            "warning: B3 (J3.3) meets LED (J3.3 of io). Put it in nets when they belong together"
        ]
    );
    let first = &line.details[0];
    assert_eq!(first.reference.as_deref(), Some("J1"));
    assert_eq!(first.pad.as_deref(), Some("1"));
    assert_eq!(first.other_net.as_deref(), Some("INT"));
    assert_eq!(first.at, Some([10.0, 10.0]));
    // With the numbers the other way round as well, the nets are right.
    let mut parts = boards.0;
    let other = &mut parts.get_mut(Path::new("io.kicad_pro")).unwrap().0;
    for (index, pad) in other[0].pads.iter_mut().enumerate() {
        pad.net = Some(NETS[index].into());
        pad.number = (5 - index).to_string();
    }
    let known = json!({ "nets": { "B3": "LED" } });
    let line = told(&Boards(parts), known).remove(0);
    assert_eq!(line.status, TestStatus::Passed);
    assert_eq!(
        line.notes[1],
        "J1 is turned by 180°: pin 1 meets pin 5, and the nets are right"
    );
}

#[test]
fn what_only_the_author_knows_is_asked() {
    let two_rows = |on_back| {
        let mut part = row(
            "J1",
            (10.0, 10.0),
            on_back,
            &["GND", "+5V", "SDA", "SCL", "INT", "RST"],
        );
        for (index, pad) in part.pads.iter_mut().enumerate() {
            pad.at = Point::new((index % 2) as f64 * 2.54, (index / 2) as f64 * 2.54);
        }
        part
    };
    let boards = pair(vec![two_rows(false)], vec![two_rows(false)]);
    let wrong = tried(&boards, spec(json!({}))).unwrap_err();
    assert_eq!(wrong.len(), 1);
    assert!(
        wrong[0].starts_with(
            "boards: io: J1 on the front of this board and on the front of the other one"
        ),
        "{wrong:?}"
    );
    // Whoever answers that the pins go through gets a board that is right.
    let through = told(&boards, json!({ "faces": ["front", "back"] }));
    assert_eq!(through[0].status, TestStatus::Passed);
    let faced = told(&boards, json!({ "faces": ["front", "front"] }));
    assert_eq!(
        faced[0].details[0].text,
        "J1 is mirrored: pin 1 meets pin 2"
    );
    assert_eq!(
        faced[0].texts()[1],
        "GND (J1.1) meets +5V (J1.2 of io): a supply on a ground"
    );

    let wrong = |boards: &Boards, more| tried(boards, spec(more)).unwrap_err();
    assert_eq!(
        wrong(
            &boards,
            json!({ "connectors": { "J1": "J3" }, "ignore": ["U7"] })
        ),
        [
            "boards: io: ignore: no part 'U7'; known: 'J1'",
            "boards: io: connectors: no part 'J3'; known: 'J1'"
        ]
    );
    let known = json!({ "faces": ["front", "back"], "nets": { "SDA": "SDO" } });
    assert!(wrong(&boards, known)[0].starts_with("boards: io: nets: no net 'SDO'"));
    let other = pair(
        vec![row("J1", (10.0, 10.0), false, &NETS)],
        vec![row("J4", (10.0, 10.0), true, &NETS)],
    );
    assert!(wrong(&other, json!({}))[0].starts_with("boards: io: say in connectors which ones"));
    let named = told(&other, json!({ "connectors": { "J1": "J4" } }));
    assert_eq!(named[0].status, TestStatus::Passed);
}

#[test]
fn connectors_and_holes_that_are_beside_their_place_fail() {
    let own = vec![
        row("J1", (10.0, 10.0), false, &NETS),
        row("J2", (30.0, 17.0), false, &NETS),
        row("J3", (45.0, 22.0), false, &NETS),
        hole("H1", (5.0, 5.0)),
        hole("H2", (50.0, 50.0)),
        hole("H3", (5.0, 50.0)),
    ];
    let other = vec![
        row("J1", (10.0, 10.0), true, &NETS),
        row("J2", (30.0, 17.0), true, &NETS),
        row("J3", (45.0, 22.6), true, &NETS),
        hole("H7", (5.0, 5.0)),
        hole("H8", (50.0, 51.0)),
    ];
    let line = told(&pair(own, other), json!({})).remove(1);
    assert_eq!(line.status, TestStatus::Failed);
    assert_eq!(
        line.texts(),
        [
            "J3 of io is 0.60 mm beside J3: x 0.00, y 0.60 mm. When it is not plugged in there, \
             name those that are in connectors",
            "the hole H8 of io is 1.00 mm beside H2, when the connectors are plugged"
        ]
    );
    assert_eq!(line.details[0].value, Some(0.6));
    assert_eq!(
        line.notes[1],
        "a screw through H3 of this board meets io, which has no hole there"
    );
}

#[test]
fn boards_that_stand_on_each_other_have_no_holes_to_compare() {
    let mut lying = row("J1", (10.0, 10.0), true, &NETS);
    lying.id += "_Horizontal";
    let own = vec![
        row("J1", (10.0, 10.0), false, &NETS),
        hole("H1", (40.0, 40.0)),
    ];
    let boards = pair(own, vec![lying, hole("H1", (40.0, 41.0))]);
    let line = told(&boards, json!({})).remove(1);
    assert_eq!(line.status, TestStatus::Passed);
    assert!(line.notes[1].contains("because J1 takes its pins along the board"));
    // A standoff is between two boards that lie on each other.
    let line = told(&boards, json!({ "standoffMm": 9 })).remove(1);
    assert_eq!(line.status, TestStatus::Failed);
}

#[test]
fn a_module_is_a_list_of_the_names_of_its_pins() {
    let own = |nets: &[&str]| {
        let parts = vec![row("J1", (10.0, 10.0), false, nets)];
        Boards::default().with("own.kicad_pro", 0.0, parts)
    };
    let boards = own(&["+3V3", "GND", "LED", "KEY", "BUZZER"]);
    let module = |pins: Value| json!({ "project": "own.kicad_pro", "boards": [{ "name": "mcu", "pins": pins }] });
    let pins = json!({ "J1": ["3V3(OUT)", "GND", "GP1", null, "GP2"] });
    let lines = tried(&boards, module(pins)).unwrap();
    let names: Vec<&str> = lines.iter().map(|line| line.name.as_str()).collect();
    assert_eq!(names, ["mcu pins", "mcu ground"]);
    assert!(lines.iter().all(|line| line.status == TestStatus::Passed));
    assert_eq!(
        lines[0].notes[1],
        "connected only on this board: KEY (J1.4)"
    );

    let pins = json!({ "J1": { "2": "3V3(OUT)", "3": "GND", "1": "VIN", "4": "GP3" } });
    let lines = tried(&boards, module(pins)).unwrap();
    assert_eq!(
        lines[0].texts(),
        [
            "GND (J1.2) meets 3V3(OUT) of mcu: a supply on a ground",
            "LED (J1.3) meets GND of mcu: a supply or a ground on a signal. Put it in nets when \
             that is right"
        ]
    );
    assert_eq!(
        lines[1].texts(),
        ["1 signal goes over, and no pin is ground on both boards"]
    );

    let wrong = |pins| tried(&boards, module(pins)).unwrap_err();
    assert_eq!(
        wrong(json!({ "J1": ["", "", "", "", "", "GND"] })),
        ["boards: mcu: pins: J1 has 5 pads, and there are 6 names"]
    );
    assert_eq!(
        wrong(json!({ "J1": { "6": "GND" }, "J9": [] })),
        [
            "boards: mcu: pins: no pad of J1 '6'; known: '1', '2', '3', '4', '5'",
            "boards: mcu: pins: no part 'J9'; known: 'J1'"
        ]
    );
    let nothing = json!({ "project": "own.kicad_pro", "boards": [{}] });
    assert!(tried(&boards, nothing).unwrap_err()[0].contains("either project or pins"));
}

#[test]
fn a_fast_pair_and_a_socket_want_their_ground_close() {
    let nets = ["GND", "SDA", "/USB_DP", "/USB_DM", "SPI_CLK", "LED"];
    let socket = |at| {
        let pads = vec![
            pad("1", (0.0, 0.0), 1.0, "/USB_DP"),
            pad("2", (2.0, 0.0), 1.0, "GND"),
        ];
        part("J5", "Connector_USB:USB_C", at, false, pads)
    };
    let boards = |at| {
        pair(
            vec![row("J1", (10.0, 10.0), false, &nets)],
            vec![row("J1", (10.0, 10.0), true, &nets), socket(at)],
        )
    };
    let line = told(&boards((27.0, 10.0)), json!({})).remove(2);
    assert_eq!(line.status, TestStatus::Warning);
    assert_eq!(line.details.len(), 2);
    assert_eq!(
        line.details[0].text,
        "/USB_DM (J1.4) is 7.62 mm from the nearest pin that is ground on both boards, J1.1; for \
         a fast pair it should be 5.5 mm at most"
    );
    assert!(line.details[1].text.starts_with(
        "the signals of J5 on io go over, and J1.1, the nearest pin that is ground on both \
         boards, is 17.00 mm away"
    ));
    assert_eq!(told(&boards((20.0, 10.0)), json!({}))[2].details.len(), 1);
}

#[test]
fn a_board_without_a_ground_of_its_own_is_not_told_to_have_one() {
    let boards = |ground: &str| {
        let mut own = row("J1", (10.0, 10.0), false, &["", "KEY", "LED"]);
        own.pads.push(pad("X", (30.0, 0.0), 1.0, "GND"));
        let nets = ["", "KEY", "LED"];
        let mut other = row("J1", (10.0, 10.0), true, &nets);
        other.pads.push(pad("Y", (40.0, 0.0), 1.0, ground));
        pair(vec![own], vec![other])
    };
    let asked = json!({ "connectors": ["J1"] });
    let line = told(&boards("GND"), asked.clone()).remove(2);
    assert_eq!(
        line.texts(),
        ["2 signals go over, and no pin is ground on both boards"]
    );
    let line = told(&boards("COMMON"), asked).remove(2);
    assert_eq!(line.status, TestStatus::Passed);
    // The switch board of this pair calls its ground after a pin.
    let boards = pair(
        vec![row("J1", (10.0, 10.0), false, &["LEFT", "GND", "RIGHT"])],
        vec![row(
            "J1",
            (10.0, 10.0),
            true,
            &["Net-(S1-A)", "Net-(S1-B)", "Net-(S1-C)"],
        )],
    );
    let lines = told(&boards, json!({}));
    assert!(lines.iter().all(|line| line.status == TestStatus::Passed));
    assert!(lines[0].notes[1].starts_with("not judged, because a net has no name: LEFT (J1.1)"));
}

#[test]
fn parts_between_the_boards_need_room_on_whatever_side_they_are() {
    let block = |name: &str, on_back| {
        let pads = vec![
            pad("1", (0.0, 0.0), 0.3, "A"),
            pad("2", (1.0, 0.0), 0.3, "B"),
        ];
        part(name, "own:Block", (30.0, 30.0), on_back, pads)
    };
    // The other board is on the front of this one and then on its back, face up and
    // face down. Its own block is always on the side that is inside.
    for (own_back, other_back) in [(false, true), (false, false), (true, true), (true, false)] {
        let is_turned_over = own_back == other_back;
        let mut other = [
            row("J1", (10.0, 10.0), other_back, &NETS),
            block("U2", other_back),
        ];
        if is_turned_over {
            // As it lies on this board: x stays, and y is the other way round.
            for part in &mut other {
                part.place.at.y = 60.0 - part.place.at.y;
                part.place.turn = 180.0 - part.place.turn;
            }
        }
        let boards = pair(
            vec![
                row("J1", (10.0, 10.0), own_back, &NETS),
                block("U1", own_back),
            ],
            other.to_vec(),
        );
        let faces = [own_back, other_back].map(|back| if back { "back" } else { "front" });
        let at = |standoff: f64, more: Value| {
            let mut own = json!({ "faces": faces, "standoffMm": standoff });
            own.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            let line = told(&boards, own).pop().unwrap();
            assert_eq!(line.name, "io clearance");
            line
        };
        assert_eq!(at(6.2, json!({})).status, TestStatus::Passed, "{faces:?}");
        let close = at(6.2, json!({ "clearanceMm": 0.5 }));
        assert_eq!(
            close.texts(),
            ["U1 is 0.20 mm from U2 of io, less than 0.50 mm"]
        );
        let texts = at(5.0, json!({}));
        assert_eq!(
            texts.texts(),
            ["U1 goes 1.00 mm into U2 of io"],
            "{faces:?}"
        );
        assert_eq!(texts.details[0].other_ref.as_deref(), Some("U2"));
        assert!(at(5.0, json!({ "ignore": ["U2"] })).details.is_empty());
        // Both reach into the board on the other side now.
        assert_eq!(at(2.5, json!({})).details.len(), 3, "{faces:?}");
    }
}

#[test]
fn every_board_of_a_stack_has_its_own_lines() {
    let other = |name: &str| vec![row(name, (10.0, 10.0), true, &NETS)];
    let boards = Boards::default()
        .with(
            "own.kicad_pro",
            0.0,
            vec![row("J1", (10.0, 10.0), false, &NETS)],
        )
        .with("io.kicad_pro", 0.0, other("J1"));
    let board = json!({ "project": "io.kicad_pro" });
    let spec = json!({ "project": "own.kicad_pro", "boards": [board, board] });
    let lines = tried(&boards, spec).unwrap();
    let names: Vec<&str> = lines.iter().map(|line| line.name.as_str()).collect();
    assert_eq!(names[2..4], ["io ground", "io 2 pins"]);
}
