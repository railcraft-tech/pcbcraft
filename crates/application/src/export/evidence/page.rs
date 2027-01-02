//! The record as a page for a person, in Markdown. What needs attention comes
//! first, and everything that is cut here is in the data.

use pcbcraft_domain::chart::labelled;

use super::{Document, Evidence, FileState, ProgramState};
use crate::ports::{Held, Limit, TestStatus};
use crate::validate::{FoundIn, TestName, TestResult};

/// Findings of one test that are shown.
const FINDINGS: usize = 10;
/// The same for a test that does not fail, and how many such tests of one file.
const WARNINGS: (usize, usize) = (3, 10);
/// Lines of one test file that are shown among those in order.
const LINES: usize = 20;
/// Tests that are named behind a remark.
const NAMES: usize = 4;

/// What came out of one test. Unlike its status, this keeps apart what is wrong
/// with the design and what nobody found out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Failed,
    NoResult,
    Warning,
    Skipped,
    /// It is off until somebody asks for it. No test of this run.
    Off,
    InOrder,
}

/// A test with what it found.
struct Told<'a> {
    test: &'a TestResult,
    findings: Vec<&'a FoundIn>,
    answer: Answer,
}

impl<'a> Told<'a> {
    fn new(test: &'a TestResult, all: &'a [FoundIn]) -> Self {
        let findings: Vec<_> = all.iter().filter(|own| own.name == test.name).collect();
        let is_real = |own: &&&FoundIn| own.finding.no_result.is_none();
        // A test can look at a part of the design and know nothing of the rest.
        let found_nothing = !findings.iter().any(|own| is_real(&own));
        let answer = match test.status {
            TestStatus::Skipped => Answer::Skipped,
            TestStatus::Off => Answer::Off,
            _ if test.no_result && found_nothing => Answer::NoResult,
            TestStatus::Failed => Answer::Failed,
            TestStatus::Warning => Answer::Warning,
            TestStatus::Passed => Answer::InOrder,
        };
        Self {
            test,
            findings,
            answer,
        }
    }

    fn title(&self) -> String {
        format!(
            "**{}** in {}",
            literal(&title(&self.test.name)),
            literal(&self.test.name.file)
        )
    }

    /// The test with what it found, one thing on each line, and at most so many.
    fn list(&self, most: usize) -> String {
        let text = |own: &&FoundIn| {
            let unknown = own.finding.no_result.is_some() && self.answer != Answer::NoResult;
            let mark = if unknown { "no result: " } else { "" };
            format!("{mark}{}", literal(&own.finding.told()))
        };
        if let [one] = self.findings.as_slice() {
            return format!("- {}: {}\n", self.title(), text(one));
        }
        let mut out = format!("- {}\n", self.title());
        for own in self.findings.iter().take(most) {
            out += &format!("  - {}\n", text(own));
        }
        let more = self.findings.len().saturating_sub(most);
        if more > 0 {
            out += &format!("  - and {more} more, in the JSON file\n");
        }
        out
    }

    /// Whether both are lines of one test in one file.
    fn is_beside(&self, other: &Self) -> bool {
        let [one, other] = [self, other].map(|own| &own.test.name);
        (&one.test, &one.file) == (&other.test, &other.file)
    }

    fn has_run(&self) -> bool {
        !matches!(self.answer, Answer::Skipped | Answer::Off)
    }

    /// A test that did not run, with what it says of the reason.
    fn left_out(&self) -> String {
        let why = self
            .test
            .notes
            .iter()
            .map(|own| format!(": {}", literal(own)));
        format!("- {}{}\n", self.title(), why.collect::<String>())
    }

    /// What it measured, or `None` when it says no more than that all is in order.
    fn measured(&self) -> Option<String> {
        if !self.test.held.is_empty() {
            let held: Vec<String> = self.test.held.iter().map(held).collect();
            return Some(held.join("<br>"));
        }
        let line = self.test.line.as_deref()?;
        let name = self.test.name.subtest.as_deref().unwrap_or_default();
        let line = line.strip_prefix(name).unwrap_or(line).trim();
        Some(literal(line))
    }
}

impl Evidence {
    /// `15 tests: 1 failed, 2 without a result, 12 in order`.
    pub fn summary(&self) -> String {
        let told = self.told();
        let count = |answer| told.iter().filter(|own| own.answer == answer).count();
        let counts = [
            (count(Answer::Failed), "failed"),
            (count(Answer::NoResult), "without a result"),
            (count(Answer::Warning), "with a warning"),
            (count(Answer::Skipped), "skipped"),
            (count(Answer::InOrder), "in order"),
        ];
        let counts = counts.into_iter().filter(|(count, _)| *count > 0);
        let counts: Vec<String> = counts
            .map(|(count, what)| format!("{count} {what}"))
            .collect();
        let mut out = plural(told.len() - count(Answer::Off), "test");
        if !counts.is_empty() {
            out += &format!(": {}", counts.join(", "));
        }
        let broken = self.run.broken.len();
        if broken > 0 {
            out += &format!(". {} could not run", plural(broken, "test file"));
        }
        out
    }

    /// The whole record for a person.
    pub fn page(&self) -> String {
        let told = self.told();
        let mut out = self.head();
        for (answer, title, meaning) in [
            (
                Answer::Failed,
                "Failed",
                "These tests found something beyond their limits.",
            ),
            (
                Answer::NoResult,
                "Without a result",
                "Nobody knows what these tests would find. That says nothing about the board, good or bad.",
            ),
        ] {
            section(&mut out, title, meaning, &lists(&told, answer));
        }
        for (title, meaning, items) in self.gaps() {
            section(&mut out, title, meaning, &items);
        }
        let meaning =
            "These tests found something that does not make them fail. Somebody has to judge it.";
        section(&mut out, "Warnings", meaning, &warnings(&told));
        for (answer, title, meaning) in [
            (
                Answer::Skipped,
                "Skipped",
                "What these would find is not known here: `tests.skipped` in `pcbcraft.yaml` names them, or the file of the test turns them off. Somebody has to say why.",
            ),
            (
                Answer::Off,
                "Nobody asked for",
                "What these would find is not known here either: they are off until the file of a test turns them on, and they do not count as tests.",
            ),
        ] {
            let own = told.iter().filter(|own| own.answer == answer);
            let own: Vec<String> = own.map(Told::left_out).collect();
            section(&mut out, title, meaning, &own);
        }
        out += &in_order(&told);
        section(
            &mut out,
            "Charts",
            "What the tests calculated or read, each with the limit that it is held against. They are of the same run.",
            &self.charts(),
        );
        section(
            &mut out,
            "What the tests say about themselves",
            "Mostly what they leave out or assume.",
            &remarks(&told),
        );
        out += &self.state();
        out
    }

    fn charts(&self) -> Vec<String> {
        let pictures = self.pictures.iter().enumerate();
        let pictures = pictures.map(|(index, own)| {
            let gap = if index == 0 { "" } else { "\n" };
            // What it shows stands in the picture. The caption says which test it is.
            let name = format!("{} in {}", title(&own.name), own.name.file);
            format!("{gap}![{}](<{}>)\n", literal(&name), own.picture)
        });
        pictures.collect()
    }

    fn told(&self) -> Vec<Told<'_>> {
        let tests = self.run.tests.iter();
        tests
            .map(|test| Told::new(test, &self.run.findings))
            .collect()
    }

    fn head(&self) -> String {
        let made = self.made.replace('T', " ").replace('Z', " UTC");
        let asked = match &self.asked.only {
            Some(only) => format!("only {}, from {}", only, self.asked.directory),
            None => format!("every test in {}", self.asked.directory),
        };
        format!(
            "# What was calculated and checked: {}\n\n\
             {}.\n\n\
             Run on {made}: {}. The limits stand in the files of the tests, and all of it in the JSON file of the same run.\n\n\
             This page records calculations and checks of the design files. It is no measurement, and what no test asks does not stand here. It does not say whether the product meets a law or a standard: that is for the manufacturer to decide.\n",
            literal(&self.name),
            self.summary(),
            literal(&asked),
        )
    }

    /// What is missing from this record, each with a title and what it means.
    fn gaps(&self) -> [(&'static str, &'static str, Vec<String>); 5] {
        let broken = self.run.broken.iter().map(|own| {
            let problems = own.problems.join("; ");
            format!("- **{}**: {}\n", literal(&own.file), literal(&problems))
        });
        let unsure = self.files.iter().filter_map(|file| {
            let why = match file {
                FileState { changed: true, .. } => "changed while the tests ran, so nobody knows which state a result belongs to. Make this record again",
                FileState { sha256: None, .. } => "could not be read",
                FileState { open_in_kicad: true, .. } => "is open in KiCad, or KiCad left its lock file behind. What was not saved there is not tested",
                _ => return None,
            };
            Some(format!("- **{}** {why}\n", literal(&file.path)))
        });
        let open = self.documents.iter().filter_map(|own| {
            let name = literal(&own.name);
            match own {
                Document { file: None, .. } => Some(format!("- **{name}**: no document yet\n")),
                Document {
                    file: Some(file),
                    sha256: None,
                    ..
                } => Some(format!("- **{name}**: {} is not there\n", literal(file))),
                _ => None,
            }
        });
        let not_run = self.asked.not_run.iter();
        let not_run = not_run.map(|own| format!("- {}\n", literal(own)));
        let missing = self.run.missing.iter();
        let missing = missing.map(|own| {
            let tests = literal(&own.tests.join(", "));
            format!(
                "- **{}**: {}. It is for {tests}\n",
                own.program,
                literal(&own.hint)
            )
        });
        [
            (
                "Missing programs",
                "With them, the tests above that need them would have a result.",
                missing.collect(),
            ),
            (
                "Test files that could not run",
                "They are not among the counted tests.",
                broken.collect(),
            ),
            (
                "Files in an uncertain state",
                "",
                unsure.collect(),
            ),
            (
                "Documents that are not there",
                "`product.documents` in `pcbcraft.yaml` names them, because no test of pcbcraft can show what they show.",
                open.collect(),
            ),
            (
                "Not part of this run",
                "These test files lie beside the others and were not asked.",
                not_run.collect(),
            ),
        ]
    }

    /// Which files and programs the results belong to.
    fn state(&self) -> String {
        let mut out = String::new();
        let there = |own: &&Document| own.sha256.is_some();
        let documents = self.documents.iter().filter(there).map(|own| {
            let file = literal(own.file.as_deref().unwrap_or_default());
            let sum = own.sha256.as_deref().unwrap_or_default();
            format!("| {} | {file} | `{sum}` |\n", literal(&own.name))
        });
        let meaning = "pcbcraft did not read them. Whether they show what their name says is for a person to judge.";
        table(
            &mut out,
            "Documents",
            meaning,
            "| What it is about | File | SHA-256 |\n|---|---|---|\n",
            documents.collect(),
        );
        let files = self.files.iter().map(|own| {
            let title = own.title.clone().unwrap_or_default();
            let sum = own.sha256.as_ref().map(|own| format!("`{own}`"));
            format!(
                "| {} | {} | {} | {} |\n",
                literal(&own.path),
                literal(&title.revision),
                literal(&title.date),
                sum.unwrap_or("could not be read".into())
            )
        });
        table(
            &mut out,
            "Files",
            "As they were when the run began. Revision and date are those of the title block. The libraries of KiCad and what a supplier answered are not in this list.",
            "| File | Revision | Date | SHA-256 |\n|---|---|---|---|\n",
            files.collect(),
        );
        let programs = self.programs.iter().map(program);
        section(
            &mut out,
            "Programs",
            "What the tests could ask. Which of them a test needs stands in the guide of its type.",
            &programs.collect::<Vec<_>>(),
        );
        out
    }
}

fn title(name: &TestName) -> String {
    match &name.subtest {
        Some(subtest) => format!("{}.{subtest}", name.test),
        None => name.test.clone(),
    }
}

fn lists(told: &[Told], answer: Answer) -> Vec<String> {
    let own = told.iter().filter(|own| own.answer == answer);
    own.map(|own| own.list(FINDINGS)).collect()
}

/// Those of one test in one file stand together, and a long row of them is counted.
fn warnings(told: &[Told]) -> Vec<String> {
    let own = told.iter().filter(|own| own.answer == Answer::Warning);
    let own: Vec<&Told> = own.collect();
    let (findings, tests) = WARNINGS;
    let mut out = Vec::new();
    for group in own.chunk_by(|one, other| one.is_beside(other)) {
        out.extend(group.iter().take(tests).map(|own| own.list(findings)));
        let more = group.len().saturating_sub(tests);
        if more > 0 {
            let first = &group[0].test.name;
            let (test, file) = (literal(&first.test), literal(&first.file));
            out.push(format!(
                "- {more} more of **{test}** in {file}, in the JSON file\n"
            ));
        }
    }
    out
}

/// `VIN: 24 V, at most 25 V`.
fn held(own: &Held) -> String {
    let (side, limit) = match own.limit {
        Limit::Min(limit) => ("at least", limit),
        Limit::Max(limit) => ("at most", limit),
    };
    let mut texts = [own.value, limit].map(|number| labelled(number, own.unit));
    if texts[0] == texts[1] && own.value != limit {
        texts = [own.value, limit].map(|number| format!("{number} {}", own.unit));
    }
    let [value, limit] = texts;
    format!("{}: {value}, {side} {limit}", literal(&own.what))
}

/// The tests that found nothing, by their files. Those that say no number are
/// only counted.
fn in_order(told: &[Told]) -> String {
    let mut out = String::new();
    let mut rows = Vec::new();
    let own: Vec<&Told> = told
        .iter()
        .filter(|own| own.answer == Answer::InOrder)
        .collect();
    for group in own.chunk_by(|one, other| one.is_beside(other)) {
        let first = &group[0].test.name;
        let (test, file) = (literal(&first.test), literal(&first.file));
        let row = |(what, text): (String, String)| format!("| {what} | {file} | {text} |\n");
        let (silent, measured): (Vec<&Told>, Vec<&Told>) =
            group.iter().partition(|own| own.measured().is_none());
        let shown = measured.iter().take(LINES).map(|own| {
            let text = own.measured().unwrap_or_default();
            (literal(&title(&own.test.name)), text)
        });
        rows.extend(shown.map(row));
        let more = measured.len().saturating_sub(LINES);
        if more > 0 {
            rows.push(row((
                test.clone(),
                format!("{more} more, in the JSON file"),
            )));
        }
        match silent.as_slice() {
            [] => {}
            [one] => rows.push(row((
                literal(&title(&one.test.name)),
                "nothing found".into(),
            ))),
            all => rows.push(row((
                test.clone(),
                format!("{} lines, nothing found", all.len()),
            ))),
        }
    }
    table(
        &mut out,
        "In order",
        "These tests found nothing beyond their limits. That says nothing about what they do not look at.",
        "| Test | File | What it measured, or found |\n|---|---|---|\n",
        rows,
    );
    out
}

/// Each remark once, with the tests that make it.
fn remarks(told: &[Told]) -> Vec<String> {
    let mut all: Vec<(&str, Vec<String>)> = Vec::new();
    for own in told.iter().filter(|own| own.has_run()) {
        for note in &own.test.notes {
            let name = title(&own.test.name);
            match all.iter_mut().find(|(text, _)| text == note) {
                Some((_, names)) => names.push(name),
                None => all.push((note, vec![name])),
            }
        }
    }
    let remark = |(note, names): (&str, Vec<String>)| {
        let more = names.len().saturating_sub(NAMES);
        let mut own = names[..names.len() - more].join(", ");
        if more > 0 {
            own += &format!(" and {more} more");
        }
        format!("- {} ({})\n", literal(note), literal(&own))
    };
    all.into_iter().map(remark).collect()
}

fn program(own: &ProgramState) -> String {
    let what = match own {
        ProgramState {
            missing: Some(why), ..
        } => literal(why),
        ProgramState {
            version: Some(version),
            sha256,
            ..
        } => {
            let sum = sha256.as_ref().map(|own| format!(", SHA-256 `{own}`"));
            format!("{}{}", literal(version), sum.unwrap_or_default())
        }
        _ => "its version is not known".into(),
    };
    format!("- {}: {what}\n", own.name)
}

/// Nothing at all when there are no items.
fn section(out: &mut String, title: &str, meaning: &str, items: &[String]) {
    if items.is_empty() {
        return;
    }
    *out += &format!("\n## {title}\n\n");
    if !meaning.is_empty() {
        *out += &format!("{meaning}\n\n");
    }
    *out += &items.concat();
}

fn table(out: &mut String, title: &str, meaning: &str, head: &str, rows: Vec<String>) {
    if !rows.is_empty() {
        section(out, title, meaning, &[head.to_string(), rows.concat()]);
    }
}

fn plural(count: usize, what: &str) -> String {
    let ending = if count == 1 { "" } else { "s" };
    format!("{count} {what}{ending}")
}

/// A text from the design or a program, as it is. Nothing in it is markup, and it
/// stays on one line and in one cell.
fn literal(text: &str) -> String {
    let letters: Vec<char> = text.chars().collect();
    let is_word = |at: Option<usize>| {
        let own = at.and_then(|at| letters.get(at));
        own.is_some_and(|own| own.is_alphanumeric())
    };
    let mut out = String::new();
    for (at, own) in letters.iter().enumerate() {
        // Between letters, as in SPI_CLK, a line below is only a line.
        let is_inside = is_word(at.checked_sub(1)) && is_word(Some(at + 1));
        match own {
            '\r' => {}
            '\n' | '\t' => out.push(' '),
            '_' if is_inside => out.push('_'),
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|' | '~' | '&' | '#' => {
                out.extend(['\\', *own]);
            }
            _ => out.push(*own),
        }
    }
    out
}
