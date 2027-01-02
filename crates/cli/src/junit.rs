//! JUnit XML for one `tests run`.

use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use pcbcraft_application::ports::{
    BrokenFile, RunSummary, SuiteHeader, TestLine, TestPrinter, TestStatus,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub elapsed: Duration,
    pub suites: Vec<Suite>,
    pub errors: Vec<ErrorCase>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suite {
    pub name: String,
    pub cases: Vec<Case>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    pub name: String,
    pub classname: String,
    pub status: TestStatus,
    pub time: Duration,
    pub details: Vec<String>,
    /// Something went wrong, and nobody knows whether it would pass.
    pub is_error: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorCase {
    pub name: String,
    pub message: String,
}

impl Report {
    pub fn setup(message: impl Into<String>) -> Self {
        let message = message.into();
        let message = message.trim();
        Self {
            elapsed: Duration::ZERO,
            suites: Vec::new(),
            errors: vec![ErrorCase {
                name: "setup".into(),
                message: if message.is_empty() {
                    "setup error".into()
                } else {
                    message.to_string()
                },
            }],
        }
    }

    pub fn to_xml(&self) -> String {
        let broken = error_cases(&self.errors);
        let suites = self.suites.iter();
        let mut suites: Vec<(&str, &[Case])> = suites
            .map(|suite| (suite.name.as_str(), suite.cases.as_slice()))
            .collect();
        if !broken.is_empty() {
            suites.push(("pcbcraft", &broken));
        }
        let mut body = String::new();
        let mut total = (0, 0, 0, 0);
        for (name, cases) in suites {
            let own = counts(cases);
            total = (
                total.0 + own.0,
                total.1 + own.1,
                total.2 + own.2,
                total.3 + own.3,
            );
            body.push_str(&suite_xml(name, cases));
        }
        let (tests, failures, errors, skipped) = total;
        wrap(tests, failures, errors, skipped, self.elapsed, &body)
    }
}

fn error_cases(errors: &[ErrorCase]) -> Vec<Case> {
    errors
        .iter()
        .map(|error| Case {
            name: error.name.clone(),
            classname: "pcbcraft".into(),
            status: TestStatus::Failed,
            time: Duration::ZERO,
            details: vec![error.message.clone()],
            is_error: true,
        })
        .collect()
}

fn counts(cases: &[Case]) -> (usize, usize, usize, usize) {
    let count = |is: fn(&Case) -> bool| cases.iter().filter(|case| is(case)).count();
    (
        cases.len(),
        count(|case| case.status == TestStatus::Failed && !case.is_error),
        count(|case| case.is_error),
        count(|case| case.status == TestStatus::Skipped),
    )
}

fn wrap(
    tests: usize,
    failures: usize,
    errors: usize,
    skipped: usize,
    time: Duration,
    body: &str,
) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites name=\"pcbcraft\" tests=\"{tests}\" failures=\"{failures}\" errors=\"{errors}\" skipped=\"{skipped}\" time=\"{}\">\n{body}</testsuites>\n",
        seconds(time)
    )
}

fn suite_xml(name: &str, cases: &[Case]) -> String {
    let (tests, failures, error_count, skipped) = counts(cases);
    let time = cases
        .iter()
        .fold(Duration::ZERO, |sum, case| sum + case.time);
    let mut xml = format!(
        "  <testsuite name=\"{}\" tests=\"{tests}\" failures=\"{failures}\" errors=\"{error_count}\" skipped=\"{skipped}\" time=\"{}\">\n",
        escape(name),
        seconds(time)
    );
    for case in cases {
        xml.push_str(&case_xml(case));
    }
    xml.push_str("  </testsuite>\n");
    xml
}

fn case_xml(case: &Case) -> String {
    let head = format!(
        "    <testcase name=\"{}\" classname=\"{}\" time=\"{}\"",
        escape(&case.name),
        escape(&case.classname),
        seconds(case.time)
    );
    let body = case.details.join("\n");
    match case.status {
        TestStatus::Failed if case.is_error => format!(
            "{head}>\n      <error type=\"error\" message=\"{}\">{text}</error>\n    </testcase>\n",
            escape(&one_line(&body)),
            text = escape(&body)
        ),
        TestStatus::Failed => format!(
            "{head}>\n      <failure type=\"failure\" message=\"{}\">{text}</failure>\n    </testcase>\n",
            escape(&message(&body)),
            text = escape(&body)
        ),
        TestStatus::Skipped => format!("{head}>\n      <skipped/>\n    </testcase>\n"),
        TestStatus::Warning if !body.is_empty() => format!(
            "{head}>\n      <system-out>{text}</system-out>\n    </testcase>\n",
            text = escape(&body)
        ),
        TestStatus::Passed | TestStatus::Warning | TestStatus::Off => format!("{head}/>\n"),
    }
}

fn message(body: &str) -> String {
    let line = one_line(body);
    if line.is_empty() {
        "failed".into()
    } else {
        line
    }
}

fn one_line(body: &str) -> String {
    body.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn seconds(duration: Duration) -> String {
    format!("{:.3}", duration.as_secs_f64())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn write_report(path: &Path, report: &Report) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
    }
    fs::write(path, report.to_xml()).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}

/// Forwards every event, and keeps the lines and a JUnit report of the same run.
pub struct Capture<P> {
    inner: Option<P>,
    junit: bool,
    report: Report,
    lines: Vec<TestLine>,
}

impl<P> Capture<P> {
    pub fn new(inner: P) -> Self {
        Self::with_outputs(Some(inner), true)
    }

    pub fn with_outputs(inner: Option<P>, junit: bool) -> Self {
        Self {
            inner,
            junit,
            report: Report {
                elapsed: Duration::ZERO,
                suites: Vec::new(),
                errors: Vec::new(),
            },
            lines: Vec::new(),
        }
    }

    /// The JUnit report, and every line of the run with all its findings.
    pub fn finish(self) -> (Report, Vec<TestLine>) {
        (self.report, self.lines)
    }
}

impl<P: TestPrinter> TestPrinter for Capture<P> {
    fn broken_files(&mut self, files: &[BrokenFile]) {
        let case = |own: &BrokenFile| ErrorCase {
            name: own.file.clone(),
            message: own.problems.join("\n"),
        };
        self.report.errors = files.iter().map(case).collect();
        if let Some(inner) = &mut self.inner {
            inner.broken_files(files);
        }
    }

    fn suite(&mut self, header: &SuiteHeader) {
        if self.junit {
            self.report.suites.push(Suite {
                name: header.name.clone(),
                cases: Vec::new(),
            });
        }
        if let Some(inner) = &mut self.inner {
            inner.suite(header);
        }
    }

    fn test_line(&mut self, line: &TestLine) {
        if self.junit
            && self.report.suites.last().map(|suite| suite.name.as_str())
                != Some(line.group.as_str())
        {
            self.report.suites.push(Suite {
                name: line.group.clone(),
                cases: Vec::new(),
            });
        }
        // Its readers count each case as a test.
        let is_test = line.status != TestStatus::Off;
        if let Some(suite) = self.report.suites.last_mut().filter(|_| is_test) {
            suite.cases.push(Case {
                name: line.name.clone(),
                classname: line.group.clone(),
                status: line.status,
                time: line.duration,
                details: line.details.clone(),
                is_error: line.is_error(),
            });
        }
        self.lines.push(line.clone());
        if let Some(inner) = &mut self.inner {
            inner.test_line(line);
        }
    }

    fn separator(&mut self) {
        if let Some(inner) = &mut self.inner {
            inner.separator();
        }
    }

    fn summary(&mut self, summary: &RunSummary) {
        self.report.elapsed = summary.elapsed;
        if let Some(inner) = &mut self.inner {
            inner.summary(summary);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printer::ConsolePrinter;

    #[test]
    fn a_failure_a_skip_and_a_warning_keep_their_elements() {
        let report = Report {
            elapsed: Duration::from_millis(1603),
            suites: vec![Suite {
                name: "NetNames".into(),
                cases: vec![
                    Case {
                        name: "+3V3".into(),
                        classname: "NetNames".into(),
                        status: TestStatus::Passed,
                        time: Duration::from_millis(12),
                        details: Vec::new(),
                        is_error: false,
                    },
                    Case {
                        name: "Net-(D2-K)".into(),
                        classname: "NetNames".into(),
                        status: TestStatus::Failed,
                        time: Duration::ZERO,
                        details: vec!["D2.1 R8.1".into(), "also <left> & right".into()],
                        is_error: false,
                    },
                    Case {
                        name: "GND".into(),
                        classname: "NetNames".into(),
                        status: TestStatus::Skipped,
                        time: Duration::ZERO,
                        details: Vec::new(),
                        is_error: false,
                    },
                    Case {
                        name: "spacing".into(),
                        classname: "NetNames".into(),
                        status: TestStatus::Warning,
                        time: Duration::from_millis(4),
                        details: vec!["close pads".into()],
                        is_error: false,
                    },
                ],
            }],
            errors: Vec::new(),
        };
        let xml = report.to_xml();
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"));
        assert!(xml.contains("tests=\"4\""));
        assert!(xml.contains("failures=\"1\""));
        assert!(xml.contains("skipped=\"1\""));
        assert!(xml.contains("time=\"1.603\""));
        assert!(xml.contains("<testcase name=\"+3V3\" classname=\"NetNames\" time=\"0.012\"/>"));
        assert!(xml.contains(
            "<failure type=\"failure\" message=\"D2.1 R8.1 also &lt;left&gt; &amp; right\">"
        ));
        assert!(xml.contains("D2.1 R8.1\nalso &lt;left&gt; &amp; right"));
        assert!(xml.contains("<skipped/>"));
        assert!(xml.contains("<system-out>close pads</system-out>"));
    }

    #[test]
    fn a_broken_file_stands_beside_the_results_of_the_others() {
        let mut capture = Capture::new(ConsolePrinter::new(Vec::new(), false));
        capture.suite(&SuiteHeader {
            name: "ERCValidator".into(),
            count: 0,
        });
        capture.broken_files(&[BrokenFile {
            file: "voltage".into(),
            problems: vec!["no net 'VBAT'".into()],
        }]);
        let xml = capture.finish().0.to_xml();
        assert!(
            xml.contains("tests=\"1\" failures=\"0\" errors=\"1\""),
            "{xml}"
        );
        assert!(xml.contains("<testsuite name=\"ERCValidator\""), "{xml}");
        assert!(xml.contains("<testcase name=\"voltage\""), "{xml}");
    }

    #[test]
    fn a_setup_error_is_an_error_element() {
        let xml = Report::setup("no test group 'fab'\n").to_xml();
        assert!(xml.contains("errors=\"1\""));
        assert!(xml.contains("failures=\"0\""));
        assert!(xml.contains("<error type=\"error\" message=\"no test group &apos;fab&apos;\">"));
    }

    #[test]
    fn an_empty_failure_still_has_a_message() {
        let report = Report {
            elapsed: Duration::ZERO,
            suites: vec![Suite {
                name: "ERCValidator".into(),
                cases: vec![Case {
                    name: "erc-test".into(),
                    classname: "ERCValidator".into(),
                    status: TestStatus::Failed,
                    time: Duration::ZERO,
                    details: Vec::new(),
                    is_error: false,
                }],
            }],
            errors: Vec::new(),
        };
        assert!(report.to_xml().contains("message=\"failed\""));
    }
}
