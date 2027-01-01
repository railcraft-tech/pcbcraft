//! What an answer says about nets that stay open.

use pcbcraft_domain::geometry::ClearanceRules;
use serde_json::{json, Value};

use super::super::check::tests::rules;
use super::super::check::Candidate;
use super::super::draft::tests::at;
use super::super::draft::Draft;
use super::super::dump::point_from_json;
use super::tests::{push, route, Table, NO_HURRY};
use super::RouteOptions;

/// Only on the front.
fn flat() -> RouteOptions {
    RouteOptions {
        layers: vec!["F.Cu".into()],
        no_vias: true,
        ..RouteOptions::default()
    }
}

/// SDA has to go through a gap of 1.15 mm in which a via of VCC stands, with a
/// track on the back to the pad of its net.
fn gap_with_via(via: [f64; 2]) -> Draft {
    let mut draft = Table::new(&["F.Cu", "B.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .pad("R3", "VCC", 3.0, 3.0)
        .track("GND", "F.Cu", (0.0, -4.3), (0.0, -0.7))
        .locked()
        .track("GND", "F.Cu", (0.0, 0.7), (0.0, 4.3))
        .locked()
        .draft();
    let [x, y] = via;
    for place in [at(x, y), at(3.0, 3.0)] {
        let via = Candidate::Via {
            at: place,
            diameter: None,
            drill: None,
        };
        draft.add("VCC", &via, true).unwrap();
    }
    let track = Candidate::Track {
        points: vec![at(x, y), at(3.0, 3.0)],
        layer: "B.Cu".into(),
        width: None,
    };
    draft.add("VCC", &track, true).unwrap();
    draft
}

#[test]
fn a_via_in_the_way_has_a_place_where_it_is_not() {
    let mut draft = gap_with_via([0.0, 0.0]);
    let answer = route(&mut draft, "SDA", &flat());
    let missing = &answer["missing"][0];
    assert_eq!(missing["movable"], true, "{answer}");
    let violation = &missing["violations"][0];
    assert_eq!(
        (&violation["net"], &violation["draft"]),
        (&json!("VCC"), &json!(1))
    );
    let to = &violation["moveTo"];
    let place = point_from_json(&to["at"]).expect("there is room beside the gap");
    assert!(to["distanceMm"].as_f64().unwrap() >= violation["missingMm"].as_f64().unwrap());
    // With the via there the way is open.
    let mut moved = gap_with_via([place.x, place.y]);
    assert_eq!(moved.summary(None).unwrap()["violations"], json!([]));
    assert_eq!(route(&mut moved, "SDA", &flat())["ok"], true);
}

#[test]
fn what_is_in_the_way_has_its_id_and_how_much_is_missing() {
    let mut draft = Table::new(&["F.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .track("GND", "F.Cu", (0.0, -4.8), (0.0, 4.8))
        .draft();
    let answer = route(&mut draft, "SDA", &flat());
    let violation = &answer["missing"][0]["violations"][0];
    // It is what `unroute` takes.
    assert_eq!(violation["id"], "item3", "{answer}");
    // The track would have to go out of the other one too, not only 0.2 mm away.
    assert_eq!(violation["gapMm"], 0.0);
    assert!(violation["missingMm"].as_f64().unwrap() > 0.4, "{answer}");
    assert_eq!(violation["moveTo"], Value::Null);
}

#[test]
fn without_a_reason_the_answer_says_why_there_is_none() {
    let pads = || {
        Table::new(&["F.Cu"])
            .pad("R1", "SDA", -5.0, 0.0)
            .pad("R2", "SDA", 5.0, 0.0)
            .pad("R3", "SCL", -5.0, 3.0)
            .pad("R4", "SCL", 5.0, 3.0)
    };
    let fence = || {
        let fence = pads().track("GND", "F.Cu", (0.0, -4.8), (0.0, 4.8));
        fence.locked().draft()
    };
    let told = |answer: &Value| -> Vec<(bool, bool)> {
        let open = answer["open"].as_array().unwrap().iter();
        open.map(|own| {
            let missing = &own["missing"][0];
            (missing["violations"].is_array(), missing["why"].is_string())
        })
        .collect()
    };
    // The search itself leaves a tenth of the time.
    let looks = std::sync::atomic::AtomicU32::new(0);
    let left = || match looks.fetch_add(1, std::sync::atomic::Ordering::Relaxed) {
        0..3 => 1.0,
        _ => 0.05,
    };
    let answer = fence().autoroute(&[], &push(), &left).unwrap();
    assert_eq!(answer["outOfTime"], true, "{answer}");
    assert_eq!(told(&answer), [(true, false), (true, false)], "{answer}");
    let answer = fence().autoroute(&[], &push(), &|| 0.0).unwrap();
    assert_eq!(told(&answer), [(false, true), (false, true)], "{answer}");
    // No way leads from a pad on the front to a layer that it is not on.
    let back = RouteOptions {
        layers: vec!["B.Cu".into()],
        ..flat()
    };
    let answer = route(&mut small_board().draft(), "SDA", &back);
    let why = answer["missing"][0]["why"].as_str();
    assert!(why.unwrap().starts_with("no way"), "{answer}");
}

/// Two nets that a locked track keeps open, on a board with four vias, two of
/// them in pads, and with tracks of 0.15 mm.
fn small_board() -> Table {
    Table::new(&["F.Cu", "B.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .track("GND", "F.Cu", (0.0, -4.8), (0.0, 4.8))
        .locked()
        .pad("R3", "VCC", -8.0, 3.0)
        .pad("R4", "VCC", -8.0, -3.0)
        .via("VCC", (-8.0, 3.0), (0.4, 0.2))
        .via("VCC", (-8.0, -3.0), (0.4, 0.2))
        .via("VCC", (-7.0, 3.0), (0.4, 0.2))
        .via("VCC", (-7.0, -3.0), (0.4, 0.2))
        .wide_track("VCC", "F.Cu", 0.15, (-7.0, 3.0), (-7.0, -3.0))
}

fn hints(board: Table, rules: ClearanceRules, options: &RouteOptions) -> Vec<String> {
    let answer = board.with(rules).route("SDA", options, NO_HURRY).unwrap();
    assert_eq!(answer["ok"], false, "{answer}");
    let hints = answer["hints"].as_array().into_iter().flatten();
    hints.map(|own| own.as_str().unwrap().to_string()).collect()
}

#[test]
fn an_open_net_comes_with_what_the_board_does_and_the_run_did_not() {
    let small = || ClearanceRules {
        min_via_diameter: 0.4,
        ..rules()
    };
    let front = RouteOptions {
        layers: vec!["F.Cu".into()],
        ..RouteOptions::default()
    };
    let told = hints(small_board(), small(), &front);
    assert_eq!(told.len(), 3, "{told:?}");
    assert!(told[0].starts_with("2 of the 4 vias of the board are in solder pads"));
    assert!(told[1].contains("0.6/0.3 mm") && told[1].contains("0.4/0.2 mm"));
    assert!(told[2].contains("tracks of 0.25 mm") && told[2].contains("0.15 mm"));
    // What the rules of the board would refuse is no help.
    assert_eq!(hints(small_board(), rules(), &front).len(), 2);
    // Neither is what the run was allowed to do.
    let same = RouteOptions {
        via_in_pad: true,
        width: Some(0.15),
        diameter: Some(0.4),
        drill: Some(0.2),
        ..front
    };
    assert_eq!(hints(small_board(), small(), &same), [""; 0]);
}
