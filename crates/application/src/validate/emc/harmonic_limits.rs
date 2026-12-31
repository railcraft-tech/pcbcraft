//! Measured or simulated spectrum against limits the spec supplies, with a
//! citation. There is no built-in regulatory table.

use std::collections::BTreeSet;

use pcbcraft_domain::spectrum::{Band, Point};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{finish, object_schema};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    design_margin_db: f64,
    limit_column: String,
    citation: String,
    spectrum: Vec<SpectralLine>,
    bands: Vec<BandLimit>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            design_margin_db: 0.0,
            limit_column: "peak".into(),
            citation: String::new(),
            spectrum: Vec::new(),
            bands: Vec::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct SpectralLine {
    frequency_hz: f64,
    level: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct BandLimit {
    name: String,
    start_hz: f64,
    stop_hz: f64,
    #[serde(default)]
    peak: Option<LimitValue>,
    #[serde(default)]
    quasi_peak: Option<LimitValue>,
    #[serde(default)]
    average: Option<LimitValue>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum LimitValue {
    Flat(f64),
    Slope { start: f64, stop: f64 },
}

pub(super) fn run(settings: &Settings) -> Line {
    if settings.spectrum.is_empty() || settings.bands.is_empty() {
        return finish(
            "harmonic-limits",
            vec![Finding::new(
                TestStatus::Failed,
                "settings.spectrum and settings.bands are required; this check has no built-in limit table".to_string(),
            )],
        );
    }
    if settings.citation.trim().is_empty() {
        return finish(
            "harmonic-limits",
            vec![Finding::new(
                TestStatus::Failed,
                "settings.citation is required and must name the limit source".to_string(),
            )],
        );
    }
    let mut seen = BTreeSet::new();
    for line in &settings.spectrum {
        if !line.frequency_hz.is_finite() || line.frequency_hz <= 0.0 || !line.level.is_finite() {
            return finish(
                "harmonic-limits",
                vec![Finding::new(
                    TestStatus::Failed,
                    "each spectral line needs a positive finite frequencyHz and a finite level"
                        .to_string(),
                )],
            );
        }
        let key = format!("{:.6}", line.frequency_hz);
        if !seen.insert(key) {
            return finish(
                "harmonic-limits",
                vec![Finding::new(
                    TestStatus::Failed,
                    format!("duplicate frequency {:.6} Hz", line.frequency_hz),
                )],
            );
        }
    }
    let column = settings.limit_column.as_str();
    if !matches!(column, "peak" | "quasiPeak" | "average") {
        return finish(
            "harmonic-limits",
            vec![Finding::new(
                TestStatus::Failed,
                "limitColumn must be peak, quasiPeak, or average".to_string(),
            )],
        );
    }
    let mut findings = vec![Finding::new(
        TestStatus::Passed,
        "This comparison is not a compliance determination.".to_string(),
    )];
    findings.push(Finding::new(
        TestStatus::Passed,
        format!("citation: {}", settings.citation.trim()),
    ));
    let points = settings.spectrum.iter().map(|own| Point {
        hertz: own.frequency_hz,
        level: own.level,
    });
    let points: Vec<Point> = points.collect();
    for band in &settings.bands {
        let limit = match column {
            "peak" => band.peak.as_ref(),
            "quasiPeak" => band.quasi_peak.as_ref(),
            _ => band.average.as_ref(),
        };
        let margin = limit.and_then(|limit| band.line(limit).smallest_margin(&points));
        let Some(found) = margin else {
            findings.push(Finding::new(
                TestStatus::Warning,
                format!("{} not assessed", band.name),
            ));
            continue;
        };
        let (point, at, margin) = (found.point, found.limit, found.decibels);
        let (status, word) = if margin + 1e-12 >= settings.design_margin_db {
            (TestStatus::Passed, "at_or_below_limit_screen")
        } else if margin >= 0.0 {
            (TestStatus::Warning, "near_limit")
        } else {
            (TestStatus::Failed, "above_limit_screen")
        };
        let text = format!(
            "{} {:.0} Hz level {:.3} limit {:.3} margin {:.3} dB {word}",
            band.name, point.hertz, point.level, at, margin
        );
        findings.push(Finding::new(status, text).measured(point.level, at, "dB"));
    }
    finish("harmonic-limits", findings)
}

impl BandLimit {
    fn line(&self, limit: &LimitValue) -> Band {
        let (start, stop) = match limit {
            LimitValue::Flat(value) => (*value, *value),
            LimitValue::Slope { start, stop } => (*start, *stop),
        };
        Band {
            from: self.start_hz,
            to: self.stop_hz,
            start,
            stop,
        }
    }
}

pub(super) fn schema() -> Value {
    let limit = json!({
        "anyOf": [
            { "type": "number" },
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["start", "stop"],
                "properties": { "start": { "type": "number" }, "stop": { "type": "number" } }
            }
        ]
    });
    object_schema(json!({
        "designMarginDb": { "type": "number", "minimum": 0 },
        "limitColumn": { "type": "string", "enum": ["peak", "quasiPeak", "average"] },
        "citation": { "type": "string" },
        "spectrum": {
            "type": "array",
            "items": {
                "type": "object",
                "additionalProperties": false,
                "required": ["frequencyHz", "level"],
                "properties": {
                    "frequencyHz": { "type": "number", "exclusiveMinimum": 0 },
                    "level": { "type": "number" }
                }
            }
        },
        "bands": {
            "type": "array",
            "items": {
                "type": "object",
                "additionalProperties": false,
                "required": ["name", "startHz", "stopHz"],
                "properties": {
                    "name": { "type": "string" },
                    "startHz": { "type": "number", "exclusiveMinimum": 0 },
                    "stopHz": { "type": "number", "exclusiveMinimum": 0 },
                    "peak": limit,
                    "quasiPeak": limit,
                    "average": limit
                }
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use serde_json::json;

    #[test]
    fn harmonic_limits_compare_a_supplied_profile_and_refuse_an_empty_one() {
        let board = quiet();
        let enabled = json!({
            "project": "board.kicad_pro",
            "checks": { "harmonic-limits": { "enabled": true, "settings": {} } }
        });
        let lines = run(&board, &enabled);
        assert_eq!(line(&lines, "harmonic-limits").status, TestStatus::Failed);

        let screen = json!({
            "project": "board.kicad_pro",
            "checks": {
                "harmonic-limits": {
                    "enabled": true,
                    "settings": {
                        "designMarginDb": 3,
                        "limitColumn": "quasiPeak",
                        "citation": "Synthetic example, not a regulatory table",
                        "spectrum": [
                            { "frequencyHz": 500000, "level": 68 },
                            { "frequencyHz": 1000000, "level": 61 }
                        ],
                        "bands": [{
                            "name": "synthetic-band",
                            "startHz": 500000,
                            "stopHz": 1800000,
                            "quasiPeak": { "start": 70, "stop": 60 }
                        }]
                    }
                }
            }
        });
        let lines = run(&board, &screen);
        let found = line(&lines, "harmonic-limits");
        assert_eq!(found.status, TestStatus::Warning, "{:?}", found.details);
        assert!(found
            .details
            .iter()
            .any(|detail| detail.text.contains("near_limit")));
        assert!(found
            .details
            .iter()
            .any(|detail| detail.text.contains("not a compliance determination")));
    }

    /// Baselines and scripts know these texts.
    #[test]
    fn each_band_is_judged_at_the_point_with_the_smallest_margin() {
        let settings = json!({
            "designMarginDb": 3,
            "citation": " a table ",
            "spectrum": [
                { "frequencyHz": 5000000, "level": 51.5 },
                { "frequencyHz": 1000000, "level": 61 },
                { "frequencyHz": 1700000, "level": 61 },
                { "frequencyHz": 500000, "level": 60 }
            ],
            "bands": [
                { "name": "falling", "startHz": 500000, "stopHz": 1800000, "peak": { "start": 70, "stop": 60 } },
                { "name": "flat", "startHz": 1800000, "stopHz": 5000000, "peak": 54 },
                { "name": "other", "startHz": 500000, "stopHz": 1800000, "average": 50 },
                { "name": "empty", "startHz": 6000000, "stopHz": 7000000, "peak": 50 }
            ]
        });
        let line = super::run(&serde_json::from_value(settings).unwrap());
        assert_eq!(line.status, TestStatus::Failed);
        assert_eq!(
            line.texts(),
            [
                "falling 1700000 Hz level 61.000 limit 60.446 margin -0.554 dB above_limit_screen",
                "flat 5000000 Hz level 51.500 limit 54.000 margin 2.500 dB near_limit",
                "other not assessed",
                "empty not assessed",
                "This comparison is not a compliance determination.",
                "citation: a table",
            ]
        );
        let worst = &line.details[0];
        assert_eq!(
            (worst.value, worst.limit, worst.unit),
            (Some(61.0), Some(60.446225), Some("dB"))
        );
    }
}
