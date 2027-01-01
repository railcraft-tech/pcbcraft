//! Places and routes in turns.

use pcbcraft_domain::geometry::{rectangle, Point, Shape, Source};
use serde_json::{json, Value};

use super::super::check::tests::shape;
use super::super::check::Candidate;
use super::super::draft::Draft;
use super::tests::{assert_sound, push, route, Table, NO_HURRY};
use super::ImproveOptions;

/// SDA from the left to the right through a gate of 2.4 mm, on a board with one
/// layer. A capacitor is in the middle of the gate, with 0.4 mm on each side of
/// it, where a track of 0.25 mm needs 0.45 mm.
fn gate(part: &str) -> Table {
    let wall = |y: f64| {
        let post = rectangle(Point::new(0.0, y), 1.0, 3.8);
        shape(Source::Keepout, "F.Cu", None, post)
    };
    Table::new(&["F.Cu"])
        .pad("U1", "SDA", -5.0, 0.0)
        .pad("U2", "SDA", 5.0, 0.0)
        .two_pads(part, ["VCC", "GND"], 0.0)
        .pad("U3", "VCC", 3.0, 3.0)
        .track("VCC", "F.Cu", (0.0, 0.5), (3.0, 3.0))
        .with_shapes([wall(3.1), wall(-3.1)])
}

fn options() -> ImproveOptions {
    ImproveOptions {
        within: 1.0,
        ..ImproveOptions::default()
    }
}

fn improve(draft: &mut Draft, options: &ImproveOptions) -> Value {
    draft.improve(options, NO_HURRY).unwrap()
}

#[test]
fn a_capacitor_makes_room_for_a_net() {
    let mut draft = gate("C1").draft();
    let answer = improve(&mut draft, &options());
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["before"]["missing"], 1);
    assert_eq!(answer["after"]["missing"], 0);
    assert_eq!(answer["steps"][0]["did"], "move");
    assert_eq!(answer["steps"][0]["ref"], "C1");
    assert_eq!(answer["parts"][0]["ref"], "C1");
    assert!(answer["parts"][0]["movedMm"].as_f64().unwrap() <= 1.0);
    assert_sound(&draft);
    // Its own connection came along.
    assert_eq!(draft.summary(None).unwrap()["opens"], json!([]));
    // The same start gives the same end.
    let mut again = gate("C1").draft();
    improve(&mut again, &options());
    assert_eq!(again.items_json(), draft.items_json());
    // One step takes all of it back.
    draft.undo();
    assert!(draft.is_empty());
}

#[test]
fn only_parts_that_may_move_do() {
    // A lamp stays unless somebody names it.
    let mut draft = gate("D1").draft();
    let answer = improve(&mut draft, &options());
    assert_eq!(answer["ok"], false);
    assert_eq!(answer["added"], false, "{answer}");
    assert_eq!(answer["open"], json!(["SDA"]));
    let named = ImproveOptions {
        parts: vec!["D*".into()],
        ..options()
    };
    assert_eq!(improve(&mut draft, &named)["ok"], true);

    let stays = ImproveOptions {
        stay: vec!["C1".into()],
        ..options()
    };
    assert_eq!(improve(&mut gate("C1").draft(), &stays)["ok"], false);
    let unknown = ImproveOptions {
        parts: vec!["Q7".into()],
        ..options()
    };
    assert!(gate("C1").draft().improve(&unknown, NO_HURRY).is_err());
}

#[test]
fn a_draft_that_breaks_a_rule_is_not_improved_enough() {
    let mut draft = Table::new(&["F.Cu"])
        .pad("U1", "SDA", 0.0, 0.0)
        .pad("U2", "VCC", 3.0, 0.0)
        .draft();
    let track = Candidate::Track {
        points: vec![Point::new(0.0, 0.0), Point::new(3.0, 0.0)],
        layer: "F.Cu".into(),
        width: None,
    };
    draft.add("SDA", &track, true).unwrap();
    let answer = improve(&mut draft, &options());
    assert_eq!(
        (&answer["ok"], &answer["open"]),
        (&json!(false), &json!([]))
    );
    let violation = &answer["violations"][0];
    assert_eq!(
        (&violation["ref"], &violation["change"]),
        (&json!("U2"), &json!(1))
    );
}

#[test]
fn nothing_is_done_without_an_open_net_or_time() {
    let mut whole = Table::new(&["F.Cu"]).pad("U1", "SDA", 0.0, 0.0).draft();
    let answer = improve(&mut whole, &options());
    assert_eq!((&answer["ok"], &answer["tried"]), (&json!(true), &json!(0)));
    let mut late = gate("C1").draft();
    let answer = late.improve(&options(), &|| 0.0).unwrap();
    assert_eq!(answer["outOfTime"], true);
    assert_eq!(answer["added"], false);
}

/// Posts above and below the middle, with so much room between them.
fn posts(room: f64) -> [Shape; 2] {
    [1.0, -1.0].map(|side| {
        let high = 5.0 - room / 2.0;
        let middle = Point::new(0.0, side * (room + high) / 2.0);
        shape(
            Source::Keepout,
            "F.Cu",
            None,
            rectangle(middle, 1.0, high - 0.01),
        )
    })
}

/// The nets that an answer has under a key.
fn nets(answer: &Value, key: &str) -> Vec<String> {
    let nets = answer[key].as_array().unwrap().iter();
    let nets = nets.map(|own| own["net"].as_str().unwrap().to_string());
    nets.collect()
}

/// VCC goes twice from one pad to the other, around the middle of the board. SDA
/// can go around both, but that is long: up and down between posts.
fn ring() -> Table {
    let corners = [(-3.5, 1.8), (3.5, 1.8), (3.5, -1.8), (-3.5, -1.8)];
    let sides = (0..4).map(|side| (corners[side], corners[(side + 1) % 4]));
    let table = Table::new(&["F.Cu"])
        .pad("U1", "SDA", -5.0, 0.0)
        .pad("U2", "SDA", 5.0, 0.0)
        .pad("U3", "VCC", -3.5, 1.8)
        .pad("U4", "VCC", 3.5, -1.8);
    let table = sides.fold(table, |table, (from, to)| {
        table.track("VCC", "F.Cu", from, to)
    });
    let posts = (0..18).map(|index| {
        let (column, side) = (index % 9, if index < 9 { 1.0 } else { -1.0 });
        let y = if column % 2 == 0 { 3.8 } else { 3.1 };
        let middle = Point::new(-3.2 + 0.8 * f64::from(column), side * y);
        shape(Source::Keepout, "F.Cu", None, rectangle(middle, 0.2, 2.2))
    });
    table.with_shapes(posts)
}

#[test]
fn a_second_way_of_another_net_stays_when_there_is_a_way_around_it() {
    let mut draft = ring().draft();
    let answer = improve(&mut draft, &options());
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["shorter"], json!([]), "{answer}");
    assert_eq!(answer["moved"], json!([]), "{answer}");
    // The router alone takes the short way, and says what it cost.
    let mut draft = ring().draft();
    let answer = route(&mut draft, "SDA", &push());
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(nets(&answer, "shorter"), ["VCC"], "{answer}");
}

#[test]
fn a_second_way_that_has_to_go_is_named() {
    // Room for two tracks, and VCC has both.
    let twice = Table::new(&["F.Cu"])
        .pad("U1", "SDA", -5.0, 0.0)
        .pad("U2", "SDA", 5.0, 0.0)
        .pad("U3", "VCC", -3.0, 0.3)
        .pad("U4", "VCC", 3.0, 0.3)
        .track("VCC", "F.Cu", (-3.0, 0.3), (3.0, 0.3))
        .track("VCC", "F.Cu", (-3.0, 0.3), (-2.4, -0.3))
        .track("VCC", "F.Cu", (-2.4, -0.3), (2.4, -0.3))
        .track("VCC", "F.Cu", (2.4, -0.3), (3.0, 0.3));
    let mut draft = twice.with_shapes(posts(1.0)).draft();
    let answer = improve(&mut draft, &options());
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["shorter"][0]["net"], "VCC", "{answer}");
    let long = answer["shorter"][0]["byMm"].as_f64().unwrap();
    assert!((6.4..6.6).contains(&long), "{answer}");
    // The other way is where it was: all new tracks are those of SDA.
    let items = json!(draft.items_json());
    let tracks = items.as_array().unwrap().iter();
    let mut tracks = tracks.filter(|item| item["kind"] == "track");
    assert!(tracks.all(|item| item["net"] == "SDA"), "{items}");
    assert_sound(&draft);
}

#[test]
fn a_wide_track_that_makes_room_is_as_wide_afterwards() {
    let table = Table::new(&["F.Cu"])
        .pad("U1", "SDA", -5.0, 0.0)
        .pad("U2", "SDA", 5.0, 0.0)
        .pad("U3", "VCC", -3.0, 1.0)
        .pad("U4", "VCC", 3.0, 1.0)
        .wide_track("VCC", "F.Cu", 0.5, (-3.0, 1.0), (-2.0, 0.0))
        .wide_track("VCC", "F.Cu", 0.5, (-2.0, 0.0), (2.0, 0.0))
        .wide_track("VCC", "F.Cu", 0.5, (2.0, 0.0), (3.0, 1.0));
    let mut draft = table.with_shapes(posts(1.2)).draft();
    let answer = improve(&mut draft, &options());
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["narrower"], json!([]), "{answer}");
    assert_sound(&draft);
}
