//! What a run is asked for besides the rules.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{Change, Point};

use super::super::check::Candidate;
use super::super::draft::tests::at;
use super::super::draft::Draft;
use super::router::nearest;
use super::tests::{assert_sound, push, route, Table, NO_HURRY};
use super::{Avoid, Costs, Pitch, RouteOptions};

/// The tracks of a net as layers and lines.
fn lines(draft: &Draft, net: &str) -> Vec<(String, Vec<Point>)> {
    let tracks = draft
        .items()
        .into_iter()
        .filter_map(|item| match &item.change {
            Change::Track {
                net: own,
                layer,
                points,
                ..
            } if own == net => Some((layer.clone(), points.clone())),
            _ => None,
        });
    tracks.collect()
}

fn costs(costs: Costs) -> RouteOptions {
    RouteOptions {
        costs,
        ..RouteOptions::default()
    }
}

fn pair() -> Table {
    let table = Table::new(&["F.Cu", "B.Cu"]).pad("R1", "SDA", -7.0, 0.0);
    table.pad("R2", "SDA", 7.0, 0.0)
}

#[test]
fn a_dear_layer_is_left_and_a_dear_via_is_not_made() {
    let through = |costs_: Costs| {
        let mut draft = pair().draft();
        let answer = route(&mut draft, "SDA", &costs(costs_));
        assert_eq!(answer["ok"], true, "{answer}");
        assert_sound(&draft);
        answer["vias"].as_u64().unwrap()
    };
    assert_eq!(through(Costs::default()), 0);
    let layers = BTreeMap::from([("F.Cu".to_string(), 3.0)]);
    let dear = Costs {
        layers,
        ..Costs::default()
    };
    assert_eq!(through(dear.clone()), 2);
    let both = Costs {
        via: Some(20.0),
        ..dear
    };
    assert_eq!(through(both), 0);
}

#[test]
fn a_way_goes_around_a_place_to_avoid_when_that_is_not_long() {
    let nearest_to = |factor: f64, no_vias: bool| {
        let mut draft = pair().draft();
        let options = RouteOptions {
            no_vias,
            ..costs(Costs {
                avoid: vec![Avoid {
                    at: at(0.0, 0.0),
                    radius: 1.5,
                    factor,
                }],
                ..Costs::default()
            })
        };
        assert_eq!(route(&mut draft, "SDA", &options)["ok"], true);
        assert_sound(&draft);
        let lines = lines(&draft, "SDA").into_iter();
        let pieces = lines.flat_map(|line| {
            let pairs = line.1.windows(2);
            let pairs = pairs.map(|pair| nearest(at(0.0, 0.0), (pair[0], pair[1])));
            pairs.map(|on| on.x.hypot(on.y)).collect::<Vec<_>>()
        });
        pieces.fold(f64::INFINITY, f64::min)
    };
    assert!(nearest_to(1.0, true) < 0.1);
    assert!(nearest_to(5.0, true) > 1.4);
    // All of the board around the pads: dear, but no ban.
    let mut draft = pair().draft();
    let everywhere = Avoid {
        at: at(0.0, 0.0),
        radius: 30.0,
        factor: 9.0,
    };
    let options = costs(Costs {
        avoid: vec![everywhere],
        ..Costs::default()
    });
    assert_eq!(route(&mut draft, "SDA", &options)["ok"], true);
}

/// Five nets from the left to the right that are far from each other at both
/// ends.
fn fans() -> Table {
    let mut table = Table::new(&["F.Cu"]);
    for net in 0..5 {
        let y = -3.6 + 1.8 * f64::from(net);
        let name = format!("D{net}");
        table =
            table
                .pad(&format!("L{net}"), &name, -9.0, y)
                .pad(&format!("R{net}"), &name, 9.0, y);
    }
    table
}

/// The share of the way of a net on which another one is so far away.
fn beside(draft: &Draft, net: &str, pitch: f64) -> f64 {
    let others: Vec<Vec<Point>> = (0..5)
        .map(|other| format!("D{other}"))
        .filter(|other| other != net)
        .flat_map(|other| lines(draft, &other).into_iter().map(|line| line.1))
        .collect();
    let (mut all, mut some) = (0, 0);
    for (_, line) in lines(draft, net) {
        for pair in line.windows(2) {
            for part in 0..50 {
                let share = f64::from(part) / 50.0;
                let on = |from: f64, to: f64| from + (to - from) * share;
                let on = at(on(pair[0].x, pair[1].x), on(pair[0].y, pair[1].y));
                let mut away = others.iter().flat_map(|line| line.windows(2)).map(|own| {
                    let near = nearest(on, (own[0], own[1]));
                    (near.x - on.x).hypot(near.y - on.y)
                });
                all += 1;
                some += u32::from(away.any(|away| (away - pitch).abs() < 0.08));
            }
        }
    }
    f64::from(some) / f64::from(all)
}

#[test]
fn nets_of_a_bundle_run_side_by_side() {
    let routed = |bundles: Vec<Vec<String>>, pitch: Option<f64>| {
        let mut draft = fans().draft();
        let options = RouteOptions {
            bundles,
            pitch: Pitch {
                usual: pitch,
                ..Pitch::default()
            },
            ..push()
        };
        let answer = draft.autoroute(&[], &options, NO_HURRY).unwrap();
        assert_eq!(answer["ok"], true, "{answer}");
        assert_sound(&draft);
        draft
    };
    let shares = |draft: &Draft, pitch: f64| -> Vec<f64> {
        let nets = (0..5).map(|net| format!("D{net}"));
        nets.map(|net| beside(draft, &net, pitch)).collect()
    };
    // Straight lines, each for itself.
    let alone = shares(&routed(Vec::new(), None), 0.6);
    assert!(alone.iter().all(|share| *share < 0.1), "{alone:?}");
    let bundle = vec![vec!["D*".to_string()]];
    let together = shares(&routed(bundle.clone(), Some(0.6)), 0.6);
    assert!(together.iter().all(|share| *share > 0.5), "{together:?}");
    // Without a distance as close as the rules allow: 0.25 wide, 0.2 apart.
    let close = shares(&routed(bundle, None), 0.47);
    assert!(close.iter().all(|share| *share > 0.5), "{close:?}");
}

#[test]
fn ways_end_in_the_middle_of_pads_whatever_a_cell_costs() {
    let bundled = RouteOptions {
        bundles: vec![vec!["D*".to_string()]],
        ..push()
    };
    let dear = RouteOptions {
        costs: Costs {
            layers: BTreeMap::from([("F.Cu".to_string(), 6.0)]),
            ..Costs::default()
        },
        ..push()
    };
    for options in [bundled, dear] {
        let mut draft = fans().draft();
        let answer = draft.autoroute(&[], &options, NO_HURRY).unwrap();
        assert_eq!(answer["ok"], true, "{answer}");
        for net in 0..5 {
            let y = -3.6 + 1.8 * f64::from(net);
            let lines = lines(&draft, &format!("D{net}"));
            let points: Vec<Point> = lines.into_iter().flat_map(|line| line.1).collect();
            for pad in [at(-9.0, y), at(9.0, y)] {
                let is_there = |point: &Point| (point.x - pad.x).hypot(point.y - pad.y) < 0.01;
                assert!(points.iter().any(is_there), "D{net}: {points:?}");
            }
        }
    }
}

#[test]
fn a_net_may_have_copper_on_layers_that_are_not_for_tracks() {
    let table = Table::new(&["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"]).pad("R1", "SDA", -7.0, 0.0);
    let mut draft = table.pad("R2", "SDA", 7.0, 0.0).draft();
    let via = Candidate::Via {
        at: at(-7.0, 0.0),
        diameter: None,
        drill: None,
    };
    draft.add("SDA", &via, false).unwrap();
    let options = RouteOptions {
        layers: vec!["F.Cu".to_string()],
        ..RouteOptions::default()
    };
    let answer = route(&mut draft, "SDA", &options);
    assert_eq!((&answer["ok"], &answer["vias"]), (&true.into(), &0.into()));
}

#[test]
fn wishes_that_make_no_sense_are_refused() {
    let refused = |options: RouteOptions| {
        let mut draft = fans().draft();
        let answer = draft.autoroute(&[], &options, NO_HURRY);
        answer.expect_err("it is refused").to_string()
    };
    let bundles = |bundles: &[&[&str]]| RouteOptions {
        bundles: bundles
            .iter()
            .map(|own| own.iter().map(|net| net.to_string()).collect())
            .collect(),
        ..push()
    };
    let layer = |layer: &str, factor: f64| {
        costs(Costs {
            layers: BTreeMap::from([(layer.to_string(), factor)]),
            ..Costs::default()
        })
    };
    assert!(refused(bundles(&[&["D1", "D2"], &["D2", "D3"]])).contains("two bundles"));
    assert!(refused(bundles(&[&["D1"]])).contains("needs two nets"));
    assert!(refused(bundles(&[&["D1", "X9"]])).contains("X9"));
    assert!(refused(layer("In7.Cu", 2.0)).contains("In7.Cu"));
    assert!(refused(layer("F.Cu", 0.5)).contains("make the others dearer"));
}
