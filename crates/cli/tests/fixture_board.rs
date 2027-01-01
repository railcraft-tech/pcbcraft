//! End to end on a small real board: the KiCad parser, the domain geometry,
//! the geometry commands, the JLCPCB DFM validator, and the MCP server.
//!
//! `fixtures/two-resistors` holds two 0603 resistors 4 mm apart, a third one
//! rotated 45°, a routed net, a 0.6/0.3 mm via, a back ground pour, and a
//! 30 × 30 mm outline.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/two-resistors");

/// A fresh copy of the fixture, so the `.pcbcraft` cache never lands in the repository.
struct Board(PathBuf);

impl Board {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "pcbcraft-fixture-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for file in ["board.kicad_pcb", "board.kicad_pro"] {
            std::fs::copy(Path::new(FIXTURE).join(file), dir.join(file)).unwrap();
        }
        Self(dir)
    }

    /// Its via has 0.08 mm of copper around the hole. JLCPCB wants 0.10 mm.
    fn with_a_thin_via(name: &str) -> Self {
        let board = Self::new(name);
        let path = board.0.join("board.kicad_pcb");
        let text = std::fs::read_to_string(&path).unwrap();
        let old = "(via (at 26 22) (size 0.6)";
        assert!(text.contains(old));
        std::fs::write(&path, text.replace(old, "(via (at 26 22) (size 0.38)")).unwrap();
        board
    }

    fn run(&self, args: &[&str], stdin: Option<&str>) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pcbcraft"))
            .args(args)
            .current_dir(&self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn pcbcraft");
        {
            let mut input = child.stdin.take().unwrap();
            if let Some(text) = stdin {
                input.write_all(text.as_bytes()).unwrap();
            }
        }
        child.wait_with_output().unwrap()
    }

    fn json(&self, args: &[&str]) -> Value {
        let output = self.run(args, None);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("JSON output")
    }

    fn occupied(&self, x: f64, y: f64, layer: Option<&str>) -> bool {
        let (x, y) = (x.to_string(), y.to_string());
        let mut args = vec!["geometry", "is-occupied", "--x", &x, "--y", &y];
        if let Some(layer) = layer {
            args.extend(["--layer", layer]);
        }
        args.push("board.kicad_pro");
        self.json(&args)["occupied"].as_bool().unwrap()
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn close(value: &Value, expected: f64) -> bool {
    value
        .as_f64()
        .is_some_and(|got| (got - expected).abs() < 1e-3)
}

#[test]
fn the_distance_between_two_resistors_is_their_courtyard_gap() {
    let board = Board::new("distance");
    let report = board.json(&[
        "geometry",
        "get-distance-between",
        "R1",
        "R2",
        "board.kicad_pro",
        "--format",
        "json",
    ]);
    // Courtyards are 2.96 mm wide plus half the 0.05 mm stroke on each side.
    assert!(close(&report["edgeToEdgeMm"], 4.0 - 3.01), "{report}");
    assert!(close(&report["centreToCentreMm"], 4.0), "{report}");
    assert!(close(&report["dxMm"], 4.0), "{report}");
    assert!(close(&report["dyMm"], 0.0), "{report}");
    assert!(report["overlapMm"].is_null(), "{report}");
    assert_eq!(report["a"]["outline"], "courtyard");
}

#[test]
fn a_courtyard_turned_45_degrees_follows_its_footprint() {
    let board = Board::new("rotated");
    // R3 sits at (30, 30) turned 45° counter-clockwise on screen, so its long
    // axis runs towards the upper right (Y grows downward).
    assert!(board.occupied(30.99, 29.01, Some("F.CrtYd")));
    assert!(!board.occupied(30.99, 30.99, Some("F.CrtYd")));
}

#[test]
fn the_outline_blocks_outside_the_board_and_layers_filter_the_pour() {
    let board = Board::new("occupied");
    assert!(board.occupied(9.0, 9.0, None), "outside the outline");
    assert!(
        board.occupied(100.0, 100.0, None),
        "far outside, where the square does not reach the board"
    );
    let report = board.json(&[
        "geometry",
        "is-occupied",
        "--x",
        "100",
        "--y",
        "100",
        "--size",
        "1",
    ]);
    assert_eq!(report["blockedBy"][0]["source"], "edge", "{report}");
    assert!(report.get("nearby").is_none(), "{report}");
    assert!(board.occupied(15.0, 15.0, None), "the back pour");
    assert!(!board.occupied(15.0, 15.0, Some("F.Cu")));
    assert!(board.occupied(19.2, 20.0, Some("F.Cu")), "R1 pad 1");
    assert!(
        !board.occupied(20.0, 20.0, Some("F.Cu")),
        "between the R1 pads"
    );
}

#[test]
fn the_dump_lists_every_kind_of_blocking_shape() {
    let board = Board::new("dump");
    let dump = board.json(&["geometry", "dump", "board.kicad_pro"]);
    let layers = dump["layers"].as_object().unwrap();
    for layer in ["F.Cu", "B.Cu", "F.CrtYd", "Edge.Cuts"] {
        assert!(layers.contains_key(layer), "{layer} missing: {dump}");
    }
    let sources: Vec<&str> = layers
        .values()
        .flat_map(|shapes| shapes.as_array().unwrap())
        .filter_map(|shape| shape["source"].as_str())
        .collect();
    for source in ["pad", "track", "via", "zone", "courtyard", "edge"] {
        assert!(sources.contains(&source), "{source} missing: {sources:?}");
    }
}

#[test]
fn jlcpcb_dfm_fails_only_the_thin_via() {
    let board = Board::with_a_thin_via("dfm");
    let output = board.run(
        &["tests", "single-run", "JLCPCBDFM"],
        Some(r#"{"project":"board.kicad_pro"}"#),
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{text}");
    let failed: Vec<&str> = text.lines().filter(|line| line.starts_with('✗')).collect();
    assert_eq!(failed.len(), 1, "{text}");
    assert!(failed[0].contains("JLCPCBDFM.via-diameter"), "{text}");
    assert!(
        text.contains("0.080 mm above the 0.300 mm hole at 26.00,22.00"),
        "{text}"
    );
}

#[test]
fn repeated_mcp_geometry_calls_agree() {
    let board = Board::new("mcp");
    let mut child = Command::new(env!("CARGO_BIN_EXE_pcbcraft"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn pcbcraft mcp");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let _guard = KillOnDrop(&mut child);
    send(
        &mut stdin,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#,
    );
    read_line(&mut stdout);
    send(
        &mut stdin,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    );
    let cwd = board.0.display().to_string().replace('\\', "\\\\");
    let mut answers = Vec::new();
    for id in [2, 3] {
        send(
            &mut stdin,
            &format!(
                r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"geometry_get_distance_between","arguments":{{"cwd":"{cwd}","symbol1":"R1","symbol2":"R2","format":"json"}}}}}}"#
            ),
        );
        let reply: Value = serde_json::from_str(&read_line(&mut stdout)).unwrap();
        assert_ne!(reply["result"]["isError"], Value::Bool(true), "{reply}");
        answers.push(reply["result"]["content"][0]["text"].clone());
    }
    assert_eq!(answers[0], answers[1]);
    assert!(answers[0].as_str().unwrap().contains("\"edgeToEdgeMm\""));

    let mut dumps = Vec::new();
    for (id, output) in [(4, None), (5, Some("inline"))] {
        let mut arguments = serde_json::json!({"cwd": board.0, "window": "21-25x19-22"});
        if let Some(output) = output {
            arguments["output"] = output.into();
        }
        let request = serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": "geometry_dump", "arguments": arguments}
        });
        send(&mut stdin, &request.to_string());
        let reply: Value = serde_json::from_str(&read_line(&mut stdout)).unwrap();
        assert_ne!(reply["result"]["isError"], Value::Bool(true), "{reply}");
        dumps.push(reply["result"]["content"][0]["text"].clone());
    }
    assert_eq!(dumps[0], dumps[1]);
    let data: Value = serde_json::from_str(dumps[0].as_str().unwrap()).unwrap();
    assert!(data["layers"].is_object(), "{data}");
}

fn send(stdin: &mut impl Write, line: &str) {
    writeln!(stdin, "{line}").expect("write");
    stdin.flush().expect("flush");
}

fn read_line(stdout: &mut impl BufRead) -> String {
    let mut line = String::new();
    stdout.read_line(&mut line).expect("read");
    assert!(!line.is_empty(), "server closed stdout");
    line
}

struct KillOnDrop<'a>(&'a mut std::process::Child);

impl Drop for KillOnDrop<'_> {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn net_classes_are_added_listed_replaced_and_removed() {
    let board = Board::new("net-classes");
    let code = |args: &[&str]| board.run(args, None).status.code().unwrap();
    fn with<'a>(rest: &[&'a str]) -> Vec<&'a str> {
        ["board", "net-classes"]
            .iter()
            .chain(rest)
            .copied()
            .collect()
    }

    assert_eq!(
        code(&with(&[
            "add",
            "Power",
            "board.kicad_pro",
            "--track-width",
            "0.5mm",
            "--clearance",
            "0.2",
            "--pattern",
            "VBUS*"
        ])),
        0
    );
    let list = board.json(&with(&["list", "board.kicad_pro", "--format", "json"]));
    let power = list["classes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|class| class["name"] == "Power")
        .expect("Power is listed");
    assert!(close(&power["track_width"], 0.5));
    assert_eq!(power["priority"], 0);
    assert_eq!(list["references"][0]["text"], "VBUS*");
    assert_eq!(list["references"][0]["class"], "Power");
    assert_eq!(list["overlaps"], serde_json::json!([]));

    assert_eq!(code(&with(&["add", "Power", "board.kicad_pro"])), 1);
    assert_eq!(code(&with(&["add", "Power", "--track-width", "wide"])), 2);
    let replaced = board.run(
        &with(&["add", "Power", "--replace", "--clearance", "0.25"]),
        None,
    );
    let text = String::from_utf8_lossy(&replaced.stdout);
    assert!(text.contains("clearance 0.2 -> 0.25"), "{text}");

    assert_eq!(code(&with(&["remove", "Default"])), 1);
    assert_eq!(
        code(&with(&["remove", "Power"])),
        1,
        "a pattern still names Power"
    );
    assert_eq!(code(&with(&["remove", "Power", "--force"])), 0);
    let human = board.run(&with(&["list"]), None);
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(
        text.contains("Default") && !text.contains("Power"),
        "{text}"
    );
}

#[test]
fn net_classes_say_which_nets_they_catch_and_which_class_wins() {
    let board = Board::new("net-coverage");
    let text = |args: &[&str]| {
        let all: Vec<&str> = ["board", "net-classes"]
            .iter()
            .chain(args)
            .copied()
            .collect();
        let output = board.run(&all, None);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let added = text(&["add", "Fast", "--track-width", "0.2", "--pattern", "S*"]);
    assert!(
        added.contains("added pattern S* -> Fast\nS* catches 1 net: SIG\n"),
        "{added}"
    );
    // The next class goes after the first, so the first one keeps the net.
    let added = text(&["add", "Slow", "--pattern", "?IG", "--pattern", "VBUS*"]);
    assert!(
        added.contains("another class wins for 1 net of ?IG: SIG (Fast)"),
        "{added}"
    );
    assert!(added.contains("VBUS* catches no net"), "{added}");

    let list = text(&["list"]);
    assert!(
        list.ends_with("Fast wins over Slow for 1 net: SIG\n"),
        "{list}"
    );
    let list = board.json(&["board", "net-classes", "list", "--format", "json"]);
    assert_eq!(
        list["overlaps"],
        serde_json::json!([{"net": "SIG", "wins": "Fast", "classes": ["Fast", "Slow"]}])
    );

    // Without a board there are no nets to look at, and the command still works.
    std::fs::remove_file(board.0.join("board.kicad_pcb")).unwrap();
    let added = text(&["add", "Late", "board.kicad_pro", "--pattern", "X"]);
    assert!(!added.contains("catches"), "{added}");
    let list = board.json(&[
        "board",
        "net-classes",
        "list",
        "board.kicad_pro",
        "--format",
        "json",
    ]);
    assert!(list.get("overlaps").is_none(), "{list}");
}

#[test]
fn a_test_run_as_json_has_the_findings_and_the_exit_code() {
    let board = Board::with_a_thin_via("tests-json");
    let output = board.run(
        &["tests", "single-run", "JLCPCBDFM", "--format", "json"],
        Some(r#"{"project":"board.kicad_pro"}"#),
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let run: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(run["ok"], false);
    assert_eq!(run["summary"]["failed"], 1);
    let findings = run["findings"].as_array().unwrap();
    let failed: Vec<&Value> = findings
        .iter()
        .filter(|finding| finding["severity"] == "error")
        .collect();
    assert_eq!(failed.len(), 1, "{run}");
    assert_eq!(failed[0]["subtest"], "via-diameter");
    assert!(close(&failed[0]["value"], 0.08), "{run}");

    // A spec that is refused leaves stdout to the data.
    let output = board.run(
        &["tests", "single-run", "JLCPCBDFM", "--format", "json"],
        Some(r#"{"nope":1}"#),
    );
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(!output.stderr.is_empty(), "{output:?}");
}

#[test]
fn a_short_test_report_keeps_the_exit_code_and_saves_the_full_json() {
    let board = Board::with_a_thin_via("tests-summary");
    let spec = Some(r#"{"project":"board.kicad_pro"}"#);
    let args = [
        "tests",
        "single-run",
        "JLCPCBDFM",
        "--summary",
        "--report-json",
        "report.json",
    ];
    let short = board.run(&args, spec);
    assert_eq!(short.status.code(), Some(1), "{short:?}");
    let short: Value = serde_json::from_slice(&short.stdout).unwrap();
    let saved = std::fs::read(board.0.join("report.json")).unwrap();
    let full: Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(short["summary"], full["summary"]);
    assert_eq!(short["ok"], false);
    assert_eq!(
        short["reportJson"],
        board.0.join("report.json").to_str().unwrap()
    );
    assert_eq!(
        short["findingCount"],
        full["findings"].as_array().unwrap().len()
    );
    assert!(short.get("tests").is_none());
    let normal = board.run(
        &["tests", "single-run", "JLCPCBDFM", "--format", "json"],
        spec,
    );
    assert_eq!(
        full,
        serde_json::from_slice::<Value>(&normal.stdout).unwrap()
    );
    let exists = board.run(&args, spec);
    assert!(!exists.status.success());
    assert_eq!(std::fs::read(board.0.join("report.json")).unwrap(), saved);
}

#[test]
fn failure_to_save_json_keeps_the_test_results_and_junit() {
    let board = Board::new("report-write-failure");
    let tests = board.0.join("tests/pcbcraft");
    std::fs::create_dir_all(&tests).unwrap();
    std::fs::write(
        tests.join("dfm.json"),
        r#"{"type":"JLCPCBDFM","spec":{"project":"../../board.kicad_pro"}}"#,
    )
    .unwrap();
    let output = board.run(
        &[
            "tests",
            "run",
            "--summary",
            "--report-json",
            "known.json",
            "--save-baseline",
            "known.json",
            "--junit-xml",
            "report.xml",
        ],
        None,
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let short: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(short["ok"], true);
    assert_eq!(short["summary"]["failed"], 0);
    assert!(short.get("reportJson").is_none());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("cannot create"),
        "{output:?}"
    );
    let junit = std::fs::read_to_string(board.0.join("report.xml")).unwrap();
    assert!(
        junit.contains("<testcase") && junit.contains("failures=\"0\""),
        "{junit}"
    );
    let baseline: Value =
        serde_json::from_slice(&std::fs::read(board.0.join("known.json")).unwrap()).unwrap();
    assert_eq!(baseline["version"], 1);

    let caught = board.json(&[
        "script",
        "run",
        "-e",
        r#"let report = ();
try {
    tests_single_run(#{ type_name: "JLCPCBDFM", spec: #{ project: "board.kicad_pro" },
                        summary: true, save_baseline: "script-baseline.json",
                        report_json: "script-baseline.json" });
} catch (error) {
    report = parse_json(error.output);
}
report"#,
    ]);
    assert_eq!(caught["ok"], true);
    assert!(caught.get("reportJson").is_none());
}

#[test]
fn overview_matches_full_summary_and_pages_retain_the_original_order() {
    let board = Board::new("overview");
    let full = board.json(&["board", "summary"]);
    let short = board.json(&["board", "summary", "--overview"]);
    for key in ["outline", "copperLayers", "board", "openInKicad"] {
        assert_eq!(full[key], short[key], "{key}");
    }
    let mut parts = Vec::new();
    let mut nets = Vec::new();
    let mut offset = 0;
    loop {
        let page = board.json(&[
            "board",
            "summary",
            "--limit",
            "1",
            "--offset",
            &offset.to_string(),
        ]);
        parts.extend_from_slice(page["footprints"].as_array().unwrap());
        nets.extend_from_slice(page["nets"].as_array().unwrap());
        let Some(next) = page["nextOffset"].as_u64() else {
            break;
        };
        assert_eq!(next, offset + 1);
        offset = next;
    }
    assert_eq!(parts, *full["footprints"].as_array().unwrap());
    assert_eq!(nets, *full["nets"].as_array().unwrap());
    assert_eq!(short["footprintCount"], parts.len());
    assert_eq!(short["netCount"], nets.len());
}

#[test]
fn script_api_returns_the_linked_method_and_its_signatures() {
    let board = Board::new("script-api-section");
    let section = board.run(&["script", "api", "Board.md#padreference-number"], None);
    assert!(section.status.success(), "{section:?}");
    let body = String::from_utf8(section.stdout).unwrap();
    assert!(body.starts_with("### .pad(reference, number)"), "{body}");
    assert!(body.contains("Board.pad("), "{body}");
    assert!(!body.contains("### .pads("), "{body}");
    assert!(!body.contains("Board.pads("), "{body}");
}

#[test]
fn a_json_dump_is_the_same_on_stdout_and_in_a_file() {
    let board = Board::new("dump-file");
    let printed = board.run(&["geometry", "dump", "board.kicad_pro"], None);
    assert!(printed.status.success());
    let written = board.run(
        &[
            "geometry",
            "dump",
            "--output",
            "out/d.json",
            "board.kicad_pro",
        ],
        None,
    );
    assert!(written.status.success());
    assert!(String::from_utf8_lossy(&written.stderr).starts_with("Wrote "));
    let file = std::fs::read(board.0.join("out/d.json")).unwrap();
    assert_eq!(
        String::from_utf8(printed.stdout).unwrap().trim_end(),
        String::from_utf8(file).unwrap()
    );
    let png = board.run(
        &["geometry", "dump", "--format", "png", "--output", "-"],
        None,
    );
    assert_eq!(png.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&png.stderr).contains("png output cannot be stdout"));
}

/// Needs `kicad-cli`: `cargo test -p pcbcraft --test fixture_board -- --ignored`.
#[test]
#[ignore]
fn exports_write_the_same_bytes_they_print_and_refuse_binary_stdout() {
    let board = Board::new("exports");
    let printed = board.run(&["export", "pos", "board.kicad_pcb", "-o", "-"], None);
    assert!(printed.status.success(), "{printed:?}");
    let written = board.run(&["export", "pos", "board.kicad_pcb"], None);
    assert!(written.status.success(), "{written:?}");
    assert_eq!(
        printed.stdout,
        std::fs::read(board.0.join("board-pos.csv")).unwrap()
    );

    let zip = board.run(
        &["export", "gerbers", "board.kicad_pcb", "-o", "g/b.zip"],
        None,
    );
    assert!(zip.status.success(), "{zip:?}");
    assert!(std::fs::read(board.0.join("g/b.zip"))
        .unwrap()
        .starts_with(b"PK"));
    let refused = board.run(&["export", "gerbers", "board.kicad_pcb", "-o", "-"], None);
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("zip output cannot be stdout"));

    let render = board.run(&["export", "2d", "board.kicad_pcb", "--width", "128"], None);
    assert!(render.status.success(), "{render:?}");
    assert!(std::fs::read(board.0.join("board-2d.png"))
        .unwrap()
        .starts_with(b"\x89PNG"));
}

#[test]
fn an_mcp_script_returns_its_output_and_images() {
    let board = Board::new("mcp-script");
    let mut child = Command::new(env!("CARGO_BIN_EXE_pcbcraft"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn pcbcraft mcp");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let _guard = KillOnDrop(&mut child);
    send(
        &mut stdin,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#,
    );
    read_line(&mut stdout);
    send(
        &mut stdin,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    );
    let call = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "script_run",
            "arguments": {
                "cwd": board.0.display().to_string(),
                "arg": ["window=15-25x15-25"],
                "source": "print(`window ${ARGS.window}`);\nemit(geometry_find_symbol(#{ reference: \"R1\" }).reference);\ngeometry_dump(#{ format: \"png\", window: ARGS.window })"
            }
        }
    });
    send(&mut stdin, &call.to_string());
    let reply: Value = serde_json::from_str(&read_line(&mut stdout)).unwrap();
    assert_ne!(reply["result"]["isError"], Value::Bool(true), "{reply}");
    let content = reply["result"]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "text");
    assert_eq!(content[0]["text"], "window 15-25x15-25\nR1\n");
    let notes = content[1]["text"].as_str().unwrap();
    let frame = "pcb-geometry.png: 2048×2048 px, 170.67 px/mm; x 14.00 to 26.00 mm from left to right, y 14.00 to 26.00 mm from top to bottom\n";
    assert!(notes.starts_with(frame), "{notes}");
    // Two tools read the board; it is named once.
    assert_eq!(
        notes.matches("board.kicad_pcb: saved ").count(),
        1,
        "{notes}"
    );
    assert_eq!(content[2]["type"], "image");
    assert_eq!(content[2]["mimeType"], "image/png");
    assert!(content[2]["data"]
        .as_str()
        .unwrap()
        .starts_with("iVBORw0KGgo"));
    assert!(!board.0.join("pcb-geometry.png").exists());
}

#[test]
fn dump_filters_nets_and_draws_marks_without_a_script() {
    let board = Board::new("marks");
    let sig = board.json(&["geometry", "dump", "--net", "SIG", "board.kicad_pro"]);
    let shapes: Vec<&Value> = sig["layers"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|shapes| shapes.as_array().unwrap())
        .collect();
    assert!(shapes.iter().any(|shape| shape["net"] == "SIG"));
    assert!(shapes
        .iter()
        .all(|shape| shape["net"] == "SIG" || shape["source"] == "edge"));

    let marked = board.run(
        &[
            "geometry",
            "dump",
            "--format",
            "png",
            "--output",
            "m.png",
            "--mark",
            r#"{"kind":"marker","at":[20,20],"text":"1"}"#,
            "board.kicad_pro",
        ],
        None,
    );
    assert!(marked.status.success(), "{marked:?}");
    let plain = board.run(
        &[
            "geometry",
            "dump",
            "--format",
            "png",
            "--output",
            "p.png",
            "board.kicad_pro",
        ],
        None,
    );
    assert!(plain.status.success());
    assert_ne!(
        std::fs::read(board.0.join("m.png")).unwrap(),
        std::fs::read(board.0.join("p.png")).unwrap()
    );

    let json_with_mark = board.run(
        &[
            "geometry",
            "dump",
            "--mark",
            r#"{"kind":"line","from":[0,0],"to":[1,1]}"#,
        ],
        None,
    );
    assert_eq!(json_with_mark.status.code(), Some(1));
    let bad_mark = board.run(
        &[
            "geometry",
            "dump",
            "--format",
            "png",
            "--mark",
            r#"{"kind":"star"}"#,
        ],
        None,
    );
    assert_eq!(bad_mark.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad_mark.stderr).contains("mark 1"));
}

#[test]
fn an_inline_output_comes_back_over_mcp_as_an_image() {
    let board = Board::new("inline");
    let mut child = Command::new(env!("CARGO_BIN_EXE_pcbcraft"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn pcbcraft mcp");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let _guard = KillOnDrop(&mut child);
    send(
        &mut stdin,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#,
    );
    read_line(&mut stdout);
    send(
        &mut stdin,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    );
    let call = serde_json::json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "geometry_dump", "arguments": {
            "cwd": board.0.display().to_string(), "format": "png", "output": "inline",
            "window": "15-25x15-25",
            "mark": [{"kind": "arrow", "from": [16, 20], "to": [19, 20], "color": "cyan"}]
        }}
    });
    send(&mut stdin, &call.to_string());
    let reply: Value = serde_json::from_str(&read_line(&mut stdout)).unwrap();
    assert_ne!(reply["result"]["isError"], Value::Bool(true), "{reply}");
    let content = reply["result"]["content"].as_array().unwrap();
    assert!(
        content.iter().any(|block| block["type"] == "image"),
        "{reply}"
    );
    assert!(!board.0.join("pcb-geometry.png").exists());
    assert!(!board.0.join("inline").exists());
}

#[test]
fn an_open_board_is_a_warning_and_the_data_stays_clean() {
    let board = Board::new("open");
    let find = ["geometry", "find-symbol", "R1", "board.kicad_pro"];
    assert_eq!(board.run(&find, None).stderr, b"");
    // The project manager alone holds no unsaved board.
    std::fs::write(board.0.join("~board.kicad_pro.lck"), "{}").unwrap();
    assert_eq!(board.run(&find, None).stderr, b"");
    std::fs::write(board.0.join("~board.kicad_pcb.lck"), "{}").unwrap();
    let output = board.run(&find, None);
    let warning = String::from_utf8(output.stderr).unwrap();
    assert!(
        warning.starts_with("board.kicad_pcb: saved ")
            && warning.contains("KiCad has it open, or left"),
        "{warning}"
    );
    serde_json::from_slice::<Value>(&output.stdout).expect("JSON on stdout");
}

#[test]
fn board_rules_name_the_class_behind_each_length() {
    let board = Board::new("rules");
    let rules = board.json(&["board", "rules", "--net", "SIG", "--format", "json"]);
    assert_eq!(rules["netClasses"], serde_json::json!(["Default"]));
    assert_eq!(rules["rules"]["clearance"]["from"], "Default");
    assert_eq!(rules["customRules"], false);

    let add = [
        "board",
        "net-classes",
        "add",
        "Fast",
        "--track-width",
        "0.4",
    ];
    let mut add = add.to_vec();
    add.extend(["--pattern", "SI*"]);
    assert!(board.run(&add, None).status.success());
    std::fs::write(
        board.0.join("board.kicad_dru"),
        "(version 1)\n(rule \"x\" (constraint clearance (min 1mm)))\n",
    )
    .unwrap();
    let rules = board.json(&["board", "rules", "--net", "SIG", "--format", "json"]);
    assert_eq!(rules["netClasses"], serde_json::json!(["Fast", "Default"]));
    assert_eq!(rules["matchedBy"][0]["text"], "SI*");
    let width = serde_json::json!({"mm": 0.4, "from": "Fast"});
    assert_eq!(rules["rules"]["track_width"], width);
    assert_eq!(rules["rules"]["clearance"]["from"], "Default");
    assert_eq!(rules["customRules"], true);
    assert_eq!(rules["custom"]["rules"][0]["min"], 1.0);

    let text = board.run(&["board", "rules", "--net", "SIG"], None);
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.starts_with("SIG  classes: Fast, Default\n"), "{text}");
    assert!(text.contains("custom rules, which win over"), "{text}");
    let unknown = board.run(&["board", "rules", "--net", "sig"], None);
    let message = String::from_utf8(unknown.stderr).unwrap();
    assert!(message.contains("did you mean 'SIG'"), "{message}");
}

#[test]
fn a_baseline_leaves_only_what_an_edit_added() {
    let board = Board::with_a_thin_via("baseline");
    let spec = r#"{"project": "board.kicad_pro"}"#;
    let run = |args: &[&str]| {
        let mut all = vec!["tests", "single-run", "JLCPCBDFM"];
        all.extend(args);
        let output = board.run(&all, Some(spec));
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap() + &String::from_utf8_lossy(&output.stderr),
        )
    };
    let (code, text) = run(&["--baseline", "dfm.json"]);
    assert_eq!(code, Some(2));
    assert!(text.contains("save_baseline writes one"), "{text}");

    let (code, text) = run(&["--save-baseline", "dfm.json"]);
    assert_eq!(code, Some(1), "the board has a thin via: {text}");
    assert!(text.contains("dfm.json"), "{text}");
    let (code, text) = run(&["--baseline", "dfm.json"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("Baseline: 0 new"), "{text}");
    assert!(!text.contains("✗"), "{text}");

    // A via beside the first one, too close for a drill.
    let path = board.0.join("board.kicad_pcb");
    let text = std::fs::read_to_string(&path).unwrap();
    let old = "(via (at 26 22)";
    assert!(text.contains(old));
    let new = format!(
        "(via (at 26.4 22) (size 0.5) (drill 0.3) (layers \"F.Cu\" \"B.Cu\") (net 1))\n  {old}"
    );
    std::fs::write(&path, text.replace(old, &new)).unwrap();
    let (code, text) = run(&["--baseline", "dfm.json"]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("✗ JLCPCBDFM.via-hole-spacing"), "{text}");
    assert!(text.contains("via hole to via hole 0.100 mm"), "{text}");
}

#[test]
fn a_picture_can_name_the_parts_and_fade_all_but_one_net() {
    let board = Board::new("guides");
    let picture = |name: &str, args: &[&str]| {
        let mut all = vec!["geometry", "dump", "15-30x15-27", "board.kicad_pro"];
        all.extend(["--format", "png", "--output", name]);
        all.extend(args);
        let output = board.run(&all, None);
        let error = String::from_utf8_lossy(&output.stderr).into_owned();
        (
            output.status.success(),
            error,
            std::fs::read(board.0.join(name)).ok(),
        )
    };
    let (_, _, plain) = picture("plain.png", &[]);
    let (ok, error, guided) = picture(
        "guided.png",
        &["--labels", "--grid", "1", "--highlight", "SIG"],
    );
    assert!(ok, "{error}");
    assert_ne!(plain.unwrap(), guided.unwrap());
    let (ok, error, _) = picture("bad.png", &["--highlight", "sig"]);
    assert!(!ok && error.contains("did you mean 'SIG'"), "{error}");
    let json = board.run(&["geometry", "dump", "board.kicad_pro", "--labels"], None);
    assert!(!json.status.success());

    // The width of a PNG is at byte 16 of the file.
    let (ok, error, narrow) = picture("narrow.png", &["--width", "300"]);
    let narrow = narrow.unwrap_or_default();
    assert!(ok, "{error}");
    let width = u32::from_be_bytes(narrow[16..20].try_into().unwrap());
    assert!((299..=301).contains(&width), "{width}");
    let (ok, error, _) = picture("dot.png", &["--width", "3"]);
    assert!(!ok && error.contains("64 to 4096"), "{error}");
}

/// A module at the upper edge, whose footprint keeps copper from its antenna on
/// the two sides that a board with two layers has.
const MODULE: &str = r#"
  (footprint "RF:Module" (layer "F.Cu") (at 30 16)
    (property "Reference" "U1" (at 0 0 0) (layer "F.SilkS"))
    (pad "1" smd rect (at -4 2) (size 1 1) (layers "F.Cu") (net 2 "SIG"))
    (zone (layers "F.Cu" "B.Cu")
      (keepout (tracks not_allowed) (vias not_allowed) (pads allowed) (copperpour not_allowed) (footprints allowed))
      (polygon (pts (xy 25 10) (xy 35 10) (xy 35 15) (xy 25 15)))))"#;

/// The board of the fixture with four layers, a radio, and one via between the
/// inner ones.
fn board_with_a_radio(name: &str, via_at: &str, gain: &str) -> Board {
    let board = Board::new(name);
    let path = board.0.join("board.kicad_pcb");
    let text = std::fs::read_to_string(&path).unwrap();
    let inner = "(0 \"F.Cu\" signal) (1 \"In1.Cu\" signal) (2 \"In2.Cu\" signal)";
    let text = text
        .replace("(0 \"F.Cu\" signal)", inner)
        .replace("(xy 11 11) (xy 39 11)", "(xy 11 16) (xy 39 16)");
    let via = format!(
        "(via buried (at {via_at}) (size 0.6) (drill 0.3) (layers \"In1.Cu\" \"In2.Cu\") (net 1))"
    );
    let end = text.trim_end().strip_suffix(')').unwrap();
    std::fs::write(&path, format!("{end}{MODULE}\n  {via})\n")).unwrap();
    let product = format!(
        "product:\n  radio:\n    - {{ part: U1, band: 2.4GHz, power: 17dBm, loss: 1dB{gain} }}\n"
    );
    std::fs::write(board.0.join("pcbcraft.yaml"), product).unwrap();
    board
}

fn radio_findings(board: &Board) -> (Option<i32>, Vec<(String, String)>) {
    let spec = serde_json::json!({
        "project": "board.kicad_pro",
        "radiated": [{ "band": "2.4GHz", "max": "20dBm", "source": "EN 300 328 V2.2.2" }]
    });
    let args = [
        "tests",
        "single-run",
        "RadioIntegration",
        "--format",
        "json",
    ];
    let output = board.run(&args, Some(&spec.to_string()));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    let findings = report["findings"].as_array().into_iter().flatten();
    let text = |own: &Value| own.as_str().unwrap().to_string();
    let findings = findings.map(|own| (text(&own["severity"]), text(&own["message"])));
    (output.status.code(), findings.collect())
}

#[test]
fn a_via_below_an_antenna_and_a_strong_antenna_fail() {
    let good = board_with_a_radio("radio-good", "30 20", ", gain: 2dBi");
    assert_eq!(radio_findings(&good), (Some(0), Vec::new()));

    let bad = board_with_a_radio("radio-bad", "30 12", ", gain: 5dBi");
    let (code, findings) = radio_findings(&bad);
    assert_eq!(code, Some(1));
    let error = |text: &str| ("error".to_string(), text.to_string());
    assert_eq!(
        findings,
        [
            error("1 via of GND in the area of the antenna of U1, on In1.Cu, In2.Cu"),
            error(
                "U1 at 2.4 GHz radiates 21 dBm, above 20 dBm; with this antenna the transmitter \
                 may give 16 dBm at most"
            ),
        ]
    );

    let open = board_with_a_radio("radio-open", "30 20", "");
    let (code, findings) = radio_findings(&open);
    assert_eq!((code, findings.len()), (Some(0), 1));
    assert_eq!(findings[0].0, "warning");
    assert!(
        findings[0].1.ends_with("does not say: gain"),
        "{findings:?}"
    );
}

#[test]
fn a_test_of_a_radio_stops_when_the_product_has_none_or_another() {
    let board = board_with_a_radio("radio-names", "30 20", "");
    let path = board.0.join("pcbcraft.yaml");
    let said_of = |product: &str, own: &str| {
        std::fs::write(&path, product).unwrap();
        let spec = format!(r#"{{ "project": "board.kicad_pro"{own} }}"#);
        let output = board.run(&["tests", "single-run", "RadioIntegration"], Some(&spec));
        assert_eq!(output.status.code(), Some(2));
        String::from_utf8_lossy(&output.stderr).into_owned()
            + &String::from_utf8_lossy(&output.stdout)
    };
    let said = |product: &str| said_of(product, "");
    assert!(said("tests: {}\n").contains("pcbcraft.yaml says nothing of a radio"));
    let wrong = said("product: { radio: [{ part: U9, band: 2.4GHz }] }\n");
    assert!(
        wrong.contains("product.radio in pcbcraft.yaml: no part 'U9'"),
        "{wrong}"
    );

    let radio = "product: { radio: [{ part: U1, band: 2.4GHz }] }\n";
    let area = |part: &str, to: &str| {
        said_of(
            radio,
            &format!(r#", "keepOut": {{ "{part}": {{ "from": [0, 0], "to": {to} }} }}"#),
        )
    };
    assert!(area("U2", "[1, 1]").contains("has no radio 'U2'; "));
    assert!(area("U1", "[1, 0]").contains("from and to have to differ in x and in y"));
    let limit = r#", "radiated": [{ "band": "868MHz", "max": "14dBm", "source": "x" }]"#;
    assert!(said_of(radio, limit).contains("has no radio at '868 MHz'"));
}
