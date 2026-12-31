//! "What did I just break?": the findings of a run compared with those saved
//! from an earlier one. A board under way has hundreds of known findings, and
//! the one an edit added drowns in them.

use std::collections::BTreeMap;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use super::scheduler::stable_label;
use super::skip::former;
use super::validator::{worse, Line, WARNING_MARK};
use crate::ports::{Finding, TestStatus};

const VERSION: u32 = 1;

/// What a finding is remembered by. The mark of a warning on a failed line is
/// not a part of it: the same finding has none once the failures are repaired.
fn remembered(text: &str) -> &str {
    text.strip_prefix(WARNING_MARK).unwrap_or(text)
}

/// What a test that fails without a detail is remembered by.
pub(super) const BARE: &str = "(no detail)";

/// Saved findings by test, such as `JLCPCBDFM.body-spacing`. A finding is its
/// text, so one that moved or changed its value counts as new.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Baseline {
    version: u32,
    findings: BTreeMap<String, Vec<String>>,
}

/// How a run compares with its baseline.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct BaselineCounts {
    pub new: usize,
    pub known: usize,
    /// In the baseline, and not found any more.
    pub gone: usize,
}

impl Default for Baseline {
    fn default() -> Self {
        Self {
            version: VERSION,
            findings: BTreeMap::new(),
        }
    }
}

impl Baseline {
    pub fn parse(text: &str) -> Result<Self> {
        let baseline: Self = serde_json::from_str(text).context("not a baseline file")?;
        if baseline.version != VERSION {
            bail!(
                "baseline version {} is not {VERSION}; save it again",
                baseline.version
            );
        }
        Ok(baseline)
    }

    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)? + "\n")
    }
}

/// Collects the findings of one run, and keeps back those already known.
#[derive(Debug, Default)]
pub struct Comparison {
    /// `None` only collects, to save a first baseline.
    left: Option<BTreeMap<String, Vec<String>>>,
    found: BTreeMap<String, Vec<String>>,
    types: Vec<String>,
    /// Tests and whole types of which something had no result. Nobody knows
    /// whether what was saved of them is gone.
    unsure: Vec<String>,
    counts: BaselineCounts,
}

impl Comparison {
    pub fn new(known: Option<&Baseline>) -> Self {
        let left = known.map(|baseline| {
            let mut left = baseline.findings.clone();
            for (name, findings) in &mut left {
                for text in findings {
                    *text = if name == "EMCValidator.converter-loop" {
                        without_converter_estimate(remembered(text))
                    } else {
                        remembered(text).to_string()
                    };
                }
            }
            left
        });
        Self {
            left,
            ..Self::default()
        }
    }

    /// Remember the findings of `line`, and with a baseline drop the known
    /// ones from it. The line then has the status of what is new.
    pub(super) fn apply(&mut self, group: &str, line: &mut Line) {
        if !self.types.iter().any(|name| name == group) {
            self.types.push(group.to_string());
        }
        if matches!(line.status, TestStatus::Passed | TestStatus::Skipped) {
            return;
        }
        if line.details.is_empty() {
            line.details.push(BARE.into());
        }
        let key = format!("{group}.{}", stable_label(&line.name, line.subtest));
        let has_result = |finding: &&Finding| finding.no_result.is_none();
        if !line.details.iter().all(|finding| has_result(&finding)) {
            // A whole file stands for all the lines that it would have.
            let whole = if line.subtest { &key } else { group };
            self.unsure.push(whole.to_string());
        }
        let details = line.details.iter().filter(has_result);
        let details: Vec<String> = details
            .map(|finding| remembered(&finding.text).to_string())
            .collect();
        if !details.is_empty() {
            self.found.entry(key.clone()).or_default().extend(details);
        }
        let Some(left) = &mut self.left else {
            return;
        };
        // An older baseline can have them under the name the line had then.
        let former = former(&key).map(str::to_string);
        let keys = [Some(key), former];
        let before = line.details.len();
        let own = line.status;
        line.details.retain(|finding| {
            if finding.no_result.is_some() {
                return true;
            }
            let text = remembered(&finding.text);
            let is_known = keys.iter().flatten().any(|key| {
                let Some(known) = left.get_mut(key) else {
                    return false;
                };
                let at = known.iter().position(|have| have == text);
                at.map(|at| known.swap_remove(at)).is_some()
            });
            !is_known
        });
        self.counts.known += before - line.details.len();
        self.counts.new += line.details.iter().filter(has_result).count();
        line.status = line
            .details
            .iter()
            .map(|finding| finding.status.unwrap_or(own))
            .fold(TestStatus::Passed, worse);
        if line.details.is_empty() {
            line.notes.clear();
        }
    }

    /// Whether this run says all about the findings of a test.
    fn is_settled(&self, key: &str) -> bool {
        let is_in = |names: &[String]| {
            names.iter().any(|name| {
                let rest = key.strip_prefix(name.as_str());
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
            })
        };
        is_in(&self.types) && !is_in(&self.unsure)
    }

    /// `None` when there was no baseline to compare with. Only tests that ran
    /// and had a result can have findings that are gone.
    pub fn counts(&self) -> Option<BaselineCounts> {
        let left = self.left.as_ref()?;
        let gone = left
            .iter()
            .filter(|(key, _)| self.is_settled(key))
            .map(|(_, details)| details.len())
            .sum();
        Some(BaselineCounts {
            gone,
            ..self.counts
        })
    }

    /// The baseline to save: everything this run found, and what `previous`
    /// holds for tests that did not run or had no result.
    pub fn into_baseline(self, previous: Option<Baseline>) -> Baseline {
        let mut findings = previous.unwrap_or_default().findings;
        findings.retain(|key, _| !self.is_settled(key));
        for (key, mut details) in self.found {
            let before = findings.remove(&key).into_iter().flatten();
            let kept: Vec<String> = before.filter(|text| !details.contains(text)).collect();
            details.extend(kept);
            details.sort();
            findings.insert(key, details);
        }
        Baseline {
            findings,
            ..Baseline::default()
        }
    }
}

/// Older converter-loop findings put an estimate immediately after the distance.
fn without_converter_estimate(text: &str) -> String {
    if let Some((before, after)) = text.split_once(" mm and about ") {
        if let Some((nh, rest)) = after.split_once(" nH from ") {
            if nh.parse::<f64>().is_ok() {
                return format!("{before} mm from {rest}");
            }
        }
    }
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::ProgramMissing;
    use serde_json::json;

    fn line(name: &str, findings: &[(TestStatus, &str)]) -> Line {
        Line::from_findings(
            name,
            findings
                .iter()
                .map(|(status, text)| Finding::new(*status, *text))
                .collect(),
            1,
        )
    }

    use TestStatus::{Failed, Passed, Warning};

    fn saved(lines: &mut [Line]) -> Baseline {
        let mut run = Comparison::new(None);
        for line in lines {
            run.apply("DFM", line);
        }
        assert_eq!(run.counts(), None);
        run.into_baseline(None)
    }

    #[test]
    fn only_what_is_new_is_left_and_sets_the_status() {
        let known = saved(&mut [line("gap", &[(Failed, "a"), (Failed, "b"), (Failed, "b")])]);
        let known = Baseline::parse(&known.to_json().unwrap()).unwrap();

        let mut run = Comparison::new(Some(&known));
        let mut same = line("gap", &[(Failed, "a"), (Failed, "b"), (Failed, "b")]);
        run.apply("DFM", &mut same);
        assert_eq!((same.status, same.printed()), (Passed, vec![]));
        assert_eq!(
            run.counts().unwrap(),
            BaselineCounts {
                new: 0,
                known: 3,
                gone: 0
            }
        );

        // One finding went away, one came, and a third copy of a known one is new.
        let mut run = Comparison::new(Some(&known));
        let mut next = line(
            "gap",
            &[(Failed, "b"), (Failed, "b"), (Failed, "b"), (Failed, "c")],
        );
        run.apply("DFM", &mut next);
        assert_eq!(next.status, Failed);
        assert_eq!(next.texts(), ["b", "c"]);
        assert_eq!(
            run.counts().unwrap(),
            BaselineCounts {
                new: 2,
                known: 2,
                gone: 1
            }
        );
    }

    #[test]
    fn a_new_warning_beside_known_failures_only_warns() {
        let known = saved(&mut [line("gap", &[(Failed, "a")])]);
        let mut run = Comparison::new(Some(&known));
        let mut next = line("gap", &[(Failed, "a"), (Warning, "w")]);
        run.apply("DFM", &mut next);
        assert_eq!(next.status, Warning);
    }

    #[test]
    fn a_known_warning_stays_known_when_the_failures_beside_it_are_repaired() {
        let known = saved(&mut [line("gap", &[(Failed, "a"), (Warning, "w")])]);
        assert_eq!(known.findings["DFM.gap"], ["a", "w"]);
        // An older file has the mark that is printed on a failed line.
        let older = r#"{"version": 1, "findings": {"DFM.gap": ["a", "warning: w"]}}"#;
        for known in [known, Baseline::parse(older).unwrap()] {
            for now in [vec![(Warning, "w")], vec![(Failed, "a"), (Warning, "w")]] {
                let mut run = Comparison::new(Some(&known));
                let mut next = line("gap", &now);
                run.apply("DFM", &mut next);
                assert_eq!((next.status, run.counts().unwrap().new), (Passed, 0));
            }
        }
    }

    #[test]
    fn older_converter_loop_estimates_do_not_make_a_known_warning_new() {
        let older = json!({"version": 1, "findings": {
            "EMCValidator.converter-loop": ["U1: 9.0 mm and about 4.1 nH from VIN, more than 6 mm"]
        }});
        let older = Baseline::parse(&older.to_string()).unwrap();
        let mut run = Comparison::new(Some(&older));
        let mut current = line(
            "converter-loop",
            &[(Warning, "U1: 9.0 mm from VIN, more than 6 mm")],
        );
        run.apply("EMCValidator", &mut current);
        assert_eq!(current.status, Passed);
        assert_eq!(
            run.counts(),
            Some(BaselineCounts {
                new: 0,
                known: 1,
                gone: 0
            })
        );
    }

    #[test]
    fn a_test_that_no_longer_reports_counts_as_gone_and_other_types_are_kept() {
        let known = saved(&mut [line("N1", &[(Failed, "a")]), line("N2", &[(Failed, "b")])]);
        let mut run = Comparison::new(Some(&known));
        run.apply("DFM", &mut line("N1", &[(Failed, "a")]));
        assert_eq!(run.counts().unwrap().gone, 1);
        assert_eq!(run.into_baseline(Some(known.clone())).findings.len(), 1);

        let mut other = Comparison::new(Some(&known));
        other.apply("EMC", &mut line("x", &[(Failed, "z")]));
        assert_eq!(other.counts().unwrap().gone, 0);
        assert_eq!(other.into_baseline(Some(known)).findings.len(), 3);
    }

    fn without_a_program(name: &str, subtest: bool, status: TestStatus) -> Line {
        let missing = ProgramMissing {
            name: "ngspice",
            what: "there is no program ngspice".into(),
            hint: "install it".into(),
        };
        let own = Finding::new(status, missing.to_string()).no_result(&missing);
        Line {
            subtest,
            ..Line::from_findings(name, vec![own], 1)
        }
    }

    #[test]
    fn a_test_without_a_result_is_neither_saved_nor_known() {
        let empty = saved(&mut [without_a_program("hold", false, Failed)]);
        assert_eq!(empty, Baseline::default());
        // An older version saved the reason as if it were a finding.
        let text = "there is no program ngspice; install it";
        let older = json!({"version": 1, "findings": {"DFM.hold": [text], "DFM.peak": ["a"]}});
        let older = Baseline::parse(&older.to_string()).unwrap();
        let mut run = Comparison::new(Some(&older));
        let mut own = without_a_program("hold", false, Failed);
        run.apply("DFM", &mut own);
        assert_eq!((own.status, own.details.len()), (Failed, 1));
        assert_eq!(run.counts(), Some(BaselineCounts::default()));
        // What the file would have found stays saved.
        assert_eq!(run.into_baseline(Some(older.clone())), older);
    }

    #[test]
    fn one_line_without_a_result_leaves_the_others_as_they_are() {
        let known = saved(&mut [
            line("pair", &[(Warning, "160 ohms")]),
            line("gap", &[(Failed, "a")]),
        ]);
        let mut run = Comparison::new(Some(&known));
        let mut own = without_a_program("pair", true, Warning);
        own.details.push(Finding::new(Warning, "no stackup"));
        run.apply("DFM", &mut own);
        assert_eq!(own.status, Warning);
        assert_eq!((own.details.len(), run.counts().unwrap().gone), (2, 1));
        assert_eq!(run.counts().unwrap().new, 1);
        let next = run.into_baseline(Some(known));
        assert_eq!(next.findings.len(), 1, "{next:?}");
        assert_eq!(next.findings["DFM.pair"], ["160 ohms", "no stackup"]);
    }

    #[test]
    fn a_measured_value_in_the_name_does_not_make_the_test_another_one() {
        let known = saved(&mut [line("R1 62 mW", &[(Failed, "too hot")])]);
        let mut run = Comparison::new(Some(&known));
        let mut next = line("R1 63 mW", &[(Failed, "too hot")]);
        run.apply("DFM", &mut next);
        assert_eq!(next.status, Passed);
    }

    #[test]
    fn findings_of_a_line_that_was_split_off_stay_known() {
        let older = r#"{"version": 1, "findings": {"JLCPCBDFM.same-net-spacing": ["a", "v"]}}"#;
        let older = Baseline::parse(older).unwrap();
        let mut run = Comparison::new(Some(&older));
        run.apply("JLCPCBDFM", &mut line("same-net-spacing", &[(Failed, "a")]));
        let mut vias = line("same-net-via-spacing", &[(Warning, "v"), (Warning, "w")]);
        run.apply("JLCPCBDFM", &mut vias);
        assert_eq!(vias.texts(), ["w"]);
        let counts = run.counts().unwrap();
        assert_eq!((counts.new, counts.known, counts.gone), (1, 2, 0));
    }

    #[test]
    fn a_file_of_another_shape_is_refused() {
        assert!(Baseline::parse("[]").is_err());
        assert!(Baseline::parse(r#"{"version": 2, "findings": {}}"#).is_err());
    }
}
