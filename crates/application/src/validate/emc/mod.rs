//! Geometric EMC risk screen. Thresholds follow the usual layout rules
//! (decoupling distance, ground fill, edge clearance, λ/20 stitching).
//! Harmonic limits are compared only with numbers the spec supplies.

mod board_edge;
mod cavity;
mod clamps;
mod classify;
mod clock_routing;
mod converter_loop;
mod crosstalk;
mod decoupling;
mod diff_pair_skew;
mod esd_path;
mod ground_plane;
mod harmonic_limits;
mod inductor_leakage;
mod io_filtering;
mod model;
mod pair_impedance;
mod port_protection;
mod return_path;
mod stackup;
mod switching_copper;
mod via_stitching;

#[cfg(test)]
pub(super) mod test_support;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use anyhow::{bail, Context, Result};
use pcbcraft_domain::geometry::{BoardFacts, BoardGeometry};
use pcbcraft_domain::names::natural;
use pcbcraft_domain::net::roles as nets;
use pcbcraft_domain::parts::PartRecord;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Map, Value};

pub(super) use classify::{is_called_connector, is_external_footprint};
pub(super) use clock_routing::clock_tokens;

use super::scheduler::TestContext;
use super::validator::{
    checks_schema, ready_jobs, some, spec_schema, Job, Line, ValidatorInterface,
};
use crate::ports::{FieldSolver, Finding, ProgramMissing, TestStatus};
use crate::product::{parts_of, unknown_name, unknown_parts, Product};
use model::{Design, Model};

const DETAIL_CAP: usize = 12;

/// What calculates fields, or why nothing does.
pub type Solver<'a> = Result<&'a dyn FieldSolver, &'a ProgramMissing>;

/// What a check has to say, or the work that is left when a program has to
/// calculate first. That starts when its line is asked for, so a line that is
/// skipped costs nothing.
enum Answer {
    Now(Line),
    Later(Work),
}

type Work = Box<dyn FnOnce(&BoardGeometry, &BoardFacts, Solver<'_>) -> Line>;

impl From<Line> for Answer {
    fn from(line: Line) -> Self {
        Self::Now(line)
    }
}

/// One registered check. `run` parses the check's settings and measures the board.
struct CheckDef {
    name: &'static str,
    default_enabled: bool,
    schema: fn() -> Value,
    run: fn(&Model<'_>, &Value) -> Result<Answer>,
}

const CHECKS: &[CheckDef] = &[
    CheckDef {
        name: "ground-plane",
        default_enabled: true,
        schema: ground_plane::schema,
        run: |model, settings| Ok(ground_plane::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "decoupling",
        default_enabled: true,
        schema: decoupling::schema,
        run: |model, settings| Ok(decoupling::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "io-filtering",
        default_enabled: true,
        schema: io_filtering::schema,
        run: |model, settings| Ok(io_filtering::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "switching-copper",
        default_enabled: true,
        schema: switching_copper::schema,
        run: |model, settings| Ok(switching_copper::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "converter-loop",
        default_enabled: true,
        schema: converter_loop::schema,
        run: |model, settings| Ok(converter_loop::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "clock-routing",
        default_enabled: true,
        schema: clock_routing::schema,
        run: |model, settings| Ok(clock_routing::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "via-stitching",
        default_enabled: true,
        schema: via_stitching::schema,
        run: |model, settings| Ok(via_stitching::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "board-edge",
        default_enabled: true,
        schema: board_edge::schema,
        run: |model, settings| Ok(board_edge::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "return-path",
        default_enabled: true,
        schema: return_path::schema,
        run: |model, settings| Ok(return_path::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "crosstalk",
        default_enabled: true,
        schema: crosstalk::schema,
        run: |model, settings| Ok(crosstalk::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "esd-path",
        default_enabled: true,
        schema: esd_path::schema,
        run: |model, settings| Ok(esd_path::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: port_protection::NAME,
        default_enabled: true,
        schema: port_protection::schema,
        run: |model, settings| Ok(port_protection::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "inductor-leakage",
        default_enabled: true,
        schema: inductor_leakage::schema,
        run: |model, settings| Ok(inductor_leakage::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "diff-pair-skew",
        default_enabled: true,
        schema: diff_pair_skew::schema,
        run: |model, settings| Ok(diff_pair_skew::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: pair_impedance::NAME,
        default_enabled: true,
        schema: pair_impedance::schema,
        run: |model, settings| Ok(pair_impedance::run(model, &parse(settings)?)),
    },
    CheckDef {
        name: "stackup",
        default_enabled: true,
        schema: stackup::schema,
        run: |model, settings| Ok(stackup::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "cavity-resonance",
        default_enabled: true,
        schema: cavity::schema,
        run: |model, settings| Ok(cavity::run(model, &parse(settings)?).into()),
    },
    CheckDef {
        name: "harmonic-limits",
        default_enabled: false,
        schema: harmonic_limits::schema,
        run: |_, settings| Ok(harmonic_limits::run(&parse(settings)?).into()),
    },
];

/// Settings for one check. A missing `settings` block means every default.
fn parse<T: DeserializeOwned>(settings: &Value) -> Result<T> {
    let settings = if settings.is_null() {
        Value::Object(Map::new())
    } else {
        settings.clone()
    };
    Ok(serde_json::from_value(settings)?)
}

pub struct EMCValidator;

#[derive(Debug, Deserialize)]
struct Spec {
    project: String,
    #[serde(default)]
    checks: BTreeMap<String, CheckConfig>,
}

#[derive(Debug, Deserialize)]
struct CheckConfig {
    #[serde(default = "enabled_on")]
    enabled: bool,
    #[serde(default)]
    settings: Value,
}

fn enabled_on() -> bool {
    true
}

impl Spec {
    /// `None` when the test does not have the check, or turned it off.
    fn settings_of<T: DeserializeOwned>(&self, check: &str) -> Option<T> {
        let own = self.checks.get(check).filter(|check| check.enabled)?;
        parse(&own.settings).ok()
    }
}

/// What `product` in `pcbcraft.yaml` names and the board does not have.
fn unknown_in_product(product: &Product, board: &BoardGeometry) -> Vec<String> {
    let ports = product.ports.iter().flat_map(BTreeMap::keys);
    let mut wrong = unknown_parts("ports", ports, board);
    let nets = board.shapes.iter().filter_map(|shape| shape.net.as_deref());
    let either: BTreeSet<&str> = nets.chain(parts_of(board)).collect();
    let either: Vec<&str> = either.into_iter().collect();
    let sources = product.frequencies.keys();
    let sources =
        sources.filter_map(|name| unknown_name("frequencies", "part or net", name, &either));
    wrong.extend(sources);
    wrong
}

pub fn scaffold_checks() -> Value {
    let mut checks = Map::new();
    for check in CHECKS {
        checks.insert(
            check.name.to_string(),
            json!({
                "enabled": check.default_enabled,
                "settings": {}
            }),
        );
    }
    Value::Object(checks)
}

/// One answer for each check, by its name. `facts` gives the stackup; without it
/// the checks assume usual heights.
fn evaluate(
    board: &BoardGeometry,
    facts: &BoardFacts,
    design: &Design,
    spec: &Value,
    skip: &dyn Fn(&str) -> bool,
) -> Result<Vec<(&'static str, Answer)>> {
    let spec: Spec = serde_json::from_value(spec.clone()).context("spec EMCValidator")?;
    for name in spec.checks.keys() {
        if !CHECKS.iter().any(|check| check.name == name) {
            bail!("unknown EMC check '{name}'");
        }
    }
    let model = Model::new(board, facts, design);
    let mut answers = Vec::with_capacity(CHECKS.len());
    for check in CHECKS {
        let (enabled, settings) = match spec.checks.get(check.name) {
            Some(config) => (config.enabled, &config.settings),
            None => (check.default_enabled, &Value::Null),
        };
        if !enabled || skip(check.name) {
            let line = match check.default_enabled {
                true => not_run(check.name, TestStatus::Skipped, "disabled"),
                false => not_run(check.name, TestStatus::Off, "off by default"),
            };
            answers.push((check.name, line.into()));
            continue;
        }
        let answer =
            (check.run)(&model, settings).with_context(|| format!("{} settings", check.name))?;
        answers.push((check.name, answer));
    }
    Ok(answers)
}

impl ValidatorInterface for EMCValidator {
    fn type_name(&self) -> &'static str {
        "EMCValidator"
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({ "project": project, "checks": scaffold_checks() })
    }

    fn schema(&self) -> Value {
        let names: Vec<&str> = CHECKS.iter().map(|check| check.name).collect();
        let schema_of = |name: &str| {
            let check = CHECKS.iter().find(|check| check.name == name);
            check.map(|check| (check.schema)())
        };
        let checks = checks_schema(&names, |name| {
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "enabled": { "type": "boolean" },
                    "settings": schema_of(name)
                }
            })
        });
        spec_schema(
            json!({
                "project": { "type": "string", "minLength": 1 },
                "checks": checks
            }),
            &["project"],
        )
    }

    fn unknown_names(&self, spec: &Value, ctx: &TestContext<'_>) -> Vec<String> {
        let Ok(spec) = serde_json::from_value::<Spec>(spec.clone()) else {
            return Vec::new();
        };
        let Ok(board) = ctx.boards.load(Path::new(&spec.project)) else {
            return Vec::new();
        };
        let mut wrong = unknown_in_product(ctx.product, &board);
        if let Some(own) = spec.settings_of(pair_impedance::NAME) {
            wrong.extend(pair_impedance::unknown_nets(&own, &board));
        }
        if let Some(own) = spec.settings_of(port_protection::NAME) {
            wrong.extend(port_protection::unknown_pins(&own, &board));
        }
        wrong
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        self.run_skipping(file_name, spec, ctx, &|_| false)
    }

    fn run_skipping(
        &self,
        file_name: &str,
        spec: &Value,
        ctx: &TestContext<'_>,
        skip: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<Job>> {
        let parsed: Spec = serde_json::from_value(spec.clone()).context("spec EMCValidator")?;
        let project = Path::new(&parsed.project);
        let board = ctx.boards.load(project)?;
        let facts = ctx.boards.facts(project)?;
        // A project without readable schematics still gets every geometric check.
        let symbols = ctx.symbols.symbols(project).unwrap_or_default();
        let footprints = ctx.boards.footprints(project)?;
        let mut design = Design {
            rules: ctx.boards.rules(project)?,
            product: ctx.product.clone(),
            ..Design::default()
        };
        for part in symbols {
            for (number, name) in part.pins {
                let pin = format!("{}.{number}", part.reference);
                design.pin_names.insert(pin, name);
            }
            design.symbols.insert(part.reference.clone(), part.symbol);
            design.values.insert(part.reference, part.value);
        }
        design.coil_cards = coil_cards(project, ctx);
        // The board says it last: a part there may be older than the schematic.
        for part in footprints.iter() {
            if part.is_unfitted {
                design.unfitted.insert(part.reference.clone());
            }
            for pad in &part.pads {
                let pin = || format!("{}.{}", part.reference, pad.number);
                if let Some(kind) = &pad.pin_type {
                    design.pin_types.insert(pin(), kind.clone());
                }
                if let Some(name) = &pad.pin_name {
                    design.pin_names.insert(pin(), name.clone());
                }
            }
        }
        let answers = evaluate(&board, &facts, &design, spec, skip)?.into_iter();
        let jobs = answers.flat_map(|(name, answer)| match answer {
            Answer::Now(line) => ready_jobs(file_name, vec![line]),
            Answer::Later(work) => {
                let project = parsed.project.clone();
                let run = move |ctx: &TestContext<'_>| {
                    let project = Path::new(&project);
                    let solver = ctx.field_solver.as_ref().copied();
                    let (board, facts) = (ctx.boards.load(project)?, ctx.boards.facts(project)?);
                    Ok(work(&board, &facts, solver))
                };
                vec![Job {
                    label: name.into(),
                    subtest: true,
                    run: Box::new(run),
                }]
            }
        });
        Ok(jobs.collect())
    }
}

/// What the catalog knows of the coils. A project without cards is checked as well.
fn coil_cards(project: &Path, ctx: &TestContext<'_>) -> HashMap<String, PartRecord> {
    let parts = ctx.used_parts.list(project, ctx.variant);
    let parts = parts.unwrap_or_default().into_iter();
    let coils = parts.filter(|own| classify::prefix_is(&own.reference, &["L"]));
    let with_card = coils.filter_map(|own| {
        let card = ctx.cards.card(project, own.supplier, &own.part_id);
        Some((own.reference, card.ok()??))
    });
    with_card.collect()
}

/// Every check reports through this: the worst finding wins, details are capped.
fn finish(name: &str, findings: Vec<Finding>) -> Line {
    Line::from_findings(name, findings, DETAIL_CAP)
}

/// How many names stand in a note.
const NAMED: usize = 5;

/// What a check looked at, as `clocks: SCK, XIN and 3 more`, so that a line that
/// passes does not hide what was not recognized. `none` is said of nothing.
fn looked_at<'a>(names: impl IntoIterator<Item = &'a str>, what: &str, none: &str) -> String {
    let mut names: Vec<String> = names.into_iter().map(str::to_string).collect();
    names.sort_by_key(|name| natural(name));
    names.dedup();
    match names.is_empty() {
        true => none.into(),
        false => format!("{what}: {}", some(&names, NAMED)),
    }
}

fn pass(name: &str, detail: &str) -> Line {
    Line::passed(name, vec![detail.into()])
}

fn not_run(name: &str, status: TestStatus, why: &str) -> Line {
    Line {
        name: name.into(),
        subtest: true,
        status,
        details: vec![why.into()],
        assertions: 0,
        ..Line::default()
    }
}

fn tokens(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

fn lambda_mm(frequency_mhz: f64, epsilon_r: f64) -> Option<f64> {
    if frequency_mhz <= 0.0 || epsilon_r <= 0.0 {
        return None;
    }
    Some(299_792.458 / (frequency_mhz * epsilon_r.sqrt()))
}

fn number_schema() -> Value {
    json!({ "type": "number" })
}

fn string_list_schema() -> Value {
    json!({ "type": "array", "items": { "type": "string" } })
}

fn object_schema(properties: Value) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": properties
    })
}

#[cfg(test)]
mod tests {
    use super::super::validator::compiled;
    use super::test_support::*;
    use super::*;
    use pcbcraft_domain::geometry::{Point, Source};

    #[test]
    fn a_quiet_two_layer_board_passes_what_can_be_judged() {
        let lines = run(&quiet(), &spec_only());
        assert_eq!(lines.len(), CHECKS.len());
        for found in &lines {
            let expected = match found.name.as_str() {
                // Nobody gave it limits.
                "harmonic-limits" => TestStatus::Off,
                // Nobody named the ports.
                "port-protection" => TestStatus::Skipped,
                _ => TestStatus::Passed,
            };
            assert_eq!(found.status, expected, "{} {:?}", found.name, found.details);
        }
        assert_eq!(
            line(&lines, "cavity-resonance").texts()[0],
            "no two neighbouring planes"
        );
    }

    #[test]
    fn a_line_that_passes_says_what_it_looked_at() {
        let notes = |board: &BoardGeometry, check: &str| {
            let lines = run(board, &spec_only());
            line(&lines, check).notes.join("; ")
        };
        let mut board = quiet();
        for (check, none) in [
            ("decoupling", "no part called U or IC"),
            ("io-filtering", "no part is recognized as a connector"),
            ("switching-copper", "no switch node was recognized"),
            ("converter-loop", "no converter was recognized"),
            ("clock-routing", "no net is called like a clock"),
            ("esd-path", "no part is recognized as a TVS"),
            ("inductor-leakage", "no inductor without a shield"),
            ("diff-pair-skew", "no two nets are called like the halves"),
        ] {
            let said = notes(&board, check);
            assert!(said.starts_with(none), "{check}: {said}");
        }
        for (row, net) in ["SCK", "CLK10", "CLK2", "USB_DP", "USB_DM", "CANH", "CANL"]
            .iter()
            .enumerate()
        {
            let at = Point::new(20.0, 20.0 + 3.0 * row as f64);
            board.shapes.push(track(net, "F.Cu", at, 10.0, 0.2));
        }
        assert_eq!(
            notes(&board, "clock-routing"),
            "clocks: CLK2, CLK10, SCK; fast pairs, looked at only for gaps of the plane: USB_DP"
        );
        assert_eq!(
            notes(&board, "diff-pair-skew"),
            "pairs: USB_DP; too slow for skew to matter: CANH; without a way from part to part, judged by all their track: USB_DP"
        );
    }

    #[test]
    fn a_missing_ground_zone_fails_and_a_disabled_check_is_skipped() {
        let mut board = quiet();
        board.shapes.retain(|shape| shape.source != Source::Zone);
        let lines = run(
            &board,
            &json!({
                "project": "board.kicad_pro",
                "checks": { "ground-plane": { "enabled": false, "settings": {} } }
            }),
        );
        assert_eq!(line(&lines, "ground-plane").status, TestStatus::Skipped);
        // `tests init type` writes down what is off anyway.
        let harmonics = json!({ "harmonic-limits": { "enabled": false, "settings": {} } });
        let spec = json!({ "project": "board.kicad_pro", "checks": harmonics });
        let status = line(&run(&board, &spec), "harmonic-limits").status;
        assert_eq!(status, TestStatus::Off);
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "ground-plane").status, TestStatus::Failed);
    }

    #[test]
    fn an_unknown_check_or_setting_is_an_error_naming_the_check() {
        let unknown = json!({
            "project": "board.kicad_pro",
            "checks": { "nope": { "enabled": true } }
        });
        let error = |spec: &Value| {
            let (board, facts, design) = (quiet(), BoardFacts::default(), Design::default());
            let answers = evaluate(&board, &facts, &design, spec, &|_| false);
            format!("{:#}", answers.err().expect("an error"))
        };
        let own = error(&unknown);
        assert!(own.contains("unknown EMC check 'nope'"), "{own}");
        let bad = json!({
            "project": "board.kicad_pro",
            "checks": { "crosstalk": { "settings": { "bogus": 1 } } }
        });
        let own = error(&bad);
        assert!(own.contains("crosstalk settings"), "{own}");
    }

    #[test]
    fn every_registered_check_parses_its_default_settings() {
        let (board, facts, design) = (quiet(), BoardFacts::default(), Design::default());
        let model = Model::new(&board, &facts, &design);
        for check in CHECKS {
            let Answer::Now(found) = (check.run)(&model, &Value::Null).unwrap() else {
                panic!("{} asks a program about a board without pairs", check.name);
            };
            assert_eq!(found.name, check.name);
        }
    }

    #[test]
    fn the_schema_rejects_an_unknown_check_and_accepts_the_scaffold() {
        let validator = compiled(&EMCValidator.schema()).unwrap();
        let unknown = json!({
            "project": "board.kicad_pro",
            "checks": { "nope": { "enabled": true, "settings": {} } }
        });
        assert!(validator.validate(&unknown).is_err());
        let scaffold = serde_json::from_str::<Value>(
            &super::super::init::scaffold_body("EMCValidator", "board.kicad_pro").unwrap(),
        )
        .unwrap();
        let spec = scaffold.get("spec").unwrap();
        assert!(validator.validate(spec).is_ok(), "{spec}");
        assert_eq!(
            spec.pointer("/checks/harmonic-limits/enabled"),
            Some(&Value::Bool(false))
        );
    }

    #[test]
    fn every_setting_the_schema_accepts_also_deserializes() {
        let validator = compiled(&EMCValidator.schema()).unwrap();
        let spec = json!({
            "project": "board.kicad_pro",
            "checks": {
                "clock-routing": {
                    "settings": { "frequencyMHz": 16, "riseTimeNs": 1.0, "epsilonR": 4.2 }
                },
                "via-stitching": { "settings": { "frequencyMHz": 300, "epsilonR": 4.2 } },
                "board-edge": { "settings": { "heightFactor": 3.0 } },
                "crosstalk": { "settings": { "widthFactor": 3.0 } },
                "decoupling": { "settings": { "clusterMm": 2.0, "hfMaxUf": 1.0 } },
                "io-filtering": { "settings": { "minPins": 5 } },
                "converter-loop": { "settings": { "maxMm": 8, "nearMm": 2, "smallUf": 0.1 } },
                "pair-impedance": {
                    "settings": {
                        "tolerancePercent": 15,
                        "pairs": [{ "nets": ["A", "B"], "ohms": 120, "tolerancePercent": 5 }],
                        "ignore": ["C"]
                    }
                }
            }
        });
        assert!(validator.validate(&spec).is_ok());
        run(&quiet(), &spec);
    }
}
