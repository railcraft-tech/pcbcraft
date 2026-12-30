//! Whether chips work together, in every run: tests in VHDL that stay with the
//! project, on the connections that the schematic has now.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{Context, Result};
use pcbcraft_domain::logic::Told;
use serde::Deserialize;
use serde_json::{json, Value};

use super::scheduler::TestContext;
use super::validator::{some, spec_schema, Job, Line, ValidatorInterface};
use crate::logic::{
    connect, mutate, read_sources, run_logic, Connections, Mutation, WiringArgs, LIMIT,
};
use crate::ports::{Finding, LogicJob, LogicSimulator, TestStatus};
use crate::schematic::Sheets;

pub struct Logic;

/// Findings printed for each test.
const CAP: usize = 20;
/// Mistakes and pins named in one note.
const NAMED: usize = 6;
/// The line about mistakes, and the key that asks for it.
const MUTATE: &str = "mutate";

#[derive(Debug, Deserialize)]
struct Spec {
    project: String,
    /// Parts of the schematic, and the entity that describes each.
    schematic: BTreeMap<String, String>,
    /// The rest is named as in `ghdl run`.
    #[serde(default)]
    high: Vec<String>,
    #[serde(default)]
    wire: Vec<String>,
    settle: Option<String>,
    /// Files that every test needs, and that come before it.
    #[serde(default)]
    models: Vec<PathBuf>,
    benches: BTreeMap<String, Bench>,
    /// Whether to try mistakes, and warn of those that no test notices.
    #[serde(default)]
    mutate: bool,
}

#[derive(Debug, Deserialize)]
struct Bench {
    file: PathBuf,
    top: Option<String>,
    time: Option<String>,
    #[serde(default)]
    option: Vec<String>,
}

/// A spec with the schematic and the files that it names.
struct Ready {
    connections: Connections,
    /// Files that a test reads or writes are relative to it, as in `ghdl run`.
    folder: PathBuf,
    benches: Vec<(String, LogicJob)>,
}

impl ValidatorInterface for Logic {
    fn type_name(&self) -> &'static str {
        "Logic"
    }

    fn program(&self) -> Option<&'static str> {
        Some("GHDL")
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({
            "project": project,
            "schematic": { "U1": "ls138", "U2": "ls245" },
            "high": ["+3V3"],
            "models": ["logic/models.vhd"],
            "benches": { "bus": { "file": "logic/bus.vhd" } }
        })
    }

    fn schema(&self) -> Value {
        let text = json!({ "type": "string", "minLength": 1 });
        let texts = json!({ "type": "array", "items": text });
        spec_schema(
            json!({
                "project": text,
                "schematic": {
                    "type": "object",
                    "minProperties": 1,
                    "additionalProperties": text
                },
                "high": texts,
                "wire": texts,
                "settle": text,
                "models": texts,
                "benches": {
                    "type": "object",
                    "minProperties": 1,
                    // A line is skipped by its first word.
                    "propertyNames": { "pattern": "^\\S+$", "not": { "const": MUTATE } },
                    "additionalProperties": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["file"],
                        "properties": {
                            "file": text,
                            "top": text,
                            "time": text,
                            "option": texts
                        }
                    }
                },
                "mutate": { "type": "boolean" }
            }),
            &["project", "schematic", "benches"],
        )
    }

    fn unknown_names(&self, spec: &Value, ctx: &TestContext<'_>) -> Vec<String> {
        let Ok(spec) = serde_json::from_value::<Spec>(spec.clone()) else {
            return Vec::new();
        };
        let sheets = spec.sheets(ctx);
        sheets.map_or(Vec::new(), |sheets| spec.unknown_names(&sheets))
    }

    fn run(&self, _: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec Logic")?;
        let ready = Rc::new(spec.ready(&spec.sheets(ctx)?)?);
        let jobs = (0..ready.benches.len()).map(|index| {
            let ready = Rc::clone(&ready);
            Job {
                label: ready.benches[index].0.clone(),
                subtest: true,
                run: Box::new(move |ctx| ready.line(index, ctx.logic)),
            }
        });
        let mut jobs: Vec<Job> = jobs.collect();
        if spec.mutate {
            jobs.push(Job {
                label: MUTATE.into(),
                subtest: true,
                run: Box::new(move |ctx| ready.mutated(ctx.logic)),
            });
        }
        Ok(jobs)
    }
}

impl Spec {
    fn sheets(&self, ctx: &TestContext<'_>) -> Result<Sheets> {
        // The main sheet has the name of its project.
        let main = Path::new(&self.project).with_extension("kicad_sch");
        Ok(Sheets::new(ctx.schematics.read(&main)?))
    }

    /// Parts and nets that the schematic does not have.
    fn unknown_names(&self, sheets: &Sheets) -> Vec<String> {
        let parts = self.schematic.keys().map(|name| ("schematic", name));
        let parts = parts.chain(self.wire.iter().map(|name| ("wire", name)));
        let parts = parts.filter_map(|(key, name)| Some((key, sheets.pins(name).err()?)));
        let nets = self.high.iter();
        let nets = nets.filter_map(|name| Some(("high", sheets.net(name).err()?)));
        parts
            .chain(nets)
            .map(|(key, error)| format!("{key}: {error:#}"))
            .collect()
    }

    fn ready(&self, sheets: &Sheets) -> Result<Ready> {
        let parts = self.schematic.iter();
        let connections = connect(
            sheets,
            &WiringArgs {
                part: parts
                    .map(|(part, model)| format!("{part}={model}"))
                    .collect(),
                high: self.high.clone(),
                wire: self.wire.clone(),
                settle: self.settle.clone(),
            },
        )?;
        let benches = self.benches.iter().map(|(name, bench)| {
            let paths = self.models.iter().chain([&bench.file]);
            let paths: Vec<PathBuf> = paths.cloned().collect();
            let job = LogicJob {
                files: read_sources(&paths).with_context(|| name.clone())?,
                top: bench.top.clone().unwrap_or_else(|| "test".into()),
                time: bench.time.clone().unwrap_or_default(),
                options: bench.option.clone(),
            };
            Ok((name.clone(), job))
        });
        let folder = Path::new(&self.project).parent();
        Ok(Ready {
            connections,
            folder: folder.unwrap_or(Path::new(".")).to_path_buf(),
            benches: benches.collect::<Result<_>>()?,
        })
    }
}

impl Ready {
    fn line(&self, index: usize, simulator: &dyn LogicSimulator) -> Result<Line> {
        let (name, job) = &self.benches[index];
        let connections = Some(&self.connections);
        let answer = run_logic(simulator, job, connections, &self.folder, LIMIT)?;
        let mut line = Line::from_findings(name, answer.findings(), CAP);
        // A test that passes never comes without what it knows nothing of.
        if index == 0 {
            let gone = self.connections.not_fitted.iter();
            let gone = gone.map(|own| format!("not fitted, so it does nothing here: {own}"));
            let gaps = self.connections.left_out.iter();
            line.notes = gone
                .chain(gaps.map(|gap| format!("no model: {gap}")))
                .collect();
        }
        Ok(line)
    }

    fn mutated(&self, simulator: &dyn LogicSimulator) -> Result<Line> {
        let jobs: Vec<LogicJob> = self.benches.iter().map(|(_, job)| job.clone()).collect();
        let found = mutate(simulator, &jobs, &self.connections, &self.folder)?;
        Ok(found.map_or_else(untried, |found| mutation(&found)))
    }
}

/// A mistake says something only about a test that passes without it.
fn untried() -> Line {
    let text = "no mistake was tried, because a test fails without one";
    Line::from_findings(MUTATE, vec![Finding::new(TestStatus::Warning, text)], CAP)
}

/// A mistake that nobody notices says that a test is weak, and not that the board
/// is wrong. So it is a warning.
fn mutation(found: &Mutation) -> Line {
    let findings = found.unnoticed.iter().map(unnoticed).collect();
    let mut line = Line::from_findings(MUTATE, findings, CAP);
    let (noticed, counted) = (found.noticed(), found.tried - found.same.len());
    // A note, because the data of a run has only the first word of a name.
    let note = format!("{noticed} of {counted} mistakes noticed");
    line.notes.push(note);
    if found.tried < found.of {
        let (tried, of) = (found.tried, found.of);
        let note = format!("only {tried} of {of} mistakes were tried");
        line.notes.push(note);
    }
    let unsure: Vec<String> = found.unsure.iter().map(|own| own.text.clone()).collect();
    for (what, names) in [
        ("not noticed, and may change nothing", &unsure),
        ("no model looks at", &found.unused),
    ] {
        if !names.is_empty() {
            line.notes.push(format!("{what}: {}", some(names, NAMED)));
        }
    }
    line
}

fn unnoticed(own: &Told) -> Finding {
    let mut finding = Finding::new(
        TestStatus::Warning,
        format!("no test notices: {}", own.text),
    );
    if let Some(part) = own.parts.first() {
        let pad = own.pins.first().and_then(|pin| pin.rsplit_once('.'));
        finding = finding.part(part).pad(pad.map(|(_, pad)| pad));
    }
    if let Some(part) = own.parts.get(1) {
        finding = finding.other_part(part);
    }
    if let Some(net) = own.nets.first() {
        finding = finding.net(net);
    }
    if let Some(net) = own.nets.get(1) {
        finding = finding.other_net(net);
    }
    finding
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

    use super::super::validator::compiled;
    use super::*;
    use crate::ports::{LogicLog, TestStatus};
    use crate::schematic::tests::supply_sheet;
    use crate::validate::scheduler::tests::NoSimulator;

    /// A regulator whose EN is held by R1, and two tests that are only names.
    struct Files(PathBuf);

    impl Files {
        fn new(name: &str) -> Self {
            let name = format!("pcbcraft-logic-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            fs::create_dir_all(&dir).unwrap();
            for name in ["models.vhd", "enable.vhd", "start.vhd"] {
                fs::write(dir.join(name), name).unwrap();
            }
            Self(dir)
        }

        fn spec(&self, changes: Value) -> Spec {
            let path = |name: &str| self.0.join(name).display().to_string();
            let mut spec = json!({
                "project": path("board.kicad_pro"),
                "schematic": { "U1": "ldo" },
                "high": ["+5V"],
                "models": [path("models.vhd")],
                "benches": {
                    "enable": { "file": path("enable.vhd") },
                    "start": { "file": path("start.vhd"), "top": "bench", "time": "2us" }
                }
            });
            for (key, own) in changes.as_object().unwrap() {
                spec[key] = own.clone();
            }
            serde_json::from_value(spec).unwrap()
        }
    }

    impl Drop for Files {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Says one thing of the first test and another of the second.
    struct Says(PathBuf, &'static str, &'static str);

    impl LogicSimulator for Says {
        fn run(&self, job: &LogicJob, dir: &Path, _: Duration) -> Result<LogicLog> {
            assert_eq!(dir, self.0);
            let names: Vec<&str> = job.files.iter().map(|(name, _)| name.as_str()).collect();
            assert_eq!(names[1], "models.vhd", "after the connections");
            let text = match (names[2], job.top.as_str(), job.time.as_str()) {
                ("enable.vhd", "test", "1ms") => self.1,
                ("start.vhd", "bench", "2us") => self.2,
                other => panic!("{other:?}"),
            };
            Ok(LogicLog {
                has_run: true,
                text: text.into(),
            })
        }
    }

    fn sheets() -> Sheets {
        let schematic = supply_sheet().as_basis().schematic.clone();
        Sheets::new((*schematic).clone())
    }

    #[test]
    fn each_test_is_a_line_with_what_failed_and_when() {
        let files = Files::new("lines");
        let ready = files.spec(json!({})).ready(&sheets()).unwrap();
        let says = Says(
            files.0.clone(),
            "w.vhd:1:2:@46ns:(report error): pcbcraft net floats VDD_3V3\n\
             enable.vhd:9:2:@60ns:(assertion error): no output\n\
             enable.vhd:9:2:@80ns:(assertion error): no output\n\
             enable.vhd:11:2:@90ns:(assertion warning): it is late\n\
             numeric_std.vhd:1:2:@0ms:(assertion warning): metavalue\n\
             simulation finished @5us\n",
            "ghdl:info: simulation stopped by --stop-time @2us\n",
        );
        let first = ready.line(0, &says).unwrap();
        assert_eq!((&*first.name, first.status), ("enable", TestStatus::Failed));
        assert_eq!(
            first.texts(),
            [
                "VDD_3V3 at 46ns: an input floats; on it: U1.3",
                "no output at 60ns, 2 times until 80ns (enable.vhd:9)",
                "it is late at 90ns (enable.vhd:11)",
            ]
        );
        assert_eq!(first.details[0].net.as_deref(), Some("VDD_3V3"));
        assert_eq!(first.details[2].status, Some(TestStatus::Warning));
        let second = ready.line(1, &says).unwrap();
        assert_eq!(
            (&*second.name, second.status),
            ("start", TestStatus::Passed)
        );
    }

    #[test]
    fn the_first_line_says_what_has_no_model() {
        let files = Files::new("gaps");
        let mut ready = files.spec(json!({})).ready(&sheets()).unwrap();
        ready.connections.left_out = vec!["J1 on /D0".into()];
        ready.connections.not_fitted = vec!["U2".into()];
        let ends = "simulation finished @5us\n";
        let says = Says(files.0.clone(), ends, ends);
        let notes = [
            "not fitted, so it does nothing here: U2",
            "no model: J1 on /D0",
        ];
        assert_eq!(ready.line(0, &says).unwrap().notes, notes);
        assert!(ready.line(1, &says).unwrap().notes.is_empty());
    }

    #[test]
    fn without_the_simulator_nothing_passes() {
        let files = Files::new("none");
        let ready = files.spec(json!({})).ready(&sheets()).unwrap();
        for index in 0..2 {
            let err = ready.line(index, &NoSimulator).unwrap_err();
            assert!(format!("{err:#}").contains("no simulator"), "{err:#}");
        }
    }

    #[test]
    fn names_that_the_schematic_does_not_have_are_known_before() {
        let files = Files::new("names");
        let spec = files.spec(json!({
            "schematic": { "U1": "ldo", "U2": "ldo" },
            "high": ["+5V", "+5W"],
            "wire": ["R9"]
        }));
        let unknown = spec.unknown_names(&sheets());
        assert_eq!(unknown.len(), 3, "{unknown:?}");
        for (own, wanted) in unknown.iter().zip([
            "schematic: no part 'U2'",
            "wire: no part 'R9'",
            "high: no net '+5W'",
        ]) {
            assert!(own.starts_with(wanted), "{own}");
        }
        assert!(files.spec(json!({})).unknown_names(&sheets()).is_empty());
    }

    #[test]
    fn a_file_that_is_not_there_is_named() {
        let files = Files::new("missing");
        let gone = json!({ "bus": { "file": "/no/such/bus.vhd" } });
        let err = files.spec(json!({ "benches": gone })).ready(&sheets());
        let err = err.err().map(|err| format!("{err:#}")).unwrap();
        assert!(err.contains("bus: cannot read /no/such/bus.vhd"), "{err}");
    }

    #[test]
    fn the_schema_wants_parts_and_tests() {
        let schema = compiled(&Logic.schema()).unwrap();
        let with = |key: &str, own: Value| {
            let mut spec = Logic.scaffold("board.kicad_pro");
            spec[key] = own;
            schema.is_valid(&spec)
        };
        assert!(with("wire", json!(["R5"])));
        assert!(with("mutate", json!(true)));
        for (key, wrong) in [
            ("schematic", json!({})),
            ("schematic", json!(["U1=ls245"])),
            ("benches", json!({})),
            ("benches", json!({ "bus": "bus.vhd" })),
            ("benches", json!({ "a bus": { "file": "bus.vhd" } })),
            // The line about mistakes has this name.
            ("benches", json!({ "mutate": { "file": "bus.vhd" } })),
            ("mutate", json!("yes")),
            (
                "benches",
                json!({ "bus": { "file": "bus.vhd", "stop": "1us" } }),
            ),
        ] {
            assert!(!with(key, wrong.clone()), "{key}: {wrong}");
        }
    }

    #[test]
    fn mistakes_that_nobody_notices_are_warnings() {
        let told = |kind, text: &str, pins: &[&str], nets: &[&str]| Told {
            kind,
            text: text.into(),
            parts: vec![pins
                .first()
                .map_or("R3", |pin| &pin[..pin.len() - 2])
                .into()],
            pins: pins.iter().map(|own| own.to_string()).collect(),
            nets: nets.iter().map(|own| own.to_string()).collect(),
        };
        let swapped = told("swapped", "2 and 3 swapped", &["U2.2", "U2.3"], &["A", "B"]);
        let found = Mutation {
            of: 1234,
            tried: 1000,
            unnoticed: vec![
                swapped.clone(),
                told("missing", "R3 missing", &[], &["CS", "VCC"]),
            ],
            unsure: vec![told("open", "U2.7 open", &["U2.7"], &["C"])],
            same: vec![swapped],
            unused: vec!["U1.5".into()],
        };
        let line = mutation(&found);
        assert_eq!(line.status, TestStatus::Warning);
        assert_eq!(line.name, MUTATE);
        assert_eq!(
            line.texts(),
            [
                "no test notices: 2 and 3 swapped",
                "no test notices: R3 missing"
            ]
        );
        let first = &line.details[0];
        let named = [
            &first.reference,
            &first.pad,
            &first.net,
            &first.other_net,
            &line.details[1].reference,
            &line.details[1].pad,
        ];
        let named = named.map(|own| own.as_deref().unwrap_or("-"));
        assert_eq!(named, ["U2", "2", "A", "B", "R3", "-"]);
        assert_eq!(
            line.notes,
            [
                "996 of 999 mistakes noticed",
                "only 1000 of 1234 mistakes were tried",
                "not noticed, and may change nothing: U2.7 open",
                "no model looks at: U1.5",
            ]
        );
        let none = Mutation {
            unnoticed: Vec::new(),
            ..found
        };
        assert_eq!(mutation(&none).status, TestStatus::Passed);
    }

    #[test]
    fn no_mistake_is_tried_on_a_test_that_fails() {
        let files = Files::new("mutate");
        let spec = files.spec(json!({ "mutate": true }));
        assert!(spec.mutate);
        let ready = spec.ready(&sheets()).unwrap();
        let says = Says(
            files.0.clone(),
            "simulation finished @5us\n",
            "start.vhd:9:2:@60ns:(assertion error): no\n",
        );
        let line = ready.mutated(&says).unwrap();
        assert_eq!((&*line.name, line.status), (MUTATE, TestStatus::Warning));
        assert!(line.texts()[0].contains("a test fails without one"));
        assert!(ready.mutated(&NoSimulator).is_err());
    }
}
