use std::collections::BTreeSet;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use pcbcraft_application::config::Config;
use pcbcraft_application::ports::{BrokenFile, ProgramMissing, RunSummary, TestPrinter};
use pcbcraft_application::validate::{
    known_types, order, relative_path, run_tests_skipping, schema_problems, write_one,
    write_scaffold, Baseline, Comparison, LoadedTest, RunReport, RunTotals, TestContext,
};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::validate::TestFile;
use pcbcraft_kicad::project::resolve_in;
use pcbcraft_kicad::saved::SavedFile;
use pcbcraft_kicad::{KiCad, ProjectCards, ProjectFiles};
use pcbcraft_suppliers::LiveStock;

use super::args::{InitTypeArgs, OutputFormat, RunArgs, SingleRunArgs, TestsDir};
use super::output::{place, wrote, Outcome, ScratchDir};
use super::programs::{self, Simulator};
use super::providers;
use crate::junit::{self, Capture, Report};
use crate::printer::{memory_label, ConsolePrinter};

pub fn run(cwd: &Path, args: &RunArgs, color: bool) -> Outcome {
    Outcome::from_result(run_result(cwd, args, color))
}

pub fn list(cwd: &Path, args: &TestsDir) -> Outcome {
    Outcome::from_result(list_result(cwd, args))
}

pub fn init_defaults(cwd: &Path, args: &TestsDir) -> Outcome {
    Outcome::from_result(init_defaults_result(cwd, args))
}

pub fn init_type(cwd: &Path, args: &InitTypeArgs) -> Outcome {
    Outcome::from_result(init_type_result(cwd, args))
}

pub fn single_run(cwd: &Path, args: &SingleRunArgs, color: bool) -> Outcome {
    Outcome::from_result(single_run_result(cwd, args, color))
}

/// Store a piped spec, including an empty pipe, so the command can reject it.
pub fn read_piped_spec(args: &mut SingleRunArgs, piped: Option<String>) -> Result<()> {
    let Some(text) = piped else {
        return Ok(());
    };
    args.stdin_json = Some(text);
    Ok(())
}

/// Which tests somebody asks for.
#[derive(Clone, Copy)]
pub struct Asking<'a> {
    pub directory: Option<&'a Path>,
    pub name: Option<&'a str>,
    pub group: Option<&'a str>,
}

/// The files of the tests that somebody asks for, by the names of the tests.
pub struct Selection {
    pub files: Vec<(String, PathBuf)>,
    /// The other tests in the same folder.
    pub left_out: Vec<String>,
}

impl Asking<'_> {
    pub fn directory(&self, cwd: &Path) -> PathBuf {
        test_dir(cwd, self.directory)
    }

    /// The error is a mistake in the question, or that there is nothing to run.
    pub fn select(&self, cwd: &Path, config: &Config) -> Result<Selection, String> {
        if self.name.is_some() && self.group.is_some() {
            return Err("pass name or group, not both\n".into());
        }
        let directory = self.directory(cwd);
        if !directory.is_dir() {
            return Err(format!("no directory {}\n", directory.display()));
        }
        let mut files = Vec::new();
        collect_json(&directory, &directory, &mut files)
            .map_err(|err| format!("pcbcraft: {err:#}\n"))?;
        let known: Vec<String> = files.iter().map(|(name, _)| name.clone()).collect();
        let names: Vec<&str> = known.iter().map(String::as_str).collect();
        if let Some(name) = self.name {
            let wanted = keep_named(&mut files, name);
            if files.is_empty() {
                return Err(format!("{}\n", unknown("test", &wanted, &names)));
            }
        } else if let Some(group) = self.group {
            let Some(own) = config.groups.get(group) else {
                let groups: Vec<&str> = config.groups.keys().map(String::as_str).collect();
                return Err(format!("{}\n", unknown("test group", group, &groups)));
            };
            if own.is_empty() {
                return Err(format!("no test in group '{group}'\n"));
            }
            let missing = keep_grouped(&mut files, own);
            if !missing.is_empty() {
                let missing = missing.iter();
                let lines = missing
                    .map(|name| format!("group '{group}': {}\n", unknown("test", name, &names)));
                return Err(lines.collect());
            }
        } else if files.is_empty() {
            return Err(format!("no JSON files in {}\n", directory.display()));
        }
        let is_left_out = |name: &String| !files.iter().any(|(own, _)| own == name);
        let left_out = known.iter().filter(|name| is_left_out(name)).cloned();
        Ok(Selection {
            left_out: left_out.collect(),
            files,
        })
    }
}

impl Selection {
    /// The tests, with the files that they name found from where they are, and the
    /// files that are no tests.
    pub fn load(&self) -> Result<(Vec<LoadedTest>, Vec<BrokenFile>)> {
        let mut tests = Vec::new();
        let mut broken = Vec::new();
        for (name, path) in &self.files {
            let text = fs::read_to_string(path)?;
            match serde_json::from_str::<TestFile>(&text) {
                Ok(file) => {
                    let mut spec = file.spec;
                    absolutize(path, &mut spec);
                    tests.push(LoadedTest {
                        name: name.clone(),
                        type_name: file.type_name,
                        spec,
                    });
                }
                Err(err) => broken.push(unreadable(name.clone(), &err)),
            }
        }
        Ok((tests, broken))
    }
}

fn run_result(cwd: &Path, args: &RunArgs, color: bool) -> Result<Outcome> {
    let setup = |message: String| Ok(noted(cwd, args, Outcome::error(2, message)));
    let config = match super::load_config(cwd) {
        Ok(config) => config,
        Err(err) => return setup(format!("pcbcraft: {err:#}\n")),
    };
    let asking = Asking {
        directory: args.directory.as_deref(),
        name: args.name.as_deref(),
        group: args.group.as_deref(),
    };
    let selection = match asking.select(cwd, &config) {
        Ok(selection) => selection,
        Err(message) => return setup(message),
    };
    execute(
        cwd,
        args.junit_xml.as_deref(),
        selection.load()?,
        color,
        Settings {
            config: &config,
            is_whole_run: args.name.is_none() && args.group.is_none(),
        },
        (args.baseline.as_deref(), args.save_baseline.as_deref()),
        ReportOutput {
            format: args.format,
            short: args.summary,
            path: args.report_json.as_deref(),
        },
    )
}

fn unreadable(file: String, err: &serde_json::Error) -> BrokenFile {
    BrokenFile {
        file,
        problems: vec![err.to_string()],
    }
}

fn noted(cwd: &Path, args: &RunArgs, output: Outcome) -> Outcome {
    attach_junit(
        cwd,
        args.junit_xml.as_deref(),
        &Report::setup(&output.notes),
        output,
    )
}

fn single_run_result(cwd: &Path, args: &SingleRunArgs, color: bool) -> Result<Outcome> {
    let test = match load_single(cwd, args) {
        Ok(test) => test,
        Err(output) => return Ok(output),
    };
    let config = match super::load_config(cwd) {
        Ok(config) => config,
        Err(err) => {
            return Ok(Outcome::error(2, format!("pcbcraft: {err:#}\n")));
        }
    };
    execute(
        cwd,
        None,
        (vec![test], Vec::new()),
        color,
        Settings {
            config: &config,
            is_whole_run: false,
        },
        (args.baseline.as_deref(), args.save_baseline.as_deref()),
        ReportOutput {
            format: args.format,
            short: args.summary,
            path: args.report_json.as_deref(),
        },
    )
}

fn load_single(cwd: &Path, args: &SingleRunArgs) -> Result<LoadedTest, Outcome> {
    if !known_types().contains(&args.type_name.as_str()) {
        return Err(Outcome::error(
            2,
            format!("unknown test type '{}'\n", args.type_name),
        ));
    }
    let mut spec = match spec_object(args).and_then(|spec| spec_of_a_file(spec, &args.type_name)) {
        Ok(spec) => spec,
        Err(message) => return Err(Outcome::error(2, message)),
    };
    absolutize_paths(cwd, &mut spec);
    Ok(LoadedTest {
        name: args.type_name.clone(),
        type_name: args.type_name.clone(),
        spec,
    })
}

fn spec_object(args: &SingleRunArgs) -> Result<serde_json::Value, String> {
    match (&args.stdin_json, &args.spec) {
        (Some(_), Some(_)) => Err("pass the test spec on stdin or as spec, not both\n".into()),
        (Some(text), None) => parse_spec_text(text),
        (None, Some(value)) => {
            if value.is_object() {
                Ok(value.clone())
            } else {
                Err("test spec must be a JSON object\n".into())
            }
        }
        (None, None) => Err("pass the test spec as JSON on stdin\n".into()),
    }
}

/// Takes the spec out of a whole test file. No spec has the keys of one.
fn spec_of_a_file(given: serde_json::Value, type_name: &str) -> Result<serde_json::Value, String> {
    match (&given["type"], &given["spec"]) {
        (serde_json::Value::String(own), spec) if spec.is_object() => match own == type_name {
            true => Ok(spec.clone()),
            false => Err(format!(
                "this is a test of the type {own}, not {type_name}\n"
            )),
        },
        _ => Ok(given),
    }
}

fn parse_spec_text(text: &str) -> Result<serde_json::Value, String> {
    if text.trim().is_empty() {
        return Err("pass the test spec as JSON on stdin\n".into());
    }
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(value) if value.is_object() => Ok(value),
        Ok(_) => Err("test spec must be a JSON object\n".into()),
        Err(err) => Err(format!("test spec: {err}\n")),
    }
}

/// The settings of the project, and whether the run has every test that its
/// `tests.skipped` may be about.
struct Settings<'a> {
    config: &'a Config,
    is_whole_run: bool,
}

struct ReportOutput<'a> {
    format: OutputFormat,
    short: bool,
    path: Option<&'a Path>,
}

fn execute(
    cwd: &Path,
    junit: Option<&Path>,
    (tests, broken): (Vec<LoadedTest>, Vec<BrokenFile>),
    color: bool,
    settings: Settings,
    (baseline, save): (Option<&Path>, Option<&Path>),
    output: ReportOutput<'_>,
) -> Result<Outcome> {
    let format = if output.short {
        OutputFormat::Json
    } else {
        output.format
    };
    let report_path = output.path.map(|path| place(cwd, path));
    if let Some(path) = &report_path {
        anyhow::ensure!(path != Path::new("-"), "report_json requires a file path");
        anyhow::ensure!(
            !path.try_exists()?,
            "report already exists: {}",
            path.display()
        );
    }
    // Read first: a missing baseline should not cost a whole run.
    let known = match baseline.map(|path| read_baseline(&place(cwd, path))) {
        Some(Err(err)) => return Ok(Outcome::error(2, format!("pcbcraft: {err:#}\n"))),
        Some(Ok(known)) => Some(known),
        None => None,
    };
    let files = project_files(cwd, &tests);
    let mut comparison = Comparison::new(known.as_ref());
    let mut stdout = Vec::new();
    let console = (format != OutputFormat::Json).then(|| ConsolePrinter::new(&mut stdout, color));
    let mut printer = Capture::with_outputs(console, junit.is_some());
    let totals = run_all(
        cwd,
        (tests, broken),
        settings.config,
        &mut printer,
        Some(&mut comparison),
    )?;
    if !totals.is_blocked() {
        printer.summary(&RunSummary {
            elapsed: totals.elapsed,
            memory: memory_label(),
            passed: totals.is_ok(),
            tests: totals.tests,
            assertions: totals.assertions,
            skipped: totals.skipped,
            warnings: totals.warnings,
            broken: totals.broken.len(),
            without_result: totals.without_result,
            unanswered: totals.unanswered.clone(),
        });
    }
    let (report, lines) = printer.finish();
    if totals.is_blocked() && format == OutputFormat::Json {
        ConsolePrinter::new(&mut stdout, color).broken_files(&totals.broken);
    }
    let mut stdout = utf8(stdout);
    let output = if totals.is_blocked() {
        blocked(stdout, format)
    } else {
        let mut stderr = String::new();
        if settings.is_whole_run && totals.broken.is_empty() {
            for entry in &totals.unmatched_skips {
                stderr.push_str(&format!("skipped entry '{entry}' did not match a test\n"));
            }
        }
        let counts = comparison.counts();
        if let Some(counts) = counts {
            stdout.push_str(&format!(
                "Baseline: {} new, {} known, {} gone\n",
                counts.new, counts.known, counts.gone
            ));
            let has_changed = counts.new + counts.gone > 0;
            let other = known.as_ref().filter(|_| has_changed);
            if let Some(note) = other.and_then(|own| own.other_program(crate::VERSION)) {
                stderr.push_str(&format!("{note}\n"));
            }
        }
        if let (Some(_), false) = (save, totals.broken.is_empty()) {
            stderr.push_str("the baseline was not saved, because not every test file ran\n");
        } else if let Some(path) = save {
            let path = place(cwd, path);
            // Types that did not run keep what an earlier baseline says of them.
            let previous = match path.is_file() {
                true => Some(read_baseline(&path)?),
                false => None,
            };
            let left_out = comparison.left_out();
            let text = comparison
                .into_baseline(previous, crate::VERSION)
                .to_json()?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))?;
            stderr.push_str(&wrote(&path));
            if left_out > 0 {
                stderr.push_str(&format!(
                    "not in it, because they have no result: {left_out} of the tests\n"
                ));
            }
        }
        // Correcting a file comes first: until then nobody knows what it finds.
        let mut code = match (totals.broken.is_empty(), totals.failed) {
            (false, _) => 2,
            (true, 0) => 0,
            (true, _) => 1,
        };
        let data = (format == OutputFormat::Json || report_path.is_some()).then(|| RunReport {
            program: Some(crate::VERSION.into()),
            ..RunReport::new(lines, &totals, counts)
        });
        let saved_report = report_path
            .as_deref()
            .zip(data.as_ref())
            .and_then(|(path, data)| match write_json_report(path, data) {
                Ok(()) => {
                    stderr.push_str(&wrote(path));
                    Some(path)
                }
                Err(err) => {
                    stderr.push_str(&format!("pcbcraft: {err:#}\n"));
                    code = code.max(1);
                    None
                }
            });
        if let Some(data) = data.filter(|_| format == OutputFormat::Json) {
            if totals.failed > 0 {
                stderr.push_str(&format!(
                    "{} of {} tests failed\n",
                    totals.failed, totals.tests
                ));
            }
            if !totals.broken.is_empty() {
                stderr.push_str(&format!(
                    "{} test files could not run, see {}\n",
                    totals.broken.len(),
                    if output.short && saved_report.is_some() {
                        "brokenCount and the full report"
                    } else if output.short {
                        "brokenCount"
                    } else {
                        "broken"
                    }
                ));
            }
            Outcome {
                notes: stderr,
                code,
                ..if output.short {
                    Outcome::json(report_summary(&data, saved_report))?
                } else {
                    Outcome::serialized(&data)?
                }
            }
        } else {
            Outcome::status(code, stdout, stderr)
        }
    };
    Ok(attach_junit(cwd, junit, &report, output).about(files))
}

fn report_summary(data: &RunReport, path: Option<&Path>) -> serde_json::Value {
    let mut sample = Vec::new();
    use pcbcraft_application::validate::FindingSeverity::{Error, Warning};
    for severity in [Error, Warning] {
        for finding in data
            .findings
            .iter()
            .filter(|finding| finding.severity == severity)
        {
            if sample.len() == 5 {
                break;
            }
            if let Ok(value) = serde_json::to_value(finding) {
                if value.to_string().len() > 2048 {
                    continue;
                }
                sample.push(value);
            }
        }
    }
    let mut summary = serde_json::json!({
        "program": data.program,
        "ok": data.ok,
        "summary": data.summary,
        "baseline": data.baseline,
        "brokenCount": data.broken.len(),
        "missingPrograms": data.missing.iter().map(|own| own.program).collect::<Vec<_>>(),
        "findingCount": data.findings.len(),
        "omittedFindings": data.findings.len() - sample.len(),
        "findings": sample,
    });
    if let Some(path) = path {
        summary["reportJson"] = serde_json::json!(path);
    }
    summary
}

fn write_json_report(path: &Path, report: &RunReport) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create report directory {}", parent.display()))?;
    }
    let file =
        fs::File::create_new(path).with_context(|| format!("cannot create {}", path.display()))?;
    let result = (|| -> Result<()> {
        let mut writer = BufWriter::new(file);
        serde_json::to_writer_pretty(&mut writer, report)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result.with_context(|| format!("cannot write {}", path.display()))
}
/// Runs tests with everything that they can ask on this computer.
pub fn run_all(
    cwd: &Path,
    (tests, broken): (Vec<LoadedTest>, Vec<BrokenFile>),
    config: &Config,
    printer: &mut dyn TestPrinter,
    comparison: Option<&mut Comparison>,
) -> Result<RunTotals> {
    let kicad = KiCad::from_env();
    let stock = LiveStock::default();
    let cards = ProjectCards;
    let scratch = ScratchDir::new("tests");
    let simulator = programs::circuit_simulator(&scratch);
    let elmer = programs::installed_elmer(&scratch);
    let logic = programs::logic_simulator(&scratch);
    let drawings = providers::easyeda();
    let corrections = config.export.corrections.as_ref();
    let corrections = corrections.map(|path| place(cwd, path));
    let ctx = TestContext {
        fabrication: &kicad,
        used_parts: &kicad,
        stock: &stock,
        graph: &kicad,
        variant: None,
        cards: &cards,
        boards: &kicad,
        footprints: &kicad,
        symbols: &kicad,
        schematics: &kicad,
        simulator: &*simulator,
        field_solver: match &elmer {
            Ok(elmer) => Ok(elmer),
            Err(missing) => Err(missing.clone()),
        },
        logic: &*logic,
        placements: &kicad,
        corrections: corrections.as_deref(),
        drawings: &drawings,
        solids: &kicad,
        files: &ProjectFiles,
        product: &config.product,
    };
    run_tests_skipping(tests, broken, &ctx, printer, &config.skipped, comparison)
}

/// A run in which no file could run. Its errors are no test data, so with `json` they
/// go where every other error goes.
fn blocked(errors: String, format: OutputFormat) -> Outcome {
    match format {
        OutputFormat::Json => Outcome::error(2, errors),
        _ => Outcome::status(2, errors, ""),
    }
}

/// The schematic and board of every project under test, as they are now.
pub fn project_files(cwd: &Path, tests: &[LoadedTest]) -> Vec<SavedFile> {
    // The other boards of a stack are under test as well.
    let specs = tests.iter().flat_map(|test| {
        let boards = test.spec.get("boards").and_then(|own| own.as_array());
        std::iter::once(&test.spec).chain(boards.into_iter().flatten())
    });
    let paths: BTreeSet<PathBuf> = specs
        .filter_map(|spec| spec.get("project")?.as_str())
        .filter_map(|project| resolve_in(cwd, Some(Path::new(project)), None, None).ok())
        .flat_map(|project| [project.schematic, project.board])
        .flatten()
        .filter(|path| path.is_file())
        .collect();
    paths.iter().map(|path| SavedFile::of(path)).collect()
}

fn read_baseline(path: &Path) -> Result<Baseline> {
    let text = fs::read_to_string(path).with_context(|| {
        format!(
            "cannot read the baseline {}; save_baseline writes one",
            path.display()
        )
    })?;
    Baseline::parse(&text).with_context(|| path.display().to_string())
}

fn attach_junit(cwd: &Path, path: Option<&Path>, report: &Report, mut output: Outcome) -> Outcome {
    let Some(path) = path else {
        return output;
    };
    let path = place(cwd, path);
    if let Err(err) = junit::write_report(&path, report) {
        output.notes.push_str(&format!("pcbcraft: {err:#}\n"));
        if output.code == 0 {
            output.code = 1;
        }
    }
    output
}

fn list_result(cwd: &Path, args: &TestsDir) -> Result<Outcome> {
    let directory = test_dir(cwd, args.directory.as_deref());
    let mut loaded = Vec::new();
    let mut broken = Vec::new();
    if directory.is_dir() {
        let mut files = Vec::new();
        collect_json(&directory, &directory, &mut files)?;
        for (name, path) in files {
            let text = fs::read_to_string(&path)?;
            match serde_json::from_str::<TestFile>(&text) {
                Ok(file) => {
                    let test = LoadedTest {
                        name,
                        type_name: file.type_name,
                        spec: file.spec,
                    };
                    let problems = schema_problems(&test);
                    if problems.is_empty() {
                        loaded.push(test);
                    } else {
                        let file = test.name;
                        broken.push(BrokenFile { file, problems });
                    }
                }
                Err(err) => broken.push(unreadable(name, &err)),
            }
        }
    }
    broken.sort_by(|left, right| left.file.cmp(&right.file));
    let absent = |type_name: &str| Some(missing_program(type_name)?.name);
    Ok(Outcome::text(format_test_list(
        &order(loaded),
        &broken,
        known_types(),
        absent,
    )))
}

fn init_defaults_result(cwd: &Path, args: &TestsDir) -> Result<Outcome> {
    let directory = test_dir(cwd, args.directory.as_deref());
    if directory.is_file() {
        bail!("{} is a file, not a directory", directory.display());
    }
    let project = discover_project(cwd)?;
    let project_path = project
        .clone()
        .unwrap_or_else(|| cwd.join("project.kicad_pro"));
    let relative = relative_path(&directory, &project_path);
    let created = write_scaffold(&directory, &relative)?;
    if let Err(output) =
        write_group_file(cwd, &[("supplier", &["availability-test"]), ("quick", &[])])
    {
        return Ok(output);
    }
    let mut stderr = String::new();
    if created.is_empty() {
        stderr.push_str(&format!(
            "{} already has the default tests\n",
            directory.display()
        ));
    } else {
        for path in &created {
            stderr.push_str(&format!("Created {}\n", path.display()));
        }
        if project.is_none() {
            stderr.push_str("Set spec.project in those files to your .kicad_pro.\n");
        }
    }
    Ok(Outcome::note(stderr))
}

fn init_type_result(cwd: &Path, args: &InitTypeArgs) -> Result<Outcome> {
    let (Some(type_name), Some(name)) = (args.type_name.as_deref(), args.name.as_deref()) else {
        return Ok(Outcome::error(2, missing_type_choice()));
    };
    let directory = test_dir(cwd, args.directory.as_deref());
    if directory.is_file() {
        bail!("{} is a file, not a directory", directory.display());
    }
    if !known_types().contains(&type_name) {
        bail!("unknown test type '{type_name}'");
    }
    let project = discover_project(cwd)?;
    let project_path = project
        .clone()
        .unwrap_or_else(|| cwd.join("project.kicad_pro"));
    let relative = relative_path(&directory, &project_path);
    let mut stderr = String::new();
    match write_one(&directory, type_name, name, &relative)? {
        Some(path) => {
            stderr.push_str(&format!("Created {}\n", path.display()));
            if project.is_none() {
                stderr.push_str("Set spec.project in those files to your .kicad_pro.\n");
            }
        }
        None => {
            let file_name = if name.ends_with(".json") {
                name.to_string()
            } else {
                format!("{name}.json")
            };
            stderr.push_str(&format!(
                "{} already exists\n",
                directory.join(file_name).display()
            ));
        }
    }
    if let Some(ProgramMissing { what, hint, .. }) = missing_program(type_name) {
        stderr.push_str(&format!(
            "It cannot give a result here, because {what}; {hint}\n"
        ));
    }
    let test_name = name.strip_suffix(".json").unwrap_or(name);
    let names = [test_name];
    let own_group = args.group.as_deref();
    let groups = own_group
        .as_ref()
        .map_or(groups_for_type(type_name), std::slice::from_ref);
    let additions = groups.iter().map(|group| (*group, names.as_slice()));
    let additions: Vec<(&str, &[&str])> = additions.collect();
    if !additions.is_empty() {
        if let Err(output) = write_group_file(cwd, &additions) {
            return Ok(output);
        }
    }
    Ok(Outcome::note(stderr))
}

/// The program that tests of this type need and do not find here.
fn missing_program(type_name: &str) -> Option<ProgramMissing> {
    let name = pcbcraft_application::validate::find_validator(type_name)?.program()?;
    Simulator::named(name)?.missing()
}

fn groups_for_type(type_name: &str) -> &'static [&'static str] {
    pcbcraft_application::validate::find_validator(type_name)
        .map(|validator| validator.groups())
        .unwrap_or(&[])
}

/// `Err` is an output the command should return. The YAML file is left unchanged on failure.
fn write_group_file(cwd: &Path, additions: &[(&str, &[&str])]) -> Result<(), Outcome> {
    let path = cwd.join("pcbcraft.yaml");
    let text = if path.is_file() {
        fs::read_to_string(&path).map_err(|err| {
            Outcome::error(
                1,
                format!("pcbcraft: cannot read {}: {err}\n", path.display()),
            )
        })?
    } else {
        String::new()
    };
    let updated = pcbcraft_application::config::ensure_groups(&text, additions)
        .map_err(|err| Outcome::error(2, format!("pcbcraft: {err}\n")))?;
    if updated != text {
        fs::write(&path, updated).map_err(|err| {
            Outcome::error(
                1,
                format!("pcbcraft: cannot write {}: {err}\n", path.display()),
            )
        })?;
    }
    Ok(())
}

pub fn missing_type_choice() -> String {
    format!(
        "Choose a test type and a test name (file name without an extension).\n\n{}",
        super::args::type_list_help()
    )
}

fn test_dir(cwd: &Path, directory: Option<&Path>) -> PathBuf {
    match directory {
        Some(path) => place(cwd, path),
        None => cwd.join("tests/pcbcraft"),
    }
}

fn discover_project(cwd: &Path) -> Result<Option<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(cwd).with_context(|| format!("{}", cwd.display()))? {
        let entry = entry?;
        if entry.path().extension().and_then(|ext| ext.to_str()) == Some("kicad_pro") {
            found.push(entry.path());
        }
    }
    match found.len() {
        0 => Ok(None),
        1 => Ok(Some(found.remove(0))),
        _ => Ok(None),
    }
}

fn absolutize(json_path: &Path, spec: &mut serde_json::Value) {
    if let Some(parent) = json_path.parent() {
        absolutize_paths(parent, spec);
    }
}

/// The files that a spec can name.
fn absolutize_paths(base: &Path, spec: &mut serde_json::Value) {
    // An absolute path stays as it is.
    for own in files_named(spec) {
        if let Some(path) = own.as_str().map(|path| base.join(path)) {
            *own = path.display().to_string().into();
        }
    }
}

/// The places in a spec where a file can stand.
pub fn files_named(spec: &mut serde_json::Value) -> Vec<&mut serde_json::Value> {
    let mut found = Vec::new();
    for (key, value) in spec.as_object_mut().into_iter().flatten() {
        match key.as_str() {
            "project" | "local" => found.push(value),
            "models" => found.extend(value.as_array_mut().into_iter().flatten()),
            "cases" => found.extend(each(value, "step")),
            "boards" => found.extend(each(value, "project")),
            "benches" => found.extend(files_of(value)),
            "trace" => {
                for (key, value) in value.as_object_mut().into_iter().flatten() {
                    match key.as_str() {
                        "file" => found.push(value),
                        "factors" => found.extend(files_of(value)),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    found
}

/// The files of entries that have names.
fn files_of(entries: &mut serde_json::Value) -> impl Iterator<Item = &mut serde_json::Value> {
    let entries = entries.as_object_mut().into_iter().flatten();
    entries.filter_map(|(_, own)| own.get_mut("file"))
}

/// A key of each item of a list.
fn each<'a>(
    list: &'a mut serde_json::Value,
    key: &'a str,
) -> impl Iterator<Item = &'a mut serde_json::Value> {
    let items = list.as_array_mut().into_iter().flatten();
    items.filter_map(move |own| own.get_mut(key))
}

pub fn keep_named(files: &mut Vec<(String, PathBuf)>, name: &str) -> String {
    let wanted = name.strip_suffix(".json").unwrap_or(name).to_string();
    files.retain(|(test_name, _)| test_name == &wanted);
    wanted
}

/// Keep files whose names are listed. Returns names from `names` that have no file.
fn keep_grouped(files: &mut Vec<(String, PathBuf)>, names: &[String]) -> Vec<String> {
    let wanted: Vec<String> = names
        .iter()
        .map(|name| name.strip_suffix(".json").unwrap_or(name).to_string())
        .collect();
    let mut missing = Vec::new();
    for name in &wanted {
        if !files.iter().any(|(test_name, _)| test_name == name) {
            missing.push(name.clone());
        }
    }
    files.retain(|(test_name, _)| wanted.iter().any(|name| name == test_name));
    missing
}

fn collect_json(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
    let mut entries = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_json(root, &path, out)?;
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("json") {
            let name = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .with_extension("")
                .to_string_lossy()
                .replace('\\', "/");
            out.push((name, path));
        }
    }
    Ok(())
}

fn utf8(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).into_owned()
}

/// `absent` is the name of the program that a type needs and that is not here.
pub fn format_test_list(
    tests: &[LoadedTest],
    broken: &[BrokenFile],
    types: &[&str],
    absent: impl Fn(&str) -> Option<&'static str>,
) -> String {
    let mut out = String::new();
    if tests.is_empty() && broken.is_empty() {
        out.push_str("(no tests)\n");
    }
    for test in tests {
        let absent = absent(&test.type_name);
        let absent = absent.map(|name| format!("  no result here without {name}"));
        let absent = absent.unwrap_or_default();
        out.push_str(&format!("{}  {}{absent}\n", test.name, test.type_name));
    }
    for BrokenFile { file, problems } in broken {
        out.push_str(&format!("{file}  cannot run: {}\n", problems.join("; ")));
    }
    out.push('\n');
    out.push_str("Types\n");
    for type_name in types {
        out.push_str(&format!("{type_name}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{absolutize, format_test_list, keep_grouped, keep_named};
    use crate::commands::args::{InitTypeArgs, RunArgs, SingleRunArgs, TestsDir};
    use crate::commands::output::scratch;
    use crate::commands::output::Frontend;
    use pcbcraft_application::validate::{known_types, order, LoadedTest};
    use serde_json::json;
    use std::fs;
    use std::path::{Path, PathBuf};

    #[test]
    fn every_file_in_a_spec_is_found_from_the_place_of_the_test() {
        let mut spec = serde_json::json!({
            "project": "../own.kicad_pro",
            "cases": [{ "step": "case.step", "at": [0, 0] }],
            "boards": [{ "project": "/io/io.kicad_pro" }, { "project": "io.kicad_pro" }, { "pins": {} }],
            "trace": { "file": "line.csv", "factors": { "cable": { "file": "cable.csv" }, "pad": "10dB" } }
        });
        absolutize(Path::new("/own/tests/stack.json"), &mut spec);
        assert_eq!(spec["project"], "/own/tests/../own.kicad_pro");
        assert_eq!(spec["cases"][0]["step"], "/own/tests/case.step");
        assert_eq!(spec["boards"][0]["project"], "/io/io.kicad_pro");
        assert_eq!(spec["boards"][1]["project"], "/own/tests/io.kicad_pro");
        assert_eq!(spec["trace"]["file"], "/own/tests/line.csv");
        let factors = &spec["trace"]["factors"];
        assert_eq!(factors["cable"]["file"], "/own/tests/cable.csv");
        assert_eq!(factors["pad"], "10dB");
    }

    #[test]
    fn the_list_puts_project_tests_above_the_known_types() {
        let tests = order(vec![
            LoadedTest {
                name: "drc-test".into(),
                type_name: "DRCValidator".into(),
                spec: serde_json::json!({}),
            },
            LoadedTest {
                name: "erc-test".into(),
                type_name: "ERCValidator".into(),
                spec: serde_json::json!({}),
            },
            LoadedTest {
                name: "hold-up".into(),
                type_name: "Simulation".into(),
                spec: serde_json::json!({}),
            },
        ]);
        let absent = |own: &str| (own == "Simulation").then_some("ngspice");
        let types = ["ERCValidator", "DRCValidator"];
        let text = format_test_list(&tests, &[], &types, absent);
        assert_eq!(
            text,
            "\
erc-test  ERCValidator
drc-test  DRCValidator
hold-up  Simulation  no result here without ngspice

Types
ERCValidator
DRCValidator
"
        );
    }

    #[test]
    fn a_broken_file_does_not_hide_the_results_of_the_others() {
        const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/two-resistors");
        let cwd = scratch("broken-test-file");
        for file in ["board.kicad_pcb", "board.kicad_pro"] {
            fs::copy(Path::new(FIXTURE).join(file), cwd.join(file)).unwrap();
        }
        let write = |name: &str, spec| {
            let file = json!({"type": "RoutingAngles", "spec": spec});
            fs::write(cwd.join(name), file.to_string()).unwrap();
        };
        write("good.json", json!({"project": "board.kicad_pro"}));
        write("old.json", json!({"project": "board.kicad_pro", "warn": 1}));
        fs::write(cwd.join("half.json"), "{").unwrap();
        let run = |format| {
            let args = json!({"directory": ".", "format": format, "save_baseline": "known"});
            let args: RunArgs = serde_json::from_value(args).unwrap();
            super::run(&cwd, &args, false).deliver(Frontend::Cli)
        };
        let output = run("json");
        assert_eq!(output.code, 2, "{}", output.stderr);
        let data: serde_json::Value = serde_json::from_str(&output.stdout).unwrap();
        assert_eq!(data["ok"], false);
        assert_eq!(data["tests"][0]["file"], "good", "{data}");
        let broken: Vec<&str> = data["broken"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|own| own["file"].as_str())
            .collect();
        assert_eq!(broken, ["half", "old"]);
        assert!(output.stderr.contains("baseline was not saved"));
        let text = run("human");
        assert_eq!(text.code, 2);
        assert!(
            text.stdout.contains("old: no key 'warn'"),
            "{}",
            text.stdout
        );
        assert!(text.stdout.contains("2 files could not run"));

        fs::remove_file(cwd.join("good.json")).unwrap();
        let nothing = run("json");
        assert_eq!((nothing.code, nothing.stdout.as_str()), (2, ""));
        let list = TestsDir {
            directory: Some(".".into()),
        };
        let list = super::list(&cwd, &list).deliver(Frontend::Cli).stdout;
        assert!(list.contains("old  cannot run: no key 'warn'"), "{list}");
    }

    #[test]
    fn only_a_run_of_every_test_says_that_an_entry_skips_nothing() {
        const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/two-resistors");
        let cwd = scratch("unmatched-skip");
        for file in ["board.kicad_pcb", "board.kicad_pro"] {
            fs::copy(Path::new(FIXTURE).join(file), cwd.join(file)).unwrap();
        }
        let config = "tests:\n  skipped: [VoltageRating.C21]\n  groups: {quick: [angles]}\n";
        fs::write(cwd.join("pcbcraft.yaml"), config).unwrap();
        let write = |name: &str, text: &str| fs::write(cwd.join(name), text).unwrap();
        write(
            "angles.json",
            r#"{"type": "RoutingAngles", "spec": {"project": "board.kicad_pro"}}"#,
        );
        let notes = |args: serde_json::Value| {
            let args: RunArgs = serde_json::from_value(args).unwrap();
            super::run(&cwd, &args, false).deliver(Frontend::Cli).stderr
        };
        let all = notes(json!({"directory": "."}));
        assert!(all.contains("'VoltageRating.C21' did not match"), "{all}");
        let one = notes(json!({"directory": ".", "name": "angles"}));
        assert!(!one.contains("did not match"), "{one}");
        let group = notes(json!({"directory": ".", "group": "quick"}));
        assert!(!group.contains("did not match"), "{group}");
        write("half.json", "{");
        let broken = notes(json!({"directory": "."}));
        assert!(!broken.contains("did not match"), "{broken}");
    }

    #[test]
    fn a_missing_type_asks_for_the_type_and_the_file_name() {
        let text = super::missing_type_choice();
        assert!(text.contains("Choose a test type and a test name"));
        assert!(text.contains("without an extension"));
        for name in known_types() {
            assert!(text.contains(name), "{name}");
        }
    }

    #[test]
    fn name_selects_one_file_and_not_a_prefix() {
        let mut files = vec![
            ("erc-test".into(), PathBuf::from("erc-test.json")),
            (
                "erc-test-extra".into(),
                PathBuf::from("erc-test-extra.json"),
            ),
            (
                "checks/erc-test".into(),
                PathBuf::from("checks/erc-test.json"),
            ),
        ];
        let wanted = keep_named(&mut files, "erc-test.json");
        assert_eq!(wanted, "erc-test");
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].0, "erc-test");
    }

    #[test]
    fn a_group_keeps_exact_names_and_reports_every_miss() {
        let mut files = vec![
            ("erc".into(), PathBuf::from("erc.json")),
            ("erc-test".into(), PathBuf::from("erc-test.json")),
            ("power".into(), PathBuf::from("power.json")),
        ];
        let missing = keep_grouped(
            &mut files,
            &["power.json".into(), "missing".into(), "also-missing".into()],
        );
        assert_eq!(
            missing,
            vec!["missing".to_string(), "also-missing".to_string()]
        );
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].0, "power");

        let mut prefix = vec![
            ("erc".into(), PathBuf::from("erc.json")),
            ("erc-test".into(), PathBuf::from("erc-test.json")),
        ];
        let missing = keep_grouped(&mut prefix, &["erc".into()]);
        assert!(missing.is_empty());
        assert_eq!(prefix.len(), 1);
        assert_eq!(prefix[0].0, "erc");
    }

    #[test]
    fn a_missing_or_non_object_spec_is_a_setup_error() {
        let missing = SingleRunArgs {
            type_name: "ERCValidator".into(),
            spec: None,
            stdin_json: None,
            ..Default::default()
        };
        let output = super::single_run(Path::new("."), &missing, false).deliver(Frontend::Cli);
        assert_eq!(output.code, 2);
        assert!(output.stderr.contains("stdin"), "{}", output.stderr);

        let mut empty = SingleRunArgs {
            type_name: "ERCValidator".into(),
            spec: None,
            stdin_json: None,
            ..Default::default()
        };
        super::read_piped_spec(&mut empty, Some(" \n".into())).unwrap();
        let output = super::single_run(Path::new("."), &empty, false).deliver(Frontend::Cli);
        assert_eq!(output.code, 2, "{}", output.stderr);
        assert!(output.stderr.contains("stdin"), "{}", output.stderr);

        let array = SingleRunArgs {
            type_name: "ERCValidator".into(),
            spec: None,
            stdin_json: Some("[1]".into()),
            ..Default::default()
        };
        let output = super::single_run(Path::new("."), &array, false).deliver(Frontend::Cli);
        assert_eq!(output.code, 2, "{}", output.stderr);
        assert!(output.stderr.contains("object"), "{}", output.stderr);

        let broken = SingleRunArgs {
            type_name: "ERCValidator".into(),
            spec: None,
            stdin_json: Some("{".into()),
            ..Default::default()
        };
        let output = super::single_run(Path::new("."), &broken, false).deliver(Frontend::Cli);
        assert_eq!(output.code, 2, "{}", output.stderr);
        assert!(output.stderr.contains("test spec"), "{}", output.stderr);

        let both = SingleRunArgs {
            type_name: "ERCValidator".into(),
            spec: Some(json!({"project": "a.kicad_pro"})),
            stdin_json: Some(r#"{"project":"a.kicad_pro"}"#.into()),
            ..Default::default()
        };
        let output = super::single_run(Path::new("."), &both, false).deliver(Frontend::Cli);
        assert_eq!(output.code, 2, "{}", output.stderr);
        assert!(output.stderr.contains("not both"), "{}", output.stderr);
    }

    #[test]
    fn relative_files_are_joined_to_the_working_directory() {
        let relative = SingleRunArgs {
            type_name: "CplRotation".into(),
            spec: Some(json!({"project": "board.kicad_pro", "local": "own.yaml"})),
            stdin_json: None,
            ..Default::default()
        };
        let loaded = super::load_single(Path::new("/boards/radio"), &relative).unwrap();
        assert_eq!(loaded.name, "CplRotation");
        assert_eq!(loaded.type_name, "CplRotation");
        assert_eq!(loaded.spec["project"], "/boards/radio/board.kicad_pro");
        assert_eq!(loaded.spec["local"], "/boards/radio/own.yaml");

        let absolute = SingleRunArgs {
            type_name: "ERCValidator".into(),
            spec: Some(json!({"project": "/abs/board.kicad_pro"})),
            stdin_json: None,
            ..Default::default()
        };
        let loaded = super::load_single(Path::new("/boards/radio"), &absolute).unwrap();
        assert_eq!(loaded.spec, json!({"project": "/abs/board.kicad_pro"}));
    }

    #[test]
    fn an_unknown_type_is_a_setup_error() {
        let args = SingleRunArgs {
            type_name: "Nope".into(),
            spec: Some(json!({"project": "a.kicad_pro"})),
            stdin_json: None,
            ..Default::default()
        };
        let output = super::single_run(Path::new("."), &args, false).deliver(Frontend::Cli);
        assert_eq!(output.code, 2, "{}", output.stderr);
        assert!(output.stderr.contains("Nope"), "{}", output.stderr);
    }

    #[test]
    fn init_defaults_writes_supplier_and_an_empty_quick_group() {
        let cwd = scratch("groups-init");
        fs::write(
            cwd.join("pcbcraft.yaml"),
            "tests:\n  skipped:\n    - VoltageRating.C21\n  groups:\n    fab:\n      - drc-test\n    quick:\n      - resistor-power\n",
        )
        .unwrap();
        let output =
            super::init_defaults(&cwd, &TestsDir { directory: None }).deliver(Frontend::Cli);
        assert_eq!(output.code, 0, "{}", output.stderr);
        let config = read_groups(&cwd);
        assert_eq!(config.skipped, vec!["VoltageRating.C21".to_string()]);
        assert_eq!(
            config.groups.get("supplier").map(Vec::as_slice),
            Some(["availability-test".to_string()].as_slice())
        );
        assert_eq!(
            config.groups.get("quick").map(Vec::as_slice),
            Some(["resistor-power".to_string()].as_slice())
        );
        assert_eq!(
            config.groups.get("fab").map(Vec::as_slice),
            Some(["drc-test".to_string()].as_slice())
        );

        let again =
            super::init_defaults(&cwd, &TestsDir { directory: None }).deliver(Frontend::Cli);
        assert_eq!(again.code, 0, "{}", again.stderr);
        let config = read_groups(&cwd);
        assert_eq!(
            config.groups.get("supplier").map(Vec::as_slice),
            Some(["availability-test".to_string()].as_slice())
        );
        assert!(!config.groups["quick"]
            .iter()
            .any(|name| name == "availability-test"));
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn a_broken_config_is_left_unchanged() {
        let cwd = scratch("groups-broken");
        let original = "tests: [\n";
        fs::write(cwd.join("pcbcraft.yaml"), original).unwrap();
        let output =
            super::init_defaults(&cwd, &TestsDir { directory: None }).deliver(Frontend::Cli);
        assert_eq!(output.code, 2, "{}", output.stderr);
        assert_eq!(
            fs::read_to_string(cwd.join("pcbcraft.yaml")).unwrap(),
            original
        );
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn init_type_sorts_a_new_file_into_one_group() {
        let cwd = scratch("groups-type");
        let power = InitTypeArgs {
            type_name: Some("ResistorPower".into()),
            name: Some("power.json".into()),
            ..InitTypeArgs::default()
        };
        let output = super::init_type(&cwd, &power).deliver(Frontend::Cli);
        assert_eq!(output.code, 0, "{}", output.stderr);
        let config = read_groups(&cwd);
        assert_eq!(
            config.groups.get("quick").map(Vec::as_slice),
            Some(["power".to_string()].as_slice())
        );
        assert!(!config.groups.contains_key("supplier"));

        let again = super::init_type(&cwd, &power).deliver(Frontend::Cli);
        assert_eq!(again.code, 0, "{}", again.stderr);
        let config = read_groups(&cwd);
        assert_eq!(config.groups["quick"], vec!["power".to_string()]);

        let stock = InitTypeArgs {
            type_name: Some("PartAvailability".into()),
            name: Some("stock".into()),
            ..InitTypeArgs::default()
        };
        let output = super::init_type(&cwd, &stock).deliver(Frontend::Cli);
        assert_eq!(output.code, 0, "{}", output.stderr);
        let config = read_groups(&cwd);
        assert_eq!(
            config.groups.get("supplier").map(Vec::as_slice),
            Some(["stock".to_string()].as_slice())
        );
        assert_eq!(config.groups["quick"], vec!["power".to_string()]);

        let heat = InitTypeArgs {
            type_name: Some("ResistorPower".into()),
            name: Some("heat".into()),
            group: Some("certification".into()),
            ..InitTypeArgs::default()
        };
        let output = super::init_type(&cwd, &heat).deliver(Frontend::Cli);
        assert_eq!(output.code, 0, "{}", output.stderr);
        let config = read_groups(&cwd);
        assert_eq!(config.groups["certification"], ["heat"]);
        assert_eq!(config.groups["quick"], ["power"]);

        let erc_dir = scratch("groups-erc");
        let erc = InitTypeArgs {
            type_name: Some("ERCValidator".into()),
            name: Some("my-erc".into()),
            ..InitTypeArgs::default()
        };
        let output = super::init_type(&erc_dir, &erc).deliver(Frontend::Cli);
        assert_eq!(output.code, 0, "{}", output.stderr);
        assert!(!erc_dir.join("pcbcraft.yaml").exists());
        assert!(erc_dir.join("tests/pcbcraft/my-erc.json").is_file());

        let enumeration = InitTypeArgs {
            type_name: Some("Enumeration".into()),
            name: Some("enumeration".into()),
            ..InitTypeArgs::default()
        };
        let output = super::init_type(&cwd, &enumeration).deliver(Frontend::Cli);
        assert_eq!(output.code, 0, "{}", output.stderr);
        let config = read_groups(&cwd);
        assert_eq!(
            config.groups.get("schematics").map(Vec::as_slice),
            Some(["enumeration".to_string()].as_slice())
        );
        assert_eq!(
            config.groups.get("quick").map(Vec::as_slice),
            Some(["power".to_string(), "enumeration".to_string()].as_slice())
        );
        let again = super::init_type(&cwd, &enumeration).deliver(Frontend::Cli);
        assert_eq!(again.code, 0, "{}", again.stderr);
        let config = read_groups(&cwd);
        assert_eq!(config.groups["schematics"], vec!["enumeration".to_string()]);
        assert_eq!(
            config.groups["quick"],
            vec!["power".to_string(), "enumeration".to_string()]
        );

        let net_names = InitTypeArgs {
            type_name: Some("NetNames".into()),
            name: Some("net-names".into()),
            ..InitTypeArgs::default()
        };
        let output = super::init_type(&cwd, &net_names).deliver(Frontend::Cli);
        assert_eq!(output.code, 0, "{}", output.stderr);
        let config = read_groups(&cwd);
        assert_eq!(
            config.groups.get("schematics").map(Vec::as_slice),
            Some(["enumeration".to_string(), "net-names".to_string()].as_slice())
        );
        assert_eq!(
            config.groups.get("quick").map(Vec::as_slice),
            Some(
                [
                    "power".to_string(),
                    "enumeration".to_string(),
                    "net-names".to_string()
                ]
                .as_slice()
            )
        );
        let angles = InitTypeArgs {
            type_name: Some("RoutingAngles".into()),
            name: Some("angles".into()),
            ..InitTypeArgs::default()
        };
        let output = super::init_type(&cwd, &angles).deliver(Frontend::Cli);
        assert_eq!(output.code, 0, "{}", output.stderr);
        let config = read_groups(&cwd);
        assert_eq!(
            config.groups.get("pcb").map(Vec::as_slice),
            Some(["angles".to_string()].as_slice())
        );
        assert!(config.groups["quick"].iter().any(|name| name == "angles"));
        let text = fs::read_to_string(cwd.join("tests/pcbcraft/angles.json")).unwrap();
        assert!(text.contains("45deg"), "{text}");
        assert!(text.contains("90deg"), "{text}");
        let _ = fs::remove_dir_all(&cwd);
        let _ = fs::remove_dir_all(&erc_dir);
    }

    #[test]
    fn a_whole_file_of_a_test_is_as_good_as_its_spec() {
        let spec = serde_json::json!({ "project": "board.kicad_pro" });
        let file = serde_json::json!({ "type": "Divider", "spec": spec });
        let of = |given: &serde_json::Value| super::spec_of_a_file(given.clone(), "Divider");
        assert_eq!(of(&spec), Ok(spec.clone()));
        assert_eq!(of(&file), Ok(spec));
        let err = super::spec_of_a_file(file, "Logic").unwrap_err();
        assert_eq!(err, "this is a test of the type Divider, not Logic\n");
    }

    #[test]
    fn run_rejects_a_missing_group_a_missing_file_and_both_filters() {
        let cwd = scratch("groups-run");
        fs::create_dir_all(cwd.join("tests/pcbcraft")).unwrap();
        let both = RunArgs {
            directory: None,
            name: Some("erc-test".into()),
            group: Some("quick".into()),
            junit_xml: None,
            ..Default::default()
        };
        let output = super::run(&cwd, &both, false).deliver(Frontend::Cli);
        assert_eq!(output.code, 2, "{}", output.stderr);
        assert!(output.stderr.contains("not both"), "{}", output.stderr);

        let missing_group = RunArgs {
            directory: None,
            name: None,
            group: Some("fab".into()),
            junit_xml: Some(cwd.join("report.xml")),
            ..Default::default()
        };
        let output = super::run(&cwd, &missing_group, false).deliver(Frontend::Cli);
        assert_eq!(output.code, 2, "{}", output.stderr);
        assert!(
            output.stderr.contains("no test group 'fab'"),
            "{}",
            output.stderr
        );
        let report = fs::read_to_string(cwd.join("report.xml")).unwrap();
        assert!(report.contains("<error "), "{report}");
        assert!(report.contains("no test group"), "{report}");
        assert!(report.contains("errors=\"1\""), "{report}");

        fs::write(
            cwd.join("pcbcraft.yaml"),
            "tests:\n  groups:\n    quick:\n      - power\n      - also-missing\n",
        )
        .unwrap();
        fs::write(cwd.join("tests/pcbcraft/erc-test.json"), "{}\n").unwrap();
        let output = super::run(&cwd, &missing_group, false).deliver(Frontend::Cli);
        assert_eq!(output.code, 2, "{}", output.stderr);
        assert!(
            output.stderr.contains("no test group 'fab'"),
            "{}",
            output.stderr
        );

        let quick = RunArgs {
            directory: None,
            name: None,
            group: Some("quick".into()),
            junit_xml: None,
            ..Default::default()
        };
        let output = super::run(&cwd, &quick, false).deliver(Frontend::Cli);
        assert_eq!(output.code, 2, "{}", output.stderr);
        assert!(
            output.stderr.contains("no test 'power'"),
            "{}",
            output.stderr
        );
        assert!(
            output.stderr.contains("no test 'also-missing'"),
            "{}",
            output.stderr
        );
        assert!(output.stdout.is_empty(), "{}", output.stdout);
        let _ = fs::remove_dir_all(&cwd);
    }

    fn read_groups(cwd: &Path) -> pcbcraft_application::config::Config {
        let text = fs::read_to_string(cwd.join("pcbcraft.yaml")).unwrap();
        pcbcraft_application::config::parse_config(&text).unwrap()
    }
}
