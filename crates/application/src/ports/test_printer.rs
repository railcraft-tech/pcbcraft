use std::time::Duration;

use pcbcraft_domain::chart::Chart;
use serde::Serialize;

use super::{Finding, Held, NoResult, ProgramMissing};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TestStatus {
    Passed,
    Failed,
    Warning,
    /// Somebody turned it off.
    Skipped,
    /// It is off until somebody asks for it, and nobody did. It counts as no
    /// test, but a run still says that nobody looked.
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuiteHeader {
    pub name: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TestLine {
    pub group: String,
    /// The test file, or the type for a run without one.
    pub file: String,
    pub name: String,
    /// When set, the printed name is `{group}.{name}` instead of `{group}: {name}`.
    pub subtest: bool,
    pub status: TestStatus,
    pub duration: Duration,
    /// What is printed under the line. Long lists are cut.
    pub details: Vec<String>,
    /// What stands above the findings, such as the limit they are measured against.
    pub notes: Vec<String>,
    /// Every finding, worst first, also those `details` leaves out.
    pub findings: Vec<Finding>,
    /// What is inside its limits, as far as the test says it as data.
    pub held: Vec<Held>,
    /// The curves that were judged, with their limits.
    pub charts: Vec<Chart>,
}

impl TestLine {
    /// The name as it is printed.
    pub fn title(&self) -> String {
        let between = if self.subtest { "." } else { ": " };
        format!("{}{between}{}", self.group, self.name)
    }

    /// Why it has no result, or none for a part of what it looks at.
    pub fn no_result(&self) -> Option<&NoResult> {
        self.findings
            .iter()
            .find_map(|finding| finding.no_result.as_ref())
    }

    /// It failed because nobody knows, and not because of the design.
    pub fn is_error(&self) -> bool {
        self.status == TestStatus::Failed && self.no_result().is_some()
    }
}

/// Tests without a result, because a program is missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unanswered {
    pub program: ProgramMissing,
    pub tests: Vec<String>,
}

/// A test file that cannot run as it is written, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrokenFile {
    pub file: String,
    pub problems: Vec<String>,
}

pub trait TestPrinter {
    fn broken_files(&mut self, files: &[BrokenFile]);
    fn suite(&mut self, header: &SuiteHeader);
    fn test_line(&mut self, line: &TestLine);
    fn separator(&mut self);
    fn summary(&mut self, summary: &RunSummary);
}

/// Totals printed at the end of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSummary {
    pub elapsed: Duration,
    pub memory: String,
    pub passed: bool,
    pub tests: usize,
    pub assertions: usize,
    pub skipped: usize,
    pub warnings: usize,
    /// Test files that could not run.
    pub broken: usize,
    /// Tests that could not find out what they are asked, for any reason.
    pub without_result: usize,
    pub unanswered: Vec<Unanswered>,
}
