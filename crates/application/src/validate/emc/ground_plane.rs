//! Ground fill, split grounds, and islands of ground copper.

use std::collections::{BTreeMap, BTreeSet};

use pcbcraft_domain::geometry::{joined_copper, Point};
use serde::Deserialize;
use serde_json::{json, Value};

use super::model::{Model, Zone};
use super::nets::is_ground;
use super::{finish, object_schema};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::{some, Line};

/// Same-layer pours closer than this are one piece of copper.
const TOUCH_MM: f64 = 1e-3;
/// How many of the smaller pieces a note names.
const NAMED: usize = 4;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    min_fill: f64,
    max_islands: u32,
    flag_split_grounds: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            min_fill: 0.60,
            max_islands: 3,
            flag_split_grounds: true,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "minFill": { "type": "number", "exclusiveMinimum": 0, "maximum": 1 },
        "maxIslands": { "type": "integer", "minimum": 1 },
        "flagSplitGrounds": { "type": "boolean" }
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    const NAME: &str = "ground-plane";
    let mut findings = Vec::new();
    let ground: Vec<&Zone> = model
        .zones
        .iter()
        .filter(|zone| is_ground(&zone.net))
        .collect();
    let mut empty_ground = false;
    for zone in &model.facts.empty_zones {
        empty_ground |= is_ground(&zone.net);
        let status = if ground.is_empty() && is_ground(&zone.net) {
            TestStatus::Failed
        } else {
            TestStatus::Warning
        };
        let layers = zone.layers.join(", ");
        findings.push(
            Finding::new(
                status,
                format!(
                    "{} zone on {layers} has no copper in the file; fill it in KiCad (B) and save, or remove it if it stays empty",
                    zone.net
                ),
            )
            .net(&zone.net)
            .on(&layers),
        );
    }
    if ground.is_empty() {
        if model.board.copper_layers.len() >= 2 && !empty_ground {
            findings.push(Finding::new(
                TestStatus::Failed,
                "no ground zone on a board with two or more copper layers",
            ));
        }
        return finish(NAME, findings);
    }
    if let Some(area) = model.board_area().filter(|area| *area > 1e-6) {
        let mut by_layer: BTreeMap<&str, f64> = BTreeMap::new();
        for zone in &ground {
            *by_layer.entry(zone.layer.as_str()).or_default() += zone.area;
        }
        if let Some((layer, filled)) = by_layer
            .iter()
            .max_by(|left, right| left.1.total_cmp(right.1))
        {
            let ratio = filled / area;
            if ratio + 1e-9 < settings.min_fill {
                let (share, least) = (ratio * 100.0, settings.min_fill * 100.0);
                findings.push(
                    Finding::new(
                        TestStatus::Warning,
                        format!("ground fill on {layer} is {share:.0}%, below {least:.0}%"),
                    )
                    .on(layer)
                    .measured(share, least, "%"),
                );
            }
        }
    }
    let nets: BTreeSet<&str> = ground.iter().map(|zone| zone.net.as_str()).collect();
    if settings.flag_split_grounds && nets.len() > 1 {
        let names: Vec<_> = nets.iter().copied().collect();
        findings.push(Finding::new(
            TestStatus::Warning,
            format!("ground zones use {}", names.join(", ")),
        ));
    }
    let mut notes = Vec::new();
    for net in nets {
        let pieces = pieces(model, &ground, net);
        let islands = pieces.len() as u32;
        if islands > 1 {
            notes.push(told(model, net, &pieces));
        }
        if islands > settings.max_islands {
            findings.push(
                Finding::new(
                    TestStatus::Failed,
                    format!("{net} copper forms {islands} separate islands"),
                )
                .net(net)
                .measured(islands.into(), settings.max_islands.into(), "islands"),
            );
        }
    }
    Line {
        notes,
        ..finish(NAME, findings)
    }
}

/// How many pieces there are, and where all but the largest one are. Tracks and
/// pads tie a piece to the others too, but as a plane it stays one of its own.
fn told(model: &Model<'_>, net: &str, pieces: &[Vec<&Zone>]) -> String {
    let copper = joined_copper(model.board, net, true);
    let has = |group: &[usize], piece: &[&Zone]| {
        let mut own = group.iter().map(|index| &model.board.shapes[*index]);
        own.any(|shape| std::ptr::eq(&shape.occupied, piece[0].outline))
    };
    let main = copper.iter().find(|group| has(group, &pieces[0]));
    let (tied, loose): (Vec<_>, Vec<_>) = pieces[1..]
        .iter()
        .partition(|piece| main.is_some_and(|main| has(main, piece)));
    let mut text = format!("{net} copper is {} pieces", pieces.len());
    for (what, own) in [
        ("nothing joins these to the largest", loose),
        ("only tracks or pads join these", tied),
    ] {
        let places: Vec<String> = own.into_iter().map(|piece| place(piece)).collect();
        if !places.is_empty() {
            text += &format!("; {what}: {}", some(&places, NAMED));
        }
    }
    text
}

fn place(piece: &[&Zone]) -> String {
    let layers: BTreeSet<&str> = piece.iter().map(|zone| zone.layer.as_str()).collect();
    let layers: Vec<&str> = layers.into_iter().collect();
    let at = somewhere_in(piece[0]);
    format!(
        "{:.1} mm² on {} near {:.2},{:.2}",
        area(piece),
        layers.join(" and "),
        at.x,
        at.y
    )
}

fn area(piece: &[&Zone]) -> f64 {
    piece.iter().map(|zone| zone.area).sum()
}

/// A place on the copper of a pour, whose middle may be a hole.
fn somewhere_in(zone: &Zone) -> Point {
    let middle = zone.window.center();
    let crossings = zone.segments().crossings(middle.y);
    let spans = crossings.as_chunks().0.iter();
    let widest = spans.max_by(|[a, b], [c, d]| (b - a).total_cmp(&(d - c)));
    widest.map_or(middle, |[from, to]| Point::new((from + to) / 2.0, middle.y))
}

/// Pours of `net` joined into connected copper: same-layer pours that overlap
/// or touch, and pours on different layers that share a via or a plated pad of
/// the net. The largest piece comes first, and in each piece its largest pour.
fn pieces<'z, 'a>(model: &Model<'_>, ground: &[&'z Zone<'a>], net: &str) -> Vec<Vec<&'z Zone<'a>>> {
    let mut zones: Vec<&Zone> = ground
        .iter()
        .copied()
        .filter(|zone| zone.net == net)
        .collect();
    zones.sort_by(|one, other| other.area.total_cmp(&one.area));
    let mut parent: Vec<usize> = (0..zones.len()).collect();
    fn find(parent: &mut [usize], mut index: usize) -> usize {
        while parent[index] != index {
            parent[index] = parent[parent[index]];
            index = parent[index];
        }
        index
    }
    fn join(parent: &mut [usize], left: usize, right: usize) {
        let left = find(parent, left);
        let right = find(parent, right);
        parent[right] = left;
    }
    for index in 0..zones.len() {
        for other in index + 1..zones.len() {
            if zones[index].layer == zones[other].layer
                && find(&mut parent, index) != find(&mut parent, other)
                && zones[index]
                    .segments()
                    .meets(zones[other].segments(), TOUCH_MM)
            {
                join(&mut parent, index, other);
            }
        }
    }
    for via in model.barrels().filter(|via| via.net == net) {
        let mut first: Option<usize> = None;
        for (index, zone) in zones.iter().enumerate() {
            let reach = zone.window.grown(via.radius);
            if !via.layers.contains(&zone.layer)
                || !reach.contains_x(via.at.x)
                || !reach.contains_y(via.at.y)
                || !zone.touches(via.at, via.radius)
            {
                continue;
            }
            match first {
                None => first = Some(index),
                Some(first) => join(&mut parent, first, index),
            }
        }
    }
    let mut pieces: BTreeMap<usize, Vec<&Zone>> = BTreeMap::new();
    for (index, zone) in zones.iter().enumerate() {
        pieces
            .entry(find(&mut parent, index))
            .or_default()
            .push(zone);
    }
    let mut pieces: Vec<Vec<&Zone>> = pieces.into_values().collect();
    pieces.sort_by(|one, other| area(other).total_cmp(&area(one)));
    pieces
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::{polygon, BoardFacts, BoardGeometry, EmptyZone, Point, Source};

    /// Four layers, each with a full ground pour, plus ground vias.
    fn stitched(vias: bool) -> pcbcraft_domain::geometry::BoardGeometry {
        let mut board = bare();
        board.copper_layers = four_layers();
        board
            .shapes
            .retain(|shape| shape.source != pcbcraft_domain::geometry::Source::Zone);
        for layer in four_layers() {
            board
                .shapes
                .push(zone("GND", &layer, Point::new(50.0, 40.0), 98.0, 78.0));
        }
        if vias {
            for x in [10.0, 50.0, 90.0] {
                board
                    .shapes
                    .extend(through_via("GND", Point::new(x, 40.0), &four_layers()));
            }
        }
        board
    }

    #[test]
    fn a_stitched_four_layer_ground_is_one_island() {
        let lines = run(&stitched(true), &spec_only());
        let found = line(&lines, "ground-plane");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }

    #[test]
    fn unstitched_ground_layers_are_separate_islands() {
        let lines = run(&stitched(false), &spec_only());
        let found = line(&lines, "ground-plane");
        assert_eq!(found.status, TestStatus::Failed, "{:?}", found.details);
        assert!(
            found.texts()[0].contains("4 separate islands"),
            "{:?}",
            found.details
        );
    }

    #[test]
    fn same_layer_pours_inside_one_bounding_box_but_apart_are_separate() {
        let mut board = bare();
        // The full B.Cu pour, plus an L-shaped F.Cu pour whose bounding box covers
        // three small pours that do not touch it.
        board.shapes.push(zone_outline(
            "GND",
            "F.Cu",
            pcbcraft_domain::geometry::polygon(&[
                Point::new(0.0, 0.0),
                Point::new(100.0, 0.0),
                Point::new(100.0, 10.0),
                Point::new(10.0, 10.0),
                Point::new(10.0, 80.0),
                Point::new(0.0, 80.0),
            ]),
        ));
        for x in [30.0, 50.0, 70.0] {
            board
                .shapes
                .push(zone("GND", "F.Cu", Point::new(x, 50.0), 5.0, 5.0));
        }
        let lines = run(
            &board,
            &spec_with("ground-plane", serde_json::json!({ "maxIslands": 5 })),
        );
        assert_eq!(line(&lines, "ground-plane").status, TestStatus::Passed);
        let lines = run(
            &board,
            &spec_with("ground-plane", serde_json::json!({ "maxIslands": 4 })),
        );
        let found = line(&lines, "ground-plane");
        assert_eq!(found.status, TestStatus::Failed, "{:?}", found.details);
        assert!(
            found.texts()[0].contains("GND copper forms 5"),
            "{:?}",
            found.details
        );
    }

    #[test]
    fn a_few_pieces_of_ground_pass_and_a_note_says_where_the_smaller_ones_are() {
        let mut board = bare();
        // An L, whose middle has no copper, and a square. The rest is on the back.
        let bent = [
            (10.0, 10.0),
            (30.0, 10.0),
            (30.0, 14.0),
            (14.0, 14.0),
            (14.0, 30.0),
            (10.0, 30.0),
        ];
        let bent = bent.map(|(x, y)| Point::new(x, y));
        board
            .shapes
            .push(zone_outline("GND", "F.Cu", polygon(&bent)));
        board
            .shapes
            .push(zone("GND", "F.Cu", Point::new(70.0, 50.0), 5.0, 5.0));
        let found = |board: &BoardGeometry| {
            let lines = run(board, &spec_only());
            let found = line(&lines, "ground-plane");
            assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
            found.notes.join("; ")
        };
        assert_eq!(
            found(&board),
            "GND copper is 3 pieces; nothing joins these to the largest: 144.0 mm² on F.Cu near 12.00,20.00, 25.0 mm² on F.Cu near 70.00,50.00"
        );
        // A via in the first, and a track from the second to the via.
        let at = Point::new(12.0, 12.0);
        board
            .shapes
            .extend(through_via("GND", at, &board.copper_layers.clone()));
        board.shapes.push(hole("GND", at));
        let to = Point::new(70.0, 50.0);
        board.shapes.push(segment_track("GND", "F.Cu", at, to, 0.3));
        assert_eq!(
            found(&board),
            "GND copper is 2 pieces; only tracks or pads join these: 25.0 mm² on F.Cu near 70.00,50.00"
        );
        assert_eq!(found(&bare()), "");
    }

    #[test]
    fn a_zone_without_copper_is_named_instead_of_a_missing_ground() {
        let mut board = bare();
        let empty = |net: &str| BoardFacts {
            empty_zones: vec![EmptyZone {
                net: net.into(),
                layers: four_layers()[..2].to_vec(),
            }],
            ..BoardFacts::default()
        };
        let facts = empty("GND");
        let lines = run_with_facts(&board, &facts, &spec_only());
        assert_eq!(line(&lines, "ground-plane").status, TestStatus::Warning);
        board.shapes.retain(|shape| shape.source != Source::Zone);
        let lines = run_with_facts(&board, &facts, &spec_only());
        let found = line(&lines, "ground-plane");
        assert_eq!(found.status, TestStatus::Failed);
        assert_eq!(
            found.texts(),
            vec!["GND zone on F.Cu, In1.Cu has no copper in the file; fill it in KiCad (B) and save, or remove it if it stays empty"]
        );
        // An empty supply zone does not explain a missing ground.
        let lines = run_with_facts(&board, &empty("+3V3"), &spec_only());
        let found = line(&lines, "ground-plane");
        assert_eq!(found.status, TestStatus::Failed);
        assert!(
            found
                .details
                .iter()
                .any(|line| line.text.contains("no ground zone")),
            "{:?}",
            found.details
        );
    }

    #[test]
    fn plated_ground_pads_join_pours_on_two_layers() {
        let mut board = bare();
        for x in [10.0, 30.0, 50.0, 70.0] {
            board
                .shapes
                .push(zone("GND", "F.Cu", Point::new(x, 20.0), 10.0, 10.0));
        }
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "ground-plane").status, TestStatus::Failed);
        for x in [10.0, 30.0, 50.0, 70.0] {
            board.shapes.extend(numbered_pad(
                "J1",
                &x.to_string(),
                "GND",
                Point::new(x, 20.0),
                &["F.Cu", "B.Cu"],
            ));
        }
        let lines = run(&board, &spec_only());
        let found = line(&lines, "ground-plane");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }
}
