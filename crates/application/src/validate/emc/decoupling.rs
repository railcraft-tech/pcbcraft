//! A decoupling capacitor next to every power pin (or tight group of power
//! pins) of each IC, a ground or rail via next to that capacitor on boards
//! with planes, and at least one high-frequency capacitor per rail.

use std::collections::BTreeSet;

use pcbcraft_domain::geometry::{distance, Point};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::parts::{parse_quantity, Dimension};
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::prefix_is;
use super::model::{Model, Pad, Part};
use super::nets::{is_ground, is_power};
use super::{finish, number_schema, object_schema, string_list_schema};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    warn_mm: f64,
    fail_mm: f64,
    missing_mm: f64,
    via_mm: f64,
    /// Power pads of one rail closer than this share a capacitor.
    cluster_mm: f64,
    /// A rail needs at least one capacitor of this value or less.
    hf_max_uf: f64,
    /// Pins that only look at a rail, such as `U1.36`, when the symbol does
    /// not say so.
    sense_pins: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            warn_mm: 5.0,
            fail_mm: 8.0,
            missing_mm: 10.0,
            via_mm: 3.0,
            cluster_mm: 2.0,
            hf_max_uf: 1.0,
            sense_pins: Vec::new(),
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "warnMm": number_schema(),
        "failMm": number_schema(),
        "missingMm": number_schema(),
        "viaMm": number_schema(),
        "clusterMm": { "type": "number", "minimum": 0 },
        "hfMaxUf": { "type": "number", "exclusiveMinimum": 0 },
        "sensePins": string_list_schema()
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    let mut findings = unknown_pins(model, &settings.sense_pins);
    let caps: Vec<&Part> = model
        .parts
        .iter()
        .filter(|part| prefix_is(&part.reference, &["C"]))
        .filter(|part| part.pads.iter().any(|pad| is_ground(&pad.net)))
        .collect();
    let mut placed: BTreeSet<(&str, &str)> = BTreeSet::new();
    let mut rails_seen: BTreeSet<&str> = BTreeSet::new();
    for ic in model
        .parts
        .iter()
        .filter(|part| prefix_is(&part.reference, &["U", "IC"]))
    {
        let supplies = supply_pads(model, ic, &settings.sense_pins);
        for rail in rails_of(&supplies) {
            rails_seen.insert(rail);
            let on_rail: Vec<&Part> = caps
                .iter()
                .copied()
                .filter(|cap| cap.pads.iter().any(|pad| pad.net == rail))
                .collect();
            if on_rail.is_empty() {
                let text = format!("{} has no decoupling capacitor on {rail}", ic.reference);
                findings.push(
                    Finding::new(TestStatus::Failed, text)
                        .part(&ic.reference)
                        .net(rail)
                        .at(ic.center),
                );
                continue;
            }
            let mut pads = supplies.clone();
            pads.retain(|pad| pad.net == rail);
            for cluster in clusters(&pads, settings.cluster_mm) {
                let Some((pad, cap, gap)) = nearest_cap(&cluster, &on_rail, rail) else {
                    continue;
                };
                let limit = [settings.missing_mm, settings.fail_mm, settings.warn_mm]
                    .into_iter()
                    .zip([TestStatus::Failed, TestStatus::Failed, TestStatus::Warning])
                    .find(|(limit, _)| gap + 1e-6 >= *limit);
                match limit {
                    Some((limit, status)) => findings.push(
                        Finding::new(
                            status,
                            format!(
                                "{} to {} is {gap:.2} mm on {rail}, past {limit:.0} mm",
                                pad_label(&ic.reference, pad),
                                cap.reference
                            ),
                        )
                        .part(&ic.reference)
                        .pad(pad.number.as_deref())
                        .other_part(&cap.reference)
                        .net(rail)
                        .at(pad.at)
                        .measured(gap, limit, "mm"),
                    ),
                    None => {
                        placed.insert((cap.reference.as_str(), rail));
                    }
                }
            }
        }
    }
    findings.extend(via_findings(model, &caps, &placed, settings));
    for rail in rails_seen {
        if let Some(finding) = hf_finding(model, &caps, rail, settings.hf_max_uf) {
            findings.push(finding);
        }
    }
    finish("decoupling", findings)
}

/// The pads on a rail that take current from it. A pin that the symbol calls an
/// input only looks at the voltage, like the VBUS pin of a USB controller. A
/// symbol without any supply pin does not know its pins, so it is not asked.
fn supply_pads<'p>(model: &Model<'_>, ic: &'p Part, sense_pins: &[String]) -> Vec<&'p Pad> {
    let kind = |pad: &Pad| {
        let kind = model.design.pin_types.get(&pin_name(ic, pad))?;
        kind.split('+').next()
    };
    let knows_its_pins = ic.pads.iter().any(|pad| kind(pad) == Some("power_in"));
    let looks = |pad: &Pad| {
        knows_its_pins && kind(pad) == Some("input") || sense_pins.contains(&pin_name(ic, pad))
    };
    let pads = ic.pads.iter().filter(|pad| is_power(&pad.net));
    pads.filter(|pad| !looks(pad)).collect()
}

fn pin_name(part: &Part, pad: &Pad) -> String {
    let number = pad.number.as_deref().unwrap_or_default();
    format!("{}.{number}", part.reference)
}

/// A pin in the settings that is not on the board is a typo.
fn unknown_pins(model: &Model<'_>, sense_pins: &[String]) -> Vec<Finding> {
    let parts = model.parts.iter();
    let names = parts.flat_map(|part| part.pads.iter().map(|pad| pin_name(part, pad)));
    let names: BTreeSet<String> = names.collect();
    let known: Vec<&str> = names.iter().map(String::as_str).collect();
    let wrong = sense_pins.iter().filter(|name| !names.contains(*name));
    wrong
        .map(|name| format!("sensePins: {}", unknown("pin", name, &known)))
        .map(|text| Finding::new(TestStatus::Warning, text))
        .collect()
}

fn rails_of<'p>(pads: &[&'p Pad]) -> Vec<&'p str> {
    let mut rails: Vec<&str> = Vec::new();
    for pad in pads {
        if !rails.contains(&pad.net.as_str()) {
            rails.push(&pad.net);
        }
    }
    rails
}

/// Pads chained together by gaps of at most `reach`.
fn clusters<'p>(pads: &[&'p Pad], reach: f64) -> Vec<Vec<&'p Pad>> {
    let mut groups: Vec<Vec<&Pad>> = Vec::new();
    for pad in pads {
        let joined: Vec<usize> = groups
            .iter()
            .enumerate()
            .filter(|(_, group)| {
                group
                    .iter()
                    .any(|other| distance(other.at, pad.at) <= reach + 1e-9)
            })
            .map(|(index, _)| index)
            .collect();
        let mut merged = vec![*pad];
        for index in joined.into_iter().rev() {
            merged.extend(groups.swap_remove(index));
        }
        groups.push(merged);
    }
    groups
}

/// The capacitor whose rail pad is closest to any pad of the cluster.
fn nearest_cap<'p>(
    cluster: &[&'p Pad],
    caps: &[&'p Part],
    rail: &str,
) -> Option<(&'p Pad, &'p Part, f64)> {
    let mut best: Option<(&Pad, &Part, f64)> = None;
    for cap in caps {
        for cap_pad in cap.pads.iter().filter(|pad| pad.net == rail) {
            for pad in cluster {
                let gap = distance(pad.at, cap_pad.at);
                if best.is_none_or(|(_, _, so_far)| gap < so_far) {
                    best = Some((pad, cap, gap));
                }
            }
        }
    }
    best
}

fn pad_label(reference: &str, pad: &Pad) -> String {
    match &pad.number {
        Some(number) if !number.is_empty() => format!("{reference} pad {number}"),
        _ => reference.to_string(),
    }
}

/// On boards with planes the capacitor's ground pad needs a via to the
/// planes: a ground via, or one on the rail it decouples.
fn via_findings(
    model: &Model<'_>,
    caps: &[&Part],
    placed: &BTreeSet<(&str, &str)>,
    settings: &Settings,
) -> Vec<Finding> {
    if model.board.copper_layers.len() <= 2 || model.barrels().next().is_none() {
        return Vec::new();
    }
    let ground = model.ground_points(2.0);
    let mut findings = Vec::new();
    for (reference, rail) in placed {
        let Some(cap) = caps.iter().find(|cap| cap.reference == *reference) else {
            continue;
        };
        let rail_vias: Vec<Point> = model
            .barrels()
            .filter(|via| via.net == *rail)
            .map(|via| via.at)
            .collect();
        let nearest = cap
            .pads
            .iter()
            .filter(|pad| is_ground(&pad.net))
            .filter_map(|pad| {
                let rail_gap = rail_vias
                    .iter()
                    .map(|at| distance(*at, pad.at))
                    .min_by(f64::total_cmp);
                let gap = match (ground.nearest(pad.at), rail_gap) {
                    (Some(left), Some(right)) => left.min(right),
                    (left, right) => left.or(right)?,
                };
                Some((gap, pad))
            })
            .min_by(|left, right| left.0.total_cmp(&right.0));
        match nearest {
            None => findings.push(
                Finding::new(
                    TestStatus::Warning,
                    format!("{reference} has no ground or {rail} via on the board"),
                )
                .part(reference)
                .net(rail)
                .at(cap.center),
            ),
            Some((gap, pad)) if gap + 1e-6 >= settings.via_mm => findings.push(
                Finding::new(
                    TestStatus::Warning,
                    format!(
                        "{reference} ground pad is {gap:.2} mm from the nearest ground or {rail} via"
                    ),
                )
                .part(reference)
                .pad(pad.number.as_deref())
                .net(&pad.net)
                .other_net(rail)
                .at(pad.at)
                .measured(gap, settings.via_mm, "mm"),
            ),
            Some(_) => {}
        }
    }
    findings
}

/// Warns when the schematic gives values for the rail's capacitors and none
/// is small enough to decouple high frequencies.
fn hf_finding(model: &Model<'_>, caps: &[&Part], rail: &str, hf_max_uf: f64) -> Option<Finding> {
    let values: Vec<f64> = caps
        .iter()
        .filter(|cap| cap.pads.iter().any(|pad| pad.net == rail))
        .filter_map(|cap| farads(model.design.values.get(&cap.reference)?))
        .collect();
    let smallest_uf = values.into_iter().min_by(f64::total_cmp)? * 1e6;
    if smallest_uf <= hf_max_uf * (1.0 + 1e-9) {
        return None;
    }
    let text = format!("{rail} has no capacitor of {hf_max_uf} µF or less");
    Some(
        Finding::new(TestStatus::Warning, text)
            .net(rail)
            .measured(smallest_uf, hf_max_uf, "µF"),
    )
}

fn farads(value: &str) -> Option<f64> {
    let quantity = parse_quantity(value).ok()?;
    (quantity.dimension == Dimension::Farad).then_some(quantity.si)
}

#[cfg(test)]
mod tests {
    use super::super::model::Design;
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::{BoardGeometry, Point};
    use serde_json::json;

    #[test]
    fn decoupling_distance_uses_the_default_and_a_settings_override() {
        let mut board = quiet();
        board.shapes.push(pad("U1", "+3V3", Point::new(10.0, 10.0)));
        board.shapes.push(pad("U1", "GND", Point::new(11.0, 10.0)));
        board.shapes.push(pad("C1", "+3V3", Point::new(19.2, 10.0)));
        board.shapes.push(pad("C1", "GND", Point::new(20.0, 10.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "decoupling");
        assert_eq!(found.status, TestStatus::Failed, "{:?}", found.details);
        let lines = run(
            &board,
            &spec_with(
                "decoupling",
                json!({ "failMm": 20, "missingMm": 30, "warnMm": 20 }),
            ),
        );
        assert_eq!(line(&lines, "decoupling").status, TestStatus::Passed);
    }

    #[test]
    fn a_signal_net_is_not_a_decoupling_rail() {
        let mut board = quiet();
        board
            .shapes
            .push(pad("U1", "SPI_MOSI", Point::new(10.0, 10.0)));
        board.shapes.push(pad("U1", "GND", Point::new(11.0, 10.0)));
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "decoupling").status, TestStatus::Passed);
    }

    #[test]
    fn an_avdd_pin_without_a_capacitor_fails() {
        let mut board = quiet();
        board.shapes.push(pad("U1", "AVDD", Point::new(10.0, 10.0)));
        board.shapes.push(pad("U1", "AVSS", Point::new(11.0, 10.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "decoupling");
        assert_eq!(found.status, TestStatus::Failed, "{:?}", found.details);
        assert!(found.texts()[0].contains("AVDD"), "{:?}", found.details);
        // A capacitor from AVDD to AVSS counts: AVSS is ground.
        board.shapes.push(pad("C1", "AVDD", Point::new(10.0, 12.0)));
        board.shapes.push(pad("C1", "AVSS", Point::new(11.0, 12.0)));
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "decoupling").status, TestStatus::Passed);
    }

    #[test]
    fn an_enable_net_is_not_a_rail_that_needs_decoupling() {
        let mut board = quiet();
        board
            .shapes
            .push(pad("U1", "5V_EN", Point::new(10.0, 10.0)));
        board.shapes.push(pad("U1", "GND", Point::new(11.0, 10.0)));
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "decoupling").status, TestStatus::Passed);
    }

    #[test]
    fn a_pin_that_only_looks_at_a_rail_needs_no_capacitor() {
        // The VBUS pin of a USB controller, far from the capacitors.
        let mut board = quiet();
        for (number, net, x) in [
            ("1", "+3V3", 10.0),
            ("2", "GND", 11.0),
            ("36", "USB_VBUS", 14.0),
        ] {
            board
                .shapes
                .extend(numbered("U1", number, net, Point::new(x, 10.0)));
        }
        board.shapes.push(pad("C1", "+3V3", Point::new(10.0, 12.0)));
        board.shapes.push(pad("C1", "GND", Point::new(11.0, 12.0)));
        let found = |types: &[(&str, &str)], settings| {
            let types = types
                .iter()
                .map(|(pin, kind)| (pin.to_string(), kind.to_string()));
            let design = Design {
                pin_types: types.collect(),
                ..Design::default()
            };
            let lines = run_with_design(&board, &design, &spec_with("decoupling", settings));
            let found = line(&lines, "decoupling").details.iter();
            found.map(|found| found.text.clone()).collect::<Vec<_>>()
        };
        let lacks = ["U1 has no decoupling capacitor on USB_VBUS"];
        assert_eq!(found(&[], json!({})), lacks);
        let types = [("U1.1", "power_in"), ("U1.36", "input")];
        assert!(found(&types, json!({})).is_empty());
        // A symbol whose pins are all inputs says nothing about them.
        let types = [("U1.1", "input"), ("U1.36", "input")];
        assert_eq!(found(&types, json!({})), lacks);
        // The setting is for such a symbol.
        assert!(found(&[], json!({ "sensePins": ["U1.36"] })).is_empty());
        let typo = found(&types, json!({ "sensePins": ["U1.63"] }));
        assert_eq!(typo.len(), 2, "{typo:?}");
        assert!(typo[1].starts_with("sensePins: no pin 'U1.63'"), "{typo:?}");
    }

    fn mcu_with_far_pin() -> BoardGeometry {
        let mut board = quiet();
        let mut near = numbered("U1", "1", "+3V3", Point::new(10.0, 10.0));
        near.extend(numbered("U1", "2", "+3V3", Point::new(10.0, 11.0)));
        near.extend(numbered("U1", "3", "GND", Point::new(11.0, 10.0)));
        near.extend(numbered("U1", "9", "+3V3", Point::new(30.0, 10.0)));
        board.shapes.extend(near);
        board.shapes.push(pad("C1", "+3V3", Point::new(9.0, 12.0)));
        board.shapes.push(pad("C1", "GND", Point::new(9.0, 13.0)));
        board
    }

    fn numbered(
        reference: &str,
        number: &str,
        net: &str,
        at: Point,
    ) -> Vec<pcbcraft_domain::geometry::Shape> {
        numbered_pad(reference, number, net, at, &["F.Cu"])
    }

    #[test]
    fn every_power_pin_group_needs_its_own_capacitor() {
        let board = mcu_with_far_pin();
        let lines = run(&board, &spec_only());
        let found = line(&lines, "decoupling");
        assert_eq!(found.status, TestStatus::Failed, "{:?}", found.details);
        assert_eq!(found.details.len(), 1, "{:?}", found.details);
        assert!(
            found.texts()[0].starts_with("U1 pad 9 to C1"),
            "{:?}",
            found.details
        );
        let mut board = board;
        board.shapes.push(pad("C2", "+3V3", Point::new(30.0, 12.0)));
        board.shapes.push(pad("C2", "GND", Point::new(31.0, 12.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "decoupling");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }

    #[test]
    fn a_rail_with_only_bulk_capacitors_warns() {
        let mut board = quiet();
        board.shapes.push(pad("U1", "+3V3", Point::new(10.0, 10.0)));
        board.shapes.push(pad("U1", "GND", Point::new(11.0, 10.0)));
        board.shapes.push(pad("C1", "+3V3", Point::new(10.0, 12.0)));
        board.shapes.push(pad("C1", "GND", Point::new(11.0, 12.0)));
        let lines = run_with_values(&board, &[("C1", "10uF")], &spec_only());
        let found = line(&lines, "decoupling");
        assert_eq!(found.status, TestStatus::Warning, "{:?}", found.details);
        assert_eq!(found.texts(), vec!["+3V3 has no capacitor of 1 µF or less"]);
        let lines = run_with_values(&board, &[("C1", "100n")], &spec_only());
        assert_eq!(line(&lines, "decoupling").status, TestStatus::Passed);
        // Unreadable or missing values skip the value rule.
        let lines = run_with_values(&board, &[("C1", "DNP")], &spec_only());
        assert_eq!(line(&lines, "decoupling").status, TestStatus::Passed);
    }

    /// Four layers; U1 with a cap 1 mm away; a via near the cap's ground pad.
    fn four_layer_cap(via_net: &str) -> BoardGeometry {
        let mut board = bare();
        board.copper_layers = four_layers();
        board.shapes.push(pad("U1", "+3V3", Point::new(10.0, 10.0)));
        board.shapes.push(pad("U1", "GND", Point::new(11.0, 10.0)));
        board.shapes.push(pad("C1", "+3V3", Point::new(10.0, 11.0)));
        board.shapes.push(pad("C1", "GND", Point::new(11.0, 11.0)));
        board.shapes.push(via("GND", Point::new(60.0, 60.0)));
        board
            .shapes
            .extend(through_via(via_net, Point::new(12.0, 11.0), &four_layers()));
        board
    }

    #[test]
    fn a_signal_via_next_to_a_decoupling_capacitor_does_not_count() {
        let lines = run(&four_layer_cap("SPI_MOSI"), &spec_only());
        let found = line(&lines, "decoupling");
        assert_eq!(found.status, TestStatus::Warning, "{:?}", found.details);
        assert!(
            found.texts()[0].contains("C1 ground pad is"),
            "{:?}",
            found.details
        );
        for net in ["GND", "+3V3"] {
            let lines = run(&four_layer_cap(net), &spec_only());
            let found = line(&lines, "decoupling");
            assert_eq!(
                found.status,
                TestStatus::Passed,
                "{net} {:?}",
                found.details
            );
        }
    }
}
