//! `b.impedance`, `b.current`, `b.heat`, and `b.fields` on boards whose answers
//! are known, and the raw runs of Elmer and openEMS. Run with
//! `make test-fields`.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

struct Board(PathBuf);

impl Drop for Board {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const NETS: [&str; 5] = ["", "GND", "A", "D+", "D-"];

fn net(name: &str) -> usize {
    NETS.iter().position(|net| *net == name).unwrap()
}

fn track(name: &str, from: (f64, f64), to: (f64, f64), width: f64) -> String {
    format!(
        "(segment (start {} {}) (end {} {}) (width {width}) (layer \"F.Cu\") (net {}))\n",
        from.0,
        from.1,
        to.0,
        to.1,
        net(name)
    )
}

fn plane(layer: &str, from: (f64, f64), to: (f64, f64)) -> String {
    let ((x, y), (right, down)) = (from, to);
    let points = format!("(xy {x} {y}) (xy {right} {y}) (xy {right} {down}) (xy {x} {down})");
    format!(
        "(zone (net 1) (net_name \"GND\") (layer \"{layer}\") (connect_pads (clearance 0.2)) \
         (polygon (pts {points})) (filled_polygon (layer \"{layer}\") (pts {points})))\n"
    )
}

fn pad(reference: &str, at: (f64, f64), (width, height): (f64, f64), name: &str) -> String {
    format!(
        "(footprint \"Test:{reference}\" (layer \"F.Cu\") (at {} {})\n\
         (property \"Reference\" \"{reference}\" (at 0 0 0) (layer \"F.SilkS\"))\n\
         (pad \"1\" smd rect (at 0 0) (size {width} {height}) (layers \"F.Cu\" \"F.Mask\") (net {} \"{name}\")))\n",
        at.0,
        at.1,
        net(name)
    )
}

impl Board {
    /// `copper` and `insulation` are the thicknesses from the front to the back.
    fn new(
        name: &str,
        size: (f64, f64),
        copper: &[f64],
        insulation: &[(f64, f64)],
        body: &str,
    ) -> Self {
        let dir =
            std::env::temp_dir().join(format!("pcbcraft-fields-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let last = copper.len() - 1;
        let layer = |index: usize| match index {
            0 => "F.Cu".to_string(),
            own if own == last => "B.Cu".into(),
            own => format!("In{own}.Cu"),
        };
        let mut layers = String::new();
        let mut stack = String::new();
        for (index, thick) in copper.iter().enumerate() {
            let number = if index == last { 31 } else { index };
            layers += &format!("({number} \"{}\" signal) ", layer(index));
            stack += &format!(
                "(layer \"{}\" (type \"copper\") (thickness {thick}))\n",
                layer(index)
            );
            if let Some((thick, epsilon)) = insulation.get(index) {
                stack += &format!(
                    "(layer \"dielectric {}\" (type \"core\") (thickness {thick}) (material \"FR4\") (epsilon_r {epsilon}) (loss_tangent 0.02))\n",
                    index + 1
                );
            }
        }
        let nets = NETS.iter().enumerate();
        let nets: String = nets
            .map(|(number, name)| format!("(net {number} \"{name}\")\n"))
            .collect();
        let text = format!(
            "(kicad_pcb (version 20240108) (generator \"pcbcraft-fixture\") (general (thickness 1.6))\n\
             (layers {layers}(37 \"F.SilkS\" user) (39 \"F.Mask\" user) (44 \"Edge.Cuts\" user))\n\
             (setup (stackup\n{stack}))\n{nets}{body}\
             (gr_rect (start 0 0) (end {} {}) (stroke (width 0.1)) (layer \"Edge.Cuts\")))\n",
            size.0, size.1
        );
        std::fs::write(dir.join("board.kicad_pcb"), text).unwrap();
        let rules = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/two-resistors/board.kicad_pro"
        );
        std::fs::copy(rules, dir.join("board.kicad_pro")).unwrap();
        Self(dir)
    }

    /// Four layers with 0.21 mm to the plane, where 0.35 mm has 50 ohms.
    fn with_lines(name: &str, extra: &str) -> Self {
        let body = [
            pad("J1", (5.0, 5.0), (0.35, 0.35), "A"),
            pad("J2", (15.0, 5.0), (0.35, 0.35), "A"),
            track("A", (5.0, 5.0), (15.0, 5.0), 0.35),
            track("D+", (3.0, 15.0), (17.0, 15.0), 0.24),
            track("D-", (3.0, 15.39), (17.0, 15.39), 0.24),
            plane("In2.Cu", (0.3, 0.3), (19.7, 19.7)),
            extra.to_string(),
        ];
        Self::new(
            name,
            (20.0, 20.0),
            &[0.035, 0.0152, 0.0152, 0.035],
            &[(0.21, 4.4), (1.065, 4.6), (0.21, 4.4)],
            &body.concat(),
        )
    }

    fn output(&self, args: &[&str]) -> (Option<i32>, String, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_pcbcraft"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        (
            output.status.code(),
            text(&output.stdout),
            text(&output.stderr),
        )
    }

    fn script(&self, text: &str) -> Value {
        let (_, own, err) = self.output(&["script", "run", "-e", text]);
        serde_json::from_str(&own).unwrap_or_else(|_| panic!("{text}: {err}"))
    }
}

fn near(value: &Value, wanted: f64, share: f64) {
    let own = value.as_f64().unwrap_or_else(|| panic!("no number"));
    let error = (own - wanted).abs() / wanted.abs();
    assert!(error < share, "{own} is not {wanted}");
}

#[test]
#[ignore = "needs elmer"]
fn elmer_finds_the_impedance_that_the_factory_gives() {
    let own = Board::with_lines("impedance", &plane("In1.Cu", (0.3, 0.3), (19.7, 19.7)));
    let answer = own.script(r#"let b = board(); [b.impedance("A"), b.impedance(["D+", "D-"])]"#);
    near(&answer[0]["ohms"], 50.0, 0.03);
    assert_eq!(answer[0]["kind"], "single");
    near(&answer[1]["ohms"], 90.0, 0.03);
}

/// The line of `EMCValidator.pair-impedance`, for a pair that should have so
/// many ohms, and how the run ended.
fn pair_test(own: &Board, ohms: u32, elmer: Option<&str>) -> (Option<i32>, Value) {
    let pairs = json!([{ "nets": ["D+", "D-"], "ohms": ohms }]);
    let spec = json!({
        "project": "board.kicad_pro",
        "checks": { "pair-impedance": { "settings": { "pairs": pairs } } }
    });
    let mut command = Command::new(env!("CARGO_BIN_EXE_pcbcraft"));
    command.args(["tests", "single-run", "EMCValidator", "--format", "json"]);
    command.current_dir(&own.0).stdin(Stdio::piped());
    command.stdout(Stdio::piped()).stderr(Stdio::null());
    if let Some(elmer) = elmer {
        command.env("ELMERSOLVER", elmer);
    }
    let mut child = command.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(spec.to_string().as_bytes()).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON output");
    let findings = report["findings"].as_array().unwrap().iter();
    let own = findings.filter(|own| own["subtest"] == "pair-impedance");
    (output.status.code(), own.cloned().collect())
}

#[test]
#[ignore = "needs elmer"]
fn elmer_tests_a_pair_against_the_ohms_that_the_test_names() {
    let own = Board::with_lines("pair", &plane("In1.Cu", (0.3, 0.3), (19.7, 19.7)));
    let (_, found) = pair_test(&own, 90, None);
    assert_eq!(found, json!([]));
    let (_, found) = pair_test(&own, 120, None);
    assert_eq!(found[0]["severity"], "error", "{found}");
    near(&found[0]["value"], 90.0, 0.03);
}

#[test]
fn a_computer_without_a_solver_does_not_fail_a_pair() {
    let own = Board::with_lines("no-solver", &plane("In1.Cu", (0.3, 0.3), (19.7, 19.7)));
    let (_, found) = pair_test(&own, 120, Some("/there/is/no/ElmerSolver"));
    assert_eq!(found[0]["severity"], "warning", "{found}");
    let text = found[0]["message"].as_str().unwrap();
    assert!(
        text.contains("there is no program /there/is/no/ElmerSolver"),
        "{text}"
    );
}

#[test]
#[ignore = "needs elmer"]
fn elmer_heats_a_track_by_its_own_resistance() {
    let body = [
        pad("J1", (0.5, 10.0), (1.0, 1.0), "A"),
        pad("J2", (19.5, 10.0), (1.0, 1.0), "A"),
        track("A", (0.5, 10.0), (19.5, 10.0), 1.0),
    ];
    let own = Board::new(
        "current",
        (20.0, 20.0),
        &[0.035, 0.035],
        &[(1.53, 4.5)],
        &body.concat(),
    );
    let answer = own.script(
        r#"let b = board();
           let ask = #{ from: "J1", to: "J2", amps: 3, heat: false };
           let cold = b.current("A", ask);
           ask.heat = true;
           [cold, b.current("A", ask)]"#,
    );
    // 19 mm of copper of 1 × 0.035 mm, and less where the pads are.
    near(&answer[0]["milliohms"], 1.724e-2 * 19.0 / 0.035, 0.06);
    let (cold, warm) = (&answer[0]["milliohms"], &answer[1]["milliohms"]);
    let rise = answer[1]["riseK"].as_f64().unwrap();
    // The hottest place is a little warmer than all of the track.
    let growth = warm.as_f64().unwrap() / cold.as_f64().unwrap() - 1.0;
    let ambient = 5.0 * 0.0039;
    assert!((10.0..60.0).contains(&rise), "{answer}");
    assert!(
        (growth - ambient - rise * 0.0039).abs() < 0.03,
        "{growth} {rise}"
    );
}

/// On a board with such a branch the iterations of Elmer did not converge.
#[test]
#[ignore = "needs elmer"]
fn elmer_and_the_estimate_agree_on_a_net_with_a_long_branch() {
    let body = [
        pad("J1", (1.0, 2.0), (1.0, 1.0), "A"),
        pad("J2", (20.0, 2.0), (1.0, 1.0), "A"),
        pad("R1", (70.0, 18.0), (0.6, 0.6), "A"),
        track("A", (1.0, 2.0), (20.0, 2.0), 1.0),
        track("A", (10.0, 2.0), (10.0, 18.0), 0.2),
        track("A", (10.0, 18.0), (70.0, 18.0), 0.2),
    ];
    let own = Board::new(
        "branch",
        (72.0, 20.0),
        &[0.035, 0.035],
        &[(1.53, 4.5)],
        &body.concat(),
    );
    let answer = own.script(
        r#"let b = board();
           let ask = #{ from: "J1", to: #{ J2: 2, R1: 0.01 }, heat: false };
           let field = b.current("A", ask);
           ask.estimate = true;
           [field, b.current("A", ask)]"#,
    );
    let (field, estimate) = (&answer[0], &answer[1]);
    assert_eq!(field.get("estimate"), None, "{field}");
    assert_eq!(estimate["estimate"], true);
    for (sink, share) in [(0, 0.05), (1, 0.03)] {
        let volts = |own: &Value| own["drops"][sink]["millivolts"].as_f64().unwrap();
        near(&estimate["drops"][sink]["millivolts"], volts(field), share);
    }
}

/// Two tracks to a plane, one 8 mm longer than the other: what it has more is that
/// of a line, which is impedance times delay.
#[test]
#[ignore = "needs elmer"]
fn elmer_and_the_inductance_of_a_track_agree() {
    let via = |x: f64, y: f64| {
        format!(
            "(via (at {x} {y}) (size 0.4) (drill 0.2) (layers \"F.Cu\" \"B.Cu\") (net {}))\n",
            net("GND")
        )
    };
    let extra = [
        plane("In1.Cu", (0.3, 0.3), (19.7, 19.7)),
        pad("C1", (4.0, 8.0), (0.35, 0.35), "GND"),
        track("GND", (4.0, 8.0), (6.0, 8.0), 0.35),
        via(6.0, 8.0),
        pad("C2", (4.0, 11.0), (0.35, 0.35), "GND"),
        track("GND", (4.0, 11.0), (14.0, 11.0), 0.35),
        via(14.0, 11.0),
    ];
    let own = Board::with_lines("inductance", &extra.concat()).script(
        r#"let b = board();
           let line = b.impedance("A");
           let ways = ["C1", "C2"].map(|part| b.inductance(part + ".1", "GND").nh);
           #{ line: line.ohms * line.psPerMm / 1000.0, track: (ways[1] - ways[0]) / 8.0 }"#,
    );
    let line = own["line"].as_f64().unwrap();
    assert!((0.25..0.35).contains(&line), "{own}");
    near(&own["track"], line, 0.05);
}

#[test]
#[ignore = "needs elmer"]
fn elmer_spreads_heat_better_with_a_plane() {
    let part = pad("U1", (20.0, 20.0), (10.0, 10.0), "GND");
    let kelvin = |name: &str, extra: &str| {
        let body = format!("{part}{extra}");
        let own = Board::new(name, (40.0, 40.0), &[0.035, 0.035], &[(1.53, 4.5)], &body);
        let answer = own.script("board().heat(#{ U1: 1 })");
        assert_eq!(answer["parts"][0]["part"], "U1");
        answer["parts"][0]["kelvinPerWatt"].as_f64().unwrap()
    };
    let (alone, with_plane) = std::thread::scope(|scope| {
        let alone = scope.spawn(|| kelvin("alone", ""));
        let with_plane = kelvin("plane", &plane("B.Cu", (0.0, 0.0), (40.0, 40.0)));
        (alone.join().unwrap(), with_plane)
    });
    // A board of one temperature has 1 / (10 · 2 · 0.04²) = 31 K/W, and the way
    // through the insulation under the pad has 1.53 / (0.3 · 100) = 51 K/W at most.
    assert!((50.0..85.0).contains(&with_plane), "{with_plane}");
    assert!(alone > with_plane * 1.3, "{alone} {with_plane}");
}

#[test]
#[ignore = "needs openems"]
fn openems_sees_a_slot_under_a_line() {
    let slot = [
        plane("In1.Cu", (0.3, 0.3), (9.5, 19.7)),
        plane("In1.Cu", (10.5, 0.3), (19.7, 19.7)),
        plane("In1.Cu", (9.0, 7.0), (11.0, 19.7)),
    ];
    let own = Board::with_lines("slot", &slot.concat());
    let answer = own.script(
        r#"let b = board();
           let ask = #{ from: "J1.1", to: "J2.1", hertz: "5GHz", points: 5 };
           let slot = b.fields("A", ask);
           ask.solid = true;
           [slot, b.fields("A", ask)]"#,
    );
    let last = |own: &Value, key: &str| own["points"][4][key].as_f64().unwrap();
    let (slot, solid) = (&answer[0], &answer[1]);
    assert!(last(solid, "s11Db") < -15.0, "{solid}");
    assert!(last(slot, "s11Db") > last(solid, "s11Db") + 5.0, "{slot}");
    assert!(last(solid, "s21Db") > -0.5, "{solid}");
    // 10 mm with some 6.2 ps each.
    near(&solid["delayPs"], 61.6, 0.04);
    assert_eq!(solid["solid"], true);
    for own in [slot, solid] {
        assert!(own["ringingLeft"].as_f64().unwrap() < 0.005, "{own}");
        assert!(!own["leftOut"].to_string().contains("ringing"), "{own}");
    }
}

#[test]
#[ignore = "needs openems"]
fn openems_takes_a_part_of_a_line() {
    let own = Board::with_lines("part", &plane("In1.Cu", (0.3, 0.3), (19.7, 19.7)));
    let answer = own
        .script(r#"board().fields("A", #{ from: "J1.1", to: "J2.1", along: [2, 8], points: 5 })"#);
    assert_eq!(answer["along"], serde_json::json!([2.0, 8.0]));
    near(&answer["wholeMm"], 10.0, 1e-3);
    near(&answer["lengthMm"], 6.0, 1e-3);
    assert_eq!(answer["to"], "8.00 mm from J1.1");
    // 6 mm with some 6.2 ps each, and nothing that sends much back.
    near(&answer["delayPs"], 37.0, 0.06);
    near(&answer["lineOhms"], 50.0, 0.06);
    let last = answer["points"][4]["s11Db"].as_f64().unwrap();
    assert!(last < -15.0, "{answer}");
}

/// The input that a script gives runs as it is, too.
#[test]
#[ignore = "needs openems"]
fn openems_runs_an_input_by_hand() {
    let own = Board::with_lines("raw", &plane("In1.Cu", (0.3, 0.3), (19.7, 19.7)));
    let (_, xml, err) = own.output(&[
        "script",
        "run",
        "-e",
        r#"board().fields("A", #{ from: "J1.1", to: "J2.1", hertz: "5GHz", run: false }).xml"#,
    ]);
    assert!(xml.contains("<openEMS>"), "{err}");
    std::fs::write(own.0.join("case.xml"), xml).unwrap();
    let args = ["openems", "run", "case.xml", "--hertz", "1e9"];
    let (code, answer, err) = own.output(&args);
    assert_eq!(code, Some(0), "{err}");
    let answer: Value = serde_json::from_str(&answer).unwrap();
    assert!(answer["ended"].as_str().unwrap().contains("end-criteria"));
    let probe = |name: &str| answer["probes"][name]["spectrum"][0]["magnitude"].as_f64();
    // Half of the voltage of the source is on each end of a line that fits.
    let (first, last) = (probe("ut1").unwrap(), probe("ut2").unwrap());
    assert!((last / first - 1.0).abs() < 0.1, "{first} {last}");

    let (code, _, err) = own.output(&["openems", "run", "-e", "<openEMS>"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("openEMS did not come to its end"), "{err}");
}

#[test]
#[ignore = "needs elmer"]
fn elmer_runs_an_input_by_hand() {
    let own = Board::new("hand", (10.0, 10.0), &[0.035, 0.035], &[(1.53, 4.5)], "");
    // A square of 1 by 1 with 0 on the left and 10 on the right.
    let grid = "***** ElmerGrid input file for structured grid generation *****\n\
        Version = 210903\nCoordinate System = Cartesian 2D\nSubcell Divisions in 2D = 1 1\n\
        Subcell Limits 1 = 0 1\nSubcell Limits 2 = 0 1\nMaterial Structure in 2D\n  1\nEnd\n\
        Materials Interval = 1 1\nBoundary Definitions\n  1 -4 1 1\n  2 -2 1 1\nEnd\n\
        Numbering = Horizontal\nElement Degree = 1\nElement Innernodes = False\nTriangles = False\n\
        Element Divisions 1 = 10\nElement Divisions 2 = 10\n";
    let sif = |procedure: &str| {
        format!(
            "Header\n Mesh DB \".\" \"mesh\"\nEnd\n\
             Simulation\n Coordinate System = Cartesian 2D\n Simulation Type = Steady State\n Steady State Max Iterations = 1\nEnd\n\
             Solver 1\n Equation = Heat Equation\n Variable = Temperature\n Procedure = \"{procedure}\" \"HeatSolver\"\n Linear System Solver = Direct\n Linear System Direct Method = Umfpack\nEnd\n\
             Solver 2\n Exec Solver = After All\n Procedure = \"SaveData\" \"SaveScalars\"\n Filename = \"out.dat\"\n Variable 1 = Temperature\n Operator 1 = max\n Operator 2 = mean\nEnd\n\
             Equation 1\n Active Solvers(1) = 1\nEnd\n\
             Material 1\n Heat Conductivity = 1\n Density = 1\nEnd\n\
             Body 1\n Equation = 1\n Material = 1\nEnd\n\
             Boundary Condition 1\n Target Boundaries(1) = 1\n Temperature = 0\nEnd\n\
             Boundary Condition 2\n Target Boundaries(1) = 2\n Temperature = 10\nEnd\n"
        )
    };
    let (code, answer, err) =
        own.output(&["elmer", "run", "-e", &sif("HeatSolve"), "--grid", grid]);
    assert_eq!(code, Some(0), "{err}");
    let answer: Value = serde_json::from_str(&answer).unwrap();
    near(
        &answer["scalars"]["out.dat"]["max: temperature"],
        10.0,
        1e-6,
    );
    near(
        &answer["scalars"]["out.dat"]["mean: temperature"],
        5.0,
        1e-6,
    );

    // Elmer itself ends with 0 here.
    let (code, _, err) = own.output(&["elmer", "run", "-e", &sif("NoSuch"), "--grid", grid]);
    assert_eq!(code, Some(1));
    assert!(err.contains("NoSuch"), "{err}");
}

/// A width that is found, drawn, and calculated on the board gives what was
/// asked for. The stackup of the board is not from a factory here.
#[test]
#[ignore = "needs elmer"]
fn elmer_finds_a_width_that_has_the_impedance_on_the_board() {
    let own = Board::with_lines("width", &plane("In1.Cu", (0.3, 0.3), (19.7, 19.7)));
    let ask = |args: &[&str]| -> Value {
        let args = [&["impedance", "--provider", "elmer"], args].concat();
        let (code, text, err) = own.output(&args);
        assert_eq!(code, Some(0), "{err}");
        serde_json::from_str(&text).unwrap()
    };
    let line = ask(&["--ohms", "50"]);
    let row = &line["stackups"][0];
    near(&row["ohms"], 50.0, 0.01);
    near(&row["widthMm"], 0.36, 0.03);
    assert_eq!(row["from"], "board");
    assert_eq!(row["planes"][0]["layer"], "In1.Cu");
    assert_eq!(row["planes"][0]["nets"][0], "GND");
    // The tracks of the board are as wide as these.
    let pair = ask(&["--width", "0.24", "--pair", "--gap", "0.15"]);
    let routed = own.script(r#"let b = board(); [b.impedance(["D+", "D-"]), b.impedance("A")]"#);
    let ohms = routed[0]["ohms"].as_f64().unwrap();
    near(&pair["stackups"][0]["ohms"], ohms, 0.005);
    let line = ask(&["--width", "0.35"]);
    let ohms = routed[1]["ohms"].as_f64().unwrap();
    near(&line["stackups"][0]["ohms"], ohms, 0.005);
    // The same tool from a script.
    let same = own.script(r#"impedance_calculate(#{ provider: "elmer", width: 0.35 })"#);
    assert_eq!(same["stackups"][0]["ohms"], line["stackups"][0]["ohms"]);
}
