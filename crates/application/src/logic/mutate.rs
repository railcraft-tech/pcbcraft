//! Whether a test is any good: mistakes are made in the connections, one after
//! the other, and the test has to notice each of them.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use pcbcraft_domain::logic::{Alone, Mistake, Said, Told, Wiring, TWINS};
use serde_json::{json, Value};

use super::connect::Connections;
use super::run::{run_logic, LogicAnswer, LIMIT, WIRING_FILE};
use crate::ports::{LogicJob, LogicSimulator, RunStopped};

/// Mistakes that are tried at most. A card with a transceiver, a decoder, and a
/// buffer has 220, a bus with 32 lines through two chips 560.
const MOST: usize = 1000;
/// Mistakes, or pins, that are listed of each kind.
const MOST_LISTED: usize = 40;
/// No other one is begun after this time.
const TIME: Duration = Duration::from_secs(30);
/// Simulations at once. The computer has other things to do as well.
const AT_ONCE: usize = 8;
const TWINS_FILE: &str = "pcbcraft-twins.vhd";
/// Options that write a file. It has to be the one of the right connections.
const WRITING: [&str; 5] = [
    "--vcd",
    "--fst",
    "--wave",
    "--write-wave-opt",
    "--psl-report",
];

/// Which mistakes the tests noticed.
#[derive(Debug, Clone)]
pub struct Mutation {
    /// How many there are, and how many of them were tried.
    pub of: usize,
    pub tried: usize,
    /// The part alone behaves in another way, and no test noticed.
    pub unnoticed: Vec<Told>,
    /// Not noticed, but the part alone was not seen to behave in another way.
    pub unsure: Vec<Told>,
    /// They change nothing, so nobody can notice.
    pub same: Vec<Told>,
    /// Pins that no model looks at, so a mistake there changes nothing here.
    pub unused: Vec<String>,
}

/// A test that passes as the connections are.
struct Trial {
    job: LogicJob,
    /// It ends by itself.
    finishes: bool,
}

/// Tries mistakes on tests that share their connections. One is noticed when any
/// of the tests fails. `None` when a test fails without a mistake: then it says
/// nothing about one with it.
pub fn mutate(
    simulator: &dyn LogicSimulator,
    jobs: &[LogicJob],
    connections: &Connections,
    dir: &Path,
) -> Result<Option<Mutation>> {
    let run = |job: &LogicJob, own: &Connections| run_logic(simulator, job, Some(own), dir, LIMIT);
    let mut trials = Vec::new();
    for job in jobs {
        let mut job = job.clone();
        job.options.retain(|option| !writes(option));
        let answer = run(&job, connections)?;
        if !answer.passed() {
            return Ok(None);
        }
        trials.push(Trial::new(job, &answer));
    }
    let wiring = &connections.wiring;
    let texts = jobs.iter().flat_map(|job| &job.files);
    let texts: Vec<&str> = texts.map(|(_, text)| text.as_str()).collect();
    let seen = wiring.seen(&texts.join("\n"));
    let mistakes = wiring.mistakes(&seen);
    let noticed = several(mistakes.len().min(MOST), Some(TIME), |index| {
        let mut wrong = connections.clone();
        wrong.wiring = wiring.with(&mistakes[index]);
        for trial in &trials {
            // The same test ran to its end without the mistake.
            let is_noticed = match run(&trial.job, &wrong) {
                Err(err) if err.is::<RunStopped>() => true,
                answer => {
                    let answer = answer.with_context(|| wiring.tell(&mistakes[index]).text);
                    trial.notices(&answer?)
                }
            };
            if is_noticed {
                return Ok(true);
            }
        }
        Ok(false)
    })?;
    let silent = mistakes.iter().zip(&noticed);
    let silent: Vec<&Mistake> = silent.filter(|own| !own.1).map(|own| own.0).collect();
    let alone = several(silent.len(), None, |index| {
        let twins = wiring.twins(silent[index], &seen);
        // A missing resistor shows as soon as nobody drives the net.
        let Some(twins) = twins else {
            return Ok(Alone::Differs);
        };
        match simulator.run(&beside(&jobs[0], wiring, twins), dir, LIMIT) {
            Err(err) if err.is::<RunStopped>() => Ok(Alone::Unknown),
            log => Ok(Alone::read(&Said::read(&log?.text), silent[index])),
        }
    })?;
    let mut own = Mutation {
        of: mistakes.len(),
        tried: noticed.len(),
        unnoticed: Vec::new(),
        unsure: Vec::new(),
        same: Vec::new(),
        unused: wiring.unused(&seen),
    };
    for (mistake, alone) in silent.into_iter().zip(alone) {
        let list = match alone {
            Alone::Differs => &mut own.unnoticed,
            Alone::Unknown => &mut own.unsure,
            Alone::Same => &mut own.same,
        };
        list.push(wiring.tell(mistake));
    }
    // A test can write files itself. The last word is that of the right one.
    for trial in &trials {
        run(&trial.job, connections)?;
    }
    Ok(Some(own))
}

/// The job that compares a part with a wrong one, whatever the test does. The
/// models are in the files of the test.
fn beside(job: &LogicJob, wiring: &Wiring, twins: String) -> LogicJob {
    let mut job = job.clone();
    job.files.insert(0, (WIRING_FILE.into(), wiring.vhdl()));
    job.files.push((TWINS_FILE.into(), twins));
    job.top = TWINS.into();
    job.time = Alone::TIME.into();
    // Those of the test have no meaning here: its generics, and what it writes.
    let is_own = |option: &String| option.starts_with("-g") || writes(option);
    job.options.retain(|option| !is_own(option));
    job
}

/// Whether an option makes GHDL write a file.
fn writes(option: &str) -> bool {
    WRITING.iter().any(|own| option.starts_with(own))
}

impl Trial {
    fn new(mut job: LogicJob, answer: &LogicAnswer) -> Self {
        let at = answer.finished_at();
        // One that waits for something that never comes has to be stopped, and a
        // clock may run on until then.
        if let Some(time) = at.and_then(twice) {
            job.time = time;
        }
        Self {
            job,
            finishes: at.is_some(),
        }
    }

    fn notices(&self, answer: &LogicAnswer) -> bool {
        !answer.passed() || self.finishes && answer.finished_at().is_none()
    }
}

/// `4050ns` as `8100ns`. `None` for the very start, which leaves no time.
fn twice(at: &str) -> Option<String> {
    let split = at.find(|ch: char| ch.is_ascii_alphabetic())?;
    let (number, unit) = at.split_at(split);
    let number: f64 = number.trim().parse().ok()?;
    (number > 0.0).then(|| format!("{}{unit}", number * 2.0))
}

/// `work` for every number below `count`, several at once, in their order. After
/// `time` no other one is begun, so the last ones can be missing.
fn several<T: Send>(
    count: usize,
    time: Option<Duration>,
    work: impl Fn(usize) -> Result<T> + Sync,
) -> Result<Vec<T>> {
    let started = Instant::now();
    let next = AtomicUsize::new(0);
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let threads = cores.div_ceil(2).min(AT_ONCE).min(count);
    let one = || -> Result<Vec<(usize, T)>> {
        let mut own = Vec::new();
        while time.is_none_or(|time| started.elapsed() < time) {
            let index = next.fetch_add(1, Ordering::Relaxed);
            if index >= count {
                break;
            }
            // The others need not go on when one cannot.
            let done = work(index).inspect_err(|_| next.store(count, Ordering::Relaxed));
            own.push((index, done?));
        }
        Ok(own)
    };
    let mut done = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..threads).map(|_| scope.spawn(one)).collect();
        let runs = runs.into_iter().map(|run| match run.join() {
            Ok(own) => own,
            Err(_) => bail!("trying mistakes failed"),
        });
        runs.collect::<Result<Vec<_>>>()
    })?
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    done.sort_by_key(|(index, _)| *index);
    Ok(done.into_iter().map(|(_, own)| own).collect())
}

impl Mutation {
    /// Of those that change something.
    pub fn noticed(&self) -> usize {
        self.tried - self.unnoticed.len() - self.unsure.len() - self.same.len()
    }

    pub fn json(&self) -> Value {
        let text = |own: &Told| json!(own.text);
        let row = |own: &Told| json!({ "mistake": own.kind, "text": own.text, "pins": own.pins, "nets": own.nets });
        let rows = |list: &[Told], row: &dyn Fn(&Told) -> Value| list.iter().map(row).collect();
        let mut own = json!({ "of": self.of, "tried": self.tried, "noticed": self.noticed() });
        let lists: [(&str, &str, Vec<Value>); 4] = [
            ("unnoticed", "moreUnnoticed", rows(&self.unnoticed, &row)),
            ("unsure", "moreUnsure", rows(&self.unsure, &text)),
            (
                "changeNothing",
                "moreChangeNothing",
                rows(&self.same, &text),
            ),
            (
                "unusedPins",
                "moreUnusedPins",
                self.unused.iter().map(|own| json!(own)).collect(),
            ),
        ];
        for (key, more, mut list) in lists {
            let left = list.len().saturating_sub(MOST_LISTED);
            list.truncate(MOST_LISTED);
            // Without mistakes that nobody noticed there is an empty list to see.
            if key == "unnoticed" || !list.is_empty() {
                own[key] = json!(list);
            }
            if left > 0 {
                own[more] = json!(left);
            }
        }
        own
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use pcbcraft_domain::logic::{Level, Model, ModelPin, Net, Placed};

    use super::*;
    use crate::ports::LogicLog;

    /// Runs the right connections, and says this about all others.
    struct Stops(fn() -> anyhow::Error);

    impl LogicSimulator for Stops {
        fn run(&self, job: &LogicJob, _: &Path, _: Duration) -> Result<LogicLog> {
            if job.files[0].1 != gate().wiring.vhdl() {
                return Err(self.0());
            }
            Ok(LogicLog {
                has_run: true,
                text: "simulation finished @40ns\n".into(),
            })
        }
    }

    /// Knows a part by its line in the connections, as GHDL would run it.
    struct Knows {
        /// The test fails when a line of the connections has this.
        notices: &'static [&'static str],
        /// The comparison says this about a mistake with this.
        alone: &'static [(&'static str, &'static str)],
        jobs: Mutex<Vec<LogicJob>>,
    }

    impl Knows {
        fn new(
            notices: &'static [&'static str],
            alone: &'static [(&'static str, &'static str)],
        ) -> Self {
            Self {
                notices,
                alone,
                jobs: Mutex::default(),
            }
        }

        fn log(&self, job: &LogicJob) -> String {
            let (_, wiring) = &job.files[0];
            if job.top == TWINS {
                let (_, twins) = job.files.last().unwrap();
                let line = twins
                    .lines()
                    .find(|line| line.contains("wrong_0:"))
                    .unwrap();
                let counts = self.alone.iter().find(|(own, _)| line.contains(own));
                let counts = counts.map_or("1 0 0 0 0", |(_, counts)| counts);
                return format!("t.vhd:1:1:@1us:(report failure): pcbcraft twins {counts}\n");
            }
            let fails = self.notices.iter().any(|own| wiring.contains(own));
            let failure = "test.vhd:1:1:@5ns:(assertion error): no\n";
            let failure = if fails { failure } else { "" };
            format!("{failure}simulation finished @40ns\n")
        }
    }

    impl LogicSimulator for Knows {
        fn run(&self, job: &LogicJob, _: &Path, _: Duration) -> Result<LogicLog> {
            self.jobs.lock().unwrap().push(job.clone());
            Ok(LogicLog {
                has_run: true,
                text: self.log(job),
            })
        }
    }

    /// A gate on its own: inputs 1 and 2, and the output 3.
    fn gate() -> Connections {
        let pin = |number: &str, name: &str| ModelPin {
            number: number.into(),
            name: name.into(),
            is_input: name != "Y",
            is_supply: false,
        };
        let net = |name: &str, level| Net {
            name: name.into(),
            level,
            ..Net::default()
        };
        Connections {
            wiring: Wiring {
                models: vec![Model {
                    name: "gate".into(),
                    pins: vec![
                        pin("1", "A1"),
                        pin("2", "A2"),
                        pin("3", "Y"),
                        pin("4", "EN"),
                    ],
                }],
                parts: vec![Placed {
                    reference: "U1".into(),
                    model: 0,
                    nets: vec![Some(0), Some(1), Some(2), Some(3)],
                }],
                nets: vec![
                    net("IN1", None),
                    net("IN2", None),
                    net("OUT", None),
                    net("GND", Some(Level::Low)),
                    net("VCC", Some(Level::High)),
                ],
                settle: "50 ns".into(),
            },
            joined: Vec::new(),
            left_out: Vec::new(),
            not_fitted: Vec::new(),
        }
    }

    fn job(options: &[&str]) -> LogicJob {
        LogicJob {
            files: vec![(
                "test.vhd".into(),
                "assert \\IN1\\ or \\IN2\\ or \\OUT\\;".into(),
            )],
            top: "test".into(),
            time: String::new(),
            options: options.iter().map(|own| own.to_string()).collect(),
        }
    }

    fn tried(simulator: &Knows, jobs: &[LogicJob]) -> Option<Mutation> {
        mutate(simulator, jobs, &gate(), Path::new(".")).unwrap()
    }

    #[test]
    fn a_mistake_is_noticed_unnoticed_equal_or_unsure() {
        let knows = Knows::new(
            // The output, and an input that is open.
            &["p3 => open", "p1 => open", "p4 => \\VCC\\"],
            &[
                ("p1 => wrong(1), p2 => wrong(0)", "0 90 90 90 90"),
                ("p2 => open", "0 0 0 0 0"),
            ],
        );
        let own = tried(&knows, &[job(&[])]).unwrap();
        let texts = |own: &[Told]| own.iter().map(|own| own.text.clone()).collect::<Vec<_>>();
        assert_eq!(
            texts(&own.same),
            ["U1.1 (A1) and U1.2 (A2) swapped: IN1 and IN2"]
        );
        assert_eq!(texts(&own.unsure), ["U1.2 (A2) open, not on IN2"]);
        assert_eq!(
            texts(&own.unnoticed),
            [
                // Pins that are near each other come first.
                "U1.2 (A2) and U1.4 (EN) swapped: IN2 and GND",
                "U1.1 (A1) and U1.4 (EN) swapped: IN1 and GND",
                "U1.4 (EN) open, not on GND"
            ]
        );
        assert_eq!((own.of, own.tried, own.noticed()), (8, 8, 3));
        let json = own.json();
        let first = json!({
            "mistake": "swapped", "text": own.unnoticed[0].text,
            "pins": ["U1.2", "U1.4"], "nets": ["IN2", "GND"],
        });
        assert_eq!(json["unnoticed"][0], first);
        assert_eq!(json["changeNothing"][0], own.same[0].text);
        assert_eq!(json.get("unusedPins"), None);
    }

    #[test]
    fn one_test_of_several_is_enough_to_notice() {
        /// Notices nothing in the second test.
        struct First(Knows);
        impl LogicSimulator for First {
            fn run(&self, job: &LogicJob, dir: &Path, limit: Duration) -> Result<LogicLog> {
                let log = self.0.run(job, dir, limit)?;
                let is_second = job.options.iter().any(|own| own == "-gsecond=1");
                let text = match is_second {
                    true => "simulation finished @40ns\n".into(),
                    false => log.text,
                };
                Ok(LogicLog { text, ..log })
            }
        }
        let first = || First(Knows::new(&["p3 => open"], &[]));
        let jobs = [job(&["-gsecond=1"]), job(&[])];
        let own = |jobs: &[LogicJob]| mutate(&first(), jobs, &gate(), Path::new("."));
        assert_eq!(own(&jobs[..1]).unwrap().unwrap().noticed(), 0);
        assert_eq!(own(&jobs).unwrap().unwrap().noticed(), 1);
    }

    #[test]
    fn a_mistake_that_stops_the_simulation_is_noticed() {
        // As a model does that gets a number out of its range.
        let stops = Stops(|| RunStopped("bound check failure".into()).into());
        let own = mutate(&stops, &[job(&[])], &gate(), Path::new(".")).unwrap();
        let own = own.unwrap();
        assert_eq!((own.of, own.noticed()), (8, 8));
        let broken = Stops(|| anyhow::anyhow!("the disk is full"));
        assert!(mutate(&broken, &[job(&[])], &gate(), Path::new(".")).is_err());
    }

    #[test]
    fn a_test_that_fails_anyway_says_nothing() {
        let knows = Knows::new(&["entity"], &[]);
        assert!(tried(&knows, &[job(&[])]).is_none());
        assert_eq!(knows.jobs.lock().unwrap().len(), 1);
    }

    #[test]
    fn only_the_right_connections_write_files_and_they_come_last() {
        let knows = Knows::new(&[], &[]);
        tried(&knows, &[job(&["-gN=3", "--vcd=out.vcd"])]).unwrap();
        let jobs = knows.jobs.into_inner().unwrap();
        assert!(jobs
            .iter()
            .all(|job| job.options.iter().all(|own| own != "--vcd=out.vcd")));
        let right = gate().wiring.vhdl();
        let (last, others) = jobs.split_last().unwrap();
        assert_eq!((&last.files[0].1, &*last.top), (&right, "test"));
        // It ended at 40 ns, so with a mistake it need not go on for 1 ms.
        let times: Vec<&str> = others[1..].iter().map(|job| &*job.time).collect();
        assert!(
            times.contains(&"80ns") && !times.contains(&"1ms"),
            "{times:?}"
        );
        let twins = others.iter().filter(|job| job.top == TWINS);
        assert!(twins.into_iter().all(|job| job.options.is_empty()));
    }

    #[test]
    fn a_long_list_is_cut() {
        let told = |number: usize| Told {
            kind: "open",
            text: number.to_string(),
            parts: Vec::new(),
            pins: Vec::new(),
            nets: Vec::new(),
        };
        let own = Mutation {
            of: 100,
            tried: 60,
            unnoticed: (0..50).map(told).collect(),
            unsure: Vec::new(),
            same: Vec::new(),
            unused: Vec::new(),
        };
        let own = own.json();
        assert_eq!(own["unnoticed"].as_array().unwrap().len(), MOST_LISTED);
        assert_eq!(own["moreUnnoticed"], 10);
        assert_eq!(
            (&own["of"], &own["tried"], &own["noticed"]),
            (&json!(100), &json!(60), &json!(10))
        );
        assert_eq!(own.get("unsure"), None);
    }

    #[test]
    fn work_stops_at_its_time_and_at_an_error() {
        let all = several(20, None, |index| Ok(index * 2)).unwrap();
        assert_eq!(all, (0..20).map(|index| index * 2).collect::<Vec<_>>());
        let none = several(20, Some(Duration::ZERO), Ok).unwrap();
        assert!(none.is_empty());
        let broken = several(20, None, |index| match index {
            3 => bail!("no"),
            _ => Ok(index),
        });
        assert!(broken.is_err());
    }

    #[test]
    fn a_time_is_doubled() {
        assert_eq!(twice("4050ns").unwrap(), "8100ns");
        assert_eq!(twice("1.5us").unwrap(), "3us");
        assert_eq!(twice("0ns"), None);
    }
}
