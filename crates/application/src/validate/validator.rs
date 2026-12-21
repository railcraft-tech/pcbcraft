//! One implementation per test type.

use anyhow::Result;
use serde_json::{json, Value};

use crate::ports::TestStatus;

use super::scheduler::TestContext;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub name: String,
    pub subtest: bool,
    pub status: TestStatus,
    pub details: Vec<String>,
    pub assertions: usize,
}

/// The more severe of two statuses: Failed beats Warning beats Passed.
/// Skipped only survives when both sides are skipped.
pub fn worse(left: TestStatus, right: TestStatus) -> TestStatus {
    match (left, right) {
        (TestStatus::Failed, _) | (_, TestStatus::Failed) => TestStatus::Failed,
        (TestStatus::Warning, _) | (_, TestStatus::Warning) => TestStatus::Warning,
        (TestStatus::Skipped, TestStatus::Skipped) => TestStatus::Skipped,
        _ => TestStatus::Passed,
    }
}

impl Line {
    /// A passing subtest with optional detail lines.
    pub fn passed(name: &str, details: Vec<String>) -> Self {
        Self {
            name: name.into(),
            subtest: true,
            status: TestStatus::Passed,
            details,
            assertions: 1,
        }
    }

    /// A subtest built from `(status, text)` findings: the status is the worst
    /// finding, and at most `cap` detail lines are kept, failures first,
    /// followed by "N more" when some were dropped. When the line fails, the
    /// kept warnings say so, so a reader can tell which lines failed it.
    pub fn from_findings(name: &str, mut findings: Vec<(TestStatus, String)>, cap: usize) -> Self {
        let status = findings
            .iter()
            .fold(TestStatus::Passed, |acc, (status, _)| worse(acc, *status));
        let assertions = 1 + findings.len();
        findings.sort_by_key(|(status, _)| severity_rank(*status));
        let failed = status == TestStatus::Failed;
        let details = cap_details(
            findings
                .into_iter()
                .map(|(status, text)| {
                    if failed && status == TestStatus::Warning {
                        format!("warning: {text}")
                    } else {
                        text
                    }
                })
                .collect(),
            cap,
        );
        Self {
            name: name.into(),
            subtest: true,
            status,
            details,
            assertions,
        }
    }
}

fn severity_rank(status: TestStatus) -> u8 {
    match status {
        TestStatus::Failed => 0,
        TestStatus::Warning => 1,
        TestStatus::Passed => 2,
        TestStatus::Skipped => 3,
    }
}

/// Keeps the first `cap` details and appends "N more" for the rest.
pub fn cap_details(mut details: Vec<String>, cap: usize) -> Vec<String> {
    if details.len() > cap {
        let extra = details.len() - cap;
        details.truncate(cap);
        details.push(format!("{extra} more"));
    }
    details
}

/// The deferred work of one [`Job`].
pub type JobRun = Box<dyn FnOnce(&TestContext<'_>) -> Result<Line>>;

/// One line of a test file. `run` does the slow work when the scheduler asks.
pub struct Job {
    pub label: String,
    pub subtest: bool,
    pub run: JobRun,
}

/// One test type. Adding one is a file with this trait, an entry in
/// [`validators`], and a documentation page; the type list, the starter file
/// `tests init type` writes, and its `pcbcraft.yaml` groups come from here.
pub trait ValidatorInterface: Sync {
    fn type_name(&self) -> &'static str;
    fn schema(&self) -> Value;
    /// The `spec` `tests init type` writes. It must pass [`Self::schema`].
    fn scaffold(&self, project: &str) -> Value {
        json!({ "project": project })
    }
    /// The `tests.groups` in `pcbcraft.yaml` a new file of this type joins.
    fn groups(&self) -> &'static [&'static str] {
        &["quick"]
    }
    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>>;
}

pub fn project_schema() -> Value {
    spec_schema(
        json!({
            "project": { "type": "string", "minLength": 1 }
        }),
        &["project"],
    )
}

pub fn spec_schema(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": required,
        "properties": properties
    })
}

/// Wrap lines whose work is already finished.
pub fn ready_jobs(file_name: &str, lines: Vec<Line>) -> Vec<Job> {
    let expand = !(lines.len() == 1 && !lines[0].subtest);
    lines
        .into_iter()
        .map(|mut line| {
            if line.name.is_empty() {
                line.name = file_name.to_string();
            }
            line.subtest = expand && line.subtest;
            let label = line.name.clone();
            let subtest = line.subtest;
            Job {
                label,
                subtest,
                run: Box::new(move |_| Ok(line)),
            }
        })
        .collect()
}

pub fn validators() -> &'static [&'static dyn ValidatorInterface] {
    use super::attributes::Attributes;
    use super::availability::PartAvailability;
    use super::drc::DrcValidator;
    use super::electrical::{
        CatalogValue, Divider, ParallelPassives, ResistorPower, SeriesPassives, TimeConstant,
        VoltageRating,
    };
    use super::emc::EMCValidator;
    use super::enumeration::Enumeration;
    use super::erc::ErcValidator;
    use super::jlcpcb_dfm::JLCPCBDFM;
    use super::net_names::NetNames;
    use super::routing_angles::RoutingAngles;
    static ALL: &[&dyn ValidatorInterface] = &[
        &ErcValidator,
        &DrcValidator,
        &JLCPCBDFM,
        &RoutingAngles,
        &Attributes,
        &Enumeration,
        &NetNames,
        &PartAvailability,
        &CatalogValue,
        &ResistorPower,
        &VoltageRating,
        &Divider,
        &TimeConstant,
        &ParallelPassives,
        &SeriesPassives,
        &EMCValidator,
    ];
    ALL
}

pub fn find(type_name: &str) -> Option<&'static dyn ValidatorInterface> {
    validators()
        .iter()
        .copied()
        .find(|validator| validator.type_name() == type_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_kept_when_warnings_fill_the_cap() {
        let mut findings: Vec<(TestStatus, String)> = (0..5)
            .map(|index| (TestStatus::Warning, format!("via {index} far from ground")))
            .collect();
        findings.push((TestStatus::Failed, "clock via far from ground".into()));
        let line = Line::from_findings("return-path", findings, 3);
        assert_eq!(line.status, TestStatus::Failed);
        assert_eq!(line.details[0], "clock via far from ground");
        assert_eq!(line.details[1], "warning: via 0 far from ground");
        assert_eq!(line.details.last().unwrap(), "3 more");
    }
}
