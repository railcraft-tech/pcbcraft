//! Two boards that are plugged together, each of them right alone. The nets on both
//! sides of a connector, a connector that is mirrored or turned, one that is beside
//! its place, and a ground that is far from what needs it are in no file of either
//! board, so neither ERC nor DRC sees them.

mod clearance;
mod ground;
mod joint;
mod lines;

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};

use self::joint::{Board, Joint};
use super::scheduler::TestContext;
use super::validator::{ready_jobs, spec_schema, Job, ValidatorInterface};
use crate::ports::BoardSource;

pub struct BoardStack;

/// Something, or what is wrong in the file, one text each.
type Checked<T> = Result<T, Vec<String>>;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    project: String,
    /// The boards that are plugged into this one. In a stack of three this is the
    /// one in the middle.
    boards: Vec<BoardSpec>,
    /// Parts of this board that may touch another one.
    #[serde(default)]
    ignore: Vec<String>,
}

/// A board with a project of its own, or a module of which only the pins are known.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BoardSpec {
    project: Option<String>,
    /// What a module has at the pads of each connector of this board.
    pins: Option<BTreeMap<String, Pins>>,
    name: Option<String>,
    connectors: Option<Connectors>,
    /// The side of this board and that of the other one that are inside.
    faces: Option<[Side; 2]>,
    /// Between the surfaces of the two boards.
    standoff_mm: Option<f64>,
    /// Between the parts of one board and anything of the other one.
    #[serde(default)]
    clearance_mm: f64,
    /// Nets that are called differently on the other board.
    #[serde(default)]
    nets: BTreeMap<String, Names>,
    /// Parts of the other board that may touch this one.
    #[serde(default)]
    ignore: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Pins {
    /// From the first pad on. `null` or an empty name is a pin with nothing on it.
    InOrder(Vec<Option<String>>),
    ByNumber(BTreeMap<String, String>),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Connectors {
    /// Those that have the same name on both boards.
    Same(Vec<String>),
    /// The one of this board, and the one of the other board that goes into it.
    Pairs(BTreeMap<String, String>),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Names {
    One(String),
    Several(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Side {
    Front,
    Back,
}

impl ValidatorInterface for BoardStack {
    fn type_name(&self) -> &'static str {
        "BoardStack"
    }

    fn groups(&self) -> &'static [&'static str] {
        &["quick", "pcb"]
    }

    fn schema(&self) -> Value {
        let name = json!({ "type": "string", "minLength": 1 });
        let names = json!({ "type": "array", "items": name });
        let side = json!({ "enum": ["front", "back"] });
        let either = |one: &Value, two: Value| json!({ "anyOf": [one, two] });
        let map = |values: Value| json!({ "type": "object", "additionalProperties": values });
        let in_order = json!({ "type": "array", "items": { "type": ["string", "null"] } });
        spec_schema(
            json!({
                "project": name,
                "ignore": names,
                "boards": {
                    "type": "array",
                    "minItems": 1,
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "properties": {
                            "project": name,
                            "pins": map(either(&in_order, map(json!({ "type": "string" })))),
                            "name": name,
                            "connectors": either(&names, map(name.clone())),
                            "faces": {
                                "type": "array",
                                "items": side,
                                "minItems": 2,
                                "maxItems": 2
                            },
                            "standoffMm": { "type": "number", "minimum": 0 },
                            "clearanceMm": { "type": "number", "minimum": 0 },
                            "nets": map(either(&name, names.clone())),
                            "ignore": names
                        }
                    }
                }
            }),
            &["project", "boards"],
        )
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({
            "project": project,
            "boards": [{ "project": "../../../other/other.kicad_pro", "connectors": ["J1"] }]
        })
    }

    /// Also a question that only the author of the file can answer, such as which
    /// sides face each other.
    fn unknown_names(&self, spec: &Value, ctx: &TestContext<'_>) -> Vec<String> {
        let Ok(spec) = serde_json::from_value::<Spec>(spec.clone()) else {
            return Vec::new();
        };
        match joints(&spec, ctx.boards) {
            Ok(Err(problems)) => problems,
            _ => Vec::new(),
        }
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec BoardStack")?;
        let (own, joints) = match joints(&spec, ctx.boards)? {
            Ok(found) => found,
            Err(problems) => bail!("{}", problems.join("; ")),
        };
        let mut found = Vec::new();
        for joint in &joints {
            found.extend(lines::of(&own, &spec.ignore, joint, ctx.solids)?);
        }
        Ok(ready_jobs(file_name, found))
    }
}

/// How this board is joined to each of the others, or what is wrong in the file.
/// An error is about a board that cannot be read.
fn joints<'a>(
    spec: &'a Spec,
    boards: &dyn BoardSource,
) -> Result<Checked<(Board, Vec<Joint<'a>>)>> {
    let own = Board::read(&spec.project, boards)?;
    let mut problems = own.unknown_ignored(&spec.ignore);
    let mut joints: Vec<Joint> = Vec::new();
    for board in &spec.boards {
        let name = name_of(board, &joints);
        match Joint::of(&own, board, name.clone(), boards)? {
            Ok(joint) => joints.push(joint),
            Err(wrong) => {
                let wrong = wrong.into_iter();
                problems.extend(wrong.map(|text| format!("boards: {name}: {text}")));
            }
        }
    }
    Ok(match problems.is_empty() {
        true => Ok((own, joints)),
        false => Err(problems),
    })
}

/// The name of the file, unless somebody gave another one. Two of the same board
/// can be plugged in, and every line needs its own name.
fn name_of(board: &BoardSpec, others: &[Joint]) -> String {
    let file = board.project.as_deref().map(Path::new);
    let file = file.and_then(|path| Some(path.file_stem()?.to_string_lossy().into_owned()));
    let name = board.name.clone().or(file);
    let name = name.unwrap_or_else(|| "module".into());
    let is_taken = |name: &str| others.iter().any(|own| own.name == name);
    let more = (2..).map(|count| format!("{name} {count}"));
    let mut names = std::iter::once(name.clone()).chain(more);
    names.find(|name| !is_taken(name)).unwrap_or(name)
}

impl Names {
    fn all(&self) -> Vec<String> {
        match self {
            Self::One(name) => vec![name.clone()],
            Self::Several(names) => names.clone(),
        }
    }
}

impl Side {
    fn of(on_back: bool) -> Self {
        if on_back {
            Self::Back
        } else {
            Self::Front
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::Back => "back",
        }
    }
}

#[cfg(test)]
mod tests;
