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
    // A test that passed says its value and its limit too.
    let level = &report["tests"][1];
    assert_eq!(level["held"][0]["max"], 8.17, "{report}");
    let held = level["held"][0]["value"].as_f64().unwrap();
    assert!((held - 8.163).abs() < 1e-3, "{report}");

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

/// Run with `make test-spice`. The first two circuits are those of a review.
#[test]
#[ignore = "needs ngspice and kicad-cli"]
fn ngspice_disturbs_a_port() {
    let project = Project::new("port");
    let run = |spec: &Value| project.run_as("PortImmunity", spec.clone());
    let values = |report: &Value| -> Vec<(String, f64)> {
        let findings = report["findings"].as_array().unwrap();
        let row = |own: &Value| {
            let text = own["message"].as_str().unwrap().to_string();
            (text, own["value"].as_f64().unwrap())
        };
        findings.iter().map(row).collect()
    };

    // 5 V less 0.2 A · (50 mΩ + 2 ms / 470 uF).
    let mut spec = json!({
        "project": "board.kicad_pro",
        "port": { "pin": "R2.2", "supply": "5.35V", "supply_ohms": "0.25Ω" },
        "parts": {
            "block": { "kind": "diode", "nets": ["GPIO1", "5V_OUT"], "forward": 0.3, "at": 0.2 },
            "hold": { "kind": "capacitor", "nets": ["5V_OUT", "GND"], "value": "470uF", "esr": "50mΩ" },
            "load": { "kind": "current", "nets": ["5V_OUT", "GND"], "value": 0.2 }
        },
        "events": { "interruption": { "kind": "dip", "for": "2ms" } },
        "expect": {
            "rail": { "signal": "5V_OUT", "min": "4.5V" },
            "reset": { "signal": "5V_OUT", "below": "4.5V", "longest": "0.5ms" }
        }
    });
    let (code, report) = run(&spec);
    assert_eq!(code, Some(1), "{report}");
    let found = values(&report);
    assert!((found[0].1 - 4.138).abs() < 0.002, "{report}");
    assert!((found[1].1 - 908e-6).abs() < 3e-6, "{report}");
    spec["parts"]["hold"]["value"] = "1000uF".into();
    let (code, report) = run(&spec);
    assert_eq!(code, Some(0), "{report}");
    let held = report["tests"][0]["held"].as_array().unwrap();
    assert_eq!((held.len(), &held[0]["min"]), (2, &json!(4.5)), "{report}");

    // More inductance behind the clamp is more voltage at the pin.
    let mut spec = json!({
        "project": "board.kicad_pro",
        "port": { "pin": "R2.2" },
        "parts": {
            "tvs": { "kind": "diode", "nets": ["clamp", "GPIO1"], "forward": 0.9, "at": 1, "breakdown": 6, "clamp": 8, "clamp_at": 2, "capacitance": "20pF" },
            "loop": { "kind": "inductor", "nets": ["clamp", "GND"], "value": "0.5nH", "resistance": "50mΩ" },
            "series": { "kind": "resistor", "nets": ["GPIO1", "pin"], "value": 33 },
            "bias": { "kind": "resistor", "nets": ["pin", "GND"], "value": "100kΩ" },
            "input": { "kind": "capacitor", "nets": ["pin", "GND"], "value": "5pF", "esr": "1Ω" }
        },
        "events": { "touch": { "kind": "esd", "level": "4kV" } },
        "expect": { "pin": { "signal": "pin", "max": "1V" } }
    });
    // A chip that clamps at a lower voltage takes the pulse, and the clamp nothing.
    let notes = |spec: &Value| run(spec).1["tests"][0]["notes"].to_string();
    let alone = notes(&spec);
    assert!(
        alone.contains("4 kV: of the charge that comes in, tvs takes 100 %"),
        "{alone}"
    );
    let mut chip = spec.clone();
    chip["parts"]["chip"] = json!({ "kind": "diode", "nets": ["GND", "GPIO1"], "forward": 0.9, "at": 1, "breakdown": 3, "clamp": 4, "clamp_at": 20 });
    let beside = notes(&chip);
    assert!(
        beside.contains("4 kV: of the charge that comes in, chip takes "),
        "{beside}"
    );
    assert!(beside.contains("tvs takes less than 1 %"), "{beside}");

    let mut peaks = Vec::new();
    for henries in ["0.5nH", "2nH", "5nH"] {
        spec["parts"]["loop"]["value"] = henries.into();
        let (_, report) = run(&spec);
        let found = values(&report);
        assert!(found[0].0.starts_with("4 kV: pin is "), "{report}");
        peaks.push(found[0].1);
    }
    assert!(
        peaks[1] > 1.5 * peaks[0] && peaks[2] > 1.5 * peaks[1],
        "{peaks:?}"
    );

    // What a clamp carries without the pulse is no part of its charge: 5 V over 1 Ω.
    let apart = json!({
        "project": "board.kicad_pro",
        "port": { "pin": "R2.2" },
        "parts": {
            "load": { "kind": "resistor", "nets": ["GPIO1", "GND"], "value": 50 },
            "rail": { "kind": "voltage", "nets": ["5V_OUT", "GND"], "value": 5 },
            "limit": { "kind": "resistor", "nets": ["5V_OUT", "led"], "value": 1 },
            "led": { "kind": "diode", "nets": ["led", "GND"], "forward": 0.9, "at": 1 }
        },
        "events": { "touch": { "kind": "esd", "level": "4kV" } },
        "expect": { "pin": { "signal": "GPIO1", "max": "1V" } }
    });
    let own = notes(&apart);
    assert!(!own.contains("led takes 1"), "{own}");

    // The generators alone: open, shorted, and with both signs.
    let alone = |ohms: Value, event: Value, limit: Value| {
        let (_, report) = run(&json!({
            "project": "board.kicad_pro",
            "port": { "pin": "R2.2" },
            "parts": { "load": { "kind": "resistor", "nets": ["GPIO1", "GND"], "value": ohms } },
            "events": { "event": event },
            "expect": { "a": limit }
        }));
        values(&report)
    };
    let surge = |ohms: u32| json!({ "kind": "surge", "level": "1kV", "ohms": ohms });
    let (volts, amperes) = (
        json!({ "signal": "GPIO1", "max": "1V" }),
        json!({ "signal": "I(load)", "max": "1A" }),
    );
    for (what, open, shorted) in [
        (surge(2), 1000.0, 500.0),
        (surge(12), 1000.0, 83.3),
        (surge(42), 1000.0, 23.8),
    ] {
        let own = alone(json!("1MΩ"), what.clone(), volts.clone())[0].1;
        assert!((own / open - 1.0).abs() < 0.1, "{what} open: {own}");
        let own = alone(json!("1mΩ"), what.clone(), amperes.clone())[0].1;
        assert!((own / shorted - 1.0).abs() < 0.1, "{what} shorted: {own}");
    }
    let esd = json!({ "kind": "esd", "level": "4kV" });
    let own = alone(json!("1mΩ"), esd.clone(), amperes)[0].1;
    assert!((own / 15.0 - 1.0).abs() < 0.15, "{own}");
    let own = alone(json!("1MΩ"), esd, volts.clone())[0].1;
    assert!((4e3..6e3).contains(&own), "{own}");
    // Nothing more comes when somebody looks for longer.
    let late = json!({ "kind": "esd", "level": "4kV", "time": "100us" });
    let own = alone(json!("1MΩ"), late, volts.clone())[0].1;
    assert!((4e3..6e3).contains(&own), "{own}");
    let energy = alone(
        json!(8),
        surge(2),
        json!({ "energy": "load", "max": "1mJ" }),
    );
    assert_eq!(energy.len(), 2, "{energy:?}");
    assert!((energy[0].1 / energy[1].1 - 1.0).abs() < 1e-3, "{energy:?}");

    // Each pulse leaves something in 10 nF behind 1 kΩ.
    let train = |pulses: u32| {
        let (code, report) = run(&json!({
            "project": "board.kicad_pro",
            "port": { "pin": "R2.2", "supply": "0V" },
            "parts": {
                "feed": { "kind": "resistor", "nets": ["GPIO1", "in"], "value": "1kΩ" },
                "input": { "kind": "capacitor", "nets": ["in", "GND"], "value": "10nF", "esr": 0 },
                "leak": { "kind": "resistor", "nets": ["in", "GND"], "value": "100kΩ" }
            },
            "events": { "train": { "kind": "burst", "level": "1kV", "every": "2us", "pulses": pulses } },
            "expect": {
                "heat": { "energy": "leak", "max": "1J" },
                "in": { "signal": "in", "max": "9V" }
            }
        }));
        (code, report["tests"][0]["notes"].to_string())
    };
    let (one, five) = (train(1), train(5));
    assert_eq!(one.0, Some(0), "{one:?}");
    assert!(one.1.contains("one pulse does not show"), "{one:?}");
    assert!(!one.1.contains("moves from"), "{one:?}");
    assert_eq!(five.0, Some(1), "{five:?}");
    assert!(five.1.contains("in moves from"), "{five:?}");
    assert!(five.1.contains("the energy of 5 pulses"), "{five:?}");

    // Behind a diode nothing goes back: 0.3 V for each pulse, and 45 V after 75.
    let (code, report) = run(&json!({
        "project": "board.kicad_pro",
        "port": { "pin": "R2.2", "supply": "24V" },
        "parts": {
            "diode": { "kind": "diode", "nets": ["GPIO1", "in"], "forward": "0.5V", "at": "3A" },
            "bulk": { "kind": "capacitor", "nets": ["in", "GND"], "value": "2.2uF", "esr": "10mΩ", "esl": "1nH" },
            "load": { "kind": "current", "nets": ["in", "GND"], "value": "5mA" }
        },
        "events": { "train": { "kind": "burst", "level": "500V" } },
        "expect": { "in": { "signal": "in", "max": "36V" } }
    }));
    assert_eq!(code, Some(1), "{report}");
    let found = values(&report);
    assert!((found[0].1 - 45.6).abs() < 1.0, "{report}");
    let notes = report["tests"][0]["notes"].to_string();
    assert!(
        notes.contains("75 pulses") && !notes.contains("further in a whole"),
        "{notes}"
    );

    // A supply that is shorted empties 100 uF, and one that is cut off leaves them
    // to the load: 1 V in a millisecond.
    let lowest = |dip: Value| {
        let (_, report) = run(&json!({
            "project": "board.kicad_pro",
            "port": { "pin": "R2.2", "supply": "5V" },
            "parts": {
                "bulk": { "kind": "capacitor", "nets": ["GPIO1", "GND"], "value": "100uF", "esr": "10mΩ" },
                "load": { "kind": "current", "nets": ["GPIO1", "GND"], "value": "100mA" }
            },
            "events": { "away": dip },
            "expect": { "in": { "signal": "GPIO1", "min": "4.9V" } }
        }));
        values(&report)[0].1
    };
    let shorted = lowest(json!({ "kind": "dip", "for": "1ms" }));
    let open = lowest(json!({ "kind": "dip", "for": "1ms", "open": true }));
    assert!(shorted.abs() < 0.05, "{shorted}");
    assert!((open - 4.0).abs() < 0.05, "{open}");
}

/// 4 A into a clamp of 6 V and 1 Ω whose datasheet ends at 2 A: 10 V on a straight
/// line, 8 V when it stays flat from there on, and 12 V when it is twice as steep.
#[test]
#[ignore = "needs ngspice and kicad-cli"]
fn ngspice_says_when_a_limit_depends_on_what_nobody_knows() {
    let project = Project::new("open");
    let run = |limit: &str, series: Value| {
        let (code, report) = project.run_as(
            "Simulation",
            json!({
                "project": "board.kicad_pro",
                "parts": {
                    "pulse": { "kind": "current", "nets": ["GND", "in"], "step": [0, 4], "at": "1us", "rise": "1us" },
                    "series": { "kind": "resistor", "nets": ["in", "GPIO1"], "value": series },
                    "bias": { "kind": "resistor", "nets": ["GPIO1", "GND"], "value": "100kΩ" },
                    "tvs": { "kind": "diode", "nets": ["GND", "GPIO1"], "forward": 0.9, "at": 1, "breakdown": 6, "clamp": 8, "clamp_at": 2 }
                },
                "time": "10us",
                "expect": { "pin": { "signal": "in", "max": limit } }
            }),
        );
        let test = &report["tests"][0];
        let notes = test["notes"].to_string();
        let finding = report["findings"][0].clone();
        (code, test["noResult"] == true, notes, finding)
    };
    let (code, is_open, notes, _) = run("13V", json!(0));
    assert_eq!((code, is_open), (Some(0), false), "{notes}");
    assert!(notes.contains("no other answer with tvs flat"), "{notes}");
    let (code, is_open, _, finding) = run("7V", json!(0));
    assert_eq!((code, is_open), (Some(1), false), "{finding}");
    assert!((finding["value"].as_f64().unwrap() - 10.0).abs() < 0.01);
    for limit in ["9V", "11V"] {
        let (code, is_open, _, finding) = run(limit, json!(0));
        let text = finding["message"].as_str().unwrap();
        assert_eq!((code, is_open), (Some(1), true), "{text}");
        assert!(
            text.starts_with("nobody knows: in is 12 V at ")
                && text.contains("but not with tvs flat"),
            "{text}"
        );
    }
    // With 1 Ω to 2 Ω before it 14 V to 18 V are on a straight line.
    let range = || json!(["1Ω", "2Ω"]);
    let (code, _, notes, _) = run("30V", range());
    assert_eq!(code, Some(0), "{notes}");
    assert!(
        notes.contains("the worst of 2 cases, with series 2Ω"),
        "{notes}"
    );
    let (_, is_open, _, finding) = run("16.5V", range());
    let text = finding["message"].as_str().unwrap();
    assert!(
        is_open && text.contains("given as a range decide"),
        "{text}"
    );
}

/// Run with `make test-spice`. 6 A into two clamps of 5 V and 1 Ω, and 4 V and 2 Ω,
/// whose datasheets end at 1 A: the first takes 3.67 A when both go on in a straight
/// line, and 5 A when only its own voltage stays flat.
#[test]
#[ignore = "needs ngspice and kicad-cli"]
fn ngspice_tries_clamps_beyond_their_datasheets_in_every_mixture() {
    let project = Project::new("mixture");
    let clamp = |breakdown: u32| {
        json!({ "kind": "diode", "nets": ["GND", "GPIO1"], "forward": 0.9, "at": 1,
                "breakdown": breakdown, "clamp": 6, "clamp_at": 1 })
    };
    let run = |limit: &str| {
        let (_, report) = project.run_as(
            "Simulation",
            json!({
                "project": "board.kicad_pro",
                "parts": {
                    "pulse": { "kind": "current", "nets": ["GND", "GPIO1"], "step": [0, 6], "at": "1us", "rise": "1us" },
                    "bleed": { "kind": "resistor", "nets": ["GPIO1", "GND"], "value": "100kΩ" },
                    "D1": clamp(5),
                    "D2": clamp(4)
                },
                "time": "10us",
                "expect": { "share": { "signal": "I(D1)", "min": limit } }
            }),
        );
        (report["tests"][0].clone(), report["findings"].to_string())
    };
    let (open, text) = run("-4A");
    assert_eq!(open["noResult"], true, "{text}");
    assert!(text.contains("with D1 flat and D2"), "{text}");
    let (held, text) = run("-7A");
    assert_eq!(held["status"], "passed", "{held} {text}");
}

/// Run with `make test-spice`. A limit says what it found by itself, and nobody knows
/// more of a clamp than that its voltage still rises.
#[test]
#[ignore = "needs ngspice and kicad-cli"]
fn ngspice_judges_every_limit_and_every_trial_by_itself() {
    let project = Project::new("by-itself");
    let run = |parts: Value, time: &str, expect: Value| {
        let (code, report) = project.run_as(
            "Simulation",
            json!({ "project": "board.kicad_pro", "parts": parts, "time": time, "expect": expect }),
        );
        (code, report["tests"][0].clone(), report["findings"].clone())
    };
    // A supply of 4 V to 6 V misses one of the limits at each end.
    let (_, test, findings) = run(
        json!({
            "supply": { "kind": "voltage", "nets": ["GPIO1", "GND"], "value": [4, 6] },
            "load": { "kind": "resistor", "nets": ["GPIO1", "GND"], "value": "1kΩ" }
        }),
        "1ms",
        json!({ "rail": { "signal": "GPIO1", "min": "4.5V", "max": "5.5V" } }),
    );
    let text = findings.to_string();
    assert_eq!(test["noResult"], true, "{test}");
    assert!(
        text.contains("below 4.5 V") && text.contains("above 5.5 V"),
        "{text}"
    );

    // 20 A into a clamp of 10 V and 0.2 Ω up to 10 A, beside 1 mF.
    let (code, test, findings) = run(
        json!({
            "pulse": { "kind": "current", "nets": ["GND", "GPIO1"], "step": [0, 20], "at": "1us", "rise": "1us" },
            "bleed": { "kind": "resistor", "nets": ["GPIO1", "GND"], "value": "10kΩ" },
            "hold": { "kind": "capacitor", "nets": ["GPIO1", "GND"], "value": "1mF", "esr": 0 },
            "tvs": { "kind": "diode", "nets": ["GND", "GPIO1"], "forward": 0.9, "at": 1, "breakdown": 10, "clamp": 12, "clamp_at": 10 }
        }),
        "1.15ms",
        json!({ "pin": { "signal": "GPIO1", "max": "15V" } }),
    );
    assert_eq!(code, Some(0), "{test}");
    assert!(
        findings
            .to_string()
            .contains("with tvs twice as steep beyond the datasheet: "),
        "{test} {findings}"
    );
}

/// Run with `make test-spice`. Nothing but the capacitors gives the net a voltage at
/// the first moment, and they have no resistance.
#[test]
#[ignore = "needs ngspice and kicad-cli"]
fn ngspice_takes_any_number_of_capacitors_with_a_curve() {
    let project = Project::new("curves");
    let hold = json!({ "kind": "capacitor", "nets": ["GPIO1", "GND"], "value": "10uF", "esr": 0,
                       "keeps": { "0V": 1, "10V": 0.5 } });
    let mut parts = json!({
        "supply": { "kind": "voltage", "nets": ["in", "GND"], "step": [0, 5], "at": "1us", "rise": "1us" },
        "wire": { "kind": "resistor", "nets": ["in", "GPIO1"], "value": "1Ω" }
    });
    for name in ["Ca", "Cb", "Cc", "Cd"] {
        parts[name] = hold.clone();
    }
    let started = std::time::Instant::now();
    let (code, report) = project.run_as(
        "Simulation",
        json!({
            "project": "board.kicad_pro",
            "parts": parts,
            "time": "41us",
            "expect": { "rail": { "signal": "GPIO1", "max": "1V", "to": "41us" } }
        }),
    );
    assert!(started.elapsed().as_secs() < 30, "{report}");
    assert_eq!(code, Some(1), "{report}");
    // 40 µF alone would be at 3.16 V after one time constant, and with the curve they
    // hold less.
    let volts = report["findings"][0]["value"].as_f64().unwrap();
    assert!((3.2..3.7).contains(&volts), "{report}");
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
        let has_peak = report.to_string().contains(" at 340 kHz");
        assert_eq!(has_peak, !damping, "{report}");
    }

    let mut spec = spec(true);
    spec["expect"]["converter"]["harmonics_of"] = "U77".into();
    let (code, _) = project.run_as("FrequencyResponse", spec);
    assert_eq!(code, Some(2));
}
