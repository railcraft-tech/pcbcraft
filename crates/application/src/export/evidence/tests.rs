use std::time::Duration;

use pcbcraft_domain::chart::Chart;
use serde_json::{json, Value};

use super::*;
use crate::ports::{
    BrokenFile, Finding, Held, Limit, NoResult, ProgramMissing, TestLine, TestStatus, Unanswered,
};
use crate::validate::{RunReport, RunTotals};

fn line(test: &str, file: &str, name: &str, status: TestStatus) -> TestLine {
    TestLine {
        group: test.into(),
        file: file.into(),
        name: name.into(),
        subtest: name != file,
        status,
        duration: Duration::ZERO,
        details: Vec::new(),
        notes: Vec::new(),
        findings: Vec::new(),
        held: Vec::new(),
        charts: Vec::new(),
    }
}

fn ngspice() -> ProgramMissing {
    ProgramMissing {
        name: "ngspice",
        what: "there is no program ngspice".into(),
        hint: "install ngspice".into(),
    }
}

/// One of everything that a run can end with.
fn evidence() -> Evidence {
    let above = Finding::new(TestStatus::Failed, "VIN is 30 V at 10 µs, above 25 V")
        .measured(30.0, 25.0, "V");
    let unknown = Finding::from("there is no program ngspice").no_result(&ngspice());
    let far = Finding::new(TestStatus::Warning, "SPI_CLK via far from ground");
    let not_asked =
        Finding::new(TestStatus::Failed, "the supplier does not answer").no_result(NoResult::Error);
    let lines = vec![
        TestLine {
            held: vec![Held {
                what: "V(a|b)".into(),
                value: 0.0,
                limit: Limit::Max(25.0),
                unit: "V",
            }],
            notes: vec!["not simulated: U1".into()],
            ..line("Simulation", "plug", "level V(a|b) 0 V", TestStatus::Passed)
        },
        TestLine {
            findings: vec![above, not_asked],
            notes: vec!["not simulated: U1".into()],
            ..line("Simulation", "plug", "peak VIN", TestStatus::Failed)
        },
        TestLine {
            findings: vec![unknown],
            ..line("Simulation", "hold", "hold", TestStatus::Failed)
        },
        TestLine {
            findings: vec![far],
            ..line("EMCValidator", "emc", "return-path", TestStatus::Warning)
        },
        TestLine {
            notes: vec!["disabled".into()],
            ..line("EMCValidator", "emc", "esd-path", TestStatus::Skipped)
        },
        TestLine {
            notes: vec!["off by default".into()],
            ..line("EMCValidator", "emc", "harmonic-limits", TestStatus::Off)
        },
        line("VoltageRating", "caps", "C1 3.3V", TestStatus::Passed),
        line("NetNames", "nets", "/A", TestStatus::Passed),
        line("NetNames", "nets", "/B", TestStatus::Passed),
    ];
    let totals = RunTotals {
        tests: lines.len() - 1,
        failed: 2,
        warnings: 1,
        skipped: 1,
        without_result: 2,
        broken: vec![BrokenFile {
            file: "rails".into(),
            problems: vec!["no net '/VBAT'".into()],
        }],
        unanswered: vec![Unanswered {
            program: ngspice(),
            tests: vec!["Simulation: hold".into()],
        }],
        ..RunTotals::default()
    };
    let run = RunReport::new(lines, &totals, None);
    let mut own = Evidence::new("board".into(), "2026-12-30T17:52:06Z".into(), run);
    own.asked = Asked {
        directory: "tests/pcbcraft".into(),
        only: Some("the group quick".into()),
        tests: Vec::new(),
        not_run: vec!["drc".into()],
    };
    own.files = vec![FileState::of("board.kicad_pcb".into(), Some(b"abc"))];
    own.programs = vec![
        ProgramState {
            name: "KiCad".into(),
            version: Some("10.0.9".into()),
            ..ProgramState::default()
        },
        ProgramState {
            name: "ngspice".into(),
            missing: Some("there is no program ngspice".into()),
            ..ProgramState::default()
        },
    ];
    own.documents = vec![
        Document {
            name: "radiated emissions".into(),
            ..Document::default()
        },
        Document {
            name: "discharge at J1".into(),
            file: Some("lab/esd.pdf".into()),
            sha256: Some(sha256_hex(b"report")),
        },
    ];
    own
}

/// The text of a section, up to the next one.
fn section<'a>(page: &'a str, title: &str) -> &'a str {
    let (_, rest) = page
        .split_once(&format!("\n## {title}\n"))
        .unwrap_or_else(|| panic!("no section {title} in {page}"));
    rest.split("\n## ").next().unwrap()
}

#[test]
fn nothing_that_a_run_ends_with_is_left_out() {
    let page = evidence().page();
    let failed = section(&page, "Failed");
    assert!(failed.contains("- **Simulation.peak** in plug\n"), "{page}");
    assert!(failed.contains("  - VIN is 30 V at 10 µs, above 25 V\n"));
    assert!(failed.contains("  - no result: the supplier does not answer\n"));
    let unknown = section(&page, "Without a result");
    assert!(
        unknown.contains("- **Simulation** in hold: there is no program ngspice\n"),
        "{page}"
    );
    assert!(!failed.contains("in hold"), "{page}");
    for (title, text) in [
        (
            "Missing programs",
            "install ngspice. It is for Simulation: hold",
        ),
        ("Test files that could not run", "**rails**: no net '/VBAT'"),
        (
            "Documents that are not there",
            "**radiated emissions**: no document yet",
        ),
        ("Not part of this run", "- drc"),
        ("Warnings", "SPI_CLK via far from ground"),
        ("Skipped", "**EMCValidator.esd-path** in emc: disabled\n"),
        (
            "Nobody asked for",
            "**EMCValidator.harmonic-limits** in emc: off by default\n",
        ),
        (
            "In order",
            "| Simulation.level | plug | V(a\\|b): 0 V, at most 25 V |",
        ),
        ("In order", "| VoltageRating.C1 | caps | 3.3V |"),
        ("In order", "| NetNames | nets | 2 lines, nothing found |"),
        (
            "What the tests say about themselves",
            "- not simulated: U1 (Simulation.level, Simulation.peak)\n",
        ),
        ("Documents", "| discharge at J1 | lab/esd.pdf | `"),
        ("Files", "| board.kicad_pcb |  |  | `ba7816bf"),
        (
            "Programs",
            "- KiCad: 10.0.9\n- ngspice: there is no program ngspice\n",
        ),
    ] {
        assert!(section(&page, title).contains(text), "{title}: {page}");
    }
}

#[test]
fn each_curve_gets_a_picture_with_a_name_of_its_own() {
    let chart = || Chart::over_time(Some("level V(a)".into()), Vec::new());
    let mut own = evidence();
    assert!(!own.page().contains("## Charts"));
    own.run.tests[0].charts = vec![chart(), chart()];
    own.run.tests[0].name.subtest = Some("a/b".into());
    own.run.tests[1].charts = vec![chart()];
    own.run.tests[1].name.subtest = Some("A:b".into());
    own.picture_in("board charts");
    assert_eq!(
        section(&own.page(), "Charts")
            .lines()
            .skip(3)
            .collect::<Vec<_>>(),
        [
            "![Simulation.a/b in plug](<board charts/plug-a-b.png>)",
            "",
            "![Simulation.a/b in plug](<board charts/plug-a-b-2.png>)",
            "",
            "![Simulation.A:b in plug](<board charts/plug-A-b-3.png>)",
        ]
    );
    let data = serde_json::to_value(own).unwrap();
    assert_eq!(
        data["pictures"][2],
        json!({
            "test": "Simulation", "subtest": "A:b", "file": "plug",
            "picture": "board charts/plug-A-b-3.png"
        })
    );
}

#[test]
fn a_test_without_a_result_is_no_failure_of_the_board() {
    assert_eq!(
        evidence().summary(),
        "8 tests: 1 failed, 1 without a result, 1 with a warning, 1 skipped, 4 in order. 1 test file could not run"
    );
}

#[test]
fn what_nobody_measured_is_no_number() {
    let data = serde_json::to_value(evidence()).unwrap();
    let tests = data["run"]["tests"].as_array().unwrap();
    assert_eq!(tests.len(), 9);
    // A measured zero is a value.
    assert_eq!(tests[0]["held"][0]["value"], 0.0);
    let of = |file: &str| tests.iter().find(|own| own["file"] == file).unwrap();
    assert_eq!(of("hold")["noResult"], true);
    assert_eq!(of("hold").get("held"), None);
    assert_eq!(of("caps").get("held"), None);
    let findings = data["run"]["findings"].as_array().unwrap();
    let hold = findings.iter().find(|own| own["file"] == "hold").unwrap();
    assert_eq!((hold.get("value"), hold.get("limit")), (None, None));
    assert_eq!(data["programs"][1].get("version"), None);
    assert_eq!(data["documents"][0], json!({"name": "radiated emissions"}));
    assert!(!data.to_string().contains("null"), "{data}");
}

/// These words would say more than any calculation can.
#[test]
fn the_page_claims_nothing() {
    let page = evidence().page().to_lowercase();
    let mut words = page.split(|own: char| !own.is_alphanumeric());
    let claims = [
        "ce",
        "compliant",
        "complies",
        "conformity",
        "certified",
        "passes",
        "passed",
    ];
    assert_eq!(words.find(|own| claims.contains(own)), None, "{page}");
    assert!(page.contains("for the manufacturer to decide"));
}

#[test]
fn a_file_that_changed_during_the_run_makes_every_result_doubtful() {
    let mut own = evidence();
    own.files[0].compare(Some(b"abc"));
    assert!(own.is_of_one_state());
    own.files[0].compare(Some(b"abcd"));
    assert!(!own.is_of_one_state());
    let page = own.page();
    let unsure = section(&page, "Files in an uncertain state");
    assert!(
        unsure.contains("**board.kicad_pcb** changed while"),
        "{page}"
    );
    let data: Value = serde_json::to_value(own).unwrap();
    assert_eq!(data["files"][0]["changed"], true);
}

#[test]
fn a_name_from_the_design_is_no_markup() {
    let mut own = evidence();
    let text = "/_A_ on ~{RESET} | <b>\nSPI_CLK [x](y)";
    own.run.findings[0].finding.text = text.into();
    let page = own.page();
    assert!(
        page.contains(r"/\_A\_ on \~{RESET} \| \<b\> SPI_CLK \[x\](y)"),
        "{page}"
    );
}

#[test]
fn a_long_list_is_counted_and_not_cut_in_silence() {
    let mut via = line("DRCValidator", "drc", "drc", TestStatus::Failed);
    let texts = (0..25).map(|number| format!("via {number}"));
    via.findings = texts.map(Finding::from).collect();
    let rows = (0..30).map(|own| {
        let name = format!("C{own} 16V");
        line("VoltageRating", "caps", &name, TestStatus::Passed)
    });
    let angles = (0..14).map(|own| {
        let mut net = line(
            "RoutingAngles",
            "angles",
            &format!("N{own}"),
            TestStatus::Warning,
        );
        let texts = (0..5).map(|number| format!("angle {own}.{number}"));
        net.findings = texts
            .map(|text| Finding::new(TestStatus::Warning, text))
            .collect();
        net
    });
    let lines = std::iter::once(via).chain(rows).chain(angles).collect();
    let run = RunReport::new(lines, &RunTotals::default(), None);
    let page = Evidence::new("board".into(), "now".into(), run).page();
    assert!(
        page.contains("  - via 9\n  - and 15 more, in the JSON file\n"),
        "{page}"
    );
    assert!(
        page.contains("| VoltageRating | caps | 10 more, in the JSON file |"),
        "{page}"
    );
    let warnings = section(&page, "Warnings");
    assert!(
        warnings.contains("  - angle 9.2\n  - and 2 more, in the JSON file\n- 4 more of **RoutingAngles** in angles, in the JSON file\n"),
        "{page}"
    );
}
