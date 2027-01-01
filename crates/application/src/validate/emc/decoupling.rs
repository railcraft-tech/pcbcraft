//! A decoupling capacitor next to every power pin (or tight group of power
//! pins) of each IC, a ground or rail via next to that capacitor on boards
//! with planes, and at least one fast capacitor per rail.

use std::collections::BTreeSet;

use pcbcraft_domain::electrical::is_small_case;
use pcbcraft_domain::geometry::{distance, Point};
use pcbcraft_domain::names::unknown;
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::prefix_is;
use super::model::{Model, Pad, Part, LEAST_FARADS};
use super::nets::{is_ground, is_power};
use super::{finish, looked_at, number_schema, object_schema, string_list_schema};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::{some, Line};

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    warn_mm: f64,
    fail_mm: f64,
    missing_mm: f64,
    via_mm: f64,
    /// Power pads of one rail closer than this share a capacitor.
    cluster_mm: f64,
    /// A rail needs at least one fast capacitor: of this value or less, or in a
    /// case of 0402 or smaller.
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
    let (small, caps): (Vec<&Part>, Vec<&Part>) = model
        .parts
        .iter()
        .filter(|part| prefix_is(&part.reference, &["C"]))
        .filter(|part| part.pads.iter().any(|pad| is_ground(&pad.net)))
        .partition(|part| {
            let farads = model.farads(part);
            farads.is_some_and(|own| own < LEAST_FARADS * (1.0 - 1e-9))
        });
    let mut placed: BTreeSet<(&str, &str)> = BTreeSet::new();
    let mut rails_seen: BTreeSet<&str> = BTreeSet::new();
    let mut chips: Vec<&str> = Vec::new();
    for ic in model
        .parts
        .iter()
        .filter(|part| prefix_is(&part.reference, &["U", "IC"]))
    {
        let supplies = supply_pads(model, ic, &settings.sense_pins);
        if !supplies.is_empty() {
            chips.push(&ic.reference);
        }
        for rail in rails_of(&supplies) {
            rails_seen.insert(rail);
            let is_on_rail = |cap: &&Part| cap.pads.iter().any(|pad| pad.net == rail);
            let on_rail: Vec<&Part> = caps.iter().copied().filter(is_on_rail).collect();
            let fast: Vec<&Part> = {
                let own = on_rail.iter().copied();
                own.filter(|cap| is_fast(model, cap, settings.hf_max_uf).unwrap_or(true))
                    .collect()
            };
            if on_rail.is_empty() {
                let too_small: Vec<String> = small
                    .iter()
                    .filter(|cap| is_on_rail(cap))
                    .map(|cap| format!("{} ({})", cap.reference, model.value(cap)))
                    .collect();
                let but = match too_small.is_empty() {
                    true => String::new(),
                    false => format!(": {} is far too small for one", some(&too_small, 3)),
                };
                let text = format!(
                    "{} has no decoupling capacitor on {rail}{but}",
                    ic.reference
                );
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
                        findings.extend(far_fast(model, &cluster, cap, &fast, rail, ic, settings));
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
    let note = looked_at(
        chips,
        "chips with a supply",
        "no part called U or IC has a pin at a net that is called like a supply",
    );
    Line {
        notes: vec![note],
        ..finish("decoupling", findings)
    }
}

/// The pads on a rail that take current from it. A pin that the symbol calls an
/// input only looks at the voltage, like the VBUS pin of a USB controller, and one
/// for a line in both directions is no supply either, unless it is called so. A
/// symbol without any supply pin does not know its pins, so it is not asked.
fn supply_pads<'p>(model: &Model<'_>, ic: &'p Part, sense_pins: &[String]) -> Vec<&'p Pad> {
    let kind = |pad: &Pad| {
        let kind = model.design.pin_types.get(&ic.pin(pad))?;
        kind.split('+').next()
    };
    let knows_its_pins = ic.pads.iter().any(|pad| kind(pad) == Some("power_in"));
    let is_line = |pad: &Pad| match kind(pad) {
        Some("input") => true,
        Some("bidirectional" | "tri_state" | "open_collector" | "open_emitter") => {
            !model.pin_name(ic, pad).is_some_and(is_power)
        }
        _ => false,
    };
    let looks = |pad: &Pad| knows_its_pins && is_line(pad) || sense_pins.contains(&ic.pin(pad));
    let pads = ic.pads.iter().filter(|pad| model.is_power(&pad.net));
    pads.filter(|pad| !looks(pad)).collect()
}

/// A pin in the settings that is not on the board is a typo.
fn unknown_pins(model: &Model<'_>, sense_pins: &[String]) -> Vec<Finding> {
    let parts = model.places();
    let names = parts.flat_map(|part| part.pads.iter().map(|pad| part.pin(pad)));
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

/// Whether a capacitor is good for high frequencies. `None` when neither its
/// case nor its value says it.
fn is_fast(model: &Model<'_>, capacitor: &Part, hf_max_uf: f64) -> Option<bool> {
    if is_small_case(&capacitor.footprint) {
        return Some(true);
    }
    let farads = model.farads(capacitor)?;
    Some(farads <= hf_max_uf * 1e-6 * (1.0 + 1e-9))
}

/// A large capacitor stands beside the pins, and the fast one of the rail is
/// somewhere else on the board.
fn far_fast(
    model: &Model<'_>,
    cluster: &[&Pad],
    beside: &Part,
    fast: &[&Part],
    rail: &str,
    ic: &Part,
    settings: &Settings,
) -> Option<Finding> {
    if fast.iter().any(|cap| cap.reference == beside.reference) {
        return None;
    }
    let (pad, cap, gap) = nearest_cap(cluster, fast, rail)?;
    if gap + 1e-6 < settings.missing_mm {
        return None;
    }
    let text = format!(
        "{} has only {} ({}) beside it on {rail}: the nearest one of {} µF or less, or in 0402 or smaller, is {}, {gap:.1} mm away",
        pad_label(&ic.reference, pad),
        beside.reference,
        model.value(beside),
        settings.hf_max_uf,
        cap.reference
    );
    Some(
        Finding::new(TestStatus::Warning, text)
            .part(&ic.reference)
            .pad(pad.number.as_deref())
            .other_part(&cap.reference)
            .net(rail)
            .at(pad.at)
            .measured(gap, settings.missing_mm, "mm"),
    )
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
/// of them is fast.
fn hf_finding(model: &Model<'_>, caps: &[&Part], rail: &str, hf_max_uf: f64) -> Option<Finding> {
    let is_on_rail = |cap: &&&Part| cap.pads.iter().any(|pad| pad.net == rail);
    let on_rail: Vec<&Part> = caps.iter().filter(is_on_rail).copied().collect();
    let has_fast = on_rail
        .iter()
        .any(|cap| is_fast(model, cap, hf_max_uf) == Some(true));
    let values = on_rail.iter().filter_map(|cap| model.farads(cap));
    let smallest_uf = values.min_by(f64::total_cmp)? * 1e6;
    if has_fast {
        return None;
    }
    let text =
        format!("{rail} has no capacitor of {hf_max_uf} µF or less, and none in 0402 or smaller");
    Some(
        Finding::new(TestStatus::Warning, text)
            .net(rail)
            .measured(smallest_uf, hf_max_uf, "µF"),
    )
}

#[cfg(test)]
mod tests {
    use super::super::model::Design;
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::{BoardGeometry, FootprintName, Point};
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

    /// `U1` on `+3V3`, and capacitors with a value as far away from it.
    fn supplied(caps: &[(&str, &str, f64)], unfitted: &[&str]) -> (TestStatus, String) {
        let mut board = quiet();
        board.shapes.push(pad("U1", "+3V3", Point::new(10.0, 10.0)));
        board.shapes.push(pad("U1", "GND", Point::new(11.0, 10.0)));
        for (reference, _, away) in caps {
            let at = |y: f64| Point::new(10.0 + away, y);
            board.shapes.push(pad(reference, "+3V3", at(10.0)));
            board.shapes.push(pad(reference, "GND", at(11.0)));
        }
        let values = caps.iter();
        let values = values.map(|(name, value, _)| (name.to_string(), value.to_string()));
        let design = Design {
            values: values.collect(),
            unfitted: unfitted.iter().map(|own| own.to_string()).collect(),
            ..Design::default()
        };
        let lines = run_with_design(&board, &design, &spec_only());
        let found = line(&lines, "decoupling");
        (found.status, found.texts().join("; "))
    }

    #[test]
    fn a_capacitor_counts_by_its_value_and_only_when_it_is_fitted() {
        assert_eq!(supplied(&[("C1", "100nF", 3.0)], &[]).0, TestStatus::Passed);
        assert_eq!(supplied(&[("C1", "10nF", 3.0)], &[]).0, TestStatus::Passed);
        assert_eq!(
            supplied(&[("C1", "22pF", 3.0)], &[]),
            (
                TestStatus::Failed,
                "U1 has no decoupling capacitor on +3V3: C1 (22pF) is far too small for one".into()
            )
        );
        assert_eq!(
            supplied(&[("C1", "100nF", 3.0)], &["C1"]),
            (
                TestStatus::Failed,
                "U1 has no decoupling capacitor on +3V3".into()
            )
        );
    }

    #[test]
    fn a_large_capacitor_at_the_pins_does_not_hide_a_fast_one_far_away() {
        let with = |away| supplied(&[("C1", "100uF", 3.0), ("C2", "100nF", away)], &[]);
        assert_eq!(with(9.0).0, TestStatus::Passed);
        assert_eq!(
            with(40.0),
            (
                TestStatus::Warning,
                "U1 has only C1 (100uF) beside it on +3V3: the nearest one of 1 µF or less, or in 0402 or smaller, is C2, 40.0 mm away".into()
            )
        );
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
    fn a_line_at_the_level_of_a_rail_needs_no_capacitor() {
        let mut board = quiet();
        for (number, net) in [("1", "I2C0_SDA_1V8"), ("2", "CONN_RX_3V3"), ("3", "M2_3V3")] {
            let at = Point::new(20.0, 20.0);
            board
                .shapes
                .extend(numbered_pad("U1", number, net, at, &["F.Cu"]));
        }
        let found = |types: &[(&str, &str)]| {
            let own = types.iter();
            let own = own.map(|(pin, kind)| (pin.to_string(), kind.to_string()));
            let design = Design {
                pin_types: own.collect(),
                ..Design::default()
            };
            let lines = run_with_design(&board, &design, &spec_only());
            line(&lines, "decoupling").texts().join("; ")
        };
        assert_eq!(found(&[]), "U1 has no decoupling capacitor on M2_3V3");
        // The pins know it better than the names.
        let types = [("U1.2", "power_in"), ("U1.3", "bidirectional")];
        let said = "U1 has no decoupling capacitor on CONN_RX_3V3";
        assert_eq!(found(&types), said);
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
        assert_eq!(
            found.texts(),
            vec!["+3V3 has no capacitor of 1 µF or less, and none in 0402 or smaller"]
        );
        // The case makes a capacitor fast, and not a small value.
        for (case, expected) in [
            ("Capacitor_SMD:C_0402_1005Metric", TestStatus::Passed),
            ("Capacitor_SMD:C_0603_1608Metric", TestStatus::Warning),
        ] {
            let mut board = board.clone();
            board.footprints.push(FootprintName::named("C1", case));
            let lines = run_with_values(&board, &[("C1", "4.7uF")], &spec_only());
            let found = line(&lines, "decoupling");
            assert_eq!(found.status, expected, "{case}: {:?}", found.details);
        }
        // The voltage behind the value changes nothing.
        let lines = run_with_values(&board, &[("C1", "10uF 10V")], &spec_only());
        assert_eq!(line(&lines, "decoupling").status, TestStatus::Warning);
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
