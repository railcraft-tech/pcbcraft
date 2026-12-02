use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestLine {
    pub group: String,
    pub name: String,
    /// When set, the printed name is `{group}.{name}` instead of `{group}: {name}`.
    pub subtest: bool,
    pub status: TestStatus,
    pub duration: Duration,
    pub details: Vec<String>,
}

pub trait TestPrinter {
    fn schema_errors(&mut self, errors: &[String]);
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
}
