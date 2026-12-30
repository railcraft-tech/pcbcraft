//! TVS and ESD parts: close to the connector they protect, on a short way to
//! ground, and before everything else on the line.

use std::collections::BTreeSet;

use pcbcraft_domain::field::{Branch, Stack, Terminal, Wires};
use pcbcraft_domain::geometry::ways::nearest_point;
use pcbcraft_domain::geometry::{
    contains, distance, is_joined, BoardGeometry, Point, Shape, Source,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::{is_connector, is_tvs, prefix_is};
use super::model::{pad_gap, shape_center, Model, Pad, Part};
use super::nets::{is_ground, is_power};
use super::{finish, number_schema, object_schema};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

/// A pulse of 8 kV by IEC 61000-4-2 brings 1.2 µC (150 pF at 8 kV). This much to
/// ground takes it up with 1.2 V, before a clamp or behind it.
const HOLDS_A_PULSE_FARADS: f64 = 1e-6;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    max_mm: f64,
    search_mm: f64,
    /// How far around the ground pad a via is looked for.
    via_radius_mm: f64,
    /// The longest way to ground. A pulse of 8 kV by IEC 61000-4-2 rises to 30 A
    /// in less than a nanosecond, and a millimetre of track or via has about
    /// 0.7 nH. So 1.5 mm add 30 to 40 V to the voltage of the clamp.
    ground_mm: f64,
    /// How far before the clamp something may leave the line. It gets the same
    /// 30 to 40 V more there.
    branch_mm: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_mm: 15.0,
            search_mm: 50.0,
            via_radius_mm: 3.0,
            ground_mm: 1.5,
            branch_mm: 1.5,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "maxMm": number_schema(),
        "searchMm": number_schema(),
        "viaRadiusMm": number_schema(),
        "groundMm": number_schema(),
        "branchMm": number_schema()
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    let parts = |wanted: fn(&Part) -> bool| -> Vec<&Part> {
        model.parts.iter().filter(|part| wanted(part)).collect()
    };
    let (connectors, clamps) = (parts(is_connector), parts(is_tvs));
    let mut findings = Vec::new();
    for device in &clamps {
        let Some((gap, connector)) = protected(device, &connectors) else {
            continue;
        };
        if gap > settings.search_mm + 1e-6 {
            continue;
        }
        if gap + 1e-6 > settings.max_mm {
            let text = format!("{} is {gap:.1} mm from {connector}", device.reference);
            findings.push(
                Finding::new(TestStatus::Warning, text)
                    .part(&device.reference)
                    .other_part(connector)
                    .at(device.center)
                    .measured(gap, settings.max_mm, "mm"),
            );
        }
        findings.extend(ground_finding(model, device, settings));
    }
    findings.extend(branches(model, settings, &connectors, &clamps));
    finish("esd-path", findings)
}

/// The connector a clamp protects and the distance between their pads: the
/// nearest one on a shared line, else the nearest one at all.
fn protected<'a>(device: &Part, connectors: &[&'a Part]) -> Option<(f64, &'a str)> {
    let nearest = |shared: bool| {
        connectors
            .iter()
            .filter_map(|connector| {
                let gap = pad_gap(device, connector, |left, right| {
                    !shared
                        || (left.net == right.net && !left.net.is_empty() && !is_ground(&left.net))
                })?;
                Some((gap, connector.reference.as_str()))
            })
            .min_by(|left, right| left.0.total_cmp(&right.0))
    };
    nearest(true).or_else(|| nearest(false))
}

/// What is wrong with the best way of a clamp to ground. A clamp between two
/// lines has no ground of its own.
fn ground_finding(model: &Model<'_>, device: &Part, settings: &Settings) -> Option<Finding> {
    let grounds = device.pads.iter().filter(|pad| is_ground(&pad.net));
    let ways = grounds.map(|pad| {
        let mm = way_to_ground(model, device, pad, settings.via_radius_mm);
        (mm.unwrap_or(f64::INFINITY), pad)
    });
    let (mm, pad) = ways.min_by(|left, right| left.0.total_cmp(&right.0))?;
    if mm <= settings.ground_mm + 1e-6 {
        return None;
    }
    let reference = &device.reference;
    let finding = if mm.is_finite() {
        let text = format!(
            "{reference} has {mm:.1} mm of track and via to the ground plane, more than {} mm",
            settings.ground_mm
        );
        Finding::new(TestStatus::Warning, text).measured(mm, settings.ground_mm, "mm")
    } else {
        let text = format!(
            "{reference} has no copper to a ground via within {:.0} mm",
            settings.via_radius_mm
        );
        Finding::new(TestStatus::Failed, text)
    };
    let finding = finding.part(reference).pad(pad.number.as_deref());
    Some(finding.net(&pad.net).at(pad.at))
}

/// The millimetres of track and via between a ground pad and the ground plane.
/// Ways side by side count as less than one of them. `None` when no copper leads
/// to a via within `radius`.
fn way_to_ground(model: &Model<'_>, device: &Part, pad: &Pad, radius: f64) -> Option<f64> {
    let is_net = |shape: &&Shape| shape.net.as_deref() == Some(pad.net.as_str());
    let shapes = || model.board.shapes.iter().filter(is_net);
    let own = shapes().find(|shape| {
        shape.source == Source::Pad
            && shape.reference.as_deref() == Some(device.reference.as_str())
            && distance(shape_center(shape), pad.at) < 1e-6
    })?;
    let is_near =
        |shape: &&Shape| distance(nearest_point(&shape.occupied, pad.at), pad.at) <= radius;
    let copper = shapes()
        .filter(|shape| shape.layer == own.layer && !std::ptr::eq(*shape, own))
        .filter(|shape| matches!(shape.source, Source::Track | Source::Via | Source::Pad))
        .filter(is_near);
    let small = BoardGeometry {
        shapes: std::iter::once(own).chain(copper).cloned().collect(),
        copper_layers: model.board.copper_layers.clone(),
        ..BoardGeometry::default()
    };
    let barrels: Vec<(usize, Point)> = small
        .shapes
        .iter()
        .enumerate()
        .filter(|(_, shape)| shape.source != Source::Track)
        .map(|(index, shape)| (index, shape_center(shape)))
        .filter(|(_, at)| distance(*at, pad.at) <= radius)
        .filter(|(_, at)| model.barrels().any(|own| distance(own.at, *at) < 1e-6))
        .collect();
    let mut through_pours = Vec::new();
    for pour in shapes().filter(|shape| shape.source == Source::Zone && shape.layer == own.layer) {
        if !is_joined(&own.occupied, &pour.occupied) {
            continue;
        }
        for (index, at) in &barrels {
            if is_joined(&small.shapes[*index].occupied, &pour.occupied) {
                let gap = match contains(&own.occupied, *at) {
                    true => 0.0,
                    false => distance(nearest_point(&own.occupied, *at), *at),
                };
                through_pours.push(([0, *index], gap));
            }
        }
    }
    let depth = model.ground_depth(&own.layer);
    let ends: Vec<(usize, f64)> = barrels.iter().map(|(index, _)| (*index, depth)).collect();
    let stack = Stack::of(&small, model.facts).ok()?;
    Wires::new(&small, &stack, &pad.net).millimetres(0, &through_pours, &ends)
}

/// The lines on which something hangs before the clamp. The pulse comes there
/// first, and the clamp cannot hold it off. On a supply its capacitors do.
fn branches(
    model: &Model<'_>,
    settings: &Settings,
    connectors: &[&Part],
    clamps: &[&Part],
) -> Vec<Finding> {
    let Ok(stack) = Stack::of(model.board, model.facts) else {
        return Vec::new();
    };
    let pads = clamps.iter().flat_map(|clamp| &clamp.pads);
    let nets: BTreeSet<&str> = pads
        .map(|pad| pad.net.as_str())
        .filter(|net| !net.is_empty() && !is_ground(net) && !is_supply(model, net))
        .collect();
    let line = |net: &str| {
        let on = |left: &Pad, right: &Pad| left.net == net && right.net == net;
        let pairs = connectors.iter().flat_map(|connector| {
            let own = clamps.iter();
            own.filter_map(move |clamp| Some((pad_gap(connector, clamp, on)?, *connector, *clamp)))
        });
        let (gap, connector, clamp) = pairs.min_by(|left, right| left.0.total_cmp(&right.0))?;
        if gap > settings.search_mm + 1e-6 {
            return None;
        }
        let wires = Wires::new(model.board, &stack, net);
        let [from, to] = [connector, clamp].map(|part| terminal(model, part, net));
        let others = model.parts.iter().filter(|part| needs_a_clamp(part));
        let mut early: Vec<(Branch, &Part)> = others
            .filter(|part| part.pads.iter().any(|pad| pad.net == net))
            .filter_map(|part| Some((wires.branch(&from, &to, &terminal(model, part, net))?, part)))
            .filter(|(branch, _)| branch.before_end > settings.branch_mm + 1e-6)
            .collect();
        early.sort_by(|left, right| right.0.before_end.total_cmp(&left.0.before_end));
        let (branch, first) = early.first()?;
        let names: Vec<&str> = early
            .iter()
            .map(|(_, part)| part.reference.as_str())
            .collect();
        let text = format!(
            "{net} branches off to {} {:.1} mm before the clamp {}",
            names.join(", "),
            branch.before_end,
            clamp.reference
        );
        let finding = Finding::new(TestStatus::Warning, text)
            .part(&first.reference)
            .other_part(&clamp.reference)
            .net(net)
            .at(branch.at.unwrap_or(clamp.center));
        Some(finding.measured(branch.before_end, settings.branch_mm, "mm"))
    };
    nets.into_iter().filter_map(line).collect()
}

/// A capacitor may stand before the clamp, and a test point has nothing behind it.
fn needs_a_clamp(part: &Part) -> bool {
    !is_connector(part) && !is_tvs(part) && !prefix_is(&part.reference, &["C", "TP"])
}

/// A net with the name of a supply, or with the capacitors of one.
fn is_supply(model: &Model<'_>, net: &str) -> bool {
    let to_ground = |part: &&Part| {
        let has = |wanted: &dyn Fn(&str) -> bool| part.pads.iter().any(|pad| wanted(&pad.net));
        prefix_is(&part.reference, &["C"]) && has(&|own| own == net) && has(&is_ground)
    };
    let capacitors = model.parts.iter().filter(to_ground);
    let farads: f64 = capacitors.filter_map(|part| model.farads(part)).sum();
    is_power(net) || farads + 1e-12 >= HOLDS_A_PULSE_FARADS
}

fn terminal(model: &Model<'_>, part: &Part, net: &str) -> Terminal {
    let shapes = model.board.shapes.iter().enumerate();
    let own = shapes.filter(|(_, shape)| {
        shape.source == Source::Pad
            && shape.net.as_deref() == Some(net)
            && shape.reference.as_deref() == Some(part.reference.as_str())
    });
    Terminal {
        name: part.reference.clone(),
        shapes: own.map(|(index, _)| index).collect(),
        amps: 0.0,
        at: None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::evaluate;
    use super::super::model::Design;
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::{BoardGeometry, FootprintName, Point, Shape};

    /// A pin on `net` and a ground pin beside it.
    fn connector(board: &mut BoardGeometry, reference: &str, net: &str, at: Point) {
        board.shapes.push(pad(reference, net, at));
        board
            .shapes
            .push(pad(reference, "GND", Point::new(at.x, at.y - 2.0)));
    }

    /// A connector at 10,10 and a clamp `D1` with its line pad at 14,10 and its
    /// ground pad at 15,10, on a board of four layers.
    fn clamped() -> BoardGeometry {
        let mut board = bare();
        board.copper_layers = four_layers();
        let plane = zone("GND", "In1.Cu", Point::new(50.0, 40.0), 100.0, 80.0);
        board.shapes.push(plane);
        board
            .footprints
            .push(FootprintName::named("D1", "Package_TO_SOT_SMD:SOT-23_TVS"));
        connector(&mut board, "J1", "DATA", Point::new(10.0, 10.0));
        board.shapes.push(pad("D1", "DATA", Point::new(14.0, 10.0)));
        board.shapes.push(pad("D1", "GND", Point::new(15.0, 10.0)));
        board
    }

    fn wire(net: &str, from: (f64, f64), to: (f64, f64)) -> Shape {
        let [from, to] = [from, to].map(|(x, y)| Point::new(x, y));
        segment_track(net, "F.Cu", from, to, 0.3)
    }

    fn found(board: &BoardGeometry) -> (TestStatus, Vec<String>) {
        let lines = run_with_facts(board, &stackup(&[0.2, 1.2, 0.2]), &spec_only());
        let line = line(&lines, "esd-path");
        let texts = line.texts().into_iter().map(str::to_string);
        (line.status, texts.collect())
    }

    #[test]
    fn one_via_close_to_a_clamp_is_enough() {
        let mut board = clamped();
        board.shapes.push(wire("GND", (15.0, 10.0), (16.0, 10.0)));
        board.shapes.push(via("GND", Point::new(16.0, 10.0)));
        assert_eq!(found(&board), (TestStatus::Passed, vec![]));
    }

    #[test]
    fn a_long_way_to_ground_is_a_warning_however_many_vias_it_has() {
        let mut board = clamped();
        board.shapes.push(wire("GND", (15.0, 10.0), (17.0, 10.0)));
        for y in [9.7, 10.3] {
            board.shapes.push(via("GND", Point::new(17.0, y)));
        }
        let (status, texts) = found(&board);
        assert_eq!(status, TestStatus::Warning);
        assert_eq!(
            texts,
            ["D1 has 1.8 mm of track and via to the ground plane, more than 1.5 mm"]
        );
        // Two ways of their own are half as long as one.
        let mut two = clamped();
        for y in [8.0, 12.0] {
            two.shapes.push(wire("GND", (15.0, 10.0), (15.0, y)));
            two.shapes.push(via("GND", Point::new(15.0, y)));
        }
        assert_eq!(found(&two).0, TestStatus::Passed);
    }

    #[test]
    fn a_clamp_without_a_way_to_a_ground_via_fails() {
        let mut board = clamped();
        assert_eq!(found(&board).0, TestStatus::Failed);
        // The via of a neighbour is near, but no copper leads to it.
        board.shapes.push(via("GND", Point::new(15.0, 11.5)));
        assert_eq!(
            found(&board),
            (
                TestStatus::Failed,
                vec!["D1 has no copper to a ground via within 3 mm".into()]
            )
        );
        // A pour around both is a way.
        let pour = zone("GND", "F.Cu", Point::new(15.0, 11.0), 3.0, 3.0);
        board.shapes.push(pour);
        assert_eq!(found(&board).0, TestStatus::Passed);
    }

    #[test]
    fn a_line_goes_through_the_clamp_before_it_goes_on() {
        let mut board = clamped();
        board.shapes.push(wire("GND", (15.0, 10.0), (16.0, 10.0)));
        board.shapes.push(via("GND", Point::new(16.0, 10.0)));
        board.shapes.push(wire("DATA", (10.0, 10.0), (14.0, 10.0)));
        board.shapes.push(pad("R1", "DATA", Point::new(14.0, 20.0)));
        board.shapes.push(pad("R1", "RX", Point::new(15.0, 20.0)));
        let behind = wire("DATA", (14.0, 10.0), (14.0, 20.0));
        board.shapes.push(behind);
        assert_eq!(found(&board), (TestStatus::Passed, vec![]));
        // The same line, but it leaves 3 mm before the clamp.
        *board.shapes.last_mut().unwrap() = wire("DATA", (11.0, 10.0), (14.0, 20.0));
        let (status, texts) = found(&board);
        assert_eq!(status, TestStatus::Warning);
        assert_eq!(
            texts,
            ["DATA branches off to R1 3.0 mm before the clamp D1"]
        );
        // A capacitor may stand before the clamp.
        for shape in &mut board.shapes {
            if shape.reference.as_deref() == Some("R1") {
                shape.reference = Some("C1".into());
            }
        }
        assert_eq!(found(&board).0, TestStatus::Passed);
    }

    #[test]
    fn the_capacitors_of_a_supply_hold_the_pulse_wherever_the_clamp_is() {
        // The line leaves for R1 before the clamp, and C1 hangs behind it.
        let lines = |net: &str, capacitor: &str| {
            let mut board = clamped();
            board.shapes.push(wire("GND", (15.0, 10.0), (16.0, 10.0)));
            board.shapes.push(via("GND", Point::new(16.0, 10.0)));
            board.shapes.push(wire("DATA", (10.0, 10.0), (14.0, 10.0)));
            board.shapes.push(wire("DATA", (11.0, 10.0), (14.0, 20.0)));
            board.shapes.push(pad("R1", "DATA", Point::new(14.0, 20.0)));
            board.shapes.push(pad("C1", "DATA", Point::new(14.0, 10.8)));
            board.shapes.push(pad("C1", "GND", Point::new(15.0, 12.0)));
            for shape in &mut board.shapes {
                if shape.net.as_deref() == Some("DATA") {
                    shape.net = Some(net.into());
                }
            }
            let values = [("C1".to_string(), capacitor.to_string())];
            let design = Design {
                values: values.into(),
                ..Design::default()
            };
            let facts = stackup(&[0.2, 1.2, 0.2]);
            let lines = evaluate(&board, &facts, &design, &spec_only()).unwrap();
            line(&lines, "esd-path").status
        };
        assert_eq!(lines("DATA", "10nF 50V"), TestStatus::Warning);
        assert_eq!(lines("VDC", "1uF 50V"), TestStatus::Passed);
        assert_eq!(lines("+12V", "10nF 50V"), TestStatus::Passed);
    }

    #[test]
    fn a_clamp_is_measured_to_the_connector_it_protects() {
        let mut board = quiet();
        board
            .footprints
            .push(FootprintName::named("D1", "Package_TO_SOT_SMD:SOT-23_TVS"));
        connector(&mut board, "J1", "SDA", Point::new(12.0, 10.0));
        connector(&mut board, "J2", "USB_D+", Point::new(44.0, 10.0));
        board
            .shapes
            .push(pad("D1", "USB_D+", Point::new(14.0, 10.0)));
        let lines = run(&board, &spec_only());
        // No ground pad, so nothing about vias.
        assert_eq!(
            line(&lines, "esd-path").texts(),
            vec!["D1 is 30.0 mm from J2"]
        );
    }
}
