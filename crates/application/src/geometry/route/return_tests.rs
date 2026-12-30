//! Vias of ground beside those of signals.

use pcbcraft_domain::geometry::{distance, rectangle, Point, Source};
use serde_json::json;

use super::super::check::tests::shape;
use super::super::draft::tests::at;
use super::super::draft::Draft;
use super::super::returns::{ground_points, lonely, BesideOptions, Planes};
use super::tests::{assert_sound, push, route, Table, NO_HURRY};
use super::RouteOptions;

const FOUR: [&str; 4] = ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"];

/// Ground on the second layer, as KiCad filled it, and a supply on the third.
fn planes(table: Table) -> Draft {
    let ground = shape(
        Source::Zone,
        "In1.Cu",
        Some("GND"),
        rectangle(at(0.0, 0.0), 19.0, 9.0),
    );
    let supply = shape(
        Source::Zone,
        "In2.Cu",
        Some("VCC"),
        rectangle(at(0.0, 0.0), 19.0, 9.0),
    );
    table.with_shapes([ground, supply]).draft()
}

/// SDA has to go below a wall on the front.
fn walled() -> Table {
    Table::new(&FOUR)
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .track("VCC", "F.Cu", (0.0, -4.8), (0.0, 4.8))
        .locked()
}

fn with_ground() -> RouteOptions {
    RouteOptions {
        layers: vec!["F.Cu".into(), "B.Cu".into()],
        return_vias: Some(1.0),
        ..RouteOptions::default()
    }
}

fn vias(draft: &Draft, net: &str) -> Vec<Point> {
    draft.vias_since(0, net)
}

fn all_have_ground(draft: &Draft) -> bool {
    let board = draft.board();
    let changes = Planes::of(board).changes(board);
    !changes.is_empty() && lonely(changes, &ground_points(board), 1.0).is_empty()
}

#[test]
fn a_signal_takes_its_ground_along_to_another_plane() {
    let mut draft = planes(walled());
    let usual = RouteOptions {
        return_vias: None,
        ..with_ground()
    };
    assert_eq!(route(&mut draft, "SDA", &usual)["vias"], 2);
    assert!(!all_have_ground(&draft));
    let named = draft.summary(None).unwrap()["viasWithoutGround"].clone();
    let nets: Vec<_> = named
        .as_array()
        .unwrap()
        .iter()
        .map(|own| &own["net"])
        .collect();
    assert_eq!(nets, ["SDA", "SDA"], "{named}");
    draft.undo();
    let answer = route(&mut draft, "SDA", &with_ground());
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["returnVias"]["vias"], 2, "{answer}");
    assert_eq!(answer["returnVias"]["missing"], json!([]));
    let summary = draft.summary(None).unwrap();
    assert_eq!(summary["viasWithoutGround"], json!([]));
    assert!(all_have_ground(&draft));
    assert_sound(&draft);
    // One step for all of it.
    draft.undo();
    assert!(draft.is_empty());
}

#[test]
fn a_via_goes_where_ground_fits_too() {
    // Around R1 there is room for one via, and none beside it.
    let pen = |table: Table| {
        let (left, right, low, high) = (-6.4, -3.0, -0.9, 0.9);
        table
            .track("VCC", "B.Cu", (left, low), (right, low))
            .locked()
            .track("VCC", "B.Cu", (left, high), (right, high))
            .locked()
            .track("VCC", "B.Cu", (left, low), (left, high))
            .locked()
    };
    let mut draft = planes(pen(walled()));
    let usual = RouteOptions {
        return_vias: None,
        ..with_ground()
    };
    assert_eq!(route(&mut draft, "SDA", &usual)["ok"], true);
    let first = |draft: &Draft| {
        let vias = vias(draft, "SDA").into_iter();
        vias.map(|via| via.x).min_by(f64::total_cmp).unwrap()
    };
    let near = first(&draft);
    draft.undo();
    let answer = route(&mut draft, "SDA", &with_ground());
    assert_eq!(answer["ok"], true, "{answer}");
    assert!(all_have_ground(&draft), "{answer}");
    assert!(first(&draft) >= near - 1e-9);
    assert_sound(&draft);
}

#[test]
fn between_layers_beside_one_plane_no_ground_is_needed() {
    // The third layer is for signals here, so ground is beside both.
    let ground = shape(
        Source::Zone,
        "In1.Cu",
        Some("GND"),
        rectangle(at(0.0, 0.0), 19.0, 9.0),
    );
    let mut draft = walled().with_shapes([ground]).draft();
    let options = RouteOptions {
        layers: vec!["F.Cu".into(), "In2.Cu".into()],
        ..with_ground()
    };
    let answer = route(&mut draft, "SDA", &options);
    assert_eq!((&answer["ok"], &answer["vias"]), (&json!(true), &json!(2)));
    assert_eq!(answer["returnVias"]["vias"], 0, "{answer}");
}

#[test]
fn signals_side_by_side_share_their_ground_and_nothing_takes_it_away() {
    let mut table = Table::new(&FOUR)
        .track("VCC", "F.Cu", (0.0, -4.8), (0.0, 4.8))
        .locked();
    let nets: Vec<String> = (0..5).map(|index| format!("D{index}")).collect();
    for (index, net) in nets.iter().enumerate() {
        let y = index as f64 * 1.2 - 2.4;
        table =
            table
                .pad(&format!("R{index}"), net, -6.0, y)
                .pad(&format!("U{index}"), net, 6.0, -y);
    }
    let mut draft = planes(table);
    let options = RouteOptions {
        push: true,
        ..with_ground()
    };
    let answer = draft.autoroute(&nets, &options, NO_HURRY).unwrap();
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["returnVias"]["missing"], json!([]), "{answer}");
    assert!(all_have_ground(&draft));
    assert!(vias(&draft, "GND").len() < vias(&draft, "D0").len() * 5);
    assert_sound(&draft);
    // More signals come, and push others away.
    let again = route(&mut draft, "D0", &push());
    assert_eq!(again["added"], false);
}

#[test]
fn vias_that_are_there_get_ground_as_far_as_it_fits() {
    let mut draft = planes(walled());
    route(
        &mut draft,
        "SDA",
        &RouteOptions {
            return_vias: None,
            ..with_ground()
        },
    );
    let mut tight = draft.clone();
    let answer = draft
        .stitch_beside(None, &BesideOptions::default())
        .unwrap();
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(
        (&answer["net"], &answer["missing"]),
        (&json!("GND"), &json!([]))
    );
    assert!(all_have_ground(&draft));
    let spots = vias(&draft, "SDA");
    for ground in vias(&draft, "GND") {
        let least = spots.iter().map(|at| distance(*at, ground));
        assert!(least.min_by(f64::total_cmp).unwrap() < 1.0);
    }
    draft.undo();
    assert_eq!(draft.items_json(), tight.items_json());
    // Nearer than the two vias may be to each other.
    let near = BesideOptions {
        radius: Some(0.5),
        ..BesideOptions::default()
    };
    let answer = tight.stitch_beside(Some(&["SDA".into()]), &near).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["added"]),
        (&json!(false), &json!(false))
    );
    assert_eq!(answer["missing"].as_array().unwrap().len(), 2, "{answer}");
    let supply = tight.stitch_beside(Some(&["VCC".into()]), &near);
    assert!(supply
        .unwrap_err()
        .to_string()
        .contains("beside those of signals"));
}
