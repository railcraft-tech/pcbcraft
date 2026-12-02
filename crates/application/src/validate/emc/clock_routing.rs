//! Clock nets: total length, distance from connectors, and share of the
//! route on outer layers.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::segment_distance;
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::is_connector;
use super::model::{Model, Part};
use super::nets::{is_outer, net_has_token};
use super::{finish, lambda_mm, number_schema, object_schema, string_list_schema, tokens};
use crate::ports::TestStatus;
use crate::validate::validator::Line;

/// Speed of light in mm/ns.
const C_MM_PER_NS: f64 = 299.792_458;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    max_length_mm: f64,
    connector_mm: f64,
    outer_fraction: f64,
    pub(super) nets: Vec<String>,
    /// When set, the limit is also capped at λ/20 of the 5th harmonic.
    #[serde(rename = "frequencyMHz", alias = "frequencyMhz")]
    frequency_mhz: Option<f64>,
    /// When set, the limit is also capped at the length whose round trip
    /// equals the edge: tr · c / (2 · √εr).
    rise_time_ns: Option<f64>,
    epsilon_r: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_length_mm: 100.0,
            connector_mm: 10.0,
            outer_fraction: 0.5,
            nets: tokens(&["CLK", "CLOCK", "XTAL", "OSC", "XIN", "XOUT"]),
            frequency_mhz: None,
            rise_time_ns: None,
            epsilon_r: 4.4,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "maxLengthMm": number_schema(),
        "connectorMm": number_schema(),
        "outerFraction": { "type": "number", "minimum": 0, "maximum": 1 },
        "nets": string_list_schema(),
        "frequencyMHz": { "type": "number", "exclusiveMinimum": 0 },
        "riseTimeNs": { "type": "number", "exclusiveMinimum": 0 },
        "epsilonR": { "type": "number", "exclusiveMinimum": 0 }
    }))
}

/// Clock-net tokens with default settings, for checks that treat clocks as aggressors.
pub(super) fn clock_tokens() -> Vec<String> {
    Settings::default().nets
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    const NAME: &str = "clock-routing";
    let limit = match length_limit(settings) {
        Ok(limit) => limit,
        Err(message) => return finish(NAME, vec![(TestStatus::Failed, message)]),
    };
    let mut findings = Vec::new();
    let connectors: Vec<&Part> = model
        .parts
        .iter()
        .filter(|part| is_connector(part))
        .collect();
    let mut by_net: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
    for track in &model.tracks {
        if !net_has_token(&track.net, &settings.nets) {
            continue;
        }
        let entry = by_net.entry(track.net.as_str()).or_default();
        entry.0 += track.length;
        if is_outer(&track.layer) {
            entry.1 += track.length;
        }
        for connector in &connectors {
            let (gap, _) = segment_distance(connector.center, connector.center, track.a, track.b);
            if gap + 1e-6 < settings.connector_mm {
                findings.push((
                    TestStatus::Warning,
                    format!(
                        "{} passes {:.1} mm from {}",
                        track.net, gap, connector.reference
                    ),
                ));
            }
        }
    }
    let inner_available = model.board.copper_layers.len() > 2;
    for (net, (length, outer)) in by_net {
        if length + 1e-6 > limit {
            findings.push((
                TestStatus::Warning,
                format!("{net} is {length:.1} mm of clock routing, past {limit:.1} mm"),
            ));
        }
        if inner_available && length > 1e-6 && outer / length + 1e-9 > settings.outer_fraction {
            findings.push((
                TestStatus::Warning,
                format!(
                    "{net} has {:.0}% of its length on an outer layer",
                    outer / length * 100.0
                ),
            ));
        }
    }
    finish(NAME, findings)
}

/// The smallest of `maxLengthMm`, λ/20 at five times `frequencyMHz`, and the
/// rise-time critical length.
fn length_limit(settings: &Settings) -> Result<f64, String> {
    if settings.epsilon_r <= 0.0 {
        return Err("epsilonR must be positive".into());
    }
    let mut limit = settings.max_length_mm;
    if let Some(mhz) = settings.frequency_mhz {
        let lambda = lambda_mm(5.0 * mhz, settings.epsilon_r)
            .ok_or_else(|| "frequencyMHz must be positive".to_string())?;
        limit = limit.min(lambda / 20.0);
    }
    if let Some(rise) = settings.rise_time_ns {
        if rise <= 0.0 {
            return Err("riseTimeNs must be positive".into());
        }
        limit = limit.min(rise * C_MM_PER_NS / (2.0 * settings.epsilon_r.sqrt()));
    }
    Ok(limit)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::Point;
    use serde_json::json;

    fn clock(length: f64) -> pcbcraft_domain::geometry::BoardGeometry {
        let mut board = quiet();
        board
            .shapes
            .push(track("SPI_CLK", "F.Cu", Point::new(2.0, 20.0), length, 0.2));
        board
    }

    #[test]
    fn a_long_clock_is_a_warning() {
        let lines = run(&clock(120.0), &spec_only());
        assert_eq!(line(&lines, "clock-routing").status, TestStatus::Warning);
    }

    #[test]
    fn a_clock_frequency_limits_length_to_a_twentieth_of_the_fifth_harmonic() {
        let board = clock(95.0);
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "clock-routing").status, TestStatus::Passed);
        let lines = run(
            &board,
            &spec_with("clock-routing", json!({ "frequencyMHz": 16 })),
        );
        let found = line(&lines, "clock-routing");
        assert_eq!(found.status, TestStatus::Warning);
        assert!(
            found.details[0].ends_with("past 89.3 mm"),
            "{:?}",
            found.details
        );
    }

    #[test]
    fn a_rise_time_limits_length_with_the_configured_permittivity() {
        let board = clock(80.0);
        let lines = run(
            &board,
            &spec_with("clock-routing", json!({ "riseTimeNs": 1.0 })),
        );
        let found = line(&lines, "clock-routing");
        assert_eq!(found.status, TestStatus::Warning);
        assert!(
            found.details[0].ends_with("past 71.5 mm"),
            "{:?}",
            found.details
        );
        let lines = run(
            &board,
            &spec_with(
                "clock-routing",
                json!({ "riseTimeNs": 1.0, "epsilonR": 3.0 }),
            ),
        );
        assert_eq!(line(&lines, "clock-routing").status, TestStatus::Passed);
        let lines = run(
            &board,
            &spec_with("clock-routing", json!({ "riseTimeNs": -1 })),
        );
        assert_eq!(line(&lines, "clock-routing").status, TestStatus::Failed);
    }
}
