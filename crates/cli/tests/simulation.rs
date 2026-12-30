//! The test types that ask ngspice, on a project of KiCad.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

/// A copy, because reading the nets of a project leaves files beside it.
struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/crosscheck");
        let dir = std::env::temp_dir().join(format!("pcbcraft-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for file in std::fs::read_dir(fixture).unwrap() {
            let file = file.unwrap();
            // Whoever tried something there left a cache beside the files.
            if file.path().is_file() {
                std::fs::copy(file.path(), dir.join(file.file_name())).unwrap();
            }
        }
        Self(dir)
    }

    /// R2 (4k7) and R1 (10k) divide what is on GPIO1, with 1 uF at the middle.
    fn spec(limits: Value) -> Value {
        json!({
            "project": "board.kicad_pro",
            "schematic": { "R1": {}, "R2": {} },
            "parts": {
                "drive": { "kind": "voltage", "nets": ["GPIO1", "GND"], "step": ["0V", "12V"], "at": "1ms" },
                "filter": { "kind": "capacitor", "nets": ["SIG", "GND"], "value": "1uF", "esr": 0 }
            },
            "time": "40ms",
            "expect": limits
        })
    }

    fn run(&self, limits: Value) -> (Option<i32>, Value) {
        self.run_as("Simulation", Self::spec(limits))
    }

    fn run_as(&self, kind: &str, spec: Value) -> (Option<i32>, Value) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pcbcraft"))
            .args(["tests", "single-run", kind, "--format", "json"])
            .current_dir(&self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(spec.to_string().as_bytes()).unwrap();
        drop(stdin);
        let output = child.wait_with_output().unwrap();
        // A file that cannot run gives no data.
        let report = serde_json::from_slice(&output.stdout).unwrap_or_default();
        (output.status.code(), report)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run with `make test-spice`, although only the nets have to be real.
#[test]
#[ignore = "needs kicad-cli"]
fn without_ngspice_a_run_never_turns_green() {
    let project = Project::new("simulation-missing");
    let tests = project.0.join("tests/pcbcraft");
    std::fs::create_dir_all(&tests).unwrap();
    let write = |name: &str, kind: &str, spec: Value| {
        let file = json!({ "type": kind, "spec": spec });
        std::fs::write(tests.join(name), file.to_string()).unwrap();
    };
    write(
        "angles.json",
        "RoutingAngles",
        json!({ "project": "../../board.kicad_pro" }),
    );
    let mut spec = Project::spec(json!({ "level": { "signal": "SIG", "max": "9V" } }));
    spec["project"] = "../../board.kicad_pro".into();
    write("hold.json", "Simulation", spec);
    let run = |more: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pcbcraft"));
        command.args(["tests", "run"]).args(more);
        command
            .env("NGSPICE", "/there/is/no/ngspice")
            .current_dir(&project.0);
        let output = command.output().unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        (output.status.code(), text)
    };
    let (code, text) = run(&["--save-baseline", "known.json", "--junit-xml", "junit.xml"]);
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("because there is no program /there/is/no/ngspice: Simulation: hold\n  install ngspice, or set the variable NGSPICE"),
        "{text}"
    );
    let junit = std::fs::read_to_string(project.0.join("junit.xml")).unwrap();
    assert!(junit.contains("failures=\"0\" errors=\"1\""), "{junit}");

    let (code, text) = run(&["--baseline", "known.json", "--format", "json"]);
    let report: Value = serde_json::from_str(&text).unwrap();
    assert_eq!((code, &report["ok"]), (Some(1), &json!(false)), "{report}");
    assert_eq!(report["missing"][0]["program"], "ngspice", "{report}");
    assert_eq!(report["missing"][0]["tests"], json!(["Simulation: hold"]));
    assert_eq!(report["findings"][0]["needs"], "ngspice", "{report}");
    assert_eq!(report["summary"]["withoutResult"], 1, "{report}");
}

/// Run with `make test-spice`.
#[test]
#[ignore = "needs ngspice and kicad-cli"]
fn ngspice_holds_a_circuit_against_its_limits() {
    let project = Project::new("simulation-limits");
    // 12 V · 10 / 14.7 is 8.163 V.
    let limits = json!({
        "early": { "signal": "SIG", "max": "0.01V", "to": "1ms" },
        "level": { "signal": "SIG", "max": "8.17V" },
        "settled": { "signal": "SIG", "min": "8.16V", "from": "35ms" }
    });
    let (code, report) = project.run(limits);
    assert_eq!(code, Some(0), "{report}");
    let notes = report["tests"][0]["notes"].to_string();
    assert!(notes.contains("not simulated: on GPIO1"), "{report}");

    let limits = json!({
        "level": { "signal": "SIG", "max": "8V" },
        // 12 V over 4.7 kΩ while the capacitor is empty.
        "surge": { "signal": "I(filter)", "max": "2mA" }
    });
    let (code, report) = project.run(limits);
    assert_eq!(code, Some(1), "{report}");
    let findings = report["findings"].as_array().unwrap();
    for (name, value, limit, unit) in [
        ("level", 12.0 * 10.0 / 14.7, 8.0, "V"),
        ("surge", 12.0 / 4700.0, 0.002, "A"),
    ] {
        let own = findings.iter().find(|own| own["subtest"] == name).unwrap();
        let found = own["value"].as_f64().unwrap();
        assert!((found - value).abs() < value * 1e-3, "{own}");
        assert_eq!((&own["limit"], &own["unit"]), (&json!(limit), &json!(unit)));
    }
}

/// Run with `make test-spice`. The filter is that of a review, which calculated
/// its numbers by hand too: 2.2 uH and 100 nF, with 50 ohms behind them.
#[test]
#[ignore = "needs ngspice and kicad-cli"]
fn ngspice_finds_the_resonance_of_a_filter() {
    let project = Project::new("response");
    let spec = |damping: bool| {
        let mut parts = json!({
            "noise": { "kind": "voltage", "nets": ["source", "GND"], "value": 0 },
            "inside": { "kind": "resistor", "nets": ["source", "in"], "value": 1 },
            "coil": { "kind": "inductor", "nets": ["in", "port"], "value": "2.2uH", "resistance": "50mΩ" },
            "shunt": { "kind": "capacitor", "nets": ["port", "GND"], "value": "100nF", "esr": "10mΩ", "esl": "1nH" },
            "feed": { "kind": "inductor", "nets": ["port", "GND"], "value": "50uH", "resistance": "0.1Ω" },
            "coupling": { "kind": "capacitor", "nets": ["port", "rx"], "value": "100nF", "esr": "20mΩ", "esl": "1nH" },
            "receiver": { "kind": "resistor", "nets": ["rx", "GND"], "value": 50 }
        });
        let mut filter = vec!["coil", "shunt"];
        if damping {
            parts["damping"] = json!({ "kind": "capacitor", "nets": ["port", "GND"], "value": "470nF", "esr": "4.7Ω", "esl": "1nH" });
            filter.push("damping");
        }
        let question = |more: Value| {
            let mut own = json!({ "gain": "rx", "source": "noise", "without": filter, "from": "100kHz", "to": "10MHz" });
            own.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            own
        };
        json!({
            "project": "board.kicad_pro",
            "parts": parts,
            "expect": {
                "anywhere": question(json!({ "max": "0dB" })),
                "converter": question(json!({ "max": "-20dB", "harmonics_of": "1MHz" }))
            }
        })
    };
    // At 1 MHz it is 17.6 dB without the damping branch and 18.5 dB with it.
    for (damping, wanted) in [
        (false, &[("anywhere", 10.17), ("converter", -17.6)][..]),
        (true, &[("converter", -18.5)]),
    ] {
        let (code, report) = project.run_as("FrequencyResponse", spec(damping));
        assert_eq!(code, Some(1), "{report}");
        let findings = report["findings"].as_array().unwrap();
        assert_eq!(findings.len(), wanted.len(), "{report}");
        for (name, value) in wanted {
            let own = findings.iter().find(|own| own["subtest"] == *name).unwrap();
            let found = own["value"].as_f64().unwrap();
            assert!((found - value).abs() < 0.05, "{own}");
            assert_eq!(own["unit"], "dB", "{own}");
        }
        let has_peak = report.to_string().contains(" at 339 kHz");
        assert_eq!(has_peak, !damping, "{report}");
    }

    let mut spec = spec(true);
    spec["expect"]["converter"]["harmonics_of"] = "U77".into();
    let (code, _) = project.run_as("FrequencyResponse", spec);
    assert_eq!(code, Some(2));
}
