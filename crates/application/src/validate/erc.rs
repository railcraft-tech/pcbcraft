use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::geometry::Point;
use pcbcraft_domain::validate::{Report, Severity, Violation};
use serde::Deserialize;
use serde_json::Value;

use super::scheduler::TestContext;
use super::validator::{project_schema, Job, Line, ValidatorInterface};
use crate::ports::{Fabrication, Finding, TestStatus};

pub struct ErcValidator;

#[derive(Deserialize)]
struct Spec {
    project: String,
}

impl ErcValidator {
    pub fn validate(&self, spec: &Value, fab: &dyn Fabrication) -> Result<Report> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec ERC")?;
        let path = Path::new(&spec.project);
        Ok(Report::new(fab.erc(path)?))
    }
}

impl ValidatorInterface for ErcValidator {
    fn type_name(&self) -> &'static str {
        "ERCValidator"
    }

    fn groups(&self) -> &'static [&'static str] {
        &[]
    }

    fn schema(&self) -> Value {
        project_schema()
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let _ = ctx;
        let file_name = file_name.to_string();
        let spec = spec.clone();
        Ok(vec![Job {
            label: file_name.clone(),
            subtest: false,
            run: Box::new(move |ctx| {
                let report = ErcValidator.validate(&spec, ctx.fabrication)?;
                Ok(report_line(&file_name, &report))
            }),
        }])
    }
}

/// At most this many violations are printed; the rest are counted.
const DETAIL_CAP: usize = 25;

/// One line per violation, errors first: the KiCad check name, its text, and
/// each object it names with its position, so the finding can be found on the
/// board. Exclusions are counted, not listed. When there are more than fit,
/// the checks take turns and a first line counts each of them, so hundreds of
/// findings of one check never hide another, such as unrouted connections.
pub(crate) fn report_line(file_name: &str, report: &Report) -> Line {
    let mut shown: Vec<&Violation> = report
        .violations
        .iter()
        .filter(|item| item.severity != Severity::Exclusion)
        .collect();
    shown.sort_by_key(|item| rank(item.severity));
    let excluded = report.violations.len() - shown.len();
    let mut notes = Vec::new();
    if shown.len() > DETAIL_CAP {
        let mut counts: BTreeMap<(u8, &str), usize> = BTreeMap::new();
        let mut turns: Vec<(u8, usize, &Violation)> = Vec::new();
        for item in &shown {
            let count = counts
                .entry((rank(item.severity), item.kind.as_str()))
                .or_default();
            turns.push((rank(item.severity), *count, item));
            *count += 1;
        }
        turns.sort_by_key(|(severity, turn, _)| (*severity, *turn));
        shown = turns.into_iter().map(|(_, _, item)| item).collect();
        let counted: Vec<String> = counts
            .iter()
            .map(|((severity, kind), count)| {
                let word = if *severity == 0 { "error" } else { "warning" };
                format!("{count} {word} {kind}")
            })
            .collect();
        notes.push(format!("in all: {}", counted.join(", ")));
    }
    if excluded > 0 {
        notes.push(format!("{excluded} excluded in KiCad"));
    }
    let details = shown.iter().map(|item| finding(item)).collect();
    Line {
        name: file_name.to_string(),
        subtest: false,
        status: if report.has_error() {
            TestStatus::Failed
        } else if shown.is_empty() {
            TestStatus::Passed
        } else {
            TestStatus::Warning
        },
        notes,
        details,
        cap: Some(DETAIL_CAP),
        assertions: 1 + report.violations.len(),
        ..Line::default()
    }
}

fn rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Exclusion => 2,
    }
}

/// A violation as a finding, at the first object that has a place.
fn finding(item: &Violation) -> Finding {
    let status = match item.severity {
        Severity::Error => TestStatus::Failed,
        _ => TestStatus::Warning,
    };
    let found = Finding::new(status, violation_text(item));
    let mut places = item.items.iter();
    match places.find_map(|object| Some(Point::new(object.x_mm?, object.y_mm?))) {
        Some(at) => found.at(at),
        None => found,
    }
}

fn violation_text(item: &Violation) -> String {
    let severity = match item.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Exclusion => "exclusion",
    };
    let mut text = if item.kind.is_empty() {
        format!("{severity}: {}", item.description)
    } else {
        format!("{severity} {}: {}", item.kind, item.description)
    };
    for object in &item.items {
        text.push_str("\n    ");
        text.push_str(&object.description);
        if let (Some(x), Some(y)) = (object.x_mm, object.y_mm) {
            text.push_str(&format!(" at {x:.2},{y:.2}"));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::validate::ViolationItem;

    fn violation(severity: Severity, kind: &str) -> Violation {
        Violation {
            check: "drc".into(),
            severity,
            kind: kind.into(),
            description: "Missing connection between items".into(),
            items: vec![ViolationItem {
                description: "Pad 1 of R1 on F.Cu".into(),
                uuid: None,
                x_mm: Some(10.0),
                y_mm: Some(20.5),
            }],
        }
    }

    #[test]
    fn many_findings_of_one_check_do_not_hide_another() {
        let mut violations = vec![violation(Severity::Error, "items_not_allowed"); 40];
        violations.push(violation(Severity::Error, "unconnected_items"));
        let line = report_line("drc", &Report::new(violations));
        assert_eq!(
            line.notes[0],
            "in all: 40 error items_not_allowed, 1 error unconnected_items"
        );
        assert!(line.details[1].text.starts_with("error unconnected_items"));
        assert_eq!(line.printed().last().unwrap(), "16 more");
        assert_eq!(line.details.len(), 41);
    }

    #[test]
    fn errors_come_first_with_the_objects_and_their_positions() {
        let report = Report::new(vec![
            violation(Severity::Warning, "silk_overlap"),
            violation(Severity::Exclusion, "courtyards_overlap"),
            violation(Severity::Error, "unconnected_items"),
        ]);
        let line = report_line("drc", &report);
        assert_eq!(line.status, TestStatus::Failed);
        assert_eq!(
            line.texts()[0],
            "error unconnected_items: Missing connection between items\n    Pad 1 of R1 on F.Cu at 10.00,20.50"
        );
        assert_eq!(line.details[0].at, Some([10.0, 20.5]));
        assert!(line.details[1].text.starts_with("warning silk_overlap"));
        assert_eq!(line.notes, ["1 excluded in KiCad"]);
    }
}
