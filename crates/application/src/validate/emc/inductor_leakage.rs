//! Power inductors kept away from crystals, ADCs and other sensitive parts.

use pcbcraft_domain::geometry::distance;
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::{is_power_inductor, is_sensitive_part};
use super::model::{Model, Part};
use super::{finish, number_schema, object_schema};
use crate::ports::TestStatus;
use crate::validate::validator::Line;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    warn_mm: f64,
    fail_mm: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            warn_mm: 15.0,
            fail_mm: 8.0,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "warnMm": number_schema(),
        "failMm": number_schema()
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    let mut findings = Vec::new();
    let sensitive: Vec<&Part> = model
        .parts
        .iter()
        .filter(|part| is_sensitive_part(part))
        .collect();
    for inductor in model.parts.iter().filter(|part| is_power_inductor(part)) {
        for other in &sensitive {
            let gap = distance(inductor.center, other.center);
            let status = if gap + 1e-6 < settings.fail_mm {
                TestStatus::Failed
            } else if gap + 1e-6 < settings.warn_mm {
                TestStatus::Warning
            } else {
                continue;
            };
            findings.push((
                status,
                format!(
                    "{} is {gap:.1} mm from {}",
                    inductor.reference, other.reference
                ),
            ));
        }
    }
    finish("inductor-leakage", findings)
}
