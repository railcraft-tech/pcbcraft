//! A filter or TVS part on the nets of each connector, close to it, and
//! enough ground pins on wide connectors.

use std::collections::BTreeSet;

use pcbcraft_domain::geometry::distance;
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::{is_connector, is_external, is_filter};
use super::model::{Model, Part};
use super::nets::is_ground;
use super::{finish, number_schema, object_schema};
use crate::ports::TestStatus;
use crate::validate::validator::Line;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    filter_radius_mm: f64,
    min_ground_pins: u32,
    signal_divisor: u32,
    /// Connectors with fewer pins skip the ground-pin rule; a 4-pin USB or
    /// power connector carries one ground by design.
    min_pins: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            filter_radius_mm: 25.0,
            min_ground_pins: 2,
            signal_divisor: 4,
            min_pins: 5,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "filterRadiusMm": number_schema(),
        "minGroundPins": { "type": "integer", "minimum": 0 },
        "signalDivisor": { "type": "integer", "minimum": 1 },
        "minPins": { "type": "integer", "minimum": 0 }
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    let mut findings = Vec::new();
    let filters: Vec<&Part> = model.parts.iter().filter(|part| is_filter(part)).collect();
    for connector in model.parts.iter().filter(|part| is_connector(part)) {
        let nets = signal_nets(connector);
        if !nets.is_empty() {
            let nearest = filters
                .iter()
                .filter(|filter| filter.reference != connector.reference)
                .filter(|filter| {
                    filter
                        .pads
                        .iter()
                        .any(|pad| nets.contains(pad.net.as_str()))
                })
                .map(|filter| distance(filter.center, connector.center))
                .min_by(f64::total_cmp);
            let status = if is_external(connector) {
                TestStatus::Failed
            } else {
                TestStatus::Warning
            };
            match nearest {
                None => findings.push((
                    status,
                    format!("{} has no EMC filter on its nets", connector.reference),
                )),
                Some(nearest) if nearest + 1e-6 >= settings.filter_radius_mm => findings.push((
                    status,
                    format!(
                        "{} has no EMC filter within {:.0} mm; nearest filter on its nets is {nearest:.1} mm away",
                        connector.reference, settings.filter_radius_mm
                    ),
                )),
                Some(_) => {}
            }
        }
        let (ground, signal) = pin_counts(connector);
        if ((ground + signal) as u32) < settings.min_pins {
            continue;
        }
        let divisor = settings.signal_divisor.max(1);
        let needed = settings
            .min_ground_pins
            .max((signal as u32).div_ceil(divisor));
        if signal > 2 && (ground as u32) < needed {
            findings.push((
                TestStatus::Warning,
                format!(
                    "{} has {ground} ground pins and {signal} signal pins; want at least {needed}",
                    connector.reference
                ),
            ));
        }
    }
    finish("io-filtering", findings)
}

fn signal_nets(part: &Part) -> BTreeSet<&str> {
    part.pads
        .iter()
        .map(|pad| pad.net.as_str())
        .filter(|net| !net.is_empty() && !is_ground(net) && !net.starts_with("unconnected-"))
        .collect()
}

/// `(ground, signal)` pins, counting each pad number once.
fn pin_counts(part: &Part) -> (usize, usize) {
    let mut numbers = BTreeSet::new();
    let (mut ground, mut signal) = (0, 0);
    for pad in &part.pads {
        if let Some(number) = &pad.number {
            if !numbers.insert(number.as_str()) {
                continue;
            }
        }
        if is_ground(&pad.net) {
            ground += 1;
        } else {
            signal += 1;
        }
    }
    (ground, signal)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::{BoardGeometry, FootprintName, Point};

    fn usb(board: &mut BoardGeometry, nets: &[&str]) {
        board.footprints.push(FootprintName {
            reference: "J1".into(),
            name: "Connector_USB:USB_Micro-B".into(),
        });
        for (index, net) in nets.iter().enumerate() {
            board.shapes.extend(numbered_pad(
                "J1",
                &(index + 1).to_string(),
                net,
                Point::new(10.0 + index as f64 * 0.65, 10.0),
                &["F.Cu", "B.Cu"],
            ));
        }
    }

    fn ferrite(board: &mut BoardGeometry, reference: &str, nets: [&str; 2], at: Point) {
        board.shapes.push(pad(reference, nets[0], at));
        board
            .shapes
            .push(pad(reference, nets[1], Point::new(at.x + 1.0, at.y)));
    }

    #[test]
    fn a_connector_without_any_filter_names_no_distance() {
        let mut board = quiet();
        usb(&mut board, &["VBUS", "USB_D-", "USB_D+", "GND"]);
        let lines = run(&board, &spec_only());
        let found = line(&lines, "io-filtering");
        assert_eq!(found.status, TestStatus::Failed, "{:?}", found.details);
        assert_eq!(found.details, vec!["J1 has no EMC filter on its nets"]);
    }

    #[test]
    fn a_filter_on_an_unrelated_net_does_not_protect_a_connector() {
        let mut board = quiet();
        usb(&mut board, &["VBUS", "USB_D-", "USB_D+", "GND"]);
        ferrite(
            &mut board,
            "FB1",
            ["+3V3", "+3V3_A"],
            Point::new(14.0, 10.0),
        );
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "io-filtering").status, TestStatus::Failed);
        ferrite(
            &mut board,
            "FB2",
            ["VBUS", "VBUS_F"],
            Point::new(14.0, 14.0),
        );
        let lines = run(&board, &spec_only());
        let found = line(&lines, "io-filtering");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }

    #[test]
    fn a_far_filter_on_the_connector_nets_reports_its_distance() {
        let mut board = quiet();
        usb(&mut board, &["VBUS", "USB_D-", "USB_D+", "GND"]);
        ferrite(
            &mut board,
            "FB1",
            ["VBUS", "VBUS_F"],
            Point::new(60.0, 10.0),
        );
        let lines = run(&board, &spec_only());
        let found = line(&lines, "io-filtering");
        assert_eq!(found.status, TestStatus::Failed);
        assert!(
            found.details[0].contains("nearest filter on its nets is 49.5 mm away"),
            "{:?}",
            found.details
        );
    }

    #[test]
    fn a_four_pin_connector_with_one_ground_is_fine_and_through_hole_pads_count_once() {
        let mut board = quiet();
        usb(&mut board, &["VBUS", "USB_D-", "USB_D+", "GND"]);
        ferrite(
            &mut board,
            "FB1",
            ["VBUS", "VBUS_F"],
            Point::new(14.0, 14.0),
        );
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "io-filtering").status, TestStatus::Passed);

        let mut board = quiet();
        usb(&mut board, &["VBUS", "D0", "D1", "D2", "D3", "D4", "GND"]);
        ferrite(
            &mut board,
            "FB1",
            ["VBUS", "VBUS_F"],
            Point::new(14.0, 14.0),
        );
        let lines = run(&board, &spec_only());
        let found = line(&lines, "io-filtering");
        assert_eq!(found.status, TestStatus::Warning, "{:?}", found.details);
        assert_eq!(
            found.details,
            vec!["J1 has 1 ground pins and 6 signal pins; want at least 2"]
        );
    }
}
