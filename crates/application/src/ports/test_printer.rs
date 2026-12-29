use std::time::Duration;

use serde::Serialize;

use super::Finding;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TestStatus {
    Passed,
    Failed,
    Warning,
    Skipped,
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
}
