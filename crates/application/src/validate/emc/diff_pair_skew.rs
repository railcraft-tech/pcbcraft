//! Length mismatch inside differential pairs, as time skew.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{json, Value};

use super::model::Model;
use super::nets::{is_outer, leaf, net_has_token, pair_names};
use super::{finish, number_schema, object_schema, tokens};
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
    let mut used = BTreeSet::new();
    for (name, left) in &delay {
        let Some((group, positive, negative)) = pair_names(name) else {
            continue;
        };
        if !positive || used.contains(group.as_str()) {
            continue;
        }
        let Some(right) = delay.get(negative.as_str()) else {
            continue;
        };
        used.insert(group);
        let skew = (left - right).abs();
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
                .other_net(&negative)
                .measured(skew, broken, "ps"),
        );
    }
    finish("diff-pair-skew", findings)
}

struct PairRule {
    limit_ps: f64,
    fail: bool,
}

/// The limit of the pair's protocol, told by its own name, else by the sheet it
/// is on: `/USB/D+` is USB, `/USB bridge/CAN_P` is not.
fn pair_rule(net: &str, generic_ps: f64) -> PairRule {
    let own = leaf(net);
    let slow = tokens(&["CAN", "CANH", "RS485", "RS422", "MIC", "AUDIO"]);
    protocol_limit_ps(own)
        .or_else(|| (!net_has_token(own, &slow)).then(|| protocol_limit_ps(net))?)
        .map_or(
            PairRule {
                limit_ps: generic_ps,
                fail: false,
            },
            |limit_ps| PairRule {
                limit_ps,
                fail: true,
            },
        )
}

fn protocol_limit_ps(name: &str) -> Option<f64> {
    let name = name.to_ascii_uppercase();
    let has = |word: &str| name.contains(word);
    let usb = has("USB");
    if has("PCIE") || has("HDMI") || (usb && (has("SS") || has("TX") || has("RX"))) {
        Some(5.0)
    } else if usb {
        Some(25.0)
    } else if has("ETH") || has("RJ45") {
        Some(50.0)
    } else {
        None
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
