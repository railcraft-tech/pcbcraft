//! Routing with the custom rules of a board.

use pcbcraft_domain::geometry::Quantity;
use serde_json::{json, Value};

use super::super::check::tests::rules;
use super::super::custom::tests::{least, no_tracks, no_vias, with};
use super::super::draft::Draft;
use super::tests::{assert_sound, push, route, Table, NO_HURRY};
use super::RouteOptions;

/// SDA with a fence of GND across the front, on a board with three layers.
fn fenced() -> Table {
    Table::new(&["F.Cu", "In1.Cu", "B.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .track("GND", "F.Cu", (0.0, -4.8), (0.0, 4.8))
        .locked()
}

fn layers(draft: &Draft) -> Vec<(String, f64)> {
    let items = draft.items_json();
    let tracks = items.iter();
    let tracks = tracks.filter(|own| own["kind"] == "track");
    let on = |own: &Value| {
        let layer = own["layer"].as_str().unwrap();
        (layer.to_string(), own["width"].as_f64().unwrap())
    };
    let mut found: Vec<_> = tracks.map(on).collect();
    found.sort_by(|one, other| one.partial_cmp(other).unwrap());
    found.dedup();
    found
}

#[test]
fn a_net_stays_off_the_layers_that_are_closed_for_it() {
    let closed = |layer: &str| {
        let name = format!("{layer} closed");
        no_tracks(&name, &format!("A.NetName == 'S*' && A.Layer == '{layer}'"))
    };
    // As wide as the rule for the layer wants it, not as the class has it.
    let wide = least(Quantity::TrackWidth, 0.4, "A.Layer == 'In1.Cu'");
    for (shut, open) in [("In1.Cu", ("B.Cu", 0.25)), ("B.Cu", ("In1.Cu", 0.4))] {
        let rules = with(rules(), vec![wide.clone(), closed(shut)]);
        let mut draft = fenced().with(rules);
        let answer = route(&mut draft, "SDA", &RouteOptions::default());
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(answer["forbidden"][0]["layers"], json!([shut]));
        let found = layers(&draft);
        assert!(found.contains(&(open.0.into(), open.1)), "{found:?}");
        assert!(found.iter().all(|own| own.0 != shut), "{found:?}");
        assert_sound(&draft);
    }
}

#[test]
fn a_net_that_may_have_no_vias_says_why_it_is_open() {
    let rules = with(rules(), vec![no_vias("no vias", "A.NetName == 'SDA'")]);
    let mut draft = fenced().with(rules.clone());
    let answer = route(&mut draft, "SDA", &RouteOptions::default());
    assert_eq!((&answer["ok"], &answer["vias"]), (&json!(false), &json!(0)));
    let forbidden = json!([{"what": "via", "rule": "no vias"}]);
    assert_eq!(answer["forbidden"], forbidden);
    let mut draft = fenced().with(rules);
    let nets = ["SDA".to_string()];
    let answer = draft
        .autoroute(&nets, &RouteOptions::default(), NO_HURRY)
        .unwrap();
    assert_eq!(answer["open"][0]["forbidden"], forbidden, "{answer}");
}

#[test]
fn a_wish_for_more_distance_leaves_the_rules_of_a_layer_alone() {
    let wide = least(Quantity::TrackWidth, 0.4, "A.Layer == 'In1.Cu'");
    let closed = no_tracks("closed", "A.NetName == 'S*' && A.Layer == 'B.Cu'");
    let mut draft = fenced().with(with(rules(), vec![wide, closed]));
    let options = RouteOptions {
        spacing: vec![("SDA".into(), 0.6)],
        ..RouteOptions::default()
    };
    let answer = route(&mut draft, "SDA", &options);
    assert_eq!(answer["ok"], true, "{answer}");
    let found = layers(&draft);
    let inner = found.iter().filter(|own| own.0 == "In1.Cu");
    assert!(inner.clone().count() > 0, "{found:?}");
    assert!(inner.clone().all(|own| own.1 == 0.4), "{found:?}");
    assert!(found.iter().all(|own| own.0 != "B.Cu"), "{found:?}");
    assert_sound(&draft);
}

/// How far from the middle of the board a net goes around the end of a track.
fn detour(custom: Vec<pcbcraft_domain::geometry::CustomRule>) -> f64 {
    let table = Table::new(&["F.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .track("GND", "F.Cu", (0.0, -4.8), (0.0, 1.0));
    let mut draft = table.with(with(super::super::check::tests::rules(), custom));
    let answer = route(&mut draft, "SDA", &RouteOptions::default());
    assert_eq!(answer["ok"], true, "{answer}");
    assert_sound(&draft);
    let items = draft.items_json();
    let items = items.iter();
    let points = items.flat_map(|item| item["points"].as_array().unwrap().clone());
    let ys = points.map(|point| point[1].as_f64().unwrap());
    ys.fold(f64::NEG_INFINITY, f64::max)
}

#[test]
fn a_way_keeps_the_gap_that_a_rule_asks_for() {
    // The end of the track with its round end, and half of the own track.
    let edge = 1.0 + 0.125 + 0.125;
    let usual = detour(vec![]) - edge;
    assert!((0.2..0.3).contains(&usual), "{usual}");
    let gap = |mm| least(Quantity::Clearance, mm, "A.NetName == 'SDA'");
    let more = detour(vec![gap(1.0)]) - edge;
    assert!((1.0..1.1).contains(&more), "{more}");
    let less = detour(vec![gap(0.1)]) - edge;
    assert!((0.1..0.2).contains(&less), "{less}");
}

#[test]
fn what_is_pushed_away_goes_only_where_it_may() {
    // GND has to make room, and B.Cu is closed for it.
    let table = || {
        Table::new(&["F.Cu", "In1.Cu", "B.Cu"])
            .pad("R1", "SDA", -5.0, 0.0)
            .pad("R2", "SDA", 5.0, 0.0)
            .pad("R3", "GND", 0.0, -4.0)
            .pad("R4", "GND", 0.0, 4.0)
            .track("GND", "F.Cu", (0.0, -4.0), (0.0, 4.0))
    };
    let custom = vec![
        no_vias("SDA on the front", "A.NetName == 'SDA'"),
        no_tracks("back", "A.NetName == 'GND' && A.Layer == 'B.Cu'"),
        no_tracks("front only", "A.NetName == 'SDA' && A.Layer != 'F.Cu'"),
    ];
    let mut draft = table().with(with(rules(), custom));
    let answer = route(&mut draft, "SDA", &push());
    assert_eq!(answer["ok"], true, "{answer}");
    assert!(layers(&draft).iter().all(|own| own.0 != "B.Cu"));
    assert_sound(&draft);
}
