//! A filter or TVS part on the nets of each connector, close to it, and
//! enough ground pins on wide connectors.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::{is_connector, is_filter};
use super::model::{pad_gap, Model, Part};
use super::nets::is_ground;
use super::{finish, looked_at, number_schema, object_schema};
use crate::ports::{Finding, TestStatus};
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
    let mut names = Vec::new();
    for connector in model.parts.iter().filter(|part| is_connector(part)) {
        let nets = signal_nets(connector);
        // One that the product does not name as a port stays inside it.
        let is_inside = model.named_port(connector) == Some(false);
        if !is_inside {
            names.push(connector.reference.as_str());
        }
        if !nets.is_empty() && !is_inside {
            let nearest = filters
                .iter()
                .filter(|filter| filter.reference != connector.reference)
                .filter_map(|filter| {
                    let gap = pad_gap(filter, connector, |left, right| {
                        left.net == right.net && nets.contains(left.net.as_str())
                    })?;
                    Some((gap, *filter))
                })
                .min_by(|left, right| left.0.total_cmp(&right.0));
            let status = if model.is_external(connector) {
                TestStatus::Failed
            } else {
                TestStatus::Warning
            };
            match nearest {
                None => findings.push(about(
                    connector,
                    status,
                    format!("{} has no EMC filter on its nets", connector.reference),
                )),
                Some((gap, filter)) if gap + 1e-6 >= settings.filter_radius_mm => findings.push(
                    about(
                        connector,
                        status,
                        format!(
                            "{} has no EMC filter within {:.0} mm; nearest filter on its nets is {gap:.1} mm away",
                            connector.reference, settings.filter_radius_mm
                        ),
                    )
                    .other_part(&filter.reference)
                    .measured(gap, settings.filter_radius_mm, "mm"),
                ),
                Some(_) => {}
            }
        }
        let Pins {
            total,
            ground,
            signal,
        } = pins(model, connector);
        if (total as u32) < settings.min_pins {
            continue;
        }
        let divisor = settings.signal_divisor.max(1);
        let needed = settings
            .min_ground_pins
            .max((signal as u32).div_ceil(divisor));
        if signal > 2 && (ground as u32) < needed {
            findings.push(
                about(
                    connector,
                    TestStatus::Warning,
                    format!(
                        "{} has {ground} ground pins for {signal} signal pins; want at least {needed}",
                        connector.reference
                    ),
                )
                .measured(ground as f64, needed.into(), "pins"),
            );
        }
    }
    let none = match model.design.product.ports.is_some() {
        true => "no port under product.ports is a connector",
        false => "no part is recognized as a connector",
    };
    Line {
        notes: vec![looked_at(names, "connectors", none)],
        ..finish("io-filtering", findings)
    }
}

fn about(connector: &Part, status: TestStatus, text: String) -> Finding {
    Finding::new(status, text)
        .part(&connector.reference)
        .at(connector.center)
}

fn signal_nets(part: &Part) -> BTreeSet<&str> {
    part.pads
        .iter()
        .map(|pad| pad.net.as_str())
        .filter(|net| is_signal(net))
        .collect()
}

#[derive(Default)]
struct Pins {
    total: usize,
    ground: usize,
    /// Connected pins that carry neither ground nor a supply.
    signal: usize,
}

/// Pins of a connector, counting each pad number once.
fn pins(model: &Model<'_>, part: &Part) -> Pins {
    let mut pins = Pins::default();
    for pad in part.pins() {
        pins.total += 1;
        if is_ground(&pad.net) {
            pins.ground += 1;
        } else if is_signal(&pad.net) && !model.is_power(&pad.net) {
            pins.signal += 1;
        }
    }
    pins
}

/// A connected net other than ground.
fn is_signal(net: &str) -> bool {
    !net.is_empty() && !is_ground(net) && !net.starts_with("unconnected-")
}

#[cfg(test)]
mod tests {
    use super::super::model::Design;
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use crate::product::Port;
    use pcbcraft_domain::geometry::{BoardGeometry, FootprintName, Point};

    fn usb(board: &mut BoardGeometry, nets: &[&str]) {
        board
            .footprints
            .push(FootprintName::named("J1", "Connector_USB:USB_Micro-B"));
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
        assert_eq!(found.texts(), vec!["J1 has no EMC filter on its nets"]);
    }

    #[test]
    fn a_port_without_a_cable_only_warns() {
        let mut board = quiet();
        board
            .footprints
            .push(FootprintName::named("J1", "Connector_JST:JST_PH_2P"));
        for (number, net, x) in [("1", "VBAT", 10.0), ("2", "GND", 12.0)] {
            let pad = numbered_pad("J1", number, net, Point::new(x, 10.0), &["F.Cu"]);
            board.shapes.extend(pad);
        }
        let found = |port: Option<Port>| {
            let mut design = Design::default();
            let port = port.map(|port| ("J1".to_string(), port));
            design.product.ports = Some(port.into_iter().collect());
            let lines = run_with_design(&board, &design, &spec_only());
            line(&lines, "io-filtering").status
        };
        let cable = Port {
            cable: Some(1.0),
            ..Port::default()
        };
        assert_eq!(found(Some(cable)), TestStatus::Failed);
        // The battery that the user changes.
        assert_eq!(found(Some(Port::default())), TestStatus::Warning);
        assert_eq!(found(None), TestStatus::Passed);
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
            found.texts()[0].contains("nearest filter on its nets is 50.0 mm away"),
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
            found.texts(),
            vec!["J1 has 1 ground pins for 5 signal pins; want at least 2"]
        );
    }

    #[test]
    fn unconnected_and_supply_pins_need_no_ground_of_their_own() {
        let mut board = quiet();
        let mut nets = vec!["VBUS", "+3V3", "USB_D-", "USB_D+", "GND"];
        nets.extend(["unconnected-(J1-Pad6)"; 20]);
        usb(&mut board, &nets);
        ferrite(
            &mut board,
            "FB1",
            ["VBUS", "VBUS_F"],
            Point::new(10.0, 14.0),
        );
        let lines = run(&board, &spec_only());
        let found = line(&lines, "io-filtering");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }
}
