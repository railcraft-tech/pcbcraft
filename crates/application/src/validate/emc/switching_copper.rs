//! Copper area of converter switch nodes, which radiate in proportion to it.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{json, Value};

use super::model::Model;
use super::nets::is_switch_node;
use super::{finish, number_schema, object_schema, string_list_schema, tokens};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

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
            nets: tokens(&["SW", "PH", "LX"]),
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
    let mut area_by_net: BTreeMap<&str, f64> = BTreeMap::new();
    for track in &model.tracks {
        if is_switch_node(&track.net, &settings.nets) {
            *area_by_net.entry(track.net.as_str()).or_default() += track.length * track.width;
        }
    }
    for zone in &model.zones {
        if is_switch_node(&zone.net, &settings.nets) {
            *area_by_net.entry(zone.net.as_str()).or_default() += zone.area;
        }
    }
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
    finish("switching-copper", findings)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::Point;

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
