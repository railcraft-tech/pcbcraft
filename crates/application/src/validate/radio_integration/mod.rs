//! Whether the board leaves the antenna of a radio alone, and what the radio
//! sends with the antenna that is used. The radio itself is a fact of the product
//! and stands in `pcbcraft.yaml`, the limits are in the file of the test.

mod antenna;
mod power;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::chart::labelled;
use pcbcraft_domain::circuit::Unit;
use pcbcraft_domain::names::unknown;
use serde::Deserialize;
use serde_json::{json, Value};

use super::limits::limit_schema;
use super::scheduler::TestContext;
use super::validator::{ready_jobs, spec_schema, Job, Line, ValidatorInterface};
use crate::circuit::arguments::amount;
use crate::ports::Finding;
use crate::product::{unknown_parts, Radio};
use antenna::{Antennas, KeepOut};
use power::{ExposureLimit, RadiatedLimit};

pub struct RadioIntegration;

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Spec {
    project: String,
    /// By the part. It holds instead of what the footprint has.
    keep_out: BTreeMap<String, KeepOut>,
    radiated: Vec<RadiatedLimit>,
    exposure: Vec<ExposureLimit>,
}

impl ValidatorInterface for RadioIntegration {
    fn type_name(&self) -> &'static str {
        "RadioIntegration"
    }

    fn groups(&self) -> &'static [&'static str] {
        &["quick", "pcb"]
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({ "project": project, "radiated": [], "exposure": [] })
    }

    fn schema(&self) -> Value {
        let limit = |units: &[Unit], own: Value| {
            let mut properties = json!({
                "band": limit_schema(&[Unit::Hertz]),
                "max": limit_schema(units),
                // A limit without its source cannot be checked by anybody.
                "source": { "type": "string", "minLength": 1 }
            });
            let mut required = vec!["band", "max", "source"];
            if let (Some(all), Value::Object(own)) = (properties.as_object_mut(), &own) {
                required.extend(own.keys().map(String::as_str));
                all.extend(own.clone());
            }
            json!({
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": required,
                    "properties": properties
                }
            })
        };
        let corner = json!({
            "type": "array",
            "items": { "type": "number" },
            "minItems": 2,
            "maxItems": 2
        });
        let strengths = [Unit::WattPerSquareMetre, Unit::VoltPerMetre];
        let distance = json!({ "distance": limit_schema(&[Unit::Metre]) });
        spec_schema(
            json!({
                "project": { "type": "string", "minLength": 1 },
                "keepOut": {
                    "type": "object",
                    "additionalProperties": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["from", "to"],
                        "properties": { "from": corner, "to": corner }
                    }
                },
                "radiated": limit(&[Unit::DecibelMilliwatt], json!({})),
                "exposure": limit(&strengths, distance)
            }),
            &["project"],
        )
    }

    fn unknown_names(&self, spec: &Value, ctx: &TestContext<'_>) -> Vec<String> {
        let Ok(spec) = serde_json::from_value::<Spec>(spec.clone()) else {
            return Vec::new();
        };
        let radios = &ctx.product.radio;
        if radios.is_empty() {
            let example = "- { part: U1, band: 2.4GHz, power: 17dBm, gain: 2dBi, loss: 1dB }";
            return vec![format!(
                "pcbcraft.yaml says nothing of a radio; under product.radio, name each way in \
                 which it sends: {example}"
            )];
        }
        let mut wrong = spec.unknown_to(radios);
        let empty = spec.keep_out.iter().filter(|(_, area)| area.is_empty());
        wrong.extend(
            empty.map(|(part, _)| {
                format!("keepOut, {part}: from and to have to differ in x and in y")
            }),
        );
        if let Ok(board) = ctx.boards.load(Path::new(&spec.project)) {
            let parts: BTreeSet<&String> = radios.iter().map(|radio| &radio.part).collect();
            wrong.extend(unknown_parts("radio", parts.into_iter(), &board));
        }
        wrong
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec RadioIntegration")?;
        let project = Path::new(&spec.project);
        let radios = &ctx.product.radio;
        let board = ctx.boards.load(project)?;
        let facts = ctx.boards.facts(project)?;
        let parts = ctx.boards.footprints(project)?;
        let antennas = Antennas::find(radios, &parts, &board, &spec.keep_out);
        let mut lines = vec![antennas.keep_out(&board, &facts)];
        lines.extend(antennas.at_the_edge(&board));
        let mut radiated = power::radiated(radios, &spec.radiated)?;
        if spec.exposure.is_empty() {
            let note = "no limit under exposure, so nothing is said about the field at a distance";
            radiated.notes.push(note.into());
            lines.push(radiated);
        } else {
            lines.extend([radiated, power::exposure(radios, &spec.exposure)?]);
        }
        Ok(ready_jobs(file_name, lines))
    }
}

impl Spec {
    /// What it names and no radio has.
    fn unknown_to(&self, radios: &[Radio]) -> Vec<String> {
        let parts: Vec<&str> = radios.iter().map(|radio| radio.part.as_str()).collect();
        let keep_out = self.keep_out.keys();
        let keep_out = keep_out.filter(|name| !parts.contains(&name.as_str()));
        let keep_out = keep_out.map(|name| ("keepOut", unknown("radio", name, &parts)));
        let bands: Vec<String> = radios.iter().map(|radio| told_band(radio.band)).collect();
        let bands: Vec<&str> = bands.iter().map(String::as_str).collect();
        let radiated = self.radiated.iter().map(|own| ("radiated", &own.band));
        let exposure = self.exposure.iter().map(|own| ("exposure", &own.band));
        let limits = radiated.chain(exposure).filter_map(|(key, band)| {
            let hertz = amount(band, Unit::Hertz).ok()?;
            let is_known = radios.iter().any(|radio| is_band(radio, hertz));
            (!is_known).then(|| (key, unknown("radio at", &told_band(hertz), &bands)))
        });
        let wrong = keep_out.chain(limits);
        wrong
            .map(|(key, text)| format!("{key}: product.radio in pcbcraft.yaml has {text}"))
            .collect()
    }
}

fn is_band(radio: &Radio, hertz: f64) -> bool {
    (radio.band - hertz).abs() <= hertz * 1e-9
}

fn told_band(hertz: f64) -> String {
    labelled(hertz, Unit::Hertz.symbol())
}

/// `U1, Wi-Fi, at 2.4 GHz`.
fn told(radio: &Radio) -> String {
    let Radio { part, band, .. } = radio;
    let band = told_band(*band);
    match &radio.name {
        Some(name) => format!("{part}, {name}, at {band}"),
        None => format!("{part} at {band}"),
    }
}

/// A line that prints all that it found.
fn line(name: &str, notes: Vec<String>, findings: Vec<Finding>) -> Line {
    let count = findings.len();
    Line {
        notes,
        ..Line::from_findings(name, findings, count)
    }
}
