//! `SpectrumLimits` from the command line, on files such as an analyser writes. It
//! needs no other program.

use std::fmt::Write;
use std::path::PathBuf;
use std::process::Command;

use serde_json::{json, Value};

struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("pcbcraft-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("tests/pcbcraft/traces")).unwrap();
        let own = Self(dir);
        own.write(
            "pcbcraft.yaml",
            "product:\n  frequencies:\n    U3: 500kHz\n",
        );
        own
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }

    fn pcbcraft(&self, args: &[&str]) -> (Option<i32>, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pcbcraft"));
        let output = command.args(args).current_dir(&self.0).output().unwrap();
        let text = [output.stdout, output.stderr].concat();
        (output.status.code(), String::from_utf8(text).unwrap())
    }

    fn run(&self, spec: &Value) -> (Option<i32>, String) {
        let file = json!({ "type": "SpectrumLimits", "spec": spec });
        self.write("tests/pcbcraft/mains.json", &file.to_string());
        self.pcbcraft(&["tests", "run"])
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The scan of a receiver from 150 kHz to 30 MHz in steps of 4 kHz, with
/// semicolons and decimal commas. The harmonics of 500 kHz stick out.
fn scan(third_harmonic: f64) -> String {
    let mut text = String::from("Type;Receiver;\nRBW;9000,000;Hz\nFrequency [MHz];Level [dBµV]\n");
    for index in 0..=7463 {
        let hertz = (150e3 + 4e3 * f64::from(index)).min(30e6);
        let beside = |own: f64| (hertz - own).abs() < 2.1e3;
        let level = match hertz {
            _ if beside(1.5e6) => third_harmonic,
            _ if beside(500e3) || beside(1e6) => 48.0,
            _ => 30.0,
        };
        let row = format!("{:.6};{level:.2}\n", hertz / 1e6).replace('.', ",");
        write!(text, "{row}").unwrap();
    }
    text
}

fn spec() -> Value {
    let limit = |detector: &str, levels: [&str; 4]| {
        json!({
            "source": "47 CFR 15.107(a)",
            "detector": detector,
            "bandwidth": "9kHz",
            "bands": [
                { "from": "150kHz", "to": "500kHz", "limit": [levels[0], levels[1]] },
                { "from": "500kHz", "to": "5MHz", "limit": levels[2] },
                { "from": "5MHz", "to": "30MHz", "limit": levels[3] }
            ]
        })
    };
    json!({
        "trace": {
            "file": "traces/line.csv",
            "unit": "dBµV",
            "detector": "peak",
            "bandwidth": "9kHz",
            "factors": { "limiter": "10dB" }
        },
        "limits": {
            "quasi-peak": limit("quasi-peak", ["66dBµV", "56dBµV", "56dBµV", "60dBµV"]),
            "average": limit("average", ["56dBµV", "46dBµV", "46dBµV", "50dBµV"])
        }
    })
}

#[test]
fn a_scan_is_held_against_the_lines_of_a_standard() {
    let project = Project::new("spectrum-scan");
    project.write("tests/pcbcraft/traces/line.csv", &scan(35.0));
    let mut own = spec();
    own["limits"].as_object_mut().unwrap().remove("average");
    let (code, text) = project.run(&own);
    // 48 dBµV and 10 dB of the limiter.
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("quasi-peak 2.0 dB above the limit at 502 kHz"),
        "{text}"
    );

    own["trace"]["factors"]["limiter"] = "6dB".into();
    let (code, text) = project.run(&own);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("2.0 dB below the limit"), "{text}");
}

#[test]
fn a_trace_that_cannot_answer_has_no_result_and_no_baseline() {
    let project = Project::new("spectrum-open");
    project.write("tests/pcbcraft/traces/line.csv", &scan(47.0));
    let mut own = spec();
    own["trace"]["factors"]["limiter"] = "0dB".into();
    let (code, text) = project.run(&own);
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("1.498 MHz is 1.0 dB above the limit of 46.0 dBµV, which decides nothing"),
        "{text}"
    );
    assert!(text.contains("the 3rd harmonic of U3 (500 kHz)"), "{text}");
    assert!(text.contains("1 without a result"), "{text}");

    let baseline = ["tests", "run", "--save-baseline", "known.json"];
    let (_, text) = project.pcbcraft(&baseline);
    assert!(
        text.contains("not in it, because they have no result"),
        "{text}"
    );
    let (code, text) = project.pcbcraft(&["tests", "run", "--baseline", "known.json"]);
    assert_eq!(code, Some(1), "{text}");

    // The file has disappeared, or the product has no such converter.
    own["frequencies"] = json!(["U4"]);
    let (code, text) = project.run(&own);
    assert_eq!(code, Some(2), "{text}");
    assert!(text.contains("no frequency 'U4'"), "{text}");
    own["frequencies"] = json!(["U3"]);
    own["trace"]["file"] = "traces/gone.csv".into();
    let (code, text) = project.run(&own);
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("cannot read") && text.contains("gone.csv"),
        "{text}"
    );
}

#[test]
fn a_new_file_passes_its_schema() {
    let project = Project::new("spectrum-init");
    let (code, text) = project.pcbcraft(&["tests", "init", "type", "SpectrumLimits", "mains"]);
    assert_eq!(code, Some(0), "{text}");
    let (_, text) = project.pcbcraft(&["tests", "run", "--name", "mains", "--format", "json"]);
    assert!(
        text.contains("line.csv") && text.contains("noResult"),
        "{text}"
    );
}
