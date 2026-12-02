//! Length mismatch inside differential pairs, as time skew.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{json, Value};

use super::model::Model;
use super::nets::pair_names;
use super::{finish, number_schema, object_schema};
use crate::ports::TestStatus;
use crate::validate::validator::Line;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    limit_ps: f64,
    ps_per_mm: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            limit_ps: 50.0,
            ps_per_mm: 5.5,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "limitPs": number_schema(),
        "psPerMm": number_schema()
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    let mut length: BTreeMap<&str, f64> = BTreeMap::new();
    for track in &model.tracks {
        *length.entry(track.net.as_str()).or_default() += track.length;
    }
    let mut findings = Vec::new();
    let mut used = BTreeSet::new();
    for (name, left) in &length {
        let Some((group, positive, negative)) = pair_names(name) else {
            continue;
        };
        if !positive || used.contains(group.as_str()) {
            continue;
        }
        let Some(right) = length.get(negative.as_str()) else {
            continue;
        };
        used.insert(group);
        let skew = (left - right).abs() * settings.ps_per_mm;
        let rule = pair_rule(name, &negative, settings.limit_ps);
        let warn_ps = if rule.fail {
            rule.limit_ps * 0.5
        } else {
            rule.limit_ps
        };
        let status = if rule.fail && skew > rule.limit_ps + 1e-6 {
            TestStatus::Failed
        } else if skew > warn_ps + 1e-6 {
            TestStatus::Warning
        } else {
            continue;
        };
        findings.push((
            status,
            format!(
                "{name} and {negative} differ by {skew:.1} ps, limit {0:.0} ps",
                rule.limit_ps
            ),
        ));
    }
    finish("diff-pair-skew", findings)
}

struct PairRule {
    limit_ps: f64,
    fail: bool,
}

fn pair_rule(left: &str, right: &str, generic_ps: f64) -> PairRule {
    let name = format!("{left} {right}").to_ascii_uppercase();
    let usb = name.contains("USB");
    let superspeed = name.contains("PCIE")
        || name.contains("HDMI")
        || (usb && (name.contains("SS") || name.contains("TX") || name.contains("RX")));
    let (limit_ps, fail) = if superspeed {
        (5.0, true)
    } else if usb {
        (25.0, true)
    } else if name.contains("ETH") || name.contains("RJ45") {
        (50.0, true)
    } else {
        (generic_ps, false)
    };
    PairRule { limit_ps, fail }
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
            .any(|detail| detail.contains("NET_P") && detail.contains("limit 50")));
        assert!(found
            .details
            .iter()
            .any(|detail| detail.contains("USB_D+") && detail.contains("limit 25")));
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
}
