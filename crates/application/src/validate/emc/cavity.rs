//! First cavity resonances of the board between two planes. Informational.

use serde::Deserialize;
use serde_json::{json, Value};

use super::model::Model;
use super::{finish, object_schema, pass};
use crate::ports::TestStatus;
use crate::validate::validator::Line;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    epsilon_r: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self { epsilon_r: 4.4 }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({ "epsilonR": { "type": "number", "exclusiveMinimum": 0 } }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    const NAME: &str = "cavity-resonance";
    let Some(outline) = model.outline else {
        return pass(NAME, "no board outline");
    };
    let length = outline.width().max(1e-6);
    let width = outline.height().max(1e-6);
    if settings.epsilon_r <= 0.0 {
        return finish(
            NAME,
            vec![(TestStatus::Failed, "epsilonR must be positive".into())],
        );
    }
    let f10 = cavity_mhz(1.0, 0.0, length, width, settings.epsilon_r);
    let f01 = cavity_mhz(0.0, 1.0, length, width, settings.epsilon_r);
    let f11 = cavity_mhz(1.0, 1.0, length, width, settings.epsilon_r);
    pass(
        NAME,
        &format!("f10 {f10:.1} MHz, f01 {f01:.1} MHz, f11 {f11:.1} MHz"),
    )
}

fn cavity_mhz(m: f64, n: f64, length_mm: f64, width_mm: f64, epsilon_r: f64) -> f64 {
    let length_m = length_mm / 1000.0;
    let width_m = width_mm / 1000.0;
    let hz = 299_792_458.0 / (2.0 * epsilon_r.sqrt())
        * ((m / length_m).powi(2) + (n / width_m).powi(2)).sqrt();
    hz / 1e6
}
