//! Copper area of converter switch nodes, which radiate in proportion to it.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{Outline, Source, Strips};
use serde::Deserialize;
use serde_json::{json, Value};

use super::model::Model;
use super::{finish, looked_at, number_schema, object_schema, string_list_schema, tokens};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

/// Height of the rows in which copper is added up.
const STEP_MM: f64 = 0.005;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    warn_mm2: f64,
    fail_mm2: f64,
    nets: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            warn_mm2: 25.0,
            fail_mm2: 100.0,
            nets: tokens(&["SW", "VSW", "PH", "LX", "VLX"]),
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "warnMm2": number_schema(),
        "failMm2": number_schema(),
        "nets": string_list_schema()
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    let area_by_net = areas(model, settings);
    let note = looked_at(
        area_by_net.keys().copied(),
        "switch nodes",
        "no switch node was recognized: no inductor at a pin called SW, LX, PH, or PHASE, and no net called so",
    );
    let mut findings = Vec::new();
    for (net, area) in area_by_net {
        let (status, limit) = if area + 1e-6 >= settings.fail_mm2 {
            (TestStatus::Failed, settings.fail_mm2)
        } else if area + 1e-6 >= settings.warn_mm2 {
            (TestStatus::Warning, settings.warn_mm2)
        } else {
            continue;
        };
        findings.push(
            Finding::new(status, format!("{net} copper is {area:.1} mm²"))
                .net(net)
                .measured(area, limit, "mm²"),
        );
    }
    Line {
        notes: vec![note],
        ..finish("switching-copper", findings)
    }
}

/// The tracks and pours of each switch node. Where they lie on each other on one
/// layer, there is still only one sheet of copper.
fn areas<'m>(model: &'m Model<'_>, settings: &Settings) -> BTreeMap<&'m str, f64> {
    let mut copper: BTreeMap<(&str, &str), Vec<&Outline>> = BTreeMap::new();
    for shape in &model.board.shapes {
        let is_copper = shape.source == Source::Track || shape.is_area_of_net();
        let net = shape.net.as_deref().filter(|_| is_copper);
        if let Some(net) = net.filter(|net| model.is_switch_node(net, &settings.nets)) {
            let own = copper.entry((net, &shape.layer)).or_default();
            own.push(&shape.occupied);
        }
    }
    let mut areas = BTreeMap::new();
    for ((net, _), outlines) in copper {
        *areas.entry(net).or_default() += Strips::of(&[&outlines], STEP_MM).area();
    }
    areas
}

#[cfg(test)]
mod tests {
    use super::super::model::Design;
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::Point;

    #[test]
    fn the_pin_and_the_inductor_make_a_switch_node_out_of_any_name() {
        let mut board = quiet();
        for net in ["/DCDC/3V3_SW", "/DCDC/3V3_AUX"] {
            let at = Point::new(20.0, 50.0);
            board.shapes.push(zone(net, "F.Cu", at, 12.0, 10.0));
        }
        for (part, number, net) in [
            ("U1", "3", "/DCDC/3V3_SW"),
            ("U1", "4", "/DCDC/3V3_AUX"),
            ("L1", "1", "/DCDC/3V3_SW"),
            ("L1", "2", "+3V3"),
        ] {
            let at = Point::new(20.0, 50.0);
            board
                .shapes
                .extend(numbered_pad(part, number, net, at, &["F.Cu"]));
        }
        let found = |names: &[(&str, &str)]| {
            let own = names.iter();
            let own = own.map(|(pin, name)| (pin.to_string(), name.to_string()));
            let design = Design {
                pin_names: own.collect(),
                ..Design::default()
            };
            let lines = run_with_design(&board, &design, &spec_only());
            let own = |check| line(&lines, check).texts().join("; ");
            (own("switching-copper"), own("decoupling"))
        };
        // Without the pin it is a supply behind a switch.
        let supply = "U1 has no decoupling capacitor on /DCDC/3V3_AUX";
        let (copper, caps) = found(&[]);
        assert_eq!(copper, "");
        assert!(caps.contains("/DCDC/3V3_SW") && caps.contains(supply));
        let (copper, caps) = found(&[("U1.3", "PHASE")]);
        assert_eq!(copper, "/DCDC/3V3_SW copper is 120.0 mm²");
        assert_eq!(caps, supply);
        // A pin with no inductor may be a load switch.
        assert_eq!(found(&[("U1.4", "SW")]).0, "");
    }

    #[test]
    fn a_track_in_a_pour_of_its_net_counts_once() {
        let area = |layer: &str, y: f64| {
            let mut board = quiet();
            // 80 mm², and three tracks of 2 mm² along the same way.
            board
                .shapes
                .push(zone("SW", "F.Cu", Point::new(20.0, 50.0), 10.0, 8.0));
            for _ in 0..3 {
                board
                    .shapes
                    .push(track("SW", layer, Point::new(16.0, y), 4.0, 0.5));
            }
            let lines = run(&board, &spec_only());
            let found = line(&lines, "switching-copper");
            assert_eq!(found.status, TestStatus::Warning);
            found.details[0].value.unwrap()
        };
        assert!((area("F.Cu", 50.0) - 80.0).abs() < 0.05);
        assert!((area("F.Cu", 60.0) - 82.0).abs() < 0.05);
        // On another layer it is copper of its own.
        assert!((area("B.Cu", 50.0) - 82.0).abs() < 0.05);
    }

    #[test]
    fn a_large_switch_node_fails_and_a_long_button_net_does_not() {
        let mut board = quiet();
        board
            .shapes
            .push(zone("SW", "F.Cu", Point::new(20.0, 50.0), 10.0, 10.0));
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "switching-copper").status, TestStatus::Failed);

        let mut board = quiet();
        for net in ["SW1", "Net-(SW2-Pad1)", "BTN_SW"] {
            board
                .shapes
                .push(track(net, "F.Cu", Point::new(5.0, 30.0), 90.0, 0.5));
        }
        let lines = run(&board, &spec_only());
        let found = line(&lines, "switching-copper");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }
}
