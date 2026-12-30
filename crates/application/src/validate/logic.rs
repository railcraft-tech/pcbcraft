//! Whether chips work together, in every run: tests in VHDL that stay with the
//! project, on the connections that the schematic has now.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};

use super::scheduler::TestContext;
use super::validator::{spec_schema, Job, Line, ValidatorInterface};
use crate::logic::{connect, read_sources, run_logic, Connections, WiringArgs, LIMIT};
use crate::ports::{LogicJob, LogicSimulator};
use crate::schematic::Sheets;

pub struct Logic;

/// Findings printed for each test.
const CAP: usize = 20;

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
                    "propertyNames": { "pattern": "^\\S+$" },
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
                }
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
        Ok(jobs.collect())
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
            let gaps = self.connections.left_out.iter();
            line.notes = gaps.map(|gap| format!("no model: {gap}")).collect();
        }
        Ok(line)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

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
        let ends = "simulation finished @5us\n";
        let says = Says(files.0.clone(), ends, ends);
        assert_eq!(ready.line(0, &says).unwrap().notes, ["no model: J1 on /D0"]);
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
        let schema = jsonschema::validator_for(&Logic.schema()).unwrap();
        let with = |key: &str, own: Value| {
            let mut spec = Logic.scaffold("board.kicad_pro");
            spec[key] = own;
            schema.is_valid(&spec)
        };
        assert!(with("wire", json!(["R5"])));
        for (key, wrong) in [
            ("schematic", json!({})),
            ("schematic", json!(["U1=ls245"])),
            ("benches", json!({})),
            ("benches", json!({ "bus": "bus.vhd" })),
            ("benches", json!({ "a bus": { "file": "bus.vhd" } })),
            (
                "benches",
                json!({ "bus": { "file": "bus.vhd", "stop": "1us" } }),
            ),
        ] {
            assert!(!with(key, wrong.clone()), "{key}: {wrong}");
        }
    }
}
