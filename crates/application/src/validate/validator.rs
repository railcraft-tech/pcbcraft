//! One implementation per test type.

use anyhow::Result;
use jsonschema::{Draft, Validator as JsonValidator};
use pcbcraft_domain::chart::Chart;
use serde_json::{json, Map, Value};

use crate::ports::{Finding, Held, TestStatus};

use super::scheduler::TestContext;

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub name: String,
    pub subtest: bool,
    pub status: TestStatus,
    /// Printed above the findings, such as the limit they are measured against.
    pub notes: Vec<String>,
    /// Every finding, worst first. Printing keeps the first `cap`; a baseline
    /// compares them all and the data of a run lists them all, so nothing is
    /// left out here.
    pub details: Vec<Finding>,
    /// What is inside its limits. The data of a run has it, and nothing prints it.
    pub held: Vec<Held>,
    /// The curves that were judged, with their limits. Only a record draws them.
    pub charts: Vec<Chart>,
    /// Findings printed; the rest are counted. `None` prints all of them.
    pub cap: Option<usize>,
    /// Print which findings of a failed line only warn.
    pub marks_warnings: bool,
    pub assertions: usize,
}

impl Default for Line {
    fn default() -> Self {
        Self {
            name: String::new(),
            subtest: true,
            status: TestStatus::Passed,
            notes: Vec::new(),
            details: Vec::new(),
            held: Vec::new(),
            charts: Vec::new(),
            cap: None,
            marks_warnings: false,
            assertions: 1,
        }
    }
}

/// Stands before a warning on a line that fails.
pub(super) const WARNING_MARK: &str = "warning: ";

/// The more severe of two statuses: Failed beats Warning beats Passed.
/// Skipped and off only survive when both sides are.
pub fn worse(left: TestStatus, right: TestStatus) -> TestStatus {
    match (left, right) {
        (TestStatus::Failed, _) | (_, TestStatus::Failed) => TestStatus::Failed,
        (TestStatus::Warning, _) | (_, TestStatus::Warning) => TestStatus::Warning,
        (TestStatus::Skipped, TestStatus::Skipped) => TestStatus::Skipped,
        (TestStatus::Off, TestStatus::Off) => TestStatus::Off,
        _ => TestStatus::Passed,
    }
}

impl Line {
    /// What is printed: the notes, the findings up to the cap, and a count of the rest.
    pub fn printed(&self) -> Vec<String> {
        let mut lines = self.notes.clone();
        let cap = self.cap.unwrap_or(usize::MAX);
        let marks = self.marks_warnings && self.status == TestStatus::Failed;
        lines.extend(self.details.iter().take(cap).map(|finding| {
            if marks && finding.status == Some(TestStatus::Warning) {
                format!("{WARNING_MARK}{}", finding.told())
            } else {
                finding.told()
            }
        }));
        if self.details.len() > cap {
            lines.push(format!("{} more", self.details.len() - cap));
        }
        lines
    }

    /// A passing subtest with optional detail lines.
    pub fn passed(name: &str, details: Vec<String>) -> Self {
        Self {
            name: name.into(),
            subtest: true,
            status: TestStatus::Passed,
            details: details.into_iter().map(Finding::from).collect(),
            assertions: 1,
            ..Line::default()
        }
    }

    /// A subtest built from its findings: the status is the worst one, and at
    /// most `cap` of them are printed, failures first, followed by "N more"
    /// when some were left out. When the line fails, the printed warnings say
    /// so, so a reader can tell which lines failed it.
    pub fn from_findings(name: &str, mut findings: Vec<Finding>, cap: usize) -> Self {
        let rank = |finding: &Finding| finding.status.unwrap_or(TestStatus::Passed);
        let status = findings
            .iter()
            .fold(TestStatus::Passed, |acc, finding| worse(acc, rank(finding)));
        findings.sort_by_key(|finding| severity_rank(rank(finding)));
        Self {
            name: name.into(),
            subtest: true,
            status,
            assertions: 1 + findings.len(),
            details: findings,
            cap: Some(cap),
            marks_warnings: true,
            ..Line::default()
        }
    }

    #[cfg(test)]
    pub fn texts(&self) -> Vec<&str> {
        self.details
            .iter()
            .map(|finding| finding.text.as_str())
            .collect()
    }
}

pub(super) fn severity_rank(status: TestStatus) -> u8 {
    match status {
        TestStatus::Failed => 0,
        TestStatus::Warning => 1,
        TestStatus::Passed => 2,
        TestStatus::Skipped | TestStatus::Off => 3,
    }
}

/// The first texts, and how many more there are.
pub(super) fn some(texts: &[String], count: usize) -> String {
    let more = texts.len().saturating_sub(count);
    let texts = texts[..texts.len() - more].join(", ");
    if more == 0 {
        texts
    } else {
        format!("{texts} and {more} more")
    }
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
    /// Whether a variant can make a difference. The spec can name one then under
    /// `variant`, and the test gets the parts as they are in it.
    fn knows_variants(&self) -> bool {
        false
    }
    /// What the spec names and the design does not have, one text each. It is a
    /// mistake in the file, like one against the schema, and not of the design:
    /// the run stops before any test. A design that cannot be read is left to
    /// [`Self::run`], which says why.
    fn unknown_names(&self, _spec: &Value, _ctx: &TestContext<'_>) -> Vec<String> {
        Vec::new()
    }
    /// The program besides KiCad that it cannot do without, by the name in
    /// [`crate::ports::ProgramMissing`].
    fn program(&self) -> Option<&'static str> {
        None
    }
    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>>;

    /// Lets validators with fixed subtest names avoid work the scheduler will skip.
    fn run_skipping(
        &self,
        file_name: &str,
        spec: &Value,
        ctx: &TestContext<'_>,
        _skip: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<Job>> {
        self.run(file_name, spec, ctx)
    }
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

/// The schema as a run checks it. The tests of a type ask the same, because each
/// draft leaves out in silence the words that it does not know.
pub(crate) fn compiled(schema: &Value) -> Result<JsonValidator> {
    let mut options = JsonValidator::options();
    Ok(options.with_draft(Draft::Draft202012).build(schema)?)
}

/// The schema of `checks` in a spec: settings for single checks, by their name.
pub(super) fn checks_schema(names: &[&str], settings: impl Fn(&str) -> Value) -> Value {
    let checks = names.iter();
    let checks: Map<String, Value> = checks
        .map(|name| (name.to_string(), settings(name)))
        .collect();
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": checks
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
    use super::board_stack::BoardStack;
    use super::cpl_rotation::CplRotation;
    use super::drc::DrcValidator;
    use super::electrical::{
        CatalogValue, Divider, ParallelPassives, ResistorPower, SeriesPassives, TimeConstant,
        VoltageRating,
    };
    use super::emc::EMCValidator;
    use super::enumeration::Enumeration;
    use super::erc::ErcValidator;
    use super::footprint_sync::FootprintSync;
    use super::frequency_response::FrequencyResponse;
    use super::jlcpcb_dfm::JLCPCBDFM;
    use super::logic::Logic;
    use super::metal_clearance::MetalClearance;
    use super::models::Models3D;
    use super::net_names::NetNames;
    use super::pad_mask::PadMask;
    use super::port_immunity::PortImmunity;
    use super::radio_integration::RadioIntegration;
    use super::routing_angles::RoutingAngles;
    use super::simulation::Simulation;
    use super::spectrum_limits::SpectrumLimits;
    use super::thermal_vias::ThermalVias;
    static ALL: &[&dyn ValidatorInterface] = &[
        &ErcValidator,
        &DrcValidator,
        &JLCPCBDFM,
        &FootprintSync,
        &PadMask,
        &Models3D,
        &ThermalVias,
        &MetalClearance,
        &BoardStack,
        &RoutingAngles,
        &Attributes,
        &Enumeration,
        &NetNames,
        &PartAvailability,
        &CplRotation,
        &CatalogValue,
        &ResistorPower,
        &VoltageRating,
        &Divider,
        &TimeConstant,
        &ParallelPassives,
        &SeriesPassives,
        &Simulation,
        &FrequencyResponse,
        &PortImmunity,
        &SpectrumLimits,
        &Logic,
        &EMCValidator,
        &RadioIntegration,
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
        let mut findings: Vec<Finding> = (0..5)
            .map(|index| Finding::new(TestStatus::Warning, format!("via {index} far from ground")))
            .collect();
        findings.push(Finding::new(
            TestStatus::Failed,
            "clock via far from ground",
        ));
        let line = Line::from_findings("return-path", findings, 3);
        assert_eq!(line.status, TestStatus::Failed);
        let printed = line.printed();
        assert_eq!(printed[0], "clock via far from ground");
        assert_eq!(printed[1], "warning: via 0 far from ground");
        assert_eq!(printed.last().unwrap(), "3 more");
        assert_eq!(line.details.len(), 6);
        assert_eq!(line.details[1].status, Some(TestStatus::Warning));
        assert_eq!(line.details[1].text, "via 0 far from ground");
    }
}
