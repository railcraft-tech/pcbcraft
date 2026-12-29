//! The large pad under a chip takes its heat away through vias. Without them
//! it is connected, so no other check says a word, and the chip gets hot.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::geometry::{
    filled_separation, outline_area, outline_window, window_gap, BoardFacts, BoardGeometry,
    PadForm, Point, Shape, Source, Window,
};
use pcbcraft_domain::names::{natural, unknown};
use pcbcraft_domain::net::roles::is_ground;
use serde::Deserialize;
use serde_json::{json, Value};

use super::scheduler::TestContext;
use super::validator::{ready_jobs, spec_schema, Job, Line, ValidatorInterface};
use crate::ports::{Finding, TestStatus};

pub struct ThermalVias;

/// Findings printed.
const CAP: usize = 20;
/// Fewer pins than this around it, and it is a tab or a connector.
const PINS: usize = 4;
/// The pad under a chip is this many times larger than any pin.
const TIMES_LARGER: f64 = 3.0;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    project: String,
    /// Fewer vias than this fail.
    #[serde(default = "one")]
    fail_vias: usize,
    /// Fewer vias than this warn.
    #[serde(default = "four")]
    warn_vias: usize,
    /// A smaller pad needs none.
    #[serde(default = "four_mm2")]
    min_area_mm2: f64,
    /// Parts that stay cool, or give their heat away in another way.
    #[serde(default)]
    ignore: BTreeSet<String>,
}

fn one() -> usize {
    1
}

fn four() -> usize {
    4
}

fn four_mm2() -> f64 {
    4.0
}

impl ValidatorInterface for ThermalVias {
    fn type_name(&self) -> &'static str {
        "ThermalVias"
    }

    fn groups(&self) -> &'static [&'static str] {
        &["quick", "pcb"]
    }

    fn schema(&self) -> Value {
        spec_schema(
            json!({
                "project": { "type": "string", "minLength": 1 },
                "failVias": { "type": "integer", "minimum": 0 },
                "warnVias": { "type": "integer", "minimum": 0 },
                "minAreaMm2": { "type": "number", "exclusiveMinimum": 0 },
                "ignore": { "type": "array", "items": { "type": "string", "minLength": 1 } }
            }),
            &["project"],
        )
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({
            "project": project,
            "failVias": one(),
            "warnVias": four(),
            "minAreaMm2": four_mm2(),
            "ignore": []
        })
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec ThermalVias")?;
        let project = Path::new(&spec.project);
        let board = ctx.boards.load(project)?;
        let facts = ctx.boards.facts(project)?;
        let mut line = check(&board, &facts, &spec);
        line.name = file_name.to_string();
        Ok(ready_jobs(file_name, vec![line]))
    }
}

/// Something that joins copper layers: a via, or a plated hole of a footprint.
struct Barrel<'a> {
    net: &'a str,
    window: Window,
    /// Its copper on each layer.
    rings: Vec<&'a Shape>,
}

fn check(board: &BoardGeometry, facts: &BoardFacts, spec: &Spec) -> Line {
    let barrels = barrels(board);
    let zones = board.shapes.iter().filter(|s| s.source == Source::Zone);
    let zones: Vec<(&Shape, Window)> = zones
        .map(|zone| (zone, outline_window(&zone.occupied)))
        .collect();
    let mut findings = unknown_parts(board, &spec.ignore);
    let mut counts = Vec::new();
    let mut nowhere = Vec::new();
    for pad in heat_pads(board, spec) {
        let net = pad.net.as_deref().unwrap_or_default();
        // The other layers with copper that can take the heat.
        let pours: Vec<&(&Shape, Window)> = zones
            .iter()
            .filter(|(zone, _)| zone.net == pad.net && zone.layer != pad.layer)
            .collect();
        // A pour that was not filled yet is taken for one that reaches the via.
        let empty = facts.empty_zones.iter().filter(|zone| zone.net == net);
        let empty: BTreeSet<&str> = empty
            .flat_map(|zone| zone.layers.iter().map(String::as_str))
            .filter(|layer| *layer != pad.layer)
            .collect();
        let name = format!(
            "{} pad {}",
            pad.reference.as_deref().unwrap_or_default(),
            pad.pad.as_deref().unwrap_or_default()
        );
        if pours.is_empty() && empty.is_empty() {
            if board.copper_layers.len() < 2 {
                continue;
            }
            let area = outline_area(&pad.occupied);
            let text =
                format!("{name} ({area:.1} mm² on {net}): {net} has no pour on another layer");
            // The copper of a switching node is small on purpose. For a ground pad
            // somebody forgot it, or did not draw it yet.
            if is_ground(net) && spec.fail_vias.max(spec.warn_vias) > 0 {
                findings.push(placed(pad, TestStatus::Warning, text + " to take its heat"));
            } else {
                nowhere.push(text);
            }
            continue;
        }
        let own = outline_window(&pad.occupied);
        let is_in_a_pour = |copper: &Shape| {
            pours.iter().any(|(zone, window)| {
                zone.layer == copper.layer
                    && window_gap(*window, outline_window(&copper.occupied)) <= 0.0
                    && touch(zone, copper)
            })
        };
        // The pads of the same net that the pour reaches with spokes, so not each
        // of the vias in them: a footprint with vias has one on the back.
        let backs: Vec<&Shape> = pads_of(board, pad.net.as_deref())
            .filter(|back| {
                back.layer != pad.layer && window_gap(own, outline_window(&back.occupied)) <= 0.0
            })
            .filter(|back| is_in_a_pour(back))
            .collect();
        let reaches_a_pour = |barrel: &Barrel| {
            barrel.rings.iter().any(|ring| {
                empty.contains(ring.layer.as_str())
                    || is_in_a_pour(ring)
                    || backs
                        .iter()
                        .any(|back| back.layer == ring.layer && touch(back, ring))
            })
        };
        let useful = barrels.iter().filter(|barrel| {
            barrel.net == net
                && window_gap(own, barrel.window) <= 0.0
                && barrel.rings.iter().any(|ring| touch(pad, ring))
                && reaches_a_pour(barrel)
        });
        let count = useful.count();
        counts.push(format!("{name}: {count}"));
        findings.extend(finding(pad, &name, count, spec));
    }
    let mut line = Line::from_findings("", findings, CAP);
    line.subtest = false;
    if !counts.is_empty() {
        let counts = counts.join(", ");
        line.notes
            .push(format!("vias to a pour on another layer: {counts}"));
    }
    line.notes.extend(nowhere);
    if line.notes.is_empty() && line.details.is_empty() {
        line.notes.push("no chip has a large pad under it".into());
    }
    line
}

fn finding(pad: &Shape, name: &str, count: usize, spec: &Spec) -> Option<Finding> {
    let (status, limit) = if count < spec.fail_vias {
        (TestStatus::Failed, spec.fail_vias)
    } else if count < spec.warn_vias {
        (TestStatus::Warning, spec.warn_vias)
    } else {
        return None;
    };
    let net = pad.net.as_deref().unwrap_or_default();
    let count_text = match count {
        0 => "no via".to_string(),
        1 => "1 via".to_string(),
        count => format!("{count} vias"),
    };
    let text = format!(
        "{name} ({:.1} mm² on {net}) has {count_text} to a pour on another layer, needs {}",
        outline_area(&pad.occupied),
        spec.warn_vias.max(limit)
    );
    Some(placed(pad, status, text).measured(count as f64, limit as f64, "vias"))
}

fn placed(pad: &Shape, status: TestStatus, text: String) -> Finding {
    Finding::new(status, text)
        .part(pad.reference.as_deref().unwrap_or_default())
        .pad(pad.pad.as_deref())
        .net(pad.net.as_deref().unwrap_or_default())
        .on(&pad.layer)
        .at(outline_window(&pad.occupied).center())
}

/// The large pads that lie in the middle of the pins of their part.
fn heat_pads<'a>(board: &'a BoardGeometry, spec: &Spec) -> Vec<&'a Shape> {
    let mut parts: BTreeMap<&str, Vec<&Shape>> = BTreeMap::new();
    for shape in board.shapes.iter().filter(|s| s.source == Source::Pad) {
        if let Some(reference) = shape.reference.as_deref() {
            parts.entry(reference).or_default().push(shape);
        }
    }
    let mut found: Vec<&Shape> = Vec::new();
    for (reference, pads) in &parts {
        if spec.ignore.contains(*reference) {
            continue;
        }
        let large = pads.iter().filter(|pad| {
            pad.pad_form == Some(PadForm::Smd)
                && pad.net.as_deref().is_some_and(|net| !net.is_empty())
                && outline_area(&pad.occupied) >= spec.min_area_mm2
        });
        found.extend(large.filter(|pad| is_under_the_chip(pad, pads)));
    }
    found.sort_by_cached_key(|pad| natural(pad.reference.as_deref().unwrap_or_default()));
    found
}

fn is_under_the_chip(pad: &Shape, pads: &[&Shape]) -> bool {
    let is_pin = |other: &&&Shape| other.layer == pad.layer && other.pad != pad.pad;
    let pins: Vec<&&Shape> = pads.iter().filter(is_pin).collect();
    let numbers: BTreeSet<Option<&str>> = pins.iter().map(|pin| pin.pad.as_deref()).collect();
    if numbers.len() < PINS {
        return false;
    }
    let area = outline_area(&pad.occupied);
    let is_small = |pin: &&&Shape| outline_area(&pin.occupied) * TIMES_LARGER < area;
    let windows = pins.iter().map(|pin| outline_window(&pin.occupied));
    let around = windows.reduce(|a, b| Window {
        x_min: a.x_min.min(b.x_min),
        x_max: a.x_max.max(b.x_max),
        y_min: a.y_min.min(b.y_min),
        y_max: a.y_max.max(b.y_max),
    });
    let own = outline_window(&pad.occupied);
    let middle = around.map(|window| window.center());
    pins.iter().all(is_small)
        && middle.is_some_and(|at| own.contains_x(at.x) && own.contains_y(at.y))
}

fn barrels(board: &BoardGeometry) -> Vec<Barrel<'_>> {
    let mut found: BTreeMap<(&str, i64, i64), Barrel> = BTreeMap::new();
    for shape in &board.shapes {
        let is_plated = shape.source == Source::Via
            || (shape.source == Source::Pad && shape.pad_form == Some(PadForm::Through));
        let Some(net) = shape.net.as_deref().filter(|_| is_plated) else {
            continue;
        };
        let window = outline_window(&shape.occupied);
        let at: Point = window.center();
        let key = |mm: f64| (mm * 1e4).round() as i64;
        let barrel = found.entry((net, key(at.x), key(at.y)));
        let barrel = barrel.or_insert_with(|| Barrel {
            net,
            window,
            rings: Vec::new(),
        });
        barrel.rings.push(shape);
    }
    found.into_values().collect()
}

fn pads_of<'a>(board: &'a BoardGeometry, net: Option<&'a str>) -> impl Iterator<Item = &'a Shape> {
    let pads = board.shapes.iter().filter(|s| s.source == Source::Pad);
    pads.filter(move |pad| pad.net.as_deref() == net)
}

fn touch(a: &Shape, b: &Shape) -> bool {
    filled_separation(&a.occupied, &b.occupied).distance <= 0.0
}

/// A name in `ignore` that no part has is a typo.
fn unknown_parts(board: &BoardGeometry, ignore: &BTreeSet<String>) -> Vec<Finding> {
    let shapes = board.shapes.iter();
    let references: BTreeSet<&str> = shapes.filter_map(|s| s.reference.as_deref()).collect();
    let names: Vec<&str> = references.iter().copied().collect();
    let wrong = ignore
        .iter()
        .filter(|name| !references.contains(name.as_str()));
    wrong
        .map(|name| format!("ignore: {}", unknown("footprint", name, &names)))
        .map(|text| Finding::new(TestStatus::Warning, text))
        .collect()
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::{rectangle, EmptyZone, Outline};

    use super::super::emc::test_support::{bare, numbered_pad, via_on, zone};
    use super::*;

    const MIDDLE: Point = Point { x: 50.0, y: 40.0 };

    fn spec(extra: Value) -> Spec {
        let mut spec = json!({ "project": "board.kicad_pro" });
        for (name, value) in extra.as_object().unwrap() {
            spec[name] = value.clone();
        }
        serde_json::from_value(spec).unwrap()
    }

    /// A chip with a pin at each side and a pad of 9 mm² under it, over a full
    /// ground pour on the back.
    fn chip(net: &str) -> BoardGeometry {
        let mut board = bare();
        for (number, dx, dy) in [
            ("1", -2.5, 0.0),
            ("2", 0.0, 2.5),
            ("3", 2.5, 0.0),
            ("4", 0.0, -2.5),
        ] {
            let at = Point::new(MIDDLE.x + dx, MIDDLE.y + dy);
            board
                .shapes
                .extend(numbered_pad("U1", number, "SIG", at, &["F.Cu"]));
        }
        let mut pads = numbered_pad("U1", "5", net, MIDDLE, &["F.Cu"]);
        pads[0].occupied = rectangle(MIDDLE, 3.0, 3.0);
        board.shapes.extend(pads);
        for shape in &mut board.shapes {
            if shape.source == Source::Pad {
                shape.pad_form = Some(PadForm::Smd);
            }
        }
        board
    }

    fn with_vias(mut board: BoardGeometry, count: usize) -> BoardGeometry {
        for index in 0..count {
            let at = Point::new(MIDDLE.x - 1.0 + index as f64 * 0.5, MIDDLE.y);
            for layer in ["F.Cu", "B.Cu"] {
                board.shapes.push(via_on("GND", at, layer));
            }
        }
        board
    }

    fn checked(board: &BoardGeometry, extra: Value) -> Line {
        check(board, &BoardFacts::default(), &spec(extra))
    }

    #[test]
    fn a_heat_pad_without_vias_fails_and_one_with_few_warns() {
        let none = checked(&chip("GND"), json!({}));
        assert_eq!(none.status, TestStatus::Failed);
        assert_eq!(
            none.texts(),
            ["U1 pad 5 (9.0 mm² on GND) has no via to a pour on another layer, needs 4"]
        );
        assert_eq!(none.details[0].at, Some([50.0, 40.0]));
        let few = checked(&with_vias(chip("GND"), 2), json!({}));
        assert_eq!(few.status, TestStatus::Warning);
        let enough = checked(&with_vias(chip("GND"), 4), json!({}));
        assert_eq!(enough.status, TestStatus::Passed);
        assert_eq!(
            enough.notes,
            ["vias to a pour on another layer: U1 pad 5: 4"]
        );
    }

    #[test]
    fn the_limits_and_the_exceptions_can_be_set() {
        let board = with_vias(chip("GND"), 2);
        let status = |extra| checked(&board, extra).status;
        assert_eq!(status(json!({ "failVias": 3 })), TestStatus::Failed);
        assert_eq!(status(json!({ "warnVias": 2 })), TestStatus::Passed);
        assert_eq!(status(json!({ "minAreaMm2": 10 })), TestStatus::Passed);
        assert_eq!(status(json!({ "ignore": ["U1"] })), TestStatus::Passed);
        let typo = checked(&board, json!({ "ignore": ["U11"], "warnVias": 0 }));
        assert_eq!(
            typo.texts(),
            ["ignore: no footprint 'U11'; did you mean 'U1'?"]
        );
    }

    #[test]
    fn a_plated_hole_in_the_footprint_counts_and_a_via_that_ends_nowhere_does_not() {
        let mut board = chip("GND");
        let at = Point::new(MIDDLE.x + 0.5, MIDDLE.y);
        let mut holes = numbered_pad("U1", "5", "GND", at, &["F.Cu", "B.Cu"]);
        for hole in &mut holes {
            hole.pad_form = Some(PadForm::Through);
        }
        board.shapes.extend(holes);
        assert_eq!(
            checked(&board, json!({ "warnVias": 1 })).status,
            TestStatus::Passed
        );
        // The pour of the back is somewhere else, and not under the chip.
        for shape in &mut board.shapes {
            if shape.source == Source::Zone {
                shape.occupied = rectangle(Point::new(10.0, 10.0), 5.0, 5.0);
            }
        }
        assert_eq!(checked(&board, json!({})).status, TestStatus::Failed);
        // It has no copper yet, so nobody can tell where it will be.
        board.shapes.retain(|shape| shape.source != Source::Zone);
        let facts = BoardFacts {
            empty_zones: vec![EmptyZone {
                net: "GND".into(),
                layers: vec!["B.Cu".into()],
            }],
            ..BoardFacts::default()
        };
        let line = check(&board, &facts, &spec(json!({ "warnVias": 1 })));
        assert_eq!(line.status, TestStatus::Passed);
    }

    #[test]
    fn a_ground_pad_warns_before_the_plane_is_drawn() {
        let mut board = with_vias(chip("GND"), 4);
        board.shapes.retain(|shape| shape.source != Source::Zone);
        let line = checked(&board, json!({}));
        assert_eq!(line.status, TestStatus::Warning);
        assert_eq!(
            line.texts(),
            ["U1 pad 5 (9.0 mm² on GND): GND has no pour on another layer to take its heat"]
        );
        let off = checked(&board, json!({ "failVias": 0, "warnVias": 0 }));
        assert_eq!(off.status, TestStatus::Passed);
    }

    /// KiCad's footprints with vias have a pad on the back too. The pour ends
    /// around it, and only its spokes reach it.
    #[test]
    fn a_pour_that_reaches_the_pad_on_the_back_reaches_its_vias() {
        let mut board = with_vias(chip("GND"), 4);
        for shape in &mut board.shapes {
            if shape.source == Source::Zone {
                shape.occupied = rectangle(Point::new(MIDDLE.x + 5.0, MIDDLE.y), 7.1, 0.5);
            }
        }
        let status = |board: &BoardGeometry| checked(board, json!({})).status;
        assert_eq!(status(&board), TestStatus::Failed);
        let mut back = numbered_pad("U1", "5", "GND", MIDDLE, &["B.Cu"]);
        back[0].occupied = rectangle(MIDDLE, 3.0, 3.0);
        back[0].pad_form = Some(PadForm::Smd);
        board.shapes.extend(back);
        assert_eq!(status(&board), TestStatus::Passed);
    }

    #[test]
    fn what_is_no_heat_pad_is_let_be() {
        let switch = checked(&chip("SW"), json!({}));
        assert_eq!(switch.status, TestStatus::Passed);
        assert_eq!(
            switch.notes,
            ["U1 pad 5 (9.0 mm² on SW): SW has no pour on another layer"]
        );
        // A net that is no ground, with a pour of its own.
        let mut supply = chip("+3V3");
        let pour = zone("+3V3", "B.Cu", MIDDLE, 8.0, 8.0);
        supply.shapes.push(pour);
        assert_eq!(checked(&supply, json!({})).status, TestStatus::Failed);
        // The tab of a connector lies beside its pins.
        let mut tab = chip("GND");
        let pad = tab.shapes.last_mut().unwrap();
        pad.occupied = rectangle(Point::new(MIDDLE.x, MIDDLE.y + 6.0), 3.0, 3.0);
        assert!(matches!(pad.occupied, Outline::Path(_)));
        assert_eq!(checked(&tab, json!({})).status, TestStatus::Passed);
    }
}
