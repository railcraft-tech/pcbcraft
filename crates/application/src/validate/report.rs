//! A finished run as data: every test, and every finding the printed output
//! cuts or folds away.

use pcbcraft_domain::chart::Chart;
use serde::Serialize;

use super::baseline::{BaselineCounts, BARE};
use super::scheduler::{stable_label, RunTotals};
use crate::ports::{BrokenFile, Finding, Held, TestLine, TestStatus, Unanswered};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunReport {
    /// The build of pcbcraft that ran the tests.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// No test failed, and every file ran. Warnings do not fail a run.
    pub ok: bool,
    pub summary: Summary,
    pub tests: Vec<TestResult>,
    pub findings: Vec<FoundIn>,
    /// Test files that could not run.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub broken: Vec<BrokenFile>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<Missing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<BaselineCounts>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub tests: usize,
    pub failed: usize,
    pub warnings: usize,
    pub skipped: usize,
    /// Tests that could not find out what they are asked. They are also among
    /// the failed ones or the warnings.
    pub without_result: usize,
}

/// Tests without a result, because a program is missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Missing {
    pub program: &'static str,
    /// What to do about it.
    pub hint: String,
    pub tests: Vec<String>,
}

/// The test a result or a finding belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TestName {
    /// Test type, such as `EMCValidator`.
    pub test: String,
    /// The part of the test, under the name `tests.skipped` knows; missing
    /// when the line is about the whole file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtest: Option<String>,
    /// The test file, or the type for a single run.
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TestResult {
    #[serde(flatten)]
    pub name: TestName,
    /// The line as it is printed, when it says more than the name: usually what
    /// was measured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    pub status: TestStatus,
    /// It could not find out all that it is asked.
    #[serde(rename = "noResult", skip_serializing_if = "std::ops::Not::not")]
    pub no_result: bool,
    /// What the test says besides its findings.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// What is inside its limits, from the tests that say it as data.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<Held>,
    /// The curves that were judged. Thousands of points are no data for a reader.
    #[serde(skip)]
    pub charts: Vec<Chart>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FoundIn {
    #[serde(flatten)]
    pub name: TestName,
    pub severity: FindingSeverity,
    /// The program that is missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs: Option<&'static str>,
    #[serde(flatten)]
    pub finding: Finding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FindingSeverity {
    Error,
    Warning,
}

impl FindingSeverity {
    fn of(status: TestStatus) -> Option<Self> {
        match status {
            TestStatus::Failed => Some(Self::Error),
            TestStatus::Warning => Some(Self::Warning),
            TestStatus::Passed | TestStatus::Skipped | TestStatus::Off => None,
        }
    }
}

impl RunReport {
    pub fn new(lines: Vec<TestLine>, totals: &RunTotals, baseline: Option<BaselineCounts>) -> Self {
        let mut report = Self {
            program: None,
            ok: totals.is_ok(),
            summary: Summary {
                tests: totals.tests,
                failed: totals.failed,
                warnings: totals.warnings,
                skipped: totals.skipped,
                without_result: totals.without_result,
            },
            tests: Vec::new(),
            findings: Vec::new(),
            broken: totals.broken.clone(),
            missing: totals.unanswered.iter().map(Missing::from).collect(),
            baseline,
        };
        for line in lines {
            report.add(line);
        }
        report
    }

    fn add(&mut self, line: TestLine) {
        let no_result = line.no_result().is_some();
        let name = TestName {
            subtest: line.subtest.then(|| stable_label(&line.name, true)),
            test: line.group,
            file: line.file,
        };
        let known = name.subtest.as_ref().unwrap_or(&name.file);
        let text = (line.name != *known).then_some(line.name);
        let mut notes = line.notes;
        let before = self.findings.len();
        for finding in line.findings {
            match FindingSeverity::of(finding.status.unwrap_or(line.status)) {
                Some(severity) => self.findings.push(FoundIn {
                    name: name.clone(),
                    severity,
                    needs: needs(&finding),
                    finding,
                }),
                None => notes.push(finding.text),
            }
        }
        // A test can fail without saying more than its name.
        if let (true, Some(severity)) = (
            self.findings.len() == before,
            FindingSeverity::of(line.status),
        ) {
            self.findings.push(FoundIn {
                name: name.clone(),
                severity,
                needs: None,
                finding: BARE.into(),
            });
        }
        self.tests.push(TestResult {
            name,
            line: text,
            status: line.status,
            no_result,
            notes,
            held: line.held,
            charts: line.charts,
        });
    }
}

impl From<&Unanswered> for Missing {
    fn from(own: &Unanswered) -> Self {
        Self {
            program: own.program.name,
            hint: own.program.hint.clone(),
            tests: own.tests.clone(),
        }
    }
}

fn needs(finding: &Finding) -> Option<&'static str> {
    Some(finding.no_result.as_ref()?.missing()?.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::geometry::Point;
    use serde_json::json;
    use std::time::Duration;

    fn line(name: &str, status: TestStatus, findings: Vec<Finding>) -> TestLine {
        TestLine {
            group: "EMCValidator".into(),
            file: "emc".into(),
            name: name.into(),
            subtest: true,
            status,
            duration: Duration::ZERO,
            details: Vec::new(),
            notes: Vec::new(),
            findings,
            held: Vec::new(),
            charts: Vec::new(),
        }
    }

    #[test]
    fn a_finding_has_its_test_severity_and_what_is_known_of_its_place() {
        let via = Finding::new(TestStatus::Warning, "SDA via far from ground")
            .net("SDA")
            .at(Point::new(12.0, 34.5))
            .measured(2.34567, 1.0, "mm");
        let clock = Finding::new(TestStatus::Failed, "SCK via far from ground");
        let totals = RunTotals {
            tests: 1,
            failed: 1,
            ..RunTotals::default()
        };
        let lines = vec![line("return-path", TestStatus::Failed, vec![clock, via])];
        let report = serde_json::to_value(RunReport::new(lines, &totals, None)).unwrap();
        assert_eq!(
            report,
            json!({
                "ok": false,
                "summary": {"tests": 1, "failed": 1, "warnings": 0, "skipped": 0, "withoutResult": 0},
                "tests": [
                    {"test": "EMCValidator", "subtest": "return-path", "file": "emc", "status": "failed"}
                ],
                "findings": [
                    {
                        "test": "EMCValidator", "subtest": "return-path", "file": "emc",
                        "severity": "error", "message": "SCK via far from ground"
                    },
                    {
                        "test": "EMCValidator", "subtest": "return-path", "file": "emc",
                        "severity": "warning", "message": "SDA via far from ground",
                        "net": "SDA", "at": [12.0, 34.5],
                        "value": 2.34567, "limit": 1.0, "unit": "mm"
                    }
                ]
            })
        );
    }

    #[test]
    fn a_passed_detail_is_a_note_and_a_bare_failure_is_still_a_finding() {
        let mut whole_file = line("names", TestStatus::Failed, Vec::new());
        whole_file.subtest = false;
        let report = RunReport::new(
            vec![
                line("esd-path", TestStatus::Passed, vec!["no clamps".into()]),
                whole_file,
            ],
            &RunTotals::default(),
            None,
        );
        assert_eq!(report.tests[0].notes, ["no clamps"]);
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].severity, FindingSeverity::Error);
        assert_eq!(report.findings[0].name.subtest, None);
    }

    #[test]
    fn a_line_that_says_what_it_measured_keeps_its_words() {
        let lines = vec![
            line("peak VIN 0 V to 12 V", TestStatus::Passed, Vec::new()),
            line("esd-path", TestStatus::Passed, Vec::new()),
        ];
        let report = RunReport::new(lines, &RunTotals::default(), None);
        assert_eq!(report.tests[0].name.subtest.as_deref(), Some("peak"));
        assert_eq!(
            report.tests[0].line.as_deref(),
            Some("peak VIN 0 V to 12 V")
        );
        assert_eq!(report.tests[1].line, None);
    }
}
