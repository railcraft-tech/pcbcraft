//! A limit when the values of a circuit are only known from one to another. It
//! holds when it holds in every case, and is missed when it is missed in every
//! case. In between nobody knows, and the test says so.

use anyhow::Result;
use pcbcraft_domain::circuit::{Beyond, Transient};

use super::validator::{severity_rank, Line};
use crate::circuit::spec::Corner;
use crate::circuit::Circuit;
use crate::ports::{Finding, Limit, NoResult, TestStatus};

/// What is taken for true in one calculation.
#[derive(Debug, Clone, Default)]
pub(super) struct Case {
    /// The ends of the ranges that somebody gave, such as `leads 2nH`. Empty when
    /// there are none.
    corner: String,
    /// How clamps go on that carry more than their datasheet speaks of.
    beyond: Option<(String, Beyond)>,
}

impl Case {
    pub fn corner(name: &str) -> Self {
        Self {
            corner: name.into(),
            beyond: None,
        }
    }

    pub fn name(&self) -> &str {
        &self.corner
    }

    /// It is there only to see whether the answer depends on it.
    fn is_trial(&self) -> bool {
        matches!(&self.beyond, Some((_, own)) if *own != Beyond::Straight)
    }

    fn told(&self) -> String {
        let beyond = self.beyond.as_ref().map(|(clamps, beyond)| {
            let how = match beyond {
                Beyond::Straight => "on a straight line",
                Beyond::Flat => "flat",
                Beyond::Steep => "twice as steep",
            };
            format!("{clamps} {how} beyond the datasheet")
        });
        let corner = (!self.corner.is_empty()).then(|| self.corner.clone());
        let told: Vec<String> = corner.into_iter().chain(beyond).collect();
        told.join(", ")
    }
}

/// A limit that was judged in every case.
pub(super) struct Judged {
    pub line: Line,
    /// The case that the line speaks of.
    pub shown: usize,
}

/// The circuit over time in each corner. Where a clamp carries more than its
/// datasheet speaks of, its voltage is once more taken as flat from there on, and
/// once as rising twice as steeply.
pub(super) fn over_time(
    corners: &[Corner],
    ask: impl Fn(&Circuit) -> Result<Transient>,
) -> Result<Vec<(Case, Transient)>> {
    let mut cases = Vec::new();
    for Corner { name, circuit } in corners {
        let result = ask(circuit)?;
        let clamps = result.beyond_the_datasheet().into_iter();
        let clamps: Vec<&str> = clamps.map(|(name, ..)| name).collect();
        let clamps = clamps.join(", ");
        let case = |beyond| Case {
            corner: name.clone(),
            beyond: (!clamps.is_empty()).then(|| (clamps.clone(), beyond)),
        };
        cases.push((case(Beyond::Straight), result));
        if clamps.is_empty() {
            continue;
        }
        for beyond in [Beyond::Flat, Beyond::Steep] {
            cases.push((case(beyond), ask(&circuit.with_clamps(beyond))?));
        }
    }
    Ok(cases)
}

/// What the lines of one limit say together, one line for each case.
pub(super) fn judge(mut lines: Vec<(&Case, Line)>) -> Judged {
    let worst = |is_asked: &dyn Fn(&(&Case, Line)) -> bool| {
        let own = lines.iter().enumerate().filter(|(_, own)| is_asked(own));
        let rank = |line: &Line| (severity_rank(line.status), room(line));
        own.min_by(|(_, (_, one)), (_, (_, other))| {
            let ((one, near), (other, far)) = (rank(one), rank(other));
            one.cmp(&other).then(near.total_cmp(&far))
        })
        .map(|(index, _)| index)
    };
    let is_missed = |own: &(&Case, Line)| own.1.status == TestStatus::Failed;
    let missed = lines.iter().filter(|own| is_missed(own)).count();
    let shown = worst(&|(case, _)| !case.is_trial()).unwrap_or_default();
    if missed == 0 || missed == lines.len() {
        let ranges = lines.iter().filter(|(case, _)| !case.is_trial()).count();
        let (case, mut line) = lines.swap_remove(shown);
        if ranges > 1 {
            let corner = case.name();
            line.notes
                .push(format!("the worst of {ranges} cases, with {corner}"));
        }
        if let Some((clamps, _)) = &case.beyond {
            line.notes.push(format!(
                "no other answer with {clamps} flat beyond the datasheet, or twice as steep, which is a guess of pcbcraft"
            ));
        }
        return Judged { line, shown };
    }
    let shown = worst(&is_missed).unwrap_or_default();
    let holds = lines.iter().enumerate().filter(|(_, own)| !is_missed(own));
    let best = holds.max_by(|(_, (_, one)), (_, (_, other))| room(one).total_cmp(&room(other)));
    let best = best.map_or(String::new(), |(_, (case, _))| case.told());
    // When the ranges alone leave it open, no better datasheet of a clamp helps.
    let mut asked = lines.iter().filter(|(case, _)| !case.is_trial());
    let first = asked.next().map(is_missed);
    let advice = match asked.any(|own| Some(is_missed(own)) != first) {
        true => "So the values that are given as a range decide: find them out, or change the circuit",
        false => "So the datasheet decides: take clamp and clamp_at from a point at a larger current on its curve. Twice as steep is a guess of pcbcraft",
    };
    let (case, line) = &lines[shown];
    let with = case.told();
    let missed = line.details.iter();
    let missed = missed.filter(|own| own.status == Some(TestStatus::Failed));
    let open = missed.map(|own| {
        let text = format!(
            "nobody knows: {} with {with}, but not with {best}. {advice}",
            own.text
        );
        Finding::new(TestStatus::Failed, text).no_result(NoResult::NoData)
    });
    let open: Vec<Finding> = open.collect();
    let count = open.len();
    let line = Line {
        notes: line.notes.clone(),
        charts: line.charts.clone(),
        ..Line::from_findings(&line.name, open, count)
    };
    Judged { line, shown }
}

/// How far the values of a line are from their limits, as a share of the limit.
/// Below 0 when one is beyond it.
fn room(line: &Line) -> f64 {
    let share = |room: f64, limit: f64| room / limit.abs().max(f64::MIN_POSITIVE);
    let held = line.held.iter().map(|own| match own.limit {
        Limit::Min(limit) => share(own.value - limit, limit),
        Limit::Max(limit) => share(limit - own.value, limit),
    });
    let beyond = line.details.iter().filter_map(|own| {
        let (value, limit) = own.value.zip(own.limit)?;
        Some(share(-(value - limit).abs(), limit))
    });
    held.chain(beyond).fold(f64::INFINITY, f64::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::Held;

    /// `VIN` with so many volts where 25 V are allowed.
    fn volts(value: f64) -> Line {
        let limit = 25.0;
        if value <= limit {
            let held = Held {
                what: "VIN".into(),
                value,
                limit: Limit::Max(limit),
                unit: "V",
            };
            return Line {
                held: vec![held],
                ..Line::passed("peak VIN", Vec::new())
            };
        }
        let text = format!("VIN is {value} V, above 25 V");
        let own = Finding::new(TestStatus::Failed, text).measured(value, limit, "V");
        Line::from_findings("peak VIN", vec![own], 1)
    }

    fn corners(values: &[(&str, f64)]) -> Judged {
        let cases: Vec<Case> = values.iter().map(|(name, _)| Case::corner(name)).collect();
        let lines = cases.iter().zip(values);
        judge(lines.map(|(case, (_, own))| (case, volts(*own))).collect())
    }

    /// As it goes on, flat, and twice as steep.
    fn beyond(values: [f64; 3]) -> Judged {
        let ways = [Beyond::Straight, Beyond::Flat, Beyond::Steep];
        let cases = ways.map(|own| Case {
            corner: String::new(),
            beyond: Some(("D1".into(), own)),
        });
        let lines = cases.iter().zip(values);
        judge(lines.map(|(case, own)| (case, volts(own))).collect())
    }

    #[test]
    fn a_limit_that_holds_everywhere_is_shown_where_it_is_closest() {
        let own = corners(&[("leads 0.5nH", 12.0), ("leads 2nH", 20.0)]);
        assert_eq!((own.line.status, own.shown), (TestStatus::Passed, 1));
        assert_eq!(own.line.held[0].value, 20.0);
        assert_eq!(own.line.notes, ["the worst of 2 cases, with leads 2nH"]);
        let own = corners(&[("leads 0.5nH", 30.0), ("leads 2nH", 26.0)]);
        assert_eq!((own.line.status, own.shown), (TestStatus::Failed, 0));
        assert!(own.line.no_result_is_missing());
        let own = corners(&[("", 12.0)]);
        assert!(own.line.notes.is_empty());
    }

    #[test]
    fn a_limit_that_depends_on_a_range_has_no_result() {
        let own = corners(&[
            ("leads 0.5nH", 12.0),
            ("leads 2nH", 29.0),
            ("leads 1nH", 26.0),
        ]);
        assert_eq!((own.line.status, own.shown), (TestStatus::Failed, 1));
        let finding = &own.line.details[0];
        assert_eq!(finding.no_result, Some(NoResult::NoData));
        let text = &finding.text;
        let wanted = "nobody knows: VIN is 29 V, above 25 V with leads 2nH, but not with leads 0.5nH. So the values that are given as a range decide";
        assert!(text.starts_with(wanted), "{text}");
        assert!(own.line.held.is_empty());
    }

    #[test]
    fn beyond_its_datasheet_a_clamp_is_judged_by_what_it_may_do_there() {
        let own = beyond([20.0, 15.0, 24.0]);
        assert_eq!(own.line.status, TestStatus::Passed);
        // The guess decides nothing, so its number is not shown either.
        assert_eq!((own.shown, own.line.held[0].value), (0, 20.0));
        assert!(own.line.notes[0].starts_with("no other answer with D1 flat"));
        let own = beyond([20.0, 15.0, 31.0]);
        let text = &own.line.details[0].text;
        let wanted = "with D1 twice as steep beyond the datasheet, but not with D1 flat beyond the datasheet. So the datasheet decides";
        assert!(text.contains(wanted), "{text}");
        let own = beyond([40.0, 26.0, 60.0]);
        assert_eq!((own.line.status, own.shown), (TestStatus::Failed, 0));
        assert!(own.line.no_result_is_missing());
    }

    impl Line {
        fn no_result_is_missing(&self) -> bool {
            self.details.iter().all(|own| own.no_result.is_none())
        }
    }
}
