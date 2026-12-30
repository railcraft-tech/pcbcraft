//! Length mismatch inside differential pairs, as time skew.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{json, Value};

use super::model::Model;
use super::nets::{is_outer, Link};
use super::{finish, number_schema, object_schema};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    limit_ps: f64,
    /// Delay on the outer layers, partly in air.
    ps_per_mm: f64,
    /// Delay between planes, all in the laminate.
    inner_ps_per_mm: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            limit_ps: 50.0,
            ps_per_mm: 5.5,
            inner_ps_per_mm: 7.0,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "limitPs": number_schema(),
        "psPerMm": number_schema(),
        "innerPsPerMm": number_schema()
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    let mut delay: BTreeMap<&str, f64> = BTreeMap::new();
    for track in &model.tracks {
        let ps_per_mm = if is_outer(&track.layer) {
            settings.ps_per_mm
        } else {
            settings.inner_ps_per_mm
        };
        *delay.entry(track.net.as_str()).or_default() += track.length * ps_per_mm;
    }
    let mut findings = Vec::new();
    for [name, negative] in model.pairs() {
        let skew = (delay[name] - delay[negative]).abs();
        let rule = pair_rule(name, settings.limit_ps);
        let warn_ps = if rule.fail {
            rule.limit_ps * 0.5
        } else {
            rule.limit_ps
        };
        let (status, broken) = if rule.fail && skew > rule.limit_ps + 1e-6 {
            (TestStatus::Failed, rule.limit_ps)
        } else if skew > warn_ps + 1e-6 {
            (TestStatus::Warning, warn_ps)
        } else {
            continue;
        };
        let text = format!(
            "{name} and {negative} differ by {skew:.1} ps, limit {0:.0} ps",
            rule.limit_ps
        );
        findings.push(
            Finding::new(status, text)
                .net(name)
                .other_net(negative)
                .measured(skew, broken, "ps"),
        );
    }
    finish("diff-pair-skew", findings)
}

struct PairRule {
    limit_ps: f64,
    fail: bool,
}

/// The limit of the pair's protocol.
fn pair_rule(net: &str, generic_ps: f64) -> PairRule {
    let limit_ps = Link::of_net(net).map(|link| match link {
        Link::Pcie | Link::Hdmi | Link::SuperSpeed => 5.0,
        Link::Usb => 25.0,
        Link::Ethernet => 50.0,
    });
    PairRule {
        limit_ps: limit_ps.unwrap_or(generic_ps),
        fail: limit_ps.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::Point;

    #[test]
    fn a_slow_pair_warns_and_usb_full_speed_fails() {
        let mut board = quiet();
        board
            .shapes
            .push(track("NET_P", "F.Cu", Point::new(10.0, 20.0), 40.0, 0.2));
        board
            .shapes
            .push(track("NET_N", "F.Cu", Point::new(10.0, 21.0), 20.0, 0.2));
        board
            .shapes
            .push(track("USB_D+", "F.Cu", Point::new(10.0, 30.0), 40.0, 0.2));
        board
            .shapes
            .push(track("USB_D-", "F.Cu", Point::new(10.0, 31.0), 34.0, 0.2));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "diff-pair-skew");
        assert_eq!(found.status, TestStatus::Failed, "{:?}", found.details);
        assert!(found
            .details
            .iter()
            .any(|detail| detail.text.contains("NET_P") && detail.text.contains("limit 50")));
        assert!(found
            .details
            .iter()
            .any(|detail| detail.text.contains("USB_D+") && detail.text.contains("limit 25")));
    }

    #[test]
    fn battery_and_speaker_terminals_are_not_pairs() {
        let mut board = quiet();
        for (net, y, length) in [
            ("BAT+", 20.0, 60.0),
            ("BAT-", 22.0, 10.0),
            ("SPK+", 40.0, 60.0),
            ("SPK-", 42.0, 10.0),
        ] {
            board
                .shapes
                .push(track(net, "F.Cu", Point::new(10.0, y), length, 0.5));
        }
        let lines = run(&board, &spec_only());
        let found = line(&lines, "diff-pair-skew");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }

    #[test]
    fn the_same_length_on_an_inner_layer_is_later() {
        let mut board = quiet();
        board.copper_layers = four_layers();
        for (net, layer, y) in [("NET_P", "F.Cu", 20.0), ("NET_N", "In1.Cu", 21.0)] {
            board
                .shapes
                .push(track(net, layer, Point::new(10.0, y), 40.0, 0.2));
        }
        let lines = run(&board, &spec_only());
        let found = line(&lines, "diff-pair-skew");
        assert_eq!(found.status, TestStatus::Warning);
        assert!(found.texts()[0].contains("60.0 ps"), "{:?}", found.details);
    }

    #[test]
    fn a_sheet_name_does_not_make_a_slow_pair_usb() {
        use super::pair_rule;
        assert_eq!(pair_rule("/USB/D+", 50.0).limit_ps, 25.0);
        assert_eq!(pair_rule("/USB bridge/CAN_P", 50.0).limit_ps, 50.0);
        assert!(!pair_rule("/USB bridge/RS485_P", 50.0).fail);
    }
}
