//! `pcbcraft export evidence`: the record of a run has everything that the run
//! ended with, and says of which files and programs it is.

use std::path::{Path, PathBuf};
use std::process::Command;

use pcbcraft_application::digest::sha256_hex;
use serde_json::{json, Value};

struct Project(PathBuf);

impl Project {
    fn new(name: &str, fixture: &str) -> Self {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(fixture);
        let dir =
            std::env::temp_dir().join(format!("pcbcraft-evidence-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tests/pcbcraft")).unwrap();
        for file in std::fs::read_dir(fixture).unwrap() {
            let file = file.unwrap();
            if file.path().is_file() {
                std::fs::copy(file.path(), dir.join(file.file_name())).unwrap();
            }
        }
        Self(dir)
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        std::fs::write(self.0.join(name), text).unwrap();
    }

    fn test(&self, name: &str, kind: &str, mut spec: Value) {
        spec["project"] = "../../board.kicad_pro".into();
        let file = json!({ "type": kind, "spec": spec });
        self.write(&format!("tests/pcbcraft/{name}.json"), file.to_string());
    }

    /// The exit code, what it prints, and what it says beside that.
    fn export(&self, args: &[&str], programs: &[&str]) -> (Option<i32>, String, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pcbcraft"));
        command.args(["export", "evidence"]).args(args);
        for own in ["KICAD_CLI", "NGSPICE", "GHDL", "ELMERSOLVER"] {
            if !programs.contains(&own) {
                command.env(own, "/there/is/no/program");
            }
        }
        let output = command.current_dir(&self.0).output().unwrap();
        let text = |own| String::from_utf8(own).unwrap();
        (
            output.status.code(),
            text(output.stdout),
            text(output.stderr),
        )
    }

    fn data(&self, name: &str) -> Value {
        let text = std::fs::read(self.0.join(name)).unwrap();
        serde_json::from_slice(&text).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The entry of a list whose `key` is `value`.
fn entry<'a>(list: &'a Value, key: &str, value: &str) -> &'a Value {
    let mut own = list.as_array().unwrap().iter();
    let found = own.find(|own| own[key] == value);
    found.unwrap_or_else(|| panic!("no {key} {value} in {list}"))
}

#[test]
fn a_record_has_all_that_a_run_ends_with_and_names_its_files() {
    let project = Project::new("all", "two-resistors");
    project.test("angles", "RoutingAngles", json!({}));
    project.test("rules", "DRCValidator", json!({}));
    project.test("typo", "RoutingAngles", json!({ "maximum": "45deg" }));
    project.test("dfm", "JLCPCBDFM", json!({}));
    // 0.08 mm of copper around a hole. JLCPCB wants 0.10 mm.
    let board = std::fs::read_to_string(project.0.join("board.kicad_pcb")).unwrap();
    let (via, thin) = ("(via (at 26 22) (size 0.6)", "(via (at 26 22) (size 0.38)");
    assert!(board.contains(via));
    project.write("board.kicad_pcb", board.replace(via, thin));
    project.write("housing.txt", "report");
    project.write(
        "pcbcraft.yaml",
        "tests:\n  skipped: [RoutingAngles.SIG]\nproduct:\n  documents:\n    discharge at the housing: housing.txt\n    radiated emissions:\n",
    );
    let (code, stdout, stderr) = project.export(&[], &[]);
    // The record is there, and that is what was asked for.
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stdout, "");
    for own in ["without a result", "failed", "board-evidence.md"] {
        assert!(stderr.contains(own), "{stderr}");
    }

    let data = project.data("board-evidence.json");
    let run = &data["run"];
    assert_eq!(run["ok"], false);
    let failed = entry(&run["tests"], "subtest", "via-diameter");
    assert_eq!(failed["status"], "failed", "{failed}");
    let found = entry(&run["findings"], "subtest", "via-diameter");
    assert_eq!(
        (&found["value"], &found["limit"]),
        (&json!(0.08), &json!(0.1))
    );
    let skipped = entry(&run["tests"], "file", "angles");
    assert_eq!(skipped["status"], "skipped", "{skipped}");
    let unknown = entry(&run["tests"], "file", "rules");
    assert_eq!(unknown["noResult"], true, "{unknown}");
    let unknown = entry(&run["findings"], "file", "rules");
    assert_eq!((unknown.get("value"), unknown.get("limit")), (None, None));
    assert_eq!(run["missing"][0]["program"], "KiCad", "{run}");
    assert_eq!(run["broken"][0]["file"], "typo", "{run}");

    for (name, path) in [
        ("board.kicad_pcb", "board.kicad_pcb"),
        ("tests/pcbcraft/dfm.json", "tests/pcbcraft/dfm.json"),
        ("pcbcraft.yaml", "pcbcraft.yaml"),
    ] {
        let sum = sha256_hex(&std::fs::read(project.0.join(path)).unwrap());
        let own = entry(&data["files"], "path", name);
        assert_eq!(own["sha256"], sum, "{own}");
        assert_eq!(own.get("changed"), None);
    }
    // As it is written, so nothing names a folder of this computer.
    let asked = entry(&data["asked"]["tests"], "file", "rules");
    assert_eq!(asked["spec"]["project"], "../../board.kicad_pro");
    assert_eq!(asked["type"], "DRCValidator");
    assert_eq!(data["asked"]["directory"], "tests/pcbcraft");
    let kicad = entry(&data["programs"], "name", "KiCad");
    assert_eq!(kicad.get("version"), None, "{kicad}");
    assert!(kicad["missing"].is_string(), "{kicad}");
    let document = entry(&data["documents"], "name", "discharge at the housing");
    assert_eq!(document["sha256"], sha256_hex(b"report"));

    let page = std::fs::read_to_string(project.0.join("board-evidence.md")).unwrap();
    for own in [
        "\n## Failed\n",
        "\n## Without a result\n",
        "**typo**",
        "**JLCPCBDFM.via-diameter** in dfm",
        "**RoutingAngles.SIG** in angles\n",
        "**radiated emissions**: no document yet",
    ] {
        assert!(page.contains(own), "{own}: {page}");
    }
}

#[test]
fn a_part_of_the_tests_says_what_it_left_out() {
    let project = Project::new("part", "two-resistors");
    project.test("angles", "RoutingAngles", json!({}));
    project.test("rules", "DRCValidator", json!({}));
    project.write("pcbcraft.yaml", "tests:\n  groups:\n    quick: [angles]\n");
    let (code, page, stderr) = project.export(&["--group", "quick", "-o", "-"], &[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(page.contains("only the group quick"), "{page}");
    assert!(
        page.contains("## Not part of this run\n\nThese test files lie beside the others and were not asked.\n\n- rules\n"),
        "{page}"
    );
    let (code, _, stderr) = project.export(&["--name", "angles", "-o", "out/rev-1.2.json"], &[]);
    assert_eq!(code, Some(0), "{stderr}");
    let data = project.data("out/rev-1.2.json");
    assert_eq!(data["asked"]["only"], "the test angles");
    assert_eq!(data["asked"]["notRun"], json!(["rules"]));
    assert!(!project.0.join("out/rev-1.2.md").exists());
}

#[test]
fn a_question_that_nobody_can_answer_leaves_no_record() {
    let project = Project::new("none", "two-resistors");
    let (code, _, stderr) = project.export(&[], &[]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("no JSON files"), "{stderr}");
    assert!(!project.0.join("board-evidence.json").exists());
}

/// Run with `make test-spice`.
#[test]
#[ignore = "needs ngspice and kicad-cli"]
fn ngspice_values_stand_in_the_record_with_their_limits() {
    let project = Project::new("values", "crosscheck");
    // 12 V · 10 / 14.7 is 8.163 V.
    let spec = json!({
        "schematic": { "R1": {}, "R2": {} },
        "parts": {
            "drive": { "kind": "voltage", "nets": ["GPIO1", "GND"], "step": ["0V", "12V"], "at": "1ms" },
            "filter": { "kind": "capacitor", "nets": ["SIG", "GND"], "value": "1uF", "esr": 0 }
        },
        "time": "40ms",
        "expect": {
            "high": { "signal": "SIG", "max": "8.17V" },
            "low": { "signal": "SIG", "max": "8V" }
        }
    });
    project.test("hold", "Simulation", spec);
    let (code, _, stderr) = project.export(&[], &["KICAD_CLI", "NGSPICE"]);
    assert_eq!(code, Some(0), "{stderr}");
    let data = project.data("board-evidence.json");
    let high = entry(&data["run"]["tests"], "subtest", "high");
    assert_eq!(high["held"][0]["max"], 8.17, "{high}");
    let low = &data["run"]["findings"][0];
    assert_eq!((&low["limit"], &low["unit"]), (&json!(8.0), &json!("V")));
    assert!((low["value"].as_f64().unwrap() - 8.163).abs() < 0.01);
    for name in ["KiCad", "ngspice"] {
        let own = entry(&data["programs"], "name", name);
        assert!(own["version"].is_string(), "{own}");
    }
    // Every sheet, also the one below the first.
    entry(&data["files"], "path", "channel.kicad_sch");
    let picture = entry(&data["pictures"], "subtest", "high");
    assert_eq!(picture["picture"], "board-evidence-charts/hold-high.png");
    let page = std::fs::read_to_string(project.0.join("board-evidence.md")).unwrap();
    for name in ["hold-high.png", "hold-low.png"] {
        let file = format!("board-evidence-charts/{name}");
        assert!(page.contains(&format!("](<{file}>)")), "{page}");
        let bytes = std::fs::read(project.0.join(file)).unwrap();
        assert!(bytes.starts_with(b"\x89PNG"), "{name}");
    }

    let (_, page, _) = project.export(&["-o", "-"], &["KICAD_CLI"]);
    assert!(page.contains("1 test: 1 without a result"), "{page}");
    assert!(!page.contains("## In order"), "{page}");
}
