//! First what is wrong with the test files, then the validators of the others.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::Result;
use jsonschema::error::ValidationErrorKind;
use jsonschema::ValidationError;
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::net::NetGraph;
use serde_json::{json, Value};

use super::validator::compiled;
use crate::ports::{
    BoardSource, BrokenFile, CircuitSimulator, EasyedaCad, Fabrication, FieldSolver, Finding,
    FootprintLibrary, LogicSimulator, NetGraphSource, NoResult, PartCards, PartStock,
    PlacementSource, ProgramMissing, SchematicFiles, SchematicSymbols, SolidSource, SuiteHeader,
    TestLine, TestPrinter, TestStatus, TextFiles, Unanswered, UsedParts,
};
use crate::product::Product;

pub struct TestContext<'a> {
    pub fabrication: &'a dyn Fabrication,
    pub used_parts: &'a dyn UsedParts,
    pub stock: &'a dyn PartStock,
    /// With the parts of `variant` in a test that names one.
    pub graph: &'a dyn NetGraphSource,
    pub variant: Option<&'a str>,
    pub cards: &'a dyn PartCards,
    pub boards: &'a dyn BoardSource,
    pub footprints: &'a dyn FootprintLibrary,
    pub symbols: &'a dyn SchematicSymbols,
    pub schematics: &'a dyn SchematicFiles,
    pub simulator: &'a dyn CircuitSimulator,
    /// What calculates fields, or why nothing does. A test that wants it warns
    /// then, so that a computer without it does not fail a good board.
    pub field_solver: Result<&'a dyn FieldSolver, ProgramMissing>,
    pub logic: &'a dyn LogicSimulator,
    pub placements: &'a dyn PlacementSource,
    /// The corrections of the CPL for a test that names none.
    pub corrections: Option<&'a Path>,
    pub drawings: &'a dyn EasyedaCad,
    pub solids: &'a dyn SolidSource,
    /// Traces and factors that a test names.
    pub files: &'a dyn TextFiles,
    /// What `pcbcraft.yaml` says of the product.
    pub product: &'a Product,
}

struct InVariant<'a> {
    graph: &'a dyn NetGraphSource,
    name: &'a str,
}

impl NetGraphSource for InVariant<'_> {
    fn load(&self, project: &Path) -> Result<NetGraph> {
        self.graph.load(project)?.in_variant(Some(self.name))
    }
}

impl TestContext<'_> {
    /// Does something with the context that a test wants: with the parts of the
    /// variant that it names.
    fn for_test<T>(&self, test: &LoadedTest, act: impl FnOnce(&TestContext) -> T) -> T {
        let Some(name) = test.spec["variant"].as_str() else {
            return act(self);
        };
        let graph = InVariant {
            graph: self.graph,
            name,
        };
        act(&TestContext {
            graph: &graph,
            variant: Some(name),
            field_solver: self.field_solver.clone(),
            ..*self
        })
    }
}

#[derive(Debug, Clone)]
pub struct LoadedTest {
    pub name: String,
    pub type_name: String,
    pub spec: Value,
}

pub struct FinishedTest {
    pub line: TestLine,
    pub assertions: usize,
    pub failed: bool,
}

/// Why a test file does not fit its type. This needs nothing but the file.
pub fn schema_problems(test: &LoadedTest) -> Vec<String> {
    let Some(schema) = schema_for(&test.type_name) else {
        return vec![unknown("test type", &test.type_name, known_types())];
    };
    match compiled(&schema) {
        Ok(rules) => {
            let errors = rules.iter_errors(&test.spec);
            errors.flat_map(|own| described(&own, &schema)).collect()
        }
        Err(err) => vec![format!("schema: {err}")],
    }
}

/// The words of the schema library, but an unknown key comes with the closest
/// ones that are known at its place.
fn described(error: &ValidationError, schema: &Value) -> Vec<String> {
    let place = match error.instance_path.as_str() {
        "" => String::new(),
        path => format!("{path}: "),
    };
    let ValidationErrorKind::AdditionalProperties { unexpected } = &error.kind else {
        return vec![format!("{place}{error}")];
    };
    let rule = error.schema_path.as_str();
    let owner = rule.rsplit_once('/').map_or("", |(owner, _)| owner);
    let known = schema.pointer(&format!("{owner}/properties"));
    let known = known.and_then(Value::as_object).into_iter().flatten();
    let known: Vec<&str> = known.map(|(key, _)| key.as_str()).collect();
    let keys = unexpected.iter();
    keys.map(|key| format!("{place}{}", unknown("key", key, &known)))
        .collect()
}

/// Those that can run, and the others with the reason. A name that the design
/// does not have is one: a rail with a typo would leave out every part on it.
fn checked(tests: Vec<LoadedTest>, ctx: &TestContext<'_>) -> (Vec<LoadedTest>, Vec<BrokenFile>) {
    let mut usable = Vec::new();
    let mut broken = Vec::new();
    for test in tests {
        let mut problems = schema_problems(&test);
        if let (true, Some(validator)) =
            (problems.is_empty(), super::validator::find(&test.type_name))
        {
            problems = unknown_variant(&test, ctx).into_iter().collect();
            problems.extend(ctx.for_test(&test, |ctx| validator.unknown_names(&test.spec, ctx)));
        }
        if problems.is_empty() {
            usable.push(test);
        } else {
            broken.push(BrokenFile {
                file: test.name,
                problems,
            });
        }
    }
    (usable, broken)
}

/// A project that cannot be read is left to the test, which says why.
fn unknown_variant(test: &LoadedTest, ctx: &TestContext<'_>) -> Option<String> {
    let name = test.spec["variant"].as_str()?;
    let graph = ctx.graph.load(Path::new(test.spec["project"].as_str()?));
    let wrong = graph.ok()?.in_variant(Some(name)).err()?;
    Some(format!("variant: {wrong}"))
}

pub fn order(mut tests: Vec<LoadedTest>) -> Vec<LoadedTest> {
    tests.sort_by(|left, right| {
        type_rank(&left.type_name)
            .cmp(&type_rank(&right.type_name))
            .then_with(|| left.name.cmp(&right.name))
    });
    tests
}

/// Every test type, in the order a run prints them.
pub fn known_types() -> &'static [&'static str] {
    use std::sync::OnceLock;
    static NAMES: OnceLock<Vec<&'static str>> = OnceLock::new();
    NAMES.get_or_init(|| {
        super::validator::validators()
            .iter()
            .map(|validator| validator.type_name())
            .collect()
    })
}

fn type_rank(type_name: &str) -> u8 {
    known_types()
        .iter()
        .position(|name| *name == type_name)
        .map(|index| index as u8)
        .unwrap_or(u8::MAX)
}

fn schema_for(type_name: &str) -> Option<Value> {
    let validator = super::validator::find(type_name)?;
    let mut schema = validator.schema();
    if validator.knows_variants() {
        schema["properties"]["variant"] = json!({ "type": "string", "minLength": 1 });
    }
    Some(schema)
}

pub fn run_tests(
    tests: Vec<LoadedTest>,
    ctx: &TestContext<'_>,
    printer: &mut dyn TestPrinter,
) -> Result<RunTotals> {
    run_tests_skipping(tests, Vec::new(), ctx, printer, &[], None)
}

/// Runs every test that can run. `broken` are the files that could not even be
/// read; the run adds those that do not fit their type or the design.
pub fn run_tests_skipping(
    tests: Vec<LoadedTest>,
    mut broken: Vec<BrokenFile>,
    ctx: &TestContext<'_>,
    printer: &mut dyn TestPrinter,
    skipped: &[String],
    mut comparison: Option<&mut super::baseline::Comparison>,
) -> Result<RunTotals> {
    let started = Instant::now();
    let (tests, unfit) = checked(tests, ctx);
    broken.extend(unfit);
    let tests = order(tests);
    let mut totals = RunTotals::default();
    let mut skips = super::skip::Skips::new(skipped.iter().cloned());
    let mut index = 0;
    while index < tests.len() {
        let group = tests[index].type_name.clone();
        let end = tests[index..]
            .iter()
            .position(|test| test.type_name != group)
            .map(|offset| index + offset)
            .unwrap_or(tests.len());
        if index > 0 {
            printer.separator();
        }
        let validator = super::validator::find(&group).expect("schema checked");
        // Most validators do their work in `run` and hand back finished
        // lines, so that time is counted on the first line of the file.
        let mut jobs: Vec<(super::validator::Job, &str, Duration)> = Vec::new();
        for test in &tests[index..end] {
            let prepared = Instant::now();
            let batch = ctx.for_test(test, |ctx| {
                validator.run_skipping(&test.name, &test.spec, ctx, &|name| {
                    skips.would_match(&group, name, true)
                })
            });
            let batch = match batch {
                Ok(batch) => batch,
                Err(err) => vec![failed_job(&test.name, &err)],
            };
            let mut spent = prepared.elapsed();
            for job in batch {
                jobs.push((job, &test.name, std::mem::take(&mut spent)));
            }
        }
        printer.suite(&SuiteHeader {
            name: group.clone(),
            count: jobs.len(),
        });
        for (job, file, prepared) in jobs {
            let label = job.label.clone();
            let subtest = job.subtest;
            if skips.would_match(&group, &label, subtest) {
                skips.mark(&group, &label, subtest);
                record(
                    skipped_line(&group, file, &label, subtest),
                    printer,
                    &mut totals,
                    &mut skips,
                );
                continue;
            }
            let started = Instant::now();
            let mut line =
                (job.run)(ctx).unwrap_or_else(|err| failed_line(&label, subtest, failure(&err)));
            // A skipped finding is neither new nor known.
            if !skips.would_match(&group, &line.name, line.subtest) {
                if let Some(comparison) = comparison.as_deref_mut() {
                    comparison.apply(&group, &mut line);
                }
            }
            let mut item = finished_line(&group, file, line);
            item.line.duration = prepared + started.elapsed();
            record(item, printer, &mut totals, &mut skips);
        }
        index = end;
    }
    if !broken.is_empty() {
        if totals.tests > 0 {
            printer.separator();
        }
        printer.broken_files(&broken);
    } else {
        totals.unmatched_skips = skips.unmatched();
    }
    totals.broken = broken;
    totals.elapsed = started.elapsed();
    Ok(totals)
}

fn record(
    mut item: FinishedTest,
    printer: &mut dyn TestPrinter,
    totals: &mut RunTotals,
    skips: &mut super::skip::Skips,
) {
    if item.line.status != TestStatus::Skipped
        && skips.mark(&item.line.group, &item.line.name, item.line.subtest)
    {
        item.line.name = stable_label(&item.line.name, item.line.subtest);
        item.line.status = TestStatus::Skipped;
        item.line.details.clear();
        item.line.notes.clear();
        item.line.findings.clear();
        item.line.held.clear();
        item.line.charts.clear();
        item.failed = false;
        item.assertions = 0;
    }
    totals.count(&item);
    printer.test_line(&item.line);
}

pub(super) fn stable_label(name: &str, subtest: bool) -> String {
    if subtest {
        name.split_whitespace().next().unwrap_or(name).to_string()
    } else {
        name.to_string()
    }
}

/// What went wrong in a test. It says nothing about the design.
fn failure(err: &anyhow::Error) -> Finding {
    Finding::from(format!("{err:#}")).no_result(err)
}

fn failed_job(name: &str, err: &anyhow::Error) -> super::validator::Job {
    let (name, failure) = (name.to_string(), failure(err));
    super::validator::Job {
        label: name.clone(),
        subtest: false,
        run: Box::new(move |_| Ok(failed_line(&name, false, failure))),
    }
}

fn failed_line(name: &str, subtest: bool, failure: Finding) -> super::validator::Line {
    super::validator::Line {
        name: name.to_string(),
        subtest,
        status: TestStatus::Failed,
        details: vec![failure],
        ..super::validator::Line::default()
    }
}

fn finished_line(group: &str, file: &str, line: super::validator::Line) -> FinishedTest {
    let failed = line.status == TestStatus::Failed;
    FinishedTest {
        line: TestLine {
            group: group.to_string(),
            file: file.to_string(),
            details: line.printed(),
            name: line.name,
            subtest: line.subtest,
            status: line.status,
            duration: Duration::ZERO,
            notes: line.notes,
            findings: line.details,
            held: line.held,
            charts: line.charts,
        },
        assertions: line.assertions,
        failed,
    }
}

fn skipped_line(group: &str, file: &str, name: &str, subtest: bool) -> FinishedTest {
    FinishedTest {
        line: TestLine {
            group: group.to_string(),
            file: file.to_string(),
            name: name.to_string(),
            subtest,
            status: TestStatus::Skipped,
            duration: Duration::ZERO,
            details: Vec::new(),
            notes: Vec::new(),
            findings: Vec::new(),
            held: Vec::new(),
            charts: Vec::new(),
        },
        assertions: 0,
        failed: false,
    }
}

#[derive(Debug, Clone)]
pub struct RunTotals {
    pub broken: Vec<BrokenFile>,
    pub tests: usize,
    pub failed: usize,
    pub warnings: usize,
    pub assertions: usize,
    pub skipped: usize,
    /// Tests that could not find out what they are asked, for any reason.
    pub without_result: usize,
    pub unanswered: Vec<Unanswered>,
    pub unmatched_skips: Vec<String>,
    pub elapsed: Duration,
}

impl RunTotals {
    /// Every file is broken, so there is no result.
    pub fn is_blocked(&self) -> bool {
        self.tests == 0 && !self.broken.is_empty()
    }

    pub fn is_ok(&self) -> bool {
        self.failed == 0 && self.broken.is_empty()
    }

    fn count(&mut self, item: &FinishedTest) {
        let status = item.line.status;
        if status == TestStatus::Off {
            return;
        }
        self.tests += 1;
        self.count_result(&item.line);
        match status {
            TestStatus::Skipped => self.skipped += 1,
            TestStatus::Failed => self.failed += 1,
            TestStatus::Warning => self.warnings += 1,
            TestStatus::Passed | TestStatus::Off => {}
        }
        if status != TestStatus::Skipped {
            self.assertions += item.assertions;
        }
    }

    fn count_result(&mut self, line: &TestLine) {
        let Some(why) = line.no_result() else {
            return;
        };
        self.without_result += 1;
        let NoResult::Missing(program) = why else {
            return;
        };
        let mut all = self.unanswered.iter_mut();
        match all.find(|own| own.program == *program) {
            Some(own) => own.tests.push(line.title()),
            None => self.unanswered.push(Unanswered {
                program: program.clone(),
                tests: vec![line.title()],
            }),
        }
    }
}

impl Default for RunTotals {
    fn default() -> Self {
        Self {
            broken: Vec::new(),
            tests: 0,
            failed: 0,
            warnings: 0,
            assertions: 0,
            skipped: 0,
            without_result: 0,
            unanswered: Vec::new(),
            unmatched_skips: Vec::new(),
            elapsed: Duration::ZERO,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::validator::Line;
    use super::*;
    use crate::ports::Finding;
    use pcbcraft_domain::drawing::Side;
    use pcbcraft_domain::net::NetGraph;
    use pcbcraft_domain::parts::{PartRecord, Supplier};
    use pcbcraft_domain::validate::Violation;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::rc::Rc;

    struct NoBoard;
    impl crate::ports::BoardSource for NoBoard {
        fn load(
            &self,
            _: &Path,
        ) -> Result<std::sync::Arc<pcbcraft_domain::geometry::BoardGeometry>> {
            Ok(std::sync::Arc::new(
                pcbcraft_domain::geometry::BoardGeometry {
                    copper_layers: Vec::new(),
                    shapes: Vec::new(),
                    outer_copper_mm: None,
                    inner_copper_mm: None,
                    footprints: Vec::new(),
                    copper: Vec::new(),
                    pours: Vec::new(),
                    areas: Vec::new(),
                    prints: Vec::new(),
                    windows: Default::default(),
                },
            ))
        }

        fn tracks(
            &self,
            _: &Path,
        ) -> Result<std::sync::Arc<pcbcraft_domain::geometry::TrackLayout>> {
            Ok(std::sync::Arc::default())
        }
    }
    const NO_BOARD: NoBoard = NoBoard;

    struct NoParts;
    impl UsedParts for NoParts {
        fn list(&self, _: &Path, _: Option<&str>) -> Result<Vec<crate::ports::UsedPart>> {
            Ok(Vec::new())
        }
    }
    struct NoStock;
    impl PartStock for NoStock {
        fn lookup(&self, _: pcbcraft_domain::parts::Supplier, _: &str) -> Result<Option<u64>> {
            Ok(None)
        }
    }

    struct NoSymbols;
    impl SchematicSymbols for NoSymbols {
        fn symbols(&self, _: &Path) -> Result<Vec<crate::ports::SchematicSymbol>> {
            Ok(Vec::new())
        }
    }
    const NO_SYMBOLS: NoSymbols = NoSymbols;

    pub(crate) struct NoFootprints;
    impl FootprintLibrary for NoFootprints {
        fn footprint(
            &self,
            _: &Path,
            _: &str,
        ) -> Result<Option<pcbcraft_domain::schematic::LibFootprint>> {
            Ok(None)
        }
        fn find(&self, _: &Path, _: &str) -> Result<Vec<String>> {
            Ok(Vec::new())
        }
    }
    pub(crate) const NO_FOOTPRINTS: NoFootprints = NoFootprints;

    pub(crate) static NO_PRODUCT: Product = Product {
        ports: None,
        frequencies: BTreeMap::new(),
        radio: Vec::new(),
        documents: BTreeMap::new(),
    };

    pub(crate) fn no_elmer() -> ProgramMissing {
        ProgramMissing {
            name: "Elmer",
            what: "there is no program ElmerSolver".into(),
            hint: "install Elmer".into(),
        }
    }

    pub(crate) struct NoSimulator;
    impl CircuitSimulator for NoSimulator {
        fn run(&self, _: &str, _: Duration) -> Result<pcbcraft_domain::circuit::RawPlot> {
            anyhow::bail!("no simulator here")
        }
    }

    impl LogicSimulator for NoSimulator {
        fn run(
            &self,
            _: &crate::ports::LogicJob,
            _: &Path,
            _: Duration,
        ) -> Result<crate::ports::LogicLog> {
            anyhow::bail!("no simulator here")
        }
    }

    pub(crate) struct NoSchematic;
    impl SchematicFiles for NoSchematic {
        fn read(&self, _: &Path) -> Result<pcbcraft_domain::schematic::Schematic> {
            anyhow::bail!("no schematic here")
        }
        fn can_change(&self, _: &Path, _: &pcbcraft_domain::schematic::Schematic) -> Result<()> {
            anyhow::bail!("no schematic here")
        }
        fn trial(
            &self,
            _: &Path,
            _: &pcbcraft_domain::schematic::Schematic,
            _: &pcbcraft_domain::schematic::Schematic,
        ) -> Result<Box<dyn crate::ports::SchematicTrial>> {
            anyhow::bail!("no schematic here")
        }
    }

    pub(crate) struct NoSolids;
    impl SolidSource for NoSolids {
        fn models(
            &self,
            _: &Path,
            _: &dyn Fn(&str) -> bool,
        ) -> Result<Vec<crate::ports::PartModels>> {
            anyhow::bail!("no solids here")
        }
        fn file(&self, _: &Path) -> Result<std::sync::Arc<pcbcraft_domain::solid::Solid>> {
            anyhow::bail!("no solids here")
        }
        fn board(
            &self,
            _: &pcbcraft_domain::geometry::BarePlate,
        ) -> Result<std::sync::Arc<pcbcraft_domain::solid::Solid>> {
            anyhow::bail!("no solids here")
        }
    }

    pub(crate) struct NoFiles;
    impl TextFiles for NoFiles {
        fn read(&self, _: &Path) -> Result<String> {
            anyhow::bail!("no files here")
        }
    }

    pub(crate) struct NoAssembly;
    impl PlacementSource for NoAssembly {
        fn placement_files(
            &self,
            _: &Path,
            _: Option<&str>,
            _: Option<&Path>,
        ) -> Result<crate::ports::PlacementFiles> {
            anyhow::bail!("no CPL here")
        }
    }
    impl EasyedaCad for NoAssembly {
        fn component(&self, _: &str) -> Result<crate::ports::CadDocument> {
            Ok(crate::ports::CadDocument::Missing)
        }
        fn step(&self, _: &str) -> Result<Option<Vec<u8>>> {
            Ok(None)
        }
        fn obj(&self, _: &str) -> Result<Option<String>> {
            Ok(None)
        }
    }

    fn context<'a>(
        fab: &'a FakeFab,
        graph: &'a EmptyGraph,
        cards: &'a EmptyCards,
    ) -> TestContext<'a> {
        const PARTS: NoParts = NoParts;
        const STOCK: NoStock = NoStock;
        TestContext {
            fabrication: fab,
            used_parts: &PARTS,
            stock: &STOCK,
            graph,
            variant: None,
            cards,
            boards: &NO_BOARD,
            footprints: &NO_FOOTPRINTS,
            symbols: &NO_SYMBOLS,
            schematics: &NoSchematic,
            simulator: &NoSimulator,
            field_solver: Err(no_elmer()),
            logic: &NoSimulator,
            placements: &NoAssembly,
            corrections: None,
            drawings: &NoAssembly,
            solids: &NoSolids,
            files: &NoFiles,
            product: &NO_PRODUCT,
        }
    }

    struct EmptyGraph;
    impl NetGraphSource for EmptyGraph {
        fn load(&self, _: &Path) -> Result<NetGraph> {
            Ok(NetGraph::default())
        }
    }
    struct EmptyCards;
    impl PartCards for EmptyCards {
        fn card(&self, _: &Path, _: Supplier, _: &str) -> Result<Option<PartRecord>> {
            Ok(None)
        }
    }

    struct FakeFab {
        log: Rc<RefCell<Vec<String>>>,
    }

    impl FakeFab {
        fn quiet() -> Self {
            Self {
                log: Rc::new(RefCell::new(Vec::new())),
            }
        }
    }

    impl Fabrication for FakeFab {
        fn export_bom(&self, _: &Path, _: Option<&str>, _: &Path) -> Result<()> {
            Ok(())
        }
        fn export_pos(&self, _: &Path, _: Option<&str>, _: &Path) -> Result<()> {
            Ok(())
        }
        fn export_gerbers(&self, _: &Path, _: Option<&str>, _: &Path) -> Result<()> {
            Ok(())
        }
        fn export_drill_split(&self, _: &Path, _: &Path) -> Result<()> {
            Ok(())
        }
        fn export_dxf_outline(&self, _: &Path, _: &Path) -> Result<()> {
            Ok(())
        }
        fn export_excellon(&self, _: &Path, _: &Path) -> Result<()> {
            Ok(())
        }
        fn export_svg(&self, _: &Path, _: Side, _: bool, _: &Path) -> Result<()> {
            Ok(())
        }
        fn erc(&self, _: &Path) -> Result<Vec<Violation>> {
            self.log.borrow_mut().push("erc".into());
            Ok(Vec::new())
        }
        fn drc(&self, _: &Path) -> Result<Vec<Violation>> {
            self.log.borrow_mut().push("drc".into());
            Ok(Vec::new())
        }
    }

    #[derive(Default)]
    struct MemoryPrinter {
        groups: Vec<String>,
        broken: Vec<String>,
    }

    impl TestPrinter for MemoryPrinter {
        fn broken_files(&mut self, files: &[BrokenFile]) {
            let shown = |own: &BrokenFile| format!("{}: {}", own.file, own.problems.join("; "));
            self.broken = files.iter().map(shown).collect();
        }
        fn suite(&mut self, header: &SuiteHeader) {
            self.groups.push(header.name.clone());
        }
        fn test_line(&mut self, _: &TestLine) {}
        fn separator(&mut self) {}
        fn summary(&mut self, _: &crate::ports::RunSummary) {}
    }

    #[test]
    fn a_finding_past_the_printed_ones_is_still_in_the_data() {
        let findings = (0..5)
            .map(|index| Finding::new(TestStatus::Warning, format!("via {index}")))
            .collect();
        let line = Line::from_findings("return-path", findings, 2);
        let done = finished_line("EMCValidator", "emc", line).line;
        assert_eq!(done.details, ["via 0", "via 1", "3 more"]);
        assert_eq!(done.findings.len(), 5);
        assert_eq!(done.file, "emc");
    }

    #[test]
    fn every_starter_file_passes_its_own_schema() {
        for validator in super::super::validator::validators() {
            let spec = validator.scaffold("board.kicad_pro");
            let schema = compiled(&validator.schema()).unwrap();
            assert!(schema.is_valid(&spec), "{}: {spec}", validator.type_name());
        }
    }

    #[test]
    fn every_known_type_has_a_schema() {
        let registered: Vec<_> = super::super::validator::validators()
            .iter()
            .map(|validator| validator.type_name())
            .collect();
        assert_eq!(registered, known_types());
        for type_name in known_types() {
            assert!(schema_for(type_name).is_some(), "{type_name}");
        }
    }

    #[test]
    fn a_rule_between_two_keys_holds_in_a_run() {
        let limit = |more: (&str, Value)| {
            let mut own = serde_json::json!({ "from": "1kHz", "to": "1MHz", "max": "3Ω" });
            own["impedance"] = "VIN".into();
            own[more.0] = more.1;
            let expect = serde_json::json!({ "a": own });
            schema_problems(&LoadedTest {
                name: "filter".into(),
                type_name: "FrequencyResponse".into(),
                spec: serde_json::json!({ "project": "board.kicad_pro", "expect": expect }),
            })
        };
        assert_eq!(
            limit(("harmonics_of", "50kHz".into())),
            Vec::<String>::new()
        );
        let problems = limit(("source", "noise".into()));
        assert!(problems[0].contains("gain"), "{problems:?}");
    }

    #[test]
    fn a_bad_schema_does_not_run() {
        let tests = vec![LoadedTest {
            name: "erc-test".into(),
            type_name: "ERCValidator".into(),
            spec: serde_json::json!({}),
        }];
        let mut printer = MemoryPrinter::default();
        let fab = FakeFab::quiet();
        let totals = run_tests(
            tests,
            &context(&fab, &EmptyGraph, &EmptyCards),
            &mut printer,
        )
        .unwrap();
        assert!(totals.is_blocked());
        assert_eq!(printer.broken.len(), 1);
        assert!(printer.groups.is_empty());
    }

    fn test(name: &str, type_name: &str, spec: Value) -> LoadedTest {
        LoadedTest {
            name: name.into(),
            type_name: type_name.into(),
            spec,
        }
    }

    #[test]
    fn a_broken_file_is_named_and_the_others_run() {
        let rails = serde_json::json!({ "VBAT": { "min": "3V", "max": "4V" } });
        let tests = vec![
            test("drc", "DRCValidator", serde_json::json!({ "project": 3 })),
            test(
                "erc",
                "ERCValidator",
                serde_json::json!({ "project": "a.kicad_pro" }),
            ),
            test(
                "voltage",
                "VoltageRating",
                serde_json::json!({ "project": "a.kicad_pro", "rails": rails }),
            ),
        ];
        let fab = FakeFab::quiet();
        let ctx = context(&fab, &EmptyGraph, &EmptyCards);
        let mut printer = MemoryPrinter::default();
        let totals = run_tests(tests, &ctx, &mut printer).unwrap();
        assert_eq!(*fab.log.borrow(), ["erc"]);
        assert_eq!((totals.tests, totals.failed), (1, 0));
        assert!(!totals.is_blocked() && !totals.is_ok());
        assert_eq!(printer.broken.len(), 2, "{:?}", printer.broken);
        assert_eq!(
            printer.broken[0],
            "drc: /project: 3 is not of type \"string\""
        );
        assert!(
            printer.broken[1].starts_with("voltage: rails: no net 'VBAT'"),
            "{:?}",
            printer.broken
        );
    }

    #[test]
    fn a_test_gets_the_parts_of_the_variant_that_it_names() {
        struct Varied;
        impl NetGraphSource for Varied {
            fn load(&self, _: &Path) -> Result<NetGraph> {
                let part = |value: &str| pcbcraft_domain::net::Component {
                    reference: "R1".into(),
                    value: value.into(),
                    ..Default::default()
                };
                Ok(NetGraph {
                    components: vec![part("10k")],
                    variants: [("Lite".into(), vec![part("22k")])].into(),
                    ..NetGraph::default()
                })
            }
        }
        let fab = FakeFab::quiet();
        let ctx = TestContext {
            graph: &Varied,
            ..context(&fab, &EmptyGraph, &EmptyCards)
        };
        let test = |type_name: &str, variant: Option<&str>| {
            let mut spec = json!({ "project": "board.kicad_pro" });
            if let Some(name) = variant {
                spec["variant"] = json!(name);
            }
            LoadedTest {
                name: "own".into(),
                type_name: type_name.into(),
                spec,
            }
        };
        let value = |variant| {
            ctx.for_test(&test("CatalogValue", variant), |ctx| {
                assert_eq!(ctx.variant, variant);
                ctx.graph.load(Path::new("")).unwrap().components[0]
                    .value
                    .clone()
            })
        };
        assert_eq!(value(None), "10k");
        assert_eq!(value(Some("Lite")), "22k");

        let tests = vec![
            test("CatalogValue", Some("Lite")),
            test("CatalogValue", Some("lite")),
            test("DRCValidator", Some("Lite")),
        ];
        let (usable, broken) = checked(tests, &ctx);
        assert_eq!(usable.len(), 1);
        assert_eq!(
            broken[0].problems,
            ["variant: no variant 'lite'; did you mean 'Lite'?"]
        );
        assert!(broken[1].problems[0].contains("no key 'variant'"));
    }

    #[test]
    fn an_unknown_key_comes_with_the_known_ones_of_its_place() {
        let problems = |spec| schema_problems(&test("angles", "RoutingAngles", spec));
        let close = problems(serde_json::json!({ "project": "a", "minErr": "30deg" }));
        assert_eq!(close, ["no key 'minErr'; did you mean 'minError'?"]);
        let inner = serde_json::json!({ "project": "a", "nets": { "GND": { "warn": "1deg" } } });
        assert_eq!(
            problems(inner),
            ["/nets/GND: no key 'warn'; known: 'arcMinRadius', 'max', 'min', 'minError'"]
        );
        let kind = schema_problems(&test("x", "DRCValidater", serde_json::json!({})));
        assert_eq!(
            kind,
            ["no test type 'DRCValidater'; did you mean 'DRCValidator'?"]
        );
    }

    #[test]
    fn groups_run_erc_before_drc() {
        let tests = vec![
            LoadedTest {
                name: "b".into(),
                type_name: "DRCValidator".into(),
                spec: serde_json::json!({"project": "b.kicad_pro"}),
            },
            LoadedTest {
                name: "a".into(),
                type_name: "ERCValidator".into(),
                spec: serde_json::json!({"project": "a.kicad_pro"}),
            },
        ];
        let mut printer = MemoryPrinter::default();
        let fab = FakeFab::quiet();
        run_tests(
            tests,
            &context(&fab, &EmptyGraph, &EmptyCards),
            &mut printer,
        )
        .unwrap();
        assert_eq!(printer.groups, vec!["ERCValidator", "DRCValidator"]);
    }

    struct TracePrinter {
        log: Rc<RefCell<Vec<String>>>,
    }

    impl TestPrinter for TracePrinter {
        fn broken_files(&mut self, _: &[BrokenFile]) {}
        fn suite(&mut self, header: &SuiteHeader) {
            self.log
                .borrow_mut()
                .push(format!("suite {} {}", header.name, header.count));
        }
        fn test_line(&mut self, line: &TestLine) {
            let kind = if line.subtest { "sub" } else { "test" };
            self.log.borrow_mut().push(format!("{kind} {}", line.name));
        }
        fn separator(&mut self) {}
        fn summary(&mut self, _: &crate::ports::RunSummary) {}
    }

    fn used_part(number: &str) -> crate::ports::UsedPart {
        crate::ports::UsedPart {
            reference: "R1".into(),
            supplier: Supplier::Lcsc,
            part_id: number.into(),
            fallback: String::new(),
        }
    }

    struct Listing {
        log: Rc<RefCell<Vec<String>>>,
    }

    impl UsedParts for Listing {
        fn list(&self, _: &Path, _: Option<&str>) -> Result<Vec<crate::ports::UsedPart>> {
            self.log.borrow_mut().push("list".into());
            Ok(vec![used_part("C2"), used_part("C1")])
        }
    }

    struct LoggingStock {
        log: Rc<RefCell<Vec<String>>>,
    }

    impl PartStock for LoggingStock {
        fn lookup(&self, _: Supplier, part_id: &str) -> Result<Option<u64>> {
            self.log.borrow_mut().push(format!("stock {part_id}"));
            Ok(Some(100))
        }
    }

    #[test]
    fn each_line_is_printed_before_the_next_check() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let fab = FakeFab { log: log.clone() };
        let parts = Listing { log: log.clone() };
        let stock = LoggingStock { log: log.clone() };
        let ctx = TestContext {
            fabrication: &fab,
            used_parts: &parts,
            stock: &stock,
            graph: &EmptyGraph,
            variant: None,
            cards: &EmptyCards,
            boards: &NO_BOARD,
            footprints: &NO_FOOTPRINTS,
            symbols: &NO_SYMBOLS,
            schematics: &NoSchematic,
            simulator: &NoSimulator,
            field_solver: Err(no_elmer()),
            logic: &NoSimulator,
            placements: &NoAssembly,
            corrections: None,
            drawings: &NoAssembly,
            solids: &NoSolids,
            files: &NoFiles,
            product: &NO_PRODUCT,
        };
        let tests = vec![
            LoadedTest {
                name: "d".into(),
                type_name: "DRCValidator".into(),
                spec: serde_json::json!({"project": "d.kicad_pro"}),
            },
            LoadedTest {
                name: "e".into(),
                type_name: "ERCValidator".into(),
                spec: serde_json::json!({"project": "e.kicad_pro"}),
            },
            LoadedTest {
                name: "stock".into(),
                type_name: "PartAvailability".into(),
                spec: serde_json::json!({"project": "p.kicad_pro"}),
            },
        ];
        let mut printer = TracePrinter { log: log.clone() };
        run_tests(tests, &ctx, &mut printer).unwrap();
        assert_eq!(
            log.borrow().as_slice(),
            [
                "suite ERCValidator 1",
                "erc",
                "test e",
                "suite DRCValidator 1",
                "drc",
                "test d",
                "list",
                "suite PartAvailability 2",
                "stock C1",
                "sub C1",
                "stock C2",
                "sub C2",
            ]
        );
    }

    struct OnePart;
    impl UsedParts for OnePart {
        fn list(&self, _: &Path, _: Option<&str>) -> Result<Vec<crate::ports::UsedPart>> {
            Ok(vec![used_part("C21")])
        }
    }

    struct BoomStock;
    impl PartStock for BoomStock {
        fn lookup(&self, _: Supplier, _: &str) -> Result<Option<u64>> {
            panic!("stock lookup");
        }
    }

    struct SkipPrinter {
        skipped: Vec<String>,
    }

    impl TestPrinter for SkipPrinter {
        fn broken_files(&mut self, _: &[BrokenFile]) {}
        fn suite(&mut self, _: &SuiteHeader) {}
        fn test_line(&mut self, line: &TestLine) {
            if line.status == TestStatus::Skipped {
                self.skipped.push(format!("{}.{}", line.group, line.name));
            }
        }
        fn separator(&mut self) {}
        fn summary(&mut self, _: &crate::ports::RunSummary) {}
    }

    #[test]
    fn a_skipped_part_does_not_ask_for_stock() {
        let fab = FakeFab::quiet();
        let parts = OnePart;
        let stock = BoomStock;
        let ctx = TestContext {
            fabrication: &fab,
            used_parts: &parts,
            stock: &stock,
            graph: &EmptyGraph,
            variant: None,
            cards: &EmptyCards,
            boards: &NO_BOARD,
            footprints: &NO_FOOTPRINTS,
            symbols: &NO_SYMBOLS,
            schematics: &NoSchematic,
            simulator: &NoSimulator,
            field_solver: Err(no_elmer()),
            logic: &NoSimulator,
            placements: &NoAssembly,
            corrections: None,
            drawings: &NoAssembly,
            solids: &NoSolids,
            files: &NoFiles,
            product: &NO_PRODUCT,
        };
        let tests = vec![LoadedTest {
            name: "availability-test".into(),
            type_name: "PartAvailability".into(),
            spec: serde_json::json!({"project": "board.kicad_pro"}),
        }];
        let mut printer = SkipPrinter {
            skipped: Vec::new(),
        };
        let totals = run_tests_skipping(
            tests,
            Vec::new(),
            &ctx,
            &mut printer,
            &["PartAvailability.C21".into(), "Divider.R9".into()],
            None,
        )
        .unwrap();
        assert_eq!(totals.failed, 0);
        assert_eq!(totals.skipped, 1);
        assert_eq!(totals.assertions, 0);
        assert_eq!(printer.skipped, vec!["PartAvailability.C21".to_string()]);
        assert_eq!(totals.unmatched_skips, vec!["Divider.R9".to_string()]);
    }
}
