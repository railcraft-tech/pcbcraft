//! Running a test, and whether it passed. The simulator does not say: it ends
//! well also when an assertion failed.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{bail, Result};
use pcbcraft_domain::logic::{Check, Ending, Message, Said, Severity};
use serde_json::{json, Value};

use super::connect::{time, Connections};
use crate::ports::{Finding, LogicJob, LogicSimulator, RunStopped, TestStatus};

/// A test of a few chips takes a second.
pub const LIMIT: Duration = Duration::from_secs(60);
/// A test that is wrong fails in every step.
const MOST_FAILURES: usize = 20;
/// Different ones. A test may print a table.
const MOST_REPORTS: usize = 50;
/// When to stop a test that does not end.
const TIME: &str = "1ms";
pub(super) const WIRING_FILE: &str = "pcbcraft-wiring.vhd";

pub struct LogicAnswer {
    said: Said,
    is_time_given: bool,
    /// Without one a test cannot fail.
    asserts: bool,
    /// The files of whoever wrote the test.
    files: Vec<String>,
    connections: Option<Connections>,
}

/// `job` has the files of somebody else. The connections come before them.
pub fn run_logic(
    simulator: &dyn LogicSimulator,
    job: &LogicJob,
    connections: Option<&Connections>,
    dir: &Path,
    limit: Duration,
) -> Result<LogicAnswer> {
    let mut job = job.clone();
    let is_time_given = !job.time.is_empty();
    let text = if is_time_given { &job.time } else { TIME };
    job.time = time(text)?.replace(' ', "");
    let asserts = connections.is_some()
        || job.files.iter().any(|(_, text)| {
            let text = text.to_ascii_lowercase();
            text.contains("assert") || text.contains("severity")
        });
    let files = job.files.iter().map(|(name, _)| name.clone()).collect();
    if let Some(own) = connections {
        let text = own.wiring.vhdl();
        job.files.insert(0, (WIRING_FILE.into(), text));
    }
    let log = simulator.run(&job, dir, limit)?;
    if !log.has_run {
        bail!("GHDL refuses the source:\n{}", log.text.trim_end());
    }
    let said = Said::read(&log.text);
    let is_empty = said.messages.is_empty() && said.ending == Ending::Idle;
    // It began, and stopped before anything happened.
    if is_empty && said.others.iter().any(|line| line.contains(":error:")) {
        let why = said.others.join("\n");
        return Err(RunStopped(format!("GHDL cannot run '{}':\n{why}", job.top)).into());
    }
    Ok(LogicAnswer {
        said,
        is_time_given,
        asserts,
        files,
        connections: connections.cloned(),
    })
}

/// A message, and how often it came.
struct Told<'a> {
    first: &'a Message,
    last: &'a Message,
    count: usize,
}

/// A net that was bad for too long.
struct BadNet {
    check: Check,
    at: String,
    pins: Vec<String>,
}

impl BadNet {
    fn problem(&self) -> &'static str {
        match self.check.floats {
            true => "an input floats",
            false => "the level is unknown: two outputs fight, or a model gave no level",
        }
    }
}

impl LogicAnswer {
    /// Whether every assertion held, and the test came to its end.
    pub fn passed(&self) -> bool {
        self.why().is_empty() && self.failures().next().is_none()
    }

    /// When the test ended by itself.
    pub(super) fn finished_at(&self) -> Option<&str> {
        match &self.said.ending {
            Ending::Finished { at } => Some(at),
            _ => None,
        }
    }

    fn failures(&self) -> impl Iterator<Item = &Message> {
        let all = self.said.messages.iter();
        all.filter(|own| own.severity >= Severity::Error)
    }

    /// What besides an assertion says that it did not pass.
    fn why(&self) -> Vec<String> {
        let mut why = Vec::new();
        match &self.said.ending {
            Ending::Finished { .. } => {}
            Ending::Stopped { .. } if self.is_time_given => {}
            Ending::Stopped { at } => why.push(format!(
                "the test did not reach its end within {at}; call std.env.finish at its end, or pass time"
            )),
            Ending::Unsettled { at } => why.push(format!(
                "at {at} signals went on to change without any time passing: a loop without a delay"
            )),
            // A process that waits for something that never happens looks the same.
            Ending::Idle if self.failures().next().is_none() => why.push(
                "nothing was left to happen before std.env.finish, so the test may wait for something that never came"
                    .into(),
            ),
            Ending::Idle => {}
        }
        if !self.asserts {
            why.push("nothing in the source asserts anything".into());
        }
        let broke = self.said.others.iter();
        why.extend(broke.filter(|line| line.contains(":error:")).cloned());
        why
    }

    pub fn json(&self) -> Value {
        let (ended, at) = match &self.said.ending {
            Ending::Finished { at } => ("finish", Some(at)),
            Ending::Stopped { at } => ("time", Some(at)),
            Ending::Unsettled { at } => ("unsettled", Some(at)),
            Ending::Idle => ("idle", None),
        };
        let mut own = json!({ "ok": self.passed(), "ended": ended });
        if let Some(at) = at {
            own["at"] = json!(at);
        }
        let why = self.why();
        if !why.is_empty() {
            own["why"] = json!(why);
        }
        let (nets, later) = self.bad_nets();
        if !nets.is_empty() {
            let rows = nets.iter().map(|own| {
                json!({
                    "net": own.check.net,
                    "at": own.at,
                    "problem": own.problem(),
                    "pins": own.pins,
                })
            });
            let later = (later > 0).then(|| json!({ "later": later }));
            own["nets"] = rows.chain(later).collect();
        }
        let (failures, more) = told(self.asserted(), MOST_FAILURES);
        own["failures"] = failures.iter().map(Told::json).collect();
        if more > 0 {
            own["moreFailures"] = json!(more);
        }
        let reports = self.said.messages.iter();
        let reports = reports.filter(|own| own.severity < Severity::Error);
        let (reports, more) = told(reports, MOST_REPORTS);
        if !reports.is_empty() {
            own["reports"] = reports.iter().map(Told::json).collect();
        }
        if more > 0 {
            own["moreReports"] = json!(more);
        }
        if !self.said.others.is_empty() {
            own["messages"] = json!(self.said.others);
        }
        if let Some(connections) = &self.connections {
            connections.describe(&mut own);
        }
        own
    }

    /// The same for the report of the tests of a project: what fails, and what
    /// the author of the test only warns about.
    pub fn findings(&self) -> Vec<Finding> {
        let failed = |text: String| Finding::new(TestStatus::Failed, text);
        let mut own: Vec<Finding> = self.why().into_iter().map(failed).collect();
        let (nets, _) = self.bad_nets();
        own.extend(nets.into_iter().map(|own| {
            let (net, at, pins) = (&own.check.net, &own.at, own.pins.join(", "));
            failed(format!("{net} at {at}: {}; on it: {pins}", own.problem())).net(net)
        }));
        let (failures, more) = told(self.asserted(), MOST_FAILURES);
        own.extend(failures.iter().map(|own| failed(own.text())));
        if more > 0 {
            own.push(failed(format!("{more} more failures")));
        }
        // The libraries of VHDL warn too, of every level that is not known yet.
        let warnings = self
            .said
            .messages
            .iter()
            .filter(|own| own.severity == Severity::Warning && self.files.contains(&own.file));
        let (warnings, _) = told(warnings, MOST_FAILURES);
        let warned = |own: &Told| Finding::new(TestStatus::Warning, own.text());
        own.extend(warnings.iter().map(warned));
        own
    }

    /// The failures of the test itself, not those of the checks on the nets.
    fn asserted(&self) -> impl Iterator<Item = &Message> {
        self.failures()
            .filter(|own| Check::read(&own.text).is_none())
    }

    /// The nets that went bad first, and how many did so later. An unknown level
    /// spreads to all that is behind it, so the later ones say nothing.
    fn bad_nets(&self) -> (Vec<BadNet>, usize) {
        let Some(connections) = &self.connections else {
            return (Vec::new(), 0);
        };
        let all = self.failures();
        let all = all.filter_map(|own| Some((&own.at, Check::read(&own.text)?)));
        let all: Vec<_> = all.collect();
        let first = all.first().map(|(at, _)| *at);
        let (now, later): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|(at, _)| Some(*at) == first);
        let wiring = &connections.wiring;
        let mut own: Vec<BadNet> = now
            .into_iter()
            .map(|(at, check)| {
                let net = wiring.nets.iter().position(|net| net.name == check.net);
                BadNet {
                    pins: net.map(|net| wiring.pins_on(net)).unwrap_or_default(),
                    at: at.clone(),
                    check,
                }
            })
            .collect();
        // One that floats is the cause of others that are unknown.
        own.sort_by_key(|own| !own.check.floats);
        (own, later.len())
    }
}

impl Connections {
    pub fn describe(&self, own: &mut Value) {
        let pulls = self.wiring.nets.iter().flat_map(|net| {
            let pulls = net.pulls.iter();
            pulls.map(|pull| {
                let supply = &self.wiring.nets[pull.supply].name;
                format!("{} pulls {} to {supply}", pull.reference, net.name)
            })
        });
        let joined = self.joined.iter();
        let joined = joined.map(|(gone, kept)| format!("{gone} is {kept}"));
        for (key, lines) in [
            ("pulls", pulls.collect::<Vec<_>>()),
            ("joined", joined.collect()),
            ("leftOut", self.left_out.clone()),
            ("notFitted", self.not_fitted.clone()),
        ] {
            if !lines.is_empty() {
                own[key] = json!(lines);
            }
        }
    }
}

impl Told<'_> {
    fn json(&self) -> Value {
        let Self { first, last, count } = self;
        let mut row = json!({
            "at": first.at,
            "severity": first.severity.as_str(),
            "file": first.file,
            "line": first.line,
            "text": first.text,
        });
        if *count > 1 {
            row["count"] = json!(count);
            row["lastAt"] = json!(last.at);
        }
        row
    }

    fn text(&self) -> String {
        let Message {
            file,
            line,
            at,
            text,
            ..
        } = self.first;
        let again = match self.count {
            1 => String::new(),
            count => format!(", {count} times until {}", self.last.at),
        };
        format!("{text} at {at}{again} ({file}:{line})")
    }
}

/// The first `most` different messages, and how many messages are in none of
/// them. A line that says the same in every step is one.
fn told<'a>(all: impl Iterator<Item = &'a Message>, most: usize) -> (Vec<Told<'a>>, usize) {
    let mut places: HashMap<(&str, u32, Severity, &str), usize> = HashMap::new();
    let mut found: Vec<Told> = Vec::new();
    let mut more = 0;
    for own in all {
        let key = (&*own.file, own.line, own.severity, &*own.text);
        if let Some(place) = places.get(&key) {
            found[*place].last = own;
            found[*place].count += 1;
        } else if found.len() < most {
            places.insert(key, found.len());
            found.push(Told {
                first: own,
                last: own,
                count: 1,
            });
        } else {
            more += 1;
        }
    }
    (found, more)
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::logic::{Model, ModelPin, Net, Placed, Wiring};

    use super::*;
    use crate::ports::LogicLog;

    struct Says(&'static str);

    impl LogicSimulator for Says {
        fn run(&self, job: &LogicJob, _: &Path, _: Duration) -> Result<LogicLog> {
            assert!(!job.time.contains(' '), "{}", job.time);
            Ok(LogicLog {
                has_run: true,
                text: self.0.into(),
            })
        }
    }

    fn job(time: &str) -> LogicJob {
        LogicJob {
            files: vec![("test.vhd".into(), "assert a = '1';".into())],
            top: "test".into(),
            time: time.into(),
            options: Vec::new(),
        }
    }

    fn answer(text: &'static str, time: &str, connections: Option<Connections>) -> Value {
        let limit = Duration::from_secs(1);
        let own = run_logic(
            &Says(text),
            &job(time),
            connections.as_ref(),
            Path::new("."),
            limit,
        );
        own.unwrap().json()
    }

    #[test]
    fn a_test_passes_only_at_its_own_end() {
        let ok = |text, time| answer(text, time, None)["ok"] == true;
        assert!(ok("simulation finished @5ns\n", ""));
        assert!(!ok("", ""), "it ran out of events");
        let stopped = "ghdl:info: simulation stopped by --stop-time @1ms\n";
        assert!(!ok(stopped, ""));
        assert!(ok(stopped, "1ms"), "somebody asked for this time");
        assert!(!ok(
            "ghdl:info: simulation stopped @0ms by --stop-delta=5000\n",
            "1ms"
        ));
        let failed = "test.vhd:1:2:@3ns:(assertion error): no\nsimulation finished @5ns\n";
        let own = answer(failed, "", None);
        assert_eq!(
            (&own["ok"], &own["failures"][0]["text"]),
            (&json!(false), &json!("no"))
        );
        let warned = "test.vhd:1:2:@3ns:(report warning): hm\nsimulation finished @5ns\n";
        let own = answer(warned, "", None);
        assert_eq!(
            (&own["ok"], &own["reports"][0]["text"]),
            (&json!(true), &json!("hm"))
        );
        let broke = "test.vhd:1:2:@3ns:(report note): x\nghdl:error: bound check failure\n";
        assert!(answer(broke, "", None)["why"]
            .to_string()
            .contains("bound check"));
    }

    #[test]
    fn a_test_that_asserts_nothing_does_not_pass() {
        let mut own = job("");
        own.files[0].1 = "wait;".into();
        let limit = Duration::from_secs(1);
        let says = Says("simulation finished @5ns\n");
        let own = run_logic(&says, &own, None, Path::new("."), limit).unwrap();
        assert!(!own.passed());
        assert!(own.json()["why"][0].as_str().unwrap().contains("asserts"));
    }

    #[test]
    fn what_is_said_again_and_again_is_told_once() {
        let mut text = String::new();
        for step in 0..1000 {
            text += &format!("t.vhd:7:2:@{step}ns:(assertion warning): metavalue\n");
            text += &format!("t.vhd:9:2:@{step}ns:(assertion error): wrong\n");
        }
        for step in 0..60 {
            text += &format!("t.vhd:8:2:@{step}ns:(report note): row {step}\n");
        }
        text += "simulation finished @1us\n";
        let own = answer(text.leak(), "", None);
        assert_eq!(own["ok"], false);
        let first = json!({
            "at": "0ns", "severity": "error", "file": "t.vhd", "line": 9,
            "text": "wrong", "count": 1000, "lastAt": "999ns",
        });
        assert_eq!(own["failures"], json!([first]));
        assert_eq!(own.get("moreFailures"), None);
        assert_eq!(own["reports"][0]["count"], 1000);
        assert_eq!(own["reports"][1].get("count"), None);
        assert_eq!(own["reports"].as_array().unwrap().len(), MOST_REPORTS);
        assert_eq!(own["moreReports"], 11);
    }

    #[test]
    fn only_the_first_bad_nets_are_told() {
        let net = |name: &str| Net {
            name: name.into(),
            ..Net::default()
        };
        let connections = Connections {
            wiring: Wiring {
                models: vec![Model {
                    name: "m".into(),
                    pins: vec![ModelPin {
                        number: "5".into(),
                        name: "A".into(),
                        is_input: true,
                        is_supply: false,
                    }],
                }],
                parts: vec![Placed {
                    reference: "U2".into(),
                    model: 0,
                    nets: vec![Some(0)],
                }],
                nets: vec![net("/REF8"), net("/MATCH")],
                settle: "50 ns".into(),
            },
            joined: Vec::new(),
            left_out: vec!["J1 on /REF8".into()],
            not_fitted: Vec::new(),
        };
        let own = answer(
            "w.vhd:1:2:@46ns:(report error): pcbcraft net unknown /MATCH\n\
             w.vhd:1:2:@46ns:(report error): pcbcraft net floats /REF8\n\
             w.vhd:1:2:@99ns:(report error): pcbcraft net unknown /OTHER\n\
             simulation finished @5us\n",
            "",
            Some(connections),
        );
        assert_eq!(own["ok"], false);
        assert_eq!(own["failures"], json!([]));
        assert_eq!(own["nets"][0]["net"], "/REF8");
        assert_eq!(own["nets"][0]["pins"], json!(["U2.5"]));
        assert_eq!(own["nets"][1]["net"], "/MATCH");
        assert_eq!(own["nets"][2], json!({ "later": 1 }));
        assert_eq!(own["leftOut"], json!(["J1 on /REF8"]));
    }
}
