//! Every 3D model of the board is there, and it is where its part is. A picture
//! of the board, a file for the case, and every check in space are wrong
//! otherwise, and KiCad only says that a file is missing, among other lines.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use pcbcraft_domain::footprint::Footprint;
use pcbcraft_domain::geometry::{BarePlate, Point};
use pcbcraft_domain::names::{natural, unknown};
use pcbcraft_domain::solid::{Fit, Height, Meeting};
use serde::Deserialize;
use serde_json::{json, Value};

use super::scheduler::TestContext;
use super::validator::{ready_jobs, some, spec_schema, Job, Line, ValidatorInterface};
use crate::ports::{Finding, ModelProblem, PartModels, TestStatus};
use crate::solids::{Body, Case, CaseAt, CaseTurn, Clearance, ClearanceOptions, Pair, Scene};

pub struct Models3D;

/// Findings printed for each line, and parts named in one of them.
const CAP: usize = 20;
const NAMED: usize = 8;
/// What touches a case without a clearance is looked at all the same.
const LEAST_WITHIN_MM: f64 = 0.01;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    project: String,
    /// Parts that nobody has to look at.
    #[serde(default)]
    ignore: BTreeSet<String>,
    /// Files with solids around the board.
    #[serde(default)]
    cases: Vec<CaseSpec>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CaseSpec {
    step: PathBuf,
    at: Option<CaseAt>,
    turn: Option<CaseTurn>,
    /// Between the case and a part or a pin. The board may lie on the case.
    #[serde(default)]
    clearance_mm: f64,
    pin_length_mm: Option<f64>,
    parts: Option<Vec<String>>,
    /// Parts that go through the case on purpose.
    #[serde(default)]
    ignore: Vec<String>,
}

impl ValidatorInterface for Models3D {
    fn type_name(&self) -> &'static str {
        "Models3D"
    }

    /// Not among the quick ones: KiCad reads every model once.
    fn groups(&self) -> &'static [&'static str] {
        &["pcb"]
    }

    fn schema(&self) -> Value {
        let names = json!({ "type": "array", "items": { "type": "string", "minLength": 1 } });
        let numbers = |least: usize| {
            json!({
                "type": "array",
                "items": { "type": "number" },
                "minItems": least,
                "maxItems": 3
            })
        };
        spec_schema(
            json!({
                "project": { "type": "string", "minLength": 1 },
                "ignore": names,
                "cases": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["step"],
                        "properties": {
                            "step": { "type": "string", "minLength": 1 },
                            "at": numbers(2),
                            "turn": { "anyOf": [{ "type": "number" }, numbers(3)] },
                            "clearanceMm": { "type": "number", "minimum": 0 },
                            "pinLengthMm": { "type": "number", "minimum": 0 },
                            "parts": names,
                            "ignore": names
                        }
                    }
                }
            }),
            &["project"],
        )
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({ "project": project, "ignore": [] })
    }

    fn unknown_names(&self, spec: &Value, ctx: &TestContext<'_>) -> Vec<String> {
        let Ok(spec) = serde_json::from_value::<Spec>(spec.clone()) else {
            return Vec::new();
        };
        let Ok(parts) = ctx.boards.footprints(Path::new(&spec.project)) else {
            return Vec::new();
        };
        let known: Vec<&str> = parts.iter().map(|part| part.reference.as_str()).collect();
        let mut named: Vec<(&str, &String)> = Vec::new();
        named.extend(spec.ignore.iter().map(|name| ("ignore", name)));
        for case in &spec.cases {
            let parts = case.parts.iter().flatten();
            named.extend(parts.map(|name| ("cases: parts", name)));
            named.extend(case.ignore.iter().map(|name| ("cases: ignore", name)));
        }
        let wrong = named.into_iter();
        wrong
            .filter(|(_, name)| !known.contains(&name.as_str()))
            .map(|(place, name)| format!("{place}: {}", unknown("part", name, &known)))
            .collect()
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec Models3D")?;
        let project = Path::new(&spec.project);
        let parts = ctx.boards.footprints(project)?;
        let board = ctx.boards.load(project)?;
        let thickness_mm = ctx.boards.facts(project)?.thickness();
        let plate = BarePlate::of(&board, thickness_mm);
        let is_judged = |name: &str| !spec.ignore.contains(name);
        let mut models = ctx.solids.models(project, &is_judged)?;
        models.sort_by_cached_key(|own| natural(&parts[own.footprint].reference));
        let mut lines = lines(&parts, &models, &plate);
        let scene = Scene {
            project,
            board: &board,
            parts: &parts,
            thickness_mm,
            solids: ctx.solids,
        };
        for case in &spec.cases {
            lines.push(case.line(&scene)?);
        }
        Ok(ready_jobs(file_name, lines))
    }
}

impl CaseSpec {
    fn line(&self, scene: &Scene) -> Result<Line> {
        let options = ClearanceOptions {
            case: Some(Case {
                path: self.step.clone(),
                at: self.at.map(Into::into).unwrap_or_default(),
                turn: self.turn.map(Into::into).unwrap_or_default(),
            }),
            parts: self.parts.clone(),
            ignore: self.ignore.clone(),
            pin_length: self.pin_length_mm,
            within: self.clearance_mm.max(LEAST_WITHIN_MM),
            ..ClearanceOptions::default()
        };
        Ok(self.told(Clearance::of(scene, &options)?))
    }

    fn told(&self, found: Clearance) -> Line {
        let findings = found.pairs.iter().filter_map(|own| self.finding(own));
        let mut findings: Vec<Finding> = findings.collect();
        let unread = found.unread.iter().map(|own| own.0.clone());
        let mut unknown: Vec<String> = unread.chain(found.without_model).collect();
        unknown.sort_by_cached_key(|name| natural(name));
        unknown.dedup();
        // Whoever names a part wants to know about this one.
        let named = self.parts.iter().flatten();
        findings.extend(named.filter(|name| unknown.contains(name)).map(|name| {
            let text = format!("{name} was not measured, because it has no 3D model");
            Finding::new(TestStatus::Warning, text).part(name)
        }));
        let without = [
            ("not measured, because there is no 3D model", unknown),
            (
                "without the pins under the board, because the 3D model has none and pinLengthMm is not set",
                found.without_pins,
            ),
        ];
        let without = without.into_iter().filter(|(_, names)| !names.is_empty());
        let notes = without.map(|(what, names)| format!("{what}: {}", some(&names, NAMED)));
        let name = self.step.file_stem().unwrap_or_default().to_string_lossy();
        Line {
            notes: notes.collect(),
            ..Line::from_findings(&format!("case {name}"), findings, CAP)
        }
    }

    fn finding(&self, pair: &Pair) -> Option<Finding> {
        let Meeting {
            distance_mm, at, ..
        } = pair.meeting;
        let is_through = pair.meeting.is_through();
        let is_close = pair.from != Body::Board && distance_mm < self.clearance_mm;
        if !is_through && !is_close {
            return None;
        }
        let (from, to) = (&pair.from, &pair.to);
        let text = match is_through {
            true => format!("{from} goes {:.2} mm into {to}", pair.meeting.depth_mm),
            false => format!(
                "{from} is {distance_mm:.2} mm from {to}, less than {:.2} mm",
                self.clearance_mm
            ),
        };
        let finding = Finding::new(TestStatus::Failed, text)
            .at(Point::new(at[0].x, at[0].y))
            .measured(distance_mm, self.clearance_mm, "mm");
        Some(match from {
            Body::Part(part) => finding.part(part),
            Body::Pin(part, pad) => finding.part(part).pad(Some(pad)),
            Body::Board | Body::Case(_) => finding,
        })
    }
}

fn lines(parts: &[Footprint], models: &[PartModels], board: &BarePlate) -> Vec<Line> {
    let mut position = Vec::new();
    let mut height = Vec::new();
    for own in models {
        let part = &parts[own.footprint];
        let shown = own
            .models
            .iter()
            .filter_map(|own| own.solid.as_deref().ok());
        let Some(fit) = Fit::of(part, &shown.collect::<Vec<_>>(), board) else {
            continue;
        };
        let finding = |text: String| {
            let text = format!("{}: the 3D model {text} ({})", part.reference, part.id);
            let finding = Finding::new(TestStatus::Failed, text);
            finding.part(&part.reference).at(part.place.at)
        };
        position.extend(fit.beside_mm.map(|[x, y]| {
            let far = x.hypot(y);
            finding(format!(
                "is {far:.2} mm beside the part; its offset is wrong by about x {x:.2}, y {y:.2} mm"
            ))
        }));
        height.extend(fit.height.map(|own| {
            let (text, mm) = match own {
                Height::Above(mm) => (format!("is {mm:.2} mm above the board"), mm),
                Height::Into(mm) => (format!("goes {mm:.2} mm into the board"), mm),
            };
            finding(text).measured(mm, fit.leeway_mm, "mm")
        }));
    }
    vec![
        Line::from_findings("files", unread(parts, models), CAP),
        Line::from_findings("position", position, CAP),
        Line::from_findings("height", height, CAP),
    ]
}

/// One finding for each file: many parts share one.
fn unread(parts: &[Footprint], models: &[PartModels]) -> Vec<Finding> {
    let mut files: BTreeMap<(&str, ModelProblem), Vec<String>> = BTreeMap::new();
    for own in models {
        let reference = &parts[own.footprint].reference;
        for model in &own.models {
            if let Err(problem) = &model.solid {
                let users = files.entry((&model.file, *problem)).or_default();
                if users.last() != Some(reference) {
                    users.push(reference.clone());
                }
            }
        }
    }
    let findings = files.into_iter().map(|((file, problem), users)| {
        let what = match problem {
            ModelProblem::NotFound => "there is no 3D model",
            ModelProblem::Unreadable => "KiCad finds no solids in",
        };
        let text = format!("{what} {file}: {}", some(&users, NAMED));
        let finding = Finding::new(TestStatus::Failed, text);
        match &users[..] {
            [one] => finding.part(one),
            _ => finding,
        }
    });
    findings.collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pcbcraft_domain::footprint::{Drawing, Placed};
    use pcbcraft_domain::geometry::{rectangle, Edges};
    use pcbcraft_domain::solid::Solid;

    use super::*;
    use crate::ports::PartModel;

    /// A part with a body of 2 by 1 mm drawn at its middle.
    fn part(reference: &str, x: f64) -> Footprint {
        Footprint {
            reference: reference.into(),
            id: "own:Part".into(),
            place: Placed {
                at: Point::new(x, 0.0),
                ..Placed::default()
            },
            drawings: vec![Drawing {
                kind: "rect".into(),
                layer: "F.Fab".into(),
                points: vec![Point::new(-1.0, -0.5), Point::new(1.0, 0.5)],
                sizes: Vec::new(),
                is_filled: false,
                text: String::new(),
            }],
            ..Footprint::default()
        }
    }

    /// A model as large as that body, moved by `x` and `z`.
    fn model(x: f64, z: f64) -> PartModel {
        let corners = [(-1.0, -0.5), (1.0, -0.5), (1.0, 0.5), (-1.0, 0.5)];
        let corners = corners.map(|(own, y)| Point::new(own + x, y));
        PartModel {
            file: "own.step".into(),
            solid: Ok(Arc::new(Solid::prism(&corners, z, z + 1.0))),
        }
    }

    fn unread_model(file: &str, problem: ModelProblem) -> PartModel {
        PartModel {
            file: file.into(),
            solid: Err(problem),
        }
    }

    #[test]
    fn a_case_says_which_parts_nobody_measured() {
        let found = || Clearance {
            without_model: vec!["TP1".into(), "J2".into()],
            unread: vec![("U9".into(), "u9.step".into(), ModelProblem::NotFound)],
            without_pins: vec!["J1".into()],
            ..Clearance::default()
        };
        let told = |spec: Value| {
            let case: CaseSpec = serde_json::from_value(spec).unwrap();
            case.told(found())
        };
        let all = told(json!({ "step": "lid.step" }));
        assert_eq!(all.status, TestStatus::Passed);
        assert_eq!(
            all.notes,
            [
                "not measured, because there is no 3D model: J2, TP1, U9",
                "without the pins under the board, because the 3D model has none and pinLengthMm is not set: J1"
            ]
        );
        let named = told(json!({ "step": "lid.step", "parts": ["J2", "J1"] }));
        assert_eq!(named.status, TestStatus::Warning);
        assert_eq!(
            named.texts(),
            ["J2 was not measured, because it has no 3D model"]
        );
    }

    fn judged(models: Vec<Vec<PartModel>>) -> Vec<Line> {
        let parts: Vec<Footprint> = (0..models.len())
            .map(|index| part(&format!("U{}", index + 1), index as f64 * 10.0))
            .collect();
        let models: Vec<PartModels> = models
            .into_iter()
            .enumerate()
            .map(|(footprint, models)| PartModels { footprint, models })
            .collect();
        let outline = rectangle(Point::new(0.0, 0.0), 200.0, 100.0);
        let board = BarePlate {
            edges: Edges {
                boards: vec![&outline],
                cutouts: Vec::new(),
            },
            holes: Vec::new(),
            thickness_mm: 1.6,
        };
        lines(&parts, &models, &board)
    }

    #[test]
    fn a_model_that_is_far_away_or_in_the_board_or_above_it_fails() {
        let lines = judged(vec![
            vec![model(0.0, 0.0)],
            vec![model(861.57, 0.0)],
            vec![model(0.1, -0.5)],
            vec![model(0.0, 3.0)],
            Vec::new(),
        ]);
        assert!(lines[0].details.is_empty());
        assert_eq!(
            lines[1].texts(),
            ["U2: the 3D model is 861.57 mm beside the part; its offset is wrong by about x 861.57, y 0.00 mm (own:Part)"]
        );
        assert_eq!(lines[1].details[0].at, Some([10.0, 0.0]));
        assert_eq!(
            lines[2].texts(),
            [
                "U3: the 3D model goes 0.50 mm into the board (own:Part)",
                "U4: the 3D model is 3.00 mm above the board (own:Part)"
            ]
        );
        assert_eq!(lines[2].details[0].value, Some(0.5));
        assert_eq!(lines[2].details[0].limit, Some(0.2));
    }

    #[test]
    fn two_models_can_be_the_halves_of_one_part() {
        let lines = judged(vec![vec![model(-1.0, 0.0), model(1.0, 0.0)]]);
        assert!(lines.iter().all(|line| line.details.is_empty()));
    }

    #[test]
    fn a_file_that_many_parts_miss_is_told_once() {
        let missing = || unread_model("${X}/a.step", ModelProblem::NotFound);
        let lines = judged(vec![
            vec![missing(), missing()],
            vec![missing(), unread_model("b.step", ModelProblem::Unreadable)],
        ]);
        assert_eq!(
            lines[0].texts(),
            [
                "there is no 3D model ${X}/a.step: U1, U2",
                "KiCad finds no solids in b.step: U2"
            ]
        );
        assert_eq!(lines[0].status, TestStatus::Failed);
        assert_eq!(lines[0].details[1].reference.as_deref(), Some("U2"));
        assert!(lines[1].details.is_empty());
    }
}
