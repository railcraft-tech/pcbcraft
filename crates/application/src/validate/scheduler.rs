//! Schemas first, then the run list, then the validators.

use std::time::{Duration, Instant};

use anyhow::Result;
use jsonschema::{Draft, Validator as JsonValidator};
use serde_json::Value;

use crate::ports::{
    BoardSource, CircuitSimulator, Fabrication, FootprintLibrary, NetGraphSource, PartCards,
    PartStock, SchematicSymbols, SuiteHeader, TestLine, TestPrinter, TestStatus, UsedParts,
};

pub struct TestContext<'a> {
    pub fabrication: &'a dyn Fabrication,
    pub used_parts: &'a dyn UsedParts,
    pub stock: &'a dyn PartStock,
    pub graph: &'a dyn NetGraphSource,
    pub cards: &'a dyn PartCards,
    pub boards: &'a dyn BoardSource,
    pub footprints: &'a dyn FootprintLibrary,
    pub symbols: &'a dyn SchematicSymbols,
    pub simulator: &'a dyn CircuitSimulator,
}

#[derive(Debug, Clone)]
pub struct LoadedTest {
    pub name: String,
    pub type_name: String,
    pub spec: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleFailure {
    pub errors: Vec<String>,
}

pub struct FinishedTest {
    pub line: TestLine,
    pub assertions: usize,
    pub failed: bool,
}

pub fn check_schemas(tests: &[LoadedTest]) -> Result<(), ScheduleFailure> {
    let mut errors = Vec::new();
    for test in tests {
        let schema = match schema_for(&test.type_name) {
            Some(schema) => schema,
            None => {
                errors.push(format!(
                    "{}: unknown validator type '{}'",
                    test.name, test.type_name
                ));
                continue;
            }
        };
        let compiled = match JsonValidator::options()
            .with_draft(Draft::Draft7)
            .build(&schema)
        {
            Ok(compiled) => compiled,
            Err(err) => {
                errors.push(format!("{}: schema: {err}", test.name));
                continue;
            }
        };
        if let Err(error) = compiled.validate(&test.spec) {
            errors.push(format!("{}: {error}", test.name));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(ScheduleFailure { errors })
    }
}

/// Names in the test files that the design does not have, with the closest
/// ones. A rail with a typo would leave out every part on it.
fn check_names(tests: &[LoadedTest], ctx: &TestContext<'_>) -> Result<(), ScheduleFailure> {
    let errors = tests.iter().flat_map(|test| {
        let validator = super::validator::find(&test.type_name);
        let unknown = validator.map(|own| own.unknown_names(&test.spec, ctx));
        let unknown = unknown.unwrap_or_default().into_iter();
        unknown.map(|text| format!("{}: {text}", test.name))
    });
    let errors: Vec<String> = errors.collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(ScheduleFailure { errors })
    }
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
    super::validator::find(type_name).map(|validator| validator.schema())
}

pub fn run_tests(
    tests: Vec<LoadedTest>,
    ctx: &TestContext<'_>,
    printer: &mut dyn TestPrinter,
) -> Result<RunTotals> {
    run_tests_skipping(tests, ctx, printer, &[], None)
}

pub fn run_tests_skipping(
    tests: Vec<LoadedTest>,
    ctx: &TestContext<'_>,
    printer: &mut dyn TestPrinter,
    skipped: &[String],
    mut comparison: Option<&mut super::baseline::Comparison>,
) -> Result<RunTotals> {
    if let Err(failure) = check_schemas(&tests).and_then(|()| check_names(&tests, ctx)) {
        printer.schema_errors(&failure.errors);
        return Ok(RunTotals {
            blocked: true,
            ..RunTotals::default()
        });
    }
    let tests = order(tests);
    let started = Instant::now();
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
            let batch = match validator.run(&test.name, &test.spec, ctx) {
                Ok(batch) => batch,
                Err(err) => vec![failed_job(&test.name, format!("{err:#}"))],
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
            let mut line = (job.run)(ctx)
                .unwrap_or_else(|err| failed_line(&label, subtest, format!("{err:#}")));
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
    totals.elapsed = started.elapsed();
    totals.unmatched_skips = skips.unmatched();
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
        item.failed = false;
        item.assertions = 0;
    }
    totals.tests += 1;
    if item.line.status == TestStatus::Skipped {
        totals.skipped += 1;
    } else {
        totals.assertions += item.assertions;
        match item.line.status {
            TestStatus::Failed => totals.failed += 1,
            TestStatus::Warning => totals.warnings += 1,
            TestStatus::Passed | TestStatus::Skipped => {}
        }
    }
    printer.test_line(&item.line);
}

pub(super) fn stable_label(name: &str, subtest: bool) -> String {
    if subtest {
        name.split_whitespace().next().unwrap_or(name).to_string()
    } else {
        name.to_string()
    }
}

fn failed_job(name: &str, detail: String) -> super::validator::Job {
    let name = name.to_string();
    super::validator::Job {
        label: name.clone(),
        subtest: false,
        run: Box::new(move |_| Ok(failed_line(&name, false, detail.clone()))),
    }
}

fn failed_line(name: &str, subtest: bool, detail: String) -> super::validator::Line {
    super::validator::Line {
        name: name.to_string(),
        subtest,
        status: TestStatus::Failed,
        details: vec![detail.into()],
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
        },
        assertions: 0,
        failed: false,
    }
}

#[derive(Debug, Clone)]
pub struct RunTotals {
    pub blocked: bool,
    pub tests: usize,
    pub failed: usize,
    pub warnings: usize,
    pub assertions: usize,
    pub skipped: usize,
    pub unmatched_skips: Vec<String>,
    pub elapsed: Duration,
}

impl Default for RunTotals {
    fn default() -> Self {
        Self {
            blocked: false,
            tests: 0,
            failed: 0,
            warnings: 0,
            assertions: 0,
            skipped: 0,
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
    use std::path::Path;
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
        fn list(&self, _: &Path) -> Result<Vec<crate::ports::UsedPart>> {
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

    pub(crate) struct NoSimulator;
    impl CircuitSimulator for NoSimulator {
        fn run(&self, _: &str, _: Duration) -> Result<pcbcraft_domain::circuit::RawPlot> {
            anyhow::bail!("no simulator here")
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
            cards,
            boards: &NO_BOARD,
            footprints: &NO_FOOTPRINTS,
            symbols: &NO_SYMBOLS,
            simulator: &NoSimulator,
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
        fn export_bom(&self, _: &Path, _: &Path) -> Result<()> {
            Ok(())
        }
        fn export_pos(&self, _: &Path, _: &Path) -> Result<()> {
            Ok(())
        }
        fn export_gerbers(&self, _: &Path, _: &Path) -> Result<()> {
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

    struct MemoryPrinter {
        groups: Vec<String>,
        blocked: bool,
    }

    impl TestPrinter for MemoryPrinter {
        fn schema_errors(&mut self, _: &[String]) {
            self.blocked = true;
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
            let schema = JsonValidator::options()
                .with_draft(Draft::Draft7)
                .build(&validator.schema())
                .unwrap();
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
    fn a_bad_schema_does_not_run() {
        let tests = vec![LoadedTest {
            name: "erc-test".into(),
            type_name: "ERCValidator".into(),
            spec: serde_json::json!({}),
        }];
        let mut printer = MemoryPrinter {
            groups: Vec::new(),
            blocked: false,
        };
        let fab = FakeFab::quiet();
        let totals = run_tests(
            tests,
            &context(&fab, &EmptyGraph, &EmptyCards),
            &mut printer,
        )
        .unwrap();
        assert!(totals.blocked);
        assert!(printer.blocked);
        assert!(printer.groups.is_empty());
    }

    #[test]
    fn a_net_that_is_not_in_the_design_stops_the_run_before_any_test() {
        let test = |name: &str, type_name: &str, spec| LoadedTest {
            name: name.into(),
            type_name: type_name.into(),
            spec,
        };
        let rails = serde_json::json!({ "VBAT": { "min": "3V", "max": "4V" } });
        let tests = [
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
        let errors = check_names(&tests, &ctx).unwrap_err().errors;
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].starts_with("voltage: rails: no net 'VBAT'"),
            "{errors:?}"
        );

        let mut printer = MemoryPrinter {
            groups: Vec::new(),
            blocked: false,
        };
        let totals = run_tests(tests.to_vec(), &ctx, &mut printer).unwrap();
        assert!(totals.blocked && printer.blocked);
        assert!(fab.log.borrow().is_empty());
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
        let mut printer = MemoryPrinter {
            groups: Vec::new(),
            blocked: false,
        };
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
        fn schema_errors(&mut self, _: &[String]) {}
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

    struct Listing {
        log: Rc<RefCell<Vec<String>>>,
    }

    impl UsedParts for Listing {
        fn list(&self, _: &Path) -> Result<Vec<crate::ports::UsedPart>> {
            self.log.borrow_mut().push("list".into());
            Ok(vec![
                crate::ports::UsedPart {
                    supplier: Supplier::Lcsc,
                    part_id: "C2".into(),
                },
                crate::ports::UsedPart {
                    supplier: Supplier::Lcsc,
                    part_id: "C1".into(),
                },
            ])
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
            cards: &EmptyCards,
            boards: &NO_BOARD,
            footprints: &NO_FOOTPRINTS,
            symbols: &NO_SYMBOLS,
            simulator: &NoSimulator,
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
        fn list(&self, _: &Path) -> Result<Vec<crate::ports::UsedPart>> {
            Ok(vec![crate::ports::UsedPart {
                supplier: Supplier::Lcsc,
                part_id: "C21".into(),
            }])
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
        fn schema_errors(&mut self, _: &[String]) {}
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
            cards: &EmptyCards,
            boards: &NO_BOARD,
            footprints: &NO_FOOTPRINTS,
            symbols: &NO_SYMBOLS,
            simulator: &NoSimulator,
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
