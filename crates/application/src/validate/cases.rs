//! A limit when the values of a circuit are only known from one to another. It
//! holds when it holds in every case, and is missed when it is missed in every
//! case. In between nobody knows, and the test says so. The lowest and the highest
//! value of a signal have a limit each, and can have their worst in different cases.

use anyhow::Result;
use pcbcraft_domain::circuit::{Beyond, Transient};

use super::limits::Bound;
use super::validator::{severity_rank, Line};
use crate::circuit::spec::Corner;
use crate::circuit::Circuit;
use crate::ports::{Finding, Held, Limit, NoResult, TestStatus};

/// Of so many clamps every mixture is calculated, and there are twice as many with
/// each one more.
const MOST_CLAMPS: usize = 4;

/// What is taken for true in one calculation.
#[derive(Debug, Clone, Default)]
pub(super) struct Case {
    /// The ends of the ranges that somebody gave, such as `leads 2nH`. Empty when
    /// there are none.
    corner: String,
    /// How clamps go on that carry more than their datasheet speaks of. They share a
    /// current by that, so each has a way of its own.
    beyond: Vec<(String, Beyond)>,
}

impl Case {
    pub fn corner(name: &str) -> Self {
        Self {
            corner: name.into(),
            beyond: Vec::new(),
        }
    }

    pub fn name(&self) -> &str {
        &self.corner
    }

    /// It is there only to see whether the answer depends on it.
    fn is_trial(&self) -> bool {
        self.beyond.iter().any(|(_, own)| *own != Beyond::Straight)
    }

    fn clamps(&self) -> String {
        let names: Vec<&str> = self.beyond.iter().map(|(name, _)| &**name).collect();
        names.join(", ")
    }

    fn told(&self) -> String {
        let ways = [
            (Beyond::Straight, "on a straight line"),
            (Beyond::Flat, "flat"),
            (Beyond::Steep, "twice as steep"),
        ];
        let ways = ways.into_iter().filter_map(|(way, how)| {
            let own = self.beyond.iter().filter(|(_, own)| *own == way);
            let names: Vec<&str> = own.map(|(name, _)| &**name).collect();
            (!names.is_empty()).then(|| format!("{} {how}", names.join(", ")))
        });
        let ways: Vec<String> = ways.collect();
        let beyond =
            (!ways.is_empty()).then(|| format!("{} beyond the datasheet", ways.join(" and ")));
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
/// once as rising twice as steeply. Several of them do so in every mixture: two
/// clamps on one net that go on alike would share a current as no two real ones do.
pub(super) fn over_time(
    corners: &[Corner],
    ask: impl Fn(&Circuit) -> Result<Transient>,
) -> Result<Vec<(Case, Transient)>> {
    let mut cases = Vec::new();
    for Corner { name, circuit } in corners {
        let result = ask(circuit)?;
        let mut clamps = Vec::new();
        note_clamps(&mut clamps, &result);
        let mut trials: Vec<(Vec<(String, Beyond)>, Transient)> = Vec::new();
        // One that gives way more easily takes more, and can get there by that.
        let mut count = 0;
        while count < clamps.len() {
            count = clamps.len();
            for ways in mixtures(&clamps) {
                if trials.iter().any(|(own, _)| *own == ways) {
                    continue;
                }
                let result = ask(&circuit.with_clamps(&ways))?;
                note_clamps(&mut clamps, &result);
                trials.push((ways, result));
            }
        }
        let case = |beyond| Case {
            corner: name.clone(),
            beyond,
        };
        let straight = clamps.iter().map(|own| (own.clone(), Beyond::Straight));
        cases.push((case(straight.collect()), result));
        let trials = trials.into_iter();
        cases.extend(trials.map(|(ways, result)| (case(ways), result)));
    }
    Ok(cases)
}

fn note_clamps(clamps: &mut Vec<String>, result: &Transient) {
    for (name, ..) in result.beyond_the_datasheet() {
        if !clamps.iter().any(|own| own == name) {
            clamps.push(name.into());
        }
    }
}

/// Every mixture of flat and steep, with both where all go on alike first. Of more
/// than [`MOST_CLAMPS`] only these two.
fn mixtures(clamps: &[String]) -> Vec<Vec<(String, Beyond)>> {
    let of = |is_steep: &dyn Fn(usize) -> bool| -> Vec<(String, Beyond)> {
        let own = clamps.iter().enumerate();
        let own = own.map(|(index, name)| match is_steep(index) {
            true => (name.clone(), Beyond::Steep),
            false => (name.clone(), Beyond::Flat),
        });
        own.collect()
    };
    let mut all = vec![of(&|_| false), of(&|_| true)];
    if clamps.len() <= MOST_CLAMPS {
        let mixed = 1..(1_usize << clamps.len()) - 1;
        all.extend(mixed.map(|bits| of(&|index| bits & (1 << index) != 0)));
    }
    all
}

/// What the lines of one expectation say together, for each case one line for each of
/// its limits.
pub(super) fn judge(cases: Vec<(&Case, Vec<Bound>)>) -> Judged {
    let mut limits: Vec<(&str, Vec<(&Case, Line)>)> = Vec::new();
    for (case, bounds) in cases {
        for Bound { side, line } in bounds {
            match limits.iter_mut().find(|(own, _)| *own == side) {
                Some((_, lines)) => lines.push((case, line)),
                None => limits.push((side, vec![(case, line)])),
            }
        }
    }
    let judged = limits.into_iter();
    let judged = judged.map(|(side, lines)| (side, judge_one(lines)));
    let mut judged: Vec<(&str, One)> = judged.collect();
    // The line is about the limit that is in the greatest trouble.
    judged.sort_by(|(_, one), (_, other)| compared(&one.line, &other.line));
    let are_alike = judged
        .windows(2)
        .all(|own| own[0].1.about == own[1].1.about);
    let shown = judged.first().map_or(0, |(_, own)| own.shown);
    let mut notes: Vec<String> = Vec::new();
    let mut about: Vec<String> = Vec::new();
    for (side, own) in &mut judged {
        for note in std::mem::take(&mut own.line.notes) {
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
        match are_alike {
            true => about.clone_from(&own.about),
            false => about.extend(own.about.iter().map(|own| format!("{side}: {own}"))),
        }
    }
    let lines = judged.into_iter().map(|(_, own)| own.line);
    let line = lines.reduce(|line, other| {
        let held: Vec<Held> = line.held.into_iter().chain(other.held).collect();
        let found: Vec<Finding> = line.details.into_iter().chain(other.details).collect();
        let count = found.len();
        Line {
            held,
            charts: line.charts,
            ..Line::from_findings(&line.name, found, count)
        }
    });
    let line = Line {
        notes: notes.into_iter().chain(about).collect(),
        ..line.unwrap_or_default()
    };
    Judged { line, shown }
}

/// What the cases say about one limit.
struct One {
    line: Line,
    shown: usize,
    /// Which case the line speaks of, and whether the others say the same.
    about: Vec<String>,
}

/// The worse of two lines comes first.
fn compared(one: &Line, other: &Line) -> std::cmp::Ordering {
    let rank = |line: &Line| severity_rank(line.status);
    (rank(one).cmp(&rank(other))).then(room(one).total_cmp(&room(other)))
}

/// What the lines of one limit say together, one line for each case.
fn judge_one(mut lines: Vec<(&Case, Line)>) -> One {
    let worst = |is_asked: &dyn Fn(&(&Case, Line)) -> bool| {
        let own = lines.iter().enumerate().filter(|(_, own)| is_asked(own));
        own.min_by(|(_, (_, one)), (_, (_, other))| compared(one, other))
            .map(|(index, _)| index)
    };
    let is_missed = |own: &(&Case, Line)| own.1.status == TestStatus::Failed;
    let missed = lines.iter().filter(|own| is_missed(own)).count();
    let clamps = lines.iter().map(|(case, _)| case.beyond.len());
    let clamps = clamps.max().unwrap_or_default();
    if missed == 0 && clamps > MOST_CLAMPS {
        return too_many(clamps, &lines[0].1);
    }
    let usual = worst(&|(case, _)| !case.is_trial()).unwrap_or_default();
    if missed == 0 || missed == lines.len() {
        let ranges = lines.iter().filter(|(case, _)| !case.is_trial()).count();
        let rank = |own: &(&Case, Line)| severity_rank(own.1.status);
        let least = rank(&lines[usual]);
        // A trial that ends before its signal is at rest leaves it open.
        let open = worst(&|own| rank(own) < least);
        let is_certain = lines.iter().all(|own| rank(own) == least);
        let shown = open.unwrap_or(usual);
        let (case, mut line) = lines.swap_remove(shown);
        let mut about = Vec::new();
        if open.is_some() {
            let told = case.told();
            for own in &mut line.details {
                own.text = format!("with {told}: {}", own.text);
            }
        } else if ranges > 1 {
            let corner = case.name();
            about.push(format!("the worst of {ranges} cases, with {corner}"));
        }
        if is_certain && !case.beyond.is_empty() {
            let each = if case.beyond.len() > 1 {
                "each of "
            } else {
                ""
            };
            about.push(format!(
                "no other answer with {each}{} flat beyond the datasheet, or twice as steep, which is a guess of pcbcraft",
                case.clamps()
            ));
        }
        return One { line, shown, about };
    }
    let shown = worst(&is_missed).unwrap_or_default();
    let holds = lines.iter().filter(|own| !is_missed(own));
    let best = holds.max_by(|(_, one), (_, other)| compared(one, other));
    let best = best.map_or(String::new(), |(case, line)| match line.status {
        TestStatus::Warning => format!("and it is open with {}", case.told()),
        _ => format!("but not with {}", case.told()),
    });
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
    let open = missed.map(|own| format!("{} with {with}, {best}. {advice}", own.text));
    One {
        line: nobody_knows(line, open.collect()),
        shown,
        about: Vec::new(),
    }
}

/// A limit that holds in the few ways that were calculated of many.
fn too_many(clamps: usize, line: &Line) -> One {
    let text = format!(
        "{clamps} clamps carry more than their datasheets speak of, and they can share the current in more ways than pcbcraft calculates, which is up to {MOST_CLAMPS} clamps. Take clamp and clamp_at of each from a point at a larger current on its curve"
    );
    One {
        line: nobody_knows(line, vec![text]),
        shown: 0,
        about: Vec::new(),
    }
}

fn nobody_knows(line: &Line, why: Vec<String>) -> Line {
    let open = why.into_iter().map(|why| {
        let text = format!("nobody knows: {why}");
        Finding::new(TestStatus::Failed, text).no_result(NoResult::NoData)
    });
    let open: Vec<Finding> = open.collect();
    let count = open.len();
    Line {
        notes: line.notes.clone(),
        charts: line.charts.clone(),
        ..Line::from_findings(&line.name, open, count)
    }
}

/// How far the value of a line is from its limit, as a share of the limit. Below 0
/// when it is beyond it. Of a limit of 0 there is no share, so the distance counts.
fn room(line: &Line) -> f64 {
    let share = |room: f64, limit: f64| match limit == 0.0 {
        true => room,
        false => room / limit.abs(),
    };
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
    use pcbcraft_domain::circuit::Unit;

    use super::super::limits::{Limits, Reading};
    use super::*;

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

    fn judged(lines: Vec<(&Case, Line)>) -> Judged {
        let side = "max";
        let bounds = lines.into_iter();
        judge(
            bounds
                .map(|(case, line)| (case, vec![Bound { side, line }]))
                .collect(),
        )
    }

    fn corners(values: &[(&str, f64)]) -> Judged {
        let cases: Vec<Case> = values.iter().map(|(name, _)| Case::corner(name)).collect();
        let lines = cases.iter().zip(values);
        judged(lines.map(|(case, (_, own))| (case, volts(*own))).collect())
    }

    fn clamp(way: Beyond) -> Case {
        Case {
            corner: String::new(),
            beyond: vec![("D1".into(), way)],
        }
    }

    /// As it goes on, flat, and twice as steep.
    fn beyond(values: [f64; 3]) -> Judged {
        let cases = [Beyond::Straight, Beyond::Flat, Beyond::Steep].map(clamp);
        let lines = cases.iter().zip(values);
        judged(lines.map(|(case, own)| (case, volts(own))).collect())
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

    #[test]
    fn a_trial_that_ends_too_early_leaves_the_limit_open() {
        let still = |value: f64| {
            let text = format!("VIN still rises when the calculation ends, {value} V");
            let own = Finding::new(TestStatus::Warning, text).measured(value, 25.0, "V");
            Line::from_findings("peak VIN", vec![own], 1)
        };
        let cases = [Beyond::Straight, Beyond::Flat, Beyond::Steep].map(clamp);
        let [straight, flat, steep] = &cases;
        let own = judged(vec![
            (straight, volts(20.0)),
            (flat, volts(15.0)),
            (steep, still(24.0)),
        ]);
        assert_eq!((own.line.status, own.shown), (TestStatus::Warning, 2));
        let text = "with D1 twice as steep beyond the datasheet: VIN still rises when the calculation ends, 24 V";
        assert_eq!(own.line.texts(), [text]);
        assert!(own.line.notes.is_empty() && own.line.held.is_empty());
        // Open on the straight line, so a trial that holds decides nothing.
        let own = judged(vec![
            (straight, still(24.0)),
            (flat, volts(15.0)),
            (steep, still(24.5)),
        ]);
        assert_eq!((own.line.status, own.shown), (TestStatus::Warning, 0));
        assert!(own.line.notes.is_empty());
        // Missed in one and open in the others is not missed.
        let own = judged(vec![
            (straight, still(24.0)),
            (flat, still(23.0)),
            (steep, volts(26.0)),
        ]);
        let text = &own.line.details[0].text;
        let wanted = "VIN is 26 V, above 25 V with D1 twice as steep beyond the datasheet, and it is open with D1 on a straight line beyond the datasheet. So";
        assert!(text.contains(wanted), "{text}");
    }

    /// Held against 4.5 and 5.5 V.
    fn between(value: f64) -> Vec<Bound> {
        let limits = serde_json::json!({ "min": "4.5V", "max": "5.5V" });
        let limits: Limits = serde_json::from_value(limits).unwrap();
        let own = Reading { value, at: None };
        let own = limits.bounds("supply", "VCC", Unit::Volt, [own; 2]);
        own.unwrap()
    }

    #[test]
    fn the_lowest_and_the_highest_value_are_judged_one_by_one() {
        let cases = ["4 V", "6 V"].map(Case::corner);
        let own = judge(vec![(&cases[0], between(4.0)), (&cases[1], between(6.0))]);
        let missing = own.line.details.iter().map(|own| own.no_result.clone());
        let missing: Vec<_> = missing.collect();
        let no_data = || Some(NoResult::NoData);
        assert_eq!(missing, [no_data(), no_data()], "{:?}", own.line);
        assert!(own.line.held.is_empty());
        let texts = own.line.texts().join("\n");
        for wanted in [
            "VCC is 4 V, below 4.5 V with 4 V, but not with 6 V",
            "VCC is 6 V, above 5.5 V with 6 V, but not with 4 V",
        ] {
            assert!(texts.contains(wanted), "{texts}");
        }
        // Both hold, each with its own worst case.
        let own = judge(vec![(&cases[0], between(4.6)), (&cases[1], between(5.3))]);
        assert_eq!(
            (own.line.status, own.line.held.len()),
            (TestStatus::Passed, 2)
        );
        let wanted = [
            "min: the worst of 2 cases, with 4 V",
            "max: the worst of 2 cases, with 6 V",
        ];
        assert_eq!(own.line.notes, wanted);
        // The lowest value is missed in both, and the highest only in one.
        let own = judge(vec![(&cases[0], between(4.0)), (&cases[1], between(4.2))]);
        assert_eq!(own.line.texts(), ["VCC is 4 V, below 4.5 V"]);
        assert!(own.line.no_result_is_missing() && own.line.held.len() == 1);
    }

    #[test]
    fn a_limit_of_zero_has_a_closest_case_too() {
        let case = |value: f64| {
            let held = Held {
                what: "the gain".into(),
                value,
                limit: Limit::Max(0.0),
                unit: "dB",
            };
            Line {
                held: vec![held],
                ..Line::passed("filter", Vec::new())
            }
        };
        let cases = ["a", "b", "c"].map(Case::corner);
        let lines = cases.iter().zip([-20.0, -6.0, -40.0]);
        let own = judged(lines.map(|(own, value)| (own, case(value))).collect());
        assert_eq!((own.shown, own.line.held[0].value), (1, -6.0));
    }

    #[test]
    fn several_clamps_go_on_in_every_mixture() {
        let names =
            |count: usize| -> Vec<String> { (1..=count).map(|own| format!("D{own}")).collect() };
        let ways = |count: usize| -> Vec<String> {
            let all = mixtures(&names(count)).into_iter();
            let all = all.map(|beyond| {
                let corner = String::new();
                Case { corner, beyond }.told()
            });
            all.collect()
        };
        assert_eq!(
            ways(1),
            [
                "D1 flat beyond the datasheet",
                "D1 twice as steep beyond the datasheet"
            ]
        );
        assert_eq!(
            ways(2),
            [
                "D1, D2 flat beyond the datasheet",
                "D1, D2 twice as steep beyond the datasheet",
                "D2 flat and D1 twice as steep beyond the datasheet",
                "D1 flat and D2 twice as steep beyond the datasheet",
            ]
        );
        assert_eq!((ways(4).len(), ways(5).len()), (16, 2));
        // What holds in two of many ways says nothing of the others.
        let cases = mixtures(&names(5)).into_iter().map(|beyond| Case {
            corner: String::new(),
            beyond,
        });
        let cases: Vec<Case> = cases.collect();
        let with = |value: f64| judged(cases.iter().map(|own| (own, volts(value))).collect());
        let finding = &with(20.0).line.details[0];
        assert_eq!(finding.no_result, Some(NoResult::NoData));
        assert!(
            finding.text.starts_with("nobody knows: 5 clamps"),
            "{}",
            finding.text
        );
        assert!(with(30.0).line.no_result_is_missing());
    }

    impl Line {
        fn no_result_is_missing(&self) -> bool {
            self.details.iter().all(|own| own.no_result.is_none())
        }
    }
}
