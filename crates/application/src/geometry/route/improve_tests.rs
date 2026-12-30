//! Places and routes in turns.

use pcbcraft_domain::geometry::{rectangle, Point, Source};
use serde_json::{json, Value};

use super::super::check::tests::shape;
use super::super::draft::Draft;
use super::tests::{assert_sound, Table, NO_HURRY};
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
fn nothing_is_done_without_an_open_net_or_time() {
    let mut whole = Table::new(&["F.Cu"]).pad("U1", "SDA", 0.0, 0.0).draft();
    let answer = improve(&mut whole, &options());
    assert_eq!((&answer["ok"], &answer["tried"]), (&json!(true), &json!(0)));
    let mut late = gate("C1").draft();
    let answer = late.improve(&options(), &|| 0.0).unwrap();
    assert_eq!(answer["outOfTime"], true);
    assert_eq!(answer["added"], false);
}
