//! The scripts shipped with the pcbcraft skill, run on a board made for them, and
//! those that simulate on a small schematic.
//!
//! The board is 60 × 40 mm with ground on the back. A slot 1 mm wide cuts that
//! ground from the top edge down to y = 14.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

const SCRIPTS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../dist/.skills/pcbcraft/scripts"
);

/// Any project file with design rules.
const RULES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/two-resistors/board.kicad_pro"
);

struct Board {
    dir: PathBuf,
}

impl Drop for Board {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Board {
    fn new(name: &str, extra: &Extra) -> Self {
        let dir =
            std::env::temp_dir().join(format!("pcbcraft-skill-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("board.kicad_pcb"), board(extra)).unwrap();
        std::fs::copy(RULES, dir.join("board.kicad_pro")).unwrap();
        Self { dir }
    }

    fn run(&self, script: &str, args: &[&str]) -> Result<Value, String> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pcbcraft"));
        command.args(["script", "run"]);
        command.arg(Path::new(SCRIPTS).join(format!("{script}.rhai")));
        for arg in args {
            command.args(["--arg", arg]);
        }
        let output = command.current_dir(&self.dir).output().unwrap();
        if output.status.success() {
            Ok(serde_json::from_slice(&output.stdout).expect("JSON output"))
        } else {
            Err(String::from_utf8_lossy(&output.stderr).into_owned())
        }
    }

    fn json(&self, script: &str, args: &[&str]) -> Value {
        self.run(script, args)
            .unwrap_or_else(|err| panic!("{script}: {err}"))
    }
}

/// A schematic with C1 on +5V, C2 and C3 on +3V3, and an inductor L1 from +5V to
/// the net SENSE.
fn sheets(name: &str) -> Board {
    sheets_with(name, ["L1", "2.2uH"])
}

/// The same with this reference and value for the part in the place of L1.
fn sheets_with(name: &str, [reference, value]: [&str; 2]) -> Board {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/small-schematic"
    );
    let dir = std::env::temp_dir().join(format!("pcbcraft-skill-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for entry in std::fs::read_dir(fixture).unwrap() {
        let entry = entry.unwrap();
        let mut text = std::fs::read_to_string(entry.path()).unwrap();
        if entry.file_name() == "mcu.kicad_sch" {
            text = text
                .replace("\"R1\"", &format!("\"{reference}\""))
                .replace("\"10k\"", &format!("\"{value}\""));
        }
        std::fs::write(dir.join(entry.file_name()), text).unwrap();
    }
    Board { dir }
}

const NETS: [&str; 7] = ["", "GND", "SLOT", "WHOLE", "VIN", "SW", "RF"];

fn net(name: &str) -> String {
    let number = NETS.iter().position(|net| *net == name).unwrap();
    format!("(net {number} \"{name}\")")
}

fn track(name: &str, from: (f64, f64), to: (f64, f64), width: f64) -> String {
    let number = NETS.iter().position(|net| *net == name).unwrap();
    format!(
        "(segment (start {} {}) (end {} {}) (width {width}) (layer \"F.Cu\") (net {number}))\n",
        from.0, from.1, to.0, to.1
    )
}

fn ground_via(x: f64, y: f64) -> String {
    format!("(via (at {x} {y}) (size 0.6) (drill 0.3) (layers \"F.Cu\" \"B.Cu\") (net 1))\n")
}

fn ground(layer: &str, points: &[(f64, f64)]) -> String {
    let points: String = points
        .iter()
        .map(|(x, y)| format!("(xy {x} {y})"))
        .collect();
    format!(
        "(zone (net 1) (net_name \"GND\") (layer \"{layer}\") (connect_pads (clearance 0.2)) \
         (polygon (pts {points})) (filled_polygon (layer \"{layer}\") (pts {points})))\n"
    )
}

/// A footprint on the front at `at` with square pads: number, x, y, size, net.
fn part(reference: &str, at: (f64, f64), pads: &[(&str, f64, f64, f64, String)]) -> String {
    let pads: String = pads
        .iter()
        .map(|(number, x, y, size, net)| {
            format!(
                "(pad \"{number}\" smd rect (at {x} {y}) (size {size} {size}) (layers \"F.Cu\") {net})\n"
            )
        })
        .collect();
    format!(
        "(footprint \"Test:{reference}\" (layer \"F.Cu\") (at {} {})\n\
         (property \"Reference\" \"{reference}\" (at 0 0 0) (layer \"F.SilkS\"))\n\
         (property \"Value\" \"value\" (at 0 0 0) (layer \"F.Fab\"))\n{pads})\n",
        at.0, at.1
    )
}

fn board(extra: &Extra) -> String {
    let mut body = String::new();
    // Ground on the back with the slot, and two strips beside the RF line.
    body += &ground(
        "B.Cu",
        &[
            (0.5, 0.5),
            (19.5, 0.5),
            (19.5, 14.0),
            (20.5, 14.0),
            (20.5, 0.5),
            (59.5, 0.5),
            (59.5, 39.5),
            (0.5, 39.5),
        ],
    );
    body += &ground(
        "F.Cu",
        &[(5.0, 33.0), (25.0, 33.0), (25.0, 34.6), (5.0, 34.6)],
    );
    body += &ground(
        "F.Cu",
        &[(5.0, 35.5), (25.0, 35.5), (25.0, 37.0), (5.0, 37.0)],
    );
    body += &track("SLOT", (10.0, 10.0), (30.0, 10.0), 0.2);
    body += &track("WHOLE", (10.0, 28.0), (30.0, 28.0), 0.2);
    body += &track("RF", (5.0, 35.0), (25.0, 35.0), 0.4);
    // Vias every 2 mm on one side of the line, two on the other.
    for step in 0..11 {
        body += &ground_via(5.0 + 2.0 * f64::from(step), 34.0);
    }
    body += &ground_via(5.0, 36.0);
    body += &ground_via(25.0, 36.0);
    // A converter with an exposed pad, one capacitor 1 mm away from both pins,
    // and one farther off.
    body += &part(
        "U1",
        (40.0, 10.0),
        &[
            ("1", -3.0, -1.0, 0.5, net("VIN")),
            ("2", -3.0, 1.0, 0.5, net("GND")),
            ("3", 3.0, -1.0, 0.5, net("SW")),
            ("4", 3.0, 1.0, 0.5, net("GND")),
            ("5", 0.0, 0.0, 3.0, net("GND")),
        ],
    );
    for (x, y) in [(39.2, 9.2), (40.8, 9.2), (39.2, 10.8), (40.8, 10.8)] {
        body += &ground_via(x, y);
    }
    let capacitor = [
        ("1", 0.0, -1.0, 0.5, net("VIN")),
        ("2", 0.0, 1.0, 0.5, net("GND")),
    ];
    body += &part("C1", (35.5, 10.0), &capacitor);
    body += &part("C2", (32.0, 10.0), &capacitor);
    body += &ground_via(35.5, 11.8);
    body += &extra.footprint;
    let mut nets: String = NETS
        .iter()
        .enumerate()
        .map(|(number, name)| format!("(net {number} \"{name}\")\n"))
        .collect();
    nets += &extra.nets;
    format!(
        "(kicad_pcb (version 20240108) (generator \"pcbcraft-fixture\") (general (thickness 1.6))\n\
         (layers (0 \"F.Cu\" signal) (31 \"B.Cu\" signal) (37 \"F.SilkS\" user) (44 \"Edge.Cuts\" user))\n\
         (setup (pad_to_mask_clearance 0))\n{nets}{body}\
         (gr_rect (start 0 0) (end 60 40) (stroke (width 0.1)) (layer \"Edge.Cuts\")))\n"
    )
}

/// A footprint for one test, and the declarations of the nets only it has.
#[derive(Default)]
struct Extra {
    footprint: String,
    nets: String,
}

/// A 21MTC connector: 1 to 11 downwards, 12 to 22 back up. `mirrored` puts the
/// second row on the other side, which turns the direction of the numbers.
fn mtc(mirrored: bool, third: &str) -> Extra {
    let named = [
        "AUX7", "AUX8", third, "AUX4", "CLK", "DATA", "F0R", "F0F", "LSA", "LSB", "", "VCC",
        "AUX3", "AUX2", "AUX1", "UPLUS", "AUX5", "MB", "MA", "GND", "TL", "TR",
    ];
    let across = if mirrored { -3.8 } else { 3.8 };
    let mut nets = String::new();
    let pads: Vec<(String, f64, f64, f64, String)> = named
        .iter()
        .enumerate()
        // The key has no pad, as the standard asks.
        .filter(|(_, name)| !name.is_empty())
        .map(|(index, name)| {
            let row = if index < 11 { index } else { 21 - index };
            let x = if index < 11 { 0.0 } else { across };
            // Numbers above the ones of the board, so that no net has two names.
            let net = match *name {
                "GND" => net("GND"),
                name => {
                    let net = format!("(net {} \"{name}\")", 100 + index);
                    nets += &format!("{net}\n");
                    net
                }
            };
            ((index + 1).to_string(), x, 1.27 * row as f64, 0.6, net)
        })
        .collect();
    let pads: Vec<(&str, f64, f64, f64, String)> = pads
        .iter()
        .map(|(number, x, y, size, net)| (number.as_str(), *x, *y, *size, net.clone()))
        .collect();
    Extra {
        footprint: part("J1", (50.0, 20.0), &pads),
        nets,
    }
}

#[test]
fn plane_gaps_finds_the_track_over_the_slot_and_the_way_around_it() {
    let board = Board::new("gaps", &Extra::default());
    let report = board.json("plane-gaps", &["net=[\"SLOT\",\"WHOLE\"]"]);
    assert_eq!(report["findings"], 1, "{report}");
    let gap = &report["worst"][0];
    assert_eq!(gap["net"], "SLOT");
    assert_eq!(gap["plane"], serde_json::json!(["B.Cu"]));
    assert!((gap["at"][0].as_f64().unwrap() - 20.0).abs() < 0.2, "{gap}");
    assert!((gap["gapMm"].as_f64().unwrap() - 1.0).abs() < 0.25, "{gap}");
    // Down to y = 14 and back up: 4 mm each way, less the 1 mm across.
    let detour = gap["detourMm"].as_f64().unwrap();
    assert!((6.5..9.0).contains(&detour), "{gap}");
    // The whole ground below the other track is no finding, and a limit above
    // the detour leaves nothing.
    let none = board.json("plane-gaps", &["net=SLOT", "detour=10"]);
    assert_eq!(none["findings"], 0, "{none}");
}

/// The board with four layers and the net WHOLE on In2.Cu too, 0.1 mm above the
/// ground on the back with its slot and 1.2 mm below the ground on In1.Cu.
fn between_two_planes(name: &str, other_side: &str) -> Board {
    let line = track("WHOLE", (10.0, 10.0), (30.0, 10.0), 0.2).replace("F.Cu", "In2.Cu");
    let extra = Extra {
        footprint: line + other_side,
        nets: String::new(),
    };
    let result = Board::new(name, &extra);
    let copper = |name: &str| format!("(layer \"{name}\" (type \"copper\") (thickness 0.035))");
    let between = |name: &str, thickness: f64| {
        format!("(layer \"{name}\" (type \"core\") (thickness {thickness}) (epsilon_r 4.4))")
    };
    let stackup = [
        copper("F.Cu"),
        between("dielectric 1", 0.1),
        copper("In1.Cu"),
        between("dielectric 2", 1.2),
        copper("In2.Cu"),
        between("dielectric 3", 0.1),
        copper("B.Cu"),
    ];
    let text = board(&extra)
        .replace(
            "(31 \"B.Cu\" signal)",
            "(1 \"In1.Cu\" signal) (2 \"In2.Cu\" signal) (31 \"B.Cu\" signal)",
        )
        .replace(
            "(setup ",
            &format!("(setup (stackup {}) ", stackup.concat()),
        );
    std::fs::write(result.dir.join("board.kicad_pcb"), text).unwrap();
    result
}

#[test]
fn plane_gaps_warns_when_the_plane_on_the_other_side_is_whole_at_the_gap() {
    // Whole, apart from the hole of a via in the middle of the gap.
    let whole = [
        (0.5, 0.5),
        (20.0, 0.5),
        (20.0, 9.6),
        (19.6, 9.6),
        (19.6, 10.4),
        (20.4, 10.4),
        (20.4, 9.6),
        (20.0, 9.6),
        (20.0, 0.5),
        (59.5, 0.5),
        (59.5, 39.5),
        (0.5, 39.5),
    ];
    let board = between_two_planes("other-side", &ground("In1.Cu", &whole));
    let report = board.json("plane-gaps", &["net=WHOLE", "reach=3"]);
    assert_eq!(report["findings"], 1, "{report}");
    assert_eq!(report["warnings"], 1, "{report}");
    let gap = &report["worst"][0];
    assert_eq!(gap["status"], "warning", "{gap}");
    assert_eq!(gap["plane"], json!(["B.Cu"]), "{gap}");
    assert_eq!(gap["alsoOver"], "In1.Cu", "{gap}");
    assert_eq!(
        gap["finding"],
        "no way around the gap within 3.0 mm, but In1.Cu (GND) on the other side is whole there"
    );
}

#[test]
fn plane_gaps_fails_when_the_plane_on_the_other_side_has_a_gap_there_too() {
    // Its slot is beside the middle of the other one, over an end of the gap.
    let slotted = [
        (0.5, 0.5),
        (20.2, 0.5),
        (20.2, 14.0),
        (20.8, 14.0),
        (20.8, 0.5),
        (59.5, 0.5),
        (59.5, 39.5),
        (0.5, 39.5),
    ];
    let board = between_two_planes("both-sides", &ground("In1.Cu", &slotted));
    let report = board.json("plane-gaps", &["net=WHOLE", "reach=3"]);
    assert_eq!(report["warnings"], 0, "{report}");
    let gap = &report["worst"][0];
    assert_eq!(gap["status"], "failed", "{gap}");
    assert_eq!(gap["finding"], "no way around the gap within 3.0 mm");
}

#[test]
fn cap_loops_measures_pin_to_capacitor_and_back_and_counts_vias() {
    let board = Board::new("loops", &Extra::default());
    let report = board.json("cap-loops", &["chip=U1", "nets=[\"VIN\",\"GND\"]"]);
    let loops = report["loops"]["GND - VIN"].as_array().unwrap();
    assert_eq!(loops[0]["ref"], "C1", "{report}");
    // Centres 1.5 mm apart, pads of 0.5 mm: 1 mm there and 1 mm back.
    assert!((loops[0]["loopMm"].as_f64().unwrap() - 2.0).abs() < 0.01);
    assert_eq!(loops[0]["GND"]["vias"], 1);
    assert_eq!(loops[0]["VIN"]["pin"], "1");
    assert_eq!(loops[1]["ref"], "C2");
    assert_eq!(loops[1]["GND"]["vias"], 0);
    assert_eq!(report["exposedPad"]["pad"], "5");
    assert_eq!(report["exposedPad"]["vias"], 4);
    let error = board.run("cap-loops", &["chip=U1", "nets=[\"5V\",\"GND\"]"]);
    assert!(error.unwrap_err().contains("U1 has no pin on 5V"));
}

#[test]
fn compare_boards_lists_what_differs_between_boards_and_drafts() {
    let base = Board::new("compare", &Extra::default());
    let more = Extra {
        footprint: track("RF", (25.0, 35.0), (28.0, 35.0), 0.4) + &ground_via(50.0, 30.0),
        nets: String::new(),
    };
    std::fs::write(base.dir.join("other.kicad_pcb"), board(&more)).unwrap();
    // Only one of the two projects says how wide a track is.
    let rules = std::fs::read_to_string(RULES).unwrap();
    std::fs::write(base.dir.join("other.kicad_pro"), &rules).unwrap();
    let sizes = r#""track_width": 0.2, "via_diameter": 0.6, "via_drill": 0.3, "priority""#;
    let rules = rules.replace("\"priority\"", sizes);
    std::fs::write(base.dir.join("board.kicad_pro"), rules).unwrap();
    let boards = "boards=[\"board.kicad_pcb\",\"other.kicad_pcb\"]";
    // C1 goes away from the chip, so that C2 is the nearest one.
    let draft = r#"drafts={"away":[{"kind":"move","ref":"C1","at":[52,20]}]}"#;
    let report = base.json("compare-boards", &[boards, draft]);
    assert_eq!(
        report["columns"],
        json!(["board.kicad_pcb", "other.kicad_pcb", "away"])
    );
    let nets = &report["nets"];
    assert_eq!(nets["differ"], 2, "{report}");
    assert_eq!(
        nets["rows"][0],
        json!({"net": "RF", "vias": [0, 0, 0], "lengthMm": [20.0, 23.0, 20.0]})
    );
    assert_eq!(nets["rows"][1]["net"], "GND");
    assert_eq!(nets["rows"][1]["vias"], json!([18, 19, 18]));
    let pins = &report["supplyPins"];
    assert_eq!(
        pins["rows"],
        json!([{
            "pin": "U1.1", "net": "VIN", "mm": [1.0, 1.0, 4.5], "capacitor": ["C1", "C1", "C2"]
        }])
    );
    let totals = &report["totals"];
    assert_eq!(totals[1]["lengthMm"], 63.0, "{report}");
    assert_eq!(totals[2]["capacitorMm"], json!({"mean": 4.5, "most": 4.5}));
    assert_eq!(totals[0]["viaPlaces"]["pads"], 8, "{report}");
    let problem = totals[1]["viaPlaces"]["problem"].as_str().unwrap();
    assert!(problem.contains("no track width is given"), "{problem}");

    let only = base.json("compare-boards", &[boards, "nets=GND"]);
    assert_eq!(only["nets"]["differ"], 1, "{only}");
    let alone = base
        .run("compare-boards", &["boards=board.kicad_pcb"])
        .unwrap_err();
    assert!(alone.contains("pass two files in boards"), "{alone}");
}

/// A chip whose footprint brings its own thermal vias and a pad for them on the
/// other side. `front` is the side of the chip.
fn chip_with_thermal_vias(front: bool) -> Extra {
    let (own, other) = if front {
        ("F.Cu", "B.Cu")
    } else {
        ("B.Cu", "F.Cu")
    };
    let mut pads = String::new();
    for (number, x) in [("1", -3.0), ("2", -2.5), ("3", 2.5), ("4", 3.0)] {
        pads += &format!(
            "(pad \"{number}\" smd rect (at {x} 3) (size 0.3 0.5) (layers \"{own}\") {})\n",
            net("VIN")
        );
    }
    for layer in [own, other] {
        pads += &format!(
            "(pad \"5\" smd rect (at 0 0) (size 3 3) (layers \"{layer}\") {})\n",
            net("GND")
        );
    }
    for (x, y) in [(0, 0), (-1, 0), (1, 0), (0, 1)] {
        pads += &format!(
            "(pad \"5\" thru_hole circle (at {x} {y}) (size 0.6 0.6) (drill 0.3) \
             (layers \"*.Cu\") {})\n",
            net("GND")
        );
    }
    Extra {
        footprint: format!(
            "(footprint \"Test:U2\" (layer \"{own}\") (at 48 30)\n\
             (property \"Reference\" \"U2\" (at 0 0 0) (layer \"F.SilkS\"))\n{pads})\n"
        ),
        nets: String::new(),
    }
}

#[test]
fn cap_loops_counts_the_holes_of_the_footprint_once_on_either_side() {
    for front in [true, false] {
        let name = if front {
            "thermal-front"
        } else {
            "thermal-back"
        };
        let board = Board::new(name, &chip_with_thermal_vias(front));
        let report = board.json("cap-loops", &["chip=U2"]);
        assert_eq!(report["exposedPad"]["pad"], "5", "{report}");
        assert_eq!(report["exposedPad"]["mm2"], 9.0, "{report}");
        assert_eq!(report["exposedPad"]["vias"], 4, "{report}");
    }
}

#[test]
fn rf_line_measures_the_ground_beside_it_and_the_via_spacing_of_each_side() {
    let board = Board::new("rf", &Extra::default());
    let report = board.json("rf-line", &["net=RF"]);
    assert_eq!(report["lengthMm"], 20.0, "{report}");
    let line = &report["lines"][0];
    let near = |side: &str, key: &str| line[side]["groundGapMm"][key].as_f64().unwrap();
    // From x = 5 to 25 with y downward: left is up, towards y = 34.6.
    assert!((near("left", "middle") - 0.2).abs() < 0.02, "{line}");
    assert!((near("right", "middle") - 0.3).abs() < 0.02, "{line}");
    assert!((line["left"]["widestViaGapMm"].as_f64().unwrap() - 2.0).abs() < 0.01);
    assert!((line["right"]["widestViaGapMm"].as_f64().unwrap() - 20.0).abs() < 0.01);
    assert!((report["viaGoalMm"].as_f64().unwrap() - 2.92).abs() < 0.02);
}

#[test]
fn decoder_pins_reads_the_table_the_direction_and_a_swapped_output() {
    let right = Board::new("mtc", &mtc(false, "AUX6"));
    let report = right.json("decoder-pins", &["ref=J1", "type=21mtc"]);
    assert_eq!(report["warnings"], serde_json::json!([]), "{report}");
    assert_eq!(report["numberingSeenFromItsSide"], "counter-clockwise");
    assert_eq!(report["pitchMm"], 1.27);
    let pins = report["pins"].as_array().unwrap();
    assert_eq!(pins.len(), 21);
    // The names have to reach the script, or it has nothing to warn about.
    assert!(
        pins[2].as_str().unwrap().contains("AUX6  [50.0"),
        "{report}"
    );

    let wrong = Board::new("mtc-mirrored", &mtc(true, "AUX3"));
    let report = wrong.json("decoder-pins", &["ref=J1", "type=21mtc"]);
    assert_eq!(report["numberingSeenFromItsSide"], "clockwise");
    let warnings = report["warnings"].to_string();
    assert!(
        warnings.contains("pin 3 is AUX6 and has the net AUX3"),
        "{report}"
    );
    // Not the numbers of PluX22, which has 2 opposite 1.
    let report = wrong.json("decoder-pins", &["ref=J1", "type=plux22"]);
    let warnings = report["warnings"].to_string();
    assert!(
        warnings.contains("not numbered like this connector"),
        "{report}"
    );
    let error = wrong.run("decoder-pins", &["ref=J1", "type=mtc21"]);
    assert!(error.unwrap_err().contains("type is one of"));
}

#[test]
fn scripts_that_simulate_say_what_they_need() {
    let sheets = sheets("needs");
    for (script, args, wanted) in [
        (
            "hot-plug",
            &["net=+3V3"][..],
            "pass the net and the voltage",
        ),
        (
            "hot-plug",
            &["net=/MCU/SENSE", "volts=5"],
            "no capacitor from /MCU/SENSE",
        ),
        (
            "hot-plug",
            &["net=+3V3", "volts=5", "real={\"C1\":{}}"],
            "C1 is none of the parts here",
        ),
        ("inrush", &["volts=12"], "pass the net and the voltage"),
        (
            "filter-damping",
            &["coil=L1"],
            "pass coil, net, volts, and watts",
        ),
        (
            "filter-damping",
            &["coil=L1", "net=+3V3", "volts=5", "watts=1"],
            "not on +3V3",
        ),
        ("emi-filter", &["coil=L1"], "pass coil, net, and hz"),
        ("pdn", &["net=+3V3"], "pass net, step, and ripple"),
        (
            "pdn",
            &["net=/MCU/SENSE", "step=1A", "ripple=0.1"],
            "no capacitor from /MCU/SENSE to GND",
        ),
    ] {
        let error = sheets.run(script, args).unwrap_err();
        assert!(error.contains(wanted), "{script} {args:?}: {error}");
    }
}

/// Run with `make test-spice`.
#[test]
#[ignore = "needs ngspice"]
fn ngspice_scripts_take_a_bead_with_a_part_number() {
    let sheets = sheets_with("bead", ["FB1", "BLM18AG601SN1D"]);
    let args = ["coil=FB1", "net=/MCU/SENSE", "hz=500kHz"];
    let error = sheets.run("emi-filter", &args).unwrap_err();
    assert!(
        error.contains("give the bead a value of its own"),
        "{error}"
    );
    let real = r#"real={"FB1":{"value":"600R","resistance":"0.4Ω"}}"#;
    let filter = sheets.json("emi-filter", &[&args[..], &[real]].concat());
    assert_eq!(filter["filter"], json!(["FB1", "C1"]));
    let events = r#"events={"esd":{"kind":"esd","level":"4kV"}}"#;
    let port = sheets.json("port-events", &["pin=J1.1", events, real]);
    let parts = port["parts"].as_array().unwrap();
    assert!(parts.contains(&json!("FB1")), "{port}");
}

/// Run with `make test-spice`.
#[test]
#[ignore = "needs ngspice"]
fn ngspice_looks_at_a_plug_behind_the_fuse_and_the_clamp() {
    let sheets = sheets_with("fuse", ["F1", "500mA"]);
    let volts = |report: &Value| report["asBuilt"]["peakVolts"].as_f64().unwrap();
    let behind = |report: &Value| {
        let own = &report["asBuilt"]["behind"]["/MCU/SENSE"];
        own.as_f64().unwrap_or_else(|| panic!("{report}"))
    };
    let args = ["net=+5V", "volts=5"];
    let alone = sheets.json("hot-plug", &args);
    assert!(alone["asBuilt"].get("behind").is_none(), "{alone}");

    let more = [&args[..], &[r#"more=["F1"]"#]].concat();
    let error = sheets.run("hot-plug", &more).unwrap_err();
    assert!(error.contains("cold resistance"), "{error}");
    // Nothing but a pin is behind the fuse, so it sees what the net sees.
    let real = r#"real={"F1":{"value":"0.3Ω"}}"#;
    let more = [&more[..], &[real]].concat();
    let fused = sheets.json("hot-plug", &more);
    assert!((volts(&fused) - volts(&alone)).abs() < 0.05, "{fused}");
    assert!((behind(&fused) - volts(&fused)).abs() < 0.05, "{fused}");

    // The pins of U1 stand for a clamp.
    let clamp = r#"clamps={"U1":{"breakdown":6.4,"clamp":9.2,"clamp_at":40,"nh":2}}"#;
    let held = sheets.json("hot-plug", &[&more[..], &[clamp]].concat());
    assert!(volts(&held) < volts(&fused) - 0.5, "{held} {fused}");
    assert!(volts(&held) > 6.4, "{held}");
    let amperes = held["asBuilt"]["clampAmperes"]["U1"].as_f64().unwrap();
    assert!((1.0..60.0).contains(&amperes), "{held}");

    let error = sheets.run("hot-plug", &["net=+3V3", "volts=5", r#"more=["F1"]"#]);
    assert!(error.unwrap_err().contains("none of the nets"));

    // Nobody solders them, so they neither join nor clamp.
    let path = sheets.dir.join("power.kicad_sch");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, not_fitted(&text, "U1")).unwrap();
    let error = sheets.run("hot-plug", &[&more[..], &[clamp]].concat());
    let error = error.unwrap_err();
    assert!(error.contains("U1 is not fitted (DNP)"), "{error}");
    let path = sheets.dir.join("mcu.kicad_sch");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, not_fitted(&text, "F1")).unwrap();
    let error = sheets.run("hot-plug", &more).unwrap_err();
    assert!(error.contains("F1 is not fitted (DNP)"), "{error}");
}

/// A sheet on which this part is marked as not fitted.
fn not_fitted(sheet: &str, reference: &str) -> String {
    let of_part = format!("(property \"Reference\" \"{reference}\"");
    let (before, after) = sheet.split_once(&of_part).unwrap();
    let (first, last) = before.rsplit_once("(dnp no)").unwrap();
    format!("{first}(dnp yes){last}{of_part}{after}")
}

/// Run with `make test-spice`.
#[test]
#[ignore = "needs ngspice"]
fn ngspice_scripts_go_through_a_transistor_to_the_converter() {
    let sheets = sheets("through");
    // The regulator stands for a transistor between +5V and +3V3.
    let path = sheets.dir.join("power.kicad_sch");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("\"U1\"", "\"Q1\"")).unwrap();
    let through = r#"through={"Q1":"50mΩ"}"#;
    for (script, own, with_it) in [
        (
            "filter-damping",
            &["coil=L1", "net=+5V", "volts=4.5", "watts=5"][..],
            json!(["L1", "C1", "C2", "C3"]),
        ),
        (
            "emi-filter",
            &["coil=L1", "net=+5V", "hz=500kHz"],
            json!(["L1", "C1"]),
        ),
    ] {
        let alone = sheets.json(script, own);
        let notes = alone["notes"].as_array().unwrap();
        let note = notes.last().unwrap().as_str().unwrap();
        assert!(note.starts_with("C2, C3 on +3V3 are behind Q1"), "{note}");
        assert!(note.contains(r#"through={"Q1":"…"}"#), "{note}");
        let whole = sheets.json(script, &[own, &[through]].concat());
        assert_eq!(whole["filter"], with_it, "{whole}");
        let notes = whole["notes"].to_string();
        assert!(!notes.contains("behind"), "{whole}");
        // The resistance of the transistor and 11 µF more damp it.
        let value = |report: &Value| {
            let own = report["marginDb"].as_f64();
            own.unwrap_or_else(|| -report["harmonics"][0]["db"].as_f64().unwrap())
        };
        assert!(value(&whole) > value(&alone) + 4.0, "{alone} {whole}");
        let wrong = sheets.run(script, &[own, &[r#"through={"C2":"1Ω"}"#]].concat());
        assert!(wrong.unwrap_err().contains("leads on from +5V"), "{script}");
    }
}

/// Run with `make test-spice`.
#[test]
#[ignore = "needs ngspice"]
fn ngspice_scripts_answer() {
    let sheets = sheets("ngspice");
    let number = |value: &Value| value.as_f64().unwrap_or_else(|| panic!("{value}"));

    let plug = sheets.json("hot-plug", &["net=+3V3", "volts=20"]);
    let peak = |report: &Value, which: &str| number(&report[which]["peakVolts"]);
    assert!((35.0..36.5).contains(&peak(&plug, "asBuilt")), "{plug}");
    assert!((20.0..23.0).contains(&peak(&plug, "damped")), "{plug}");
    assert_eq!(plug["assumed"]["C2"]["value"], 22e-6);
    let keeps = json!({ "0V": 1, "20.0V": 0.5, "40.0V": 0.25 });
    assert_eq!(plug["assumed"]["C2"]["keeps"], keeps);
    // With one value for every voltage the peak is too low, even with less than
    // the curve has at the peak.
    for farads in ["4uF", "11uF", "22uF"] {
        let real = format!(r#"real={{"C2":{{"value":"{farads}"}}}}"#);
        let one = sheets.json("hot-plug", &["net=+3V3", "volts=20", &real]);
        assert!(peak(&one, "asBuilt") < peak(&plug, "asBuilt"), "{one}");
    }
    let real = r#"real={"C2":{"keeps":{"0V":1,"50V":0.9}}}"#;
    let known = sheets.json("hot-plug", &["net=+3V3", "volts=20", real]);
    assert_eq!(known["assumed"]["C2"]["value"], 22e-6);
    assert!(peak(&known, "asBuilt") < peak(&plug, "asBuilt"), "{known}");

    // The picture comes beside the same answer.
    for (script, args) in [
        (
            "hot-plug",
            &["net=+3V3", "volts=20", "limit=6", "picture=1"][..],
        ),
        ("inrush", &["net=+3V3", "volts=12", "ramp=5ms", "picture=1"]),
        (
            "filter-damping",
            &["coil=L1", "net=+5V", "volts=4.5", "watts=5", "picture=1"],
        ),
        (
            "emi-filter",
            &["coil=L1", "net=/MCU/SENSE", "hz=500kHz", "picture=1"],
        ),
        (
            "pdn",
            &["net=+3V3", "step=0.5A", "ripple=0.1V", "picture=1"],
        ),
    ] {
        let picture = sheets.dir.join(".pcbcraft/output/chart.png");
        sheets.json(script, args);
        assert!(picture.metadata().unwrap().len() > 1000, "{script}");
        std::fs::remove_file(picture).unwrap();
    }

    let args = ["net=+3V3", "volts=12", "more=470uF"];
    let contact = sheets.json("inrush", &args);
    // 12 V at 0.1 Ω.
    assert!(
        (number(&contact["peakAmperes"]) - 120.0).abs() < 1.0,
        "{contact}"
    );
    // C V² / 2 R.
    assert!((number(&contact["i2t"]) - 0.354).abs() < 0.004, "{contact}");
    let soft = sheets.json("inrush", &[&args[..], &["ramp=5ms"]].concat());
    // C V / t, and half of C V².
    assert!((number(&soft["peakAmperes"]) - 1.18).abs() < 0.02, "{soft}");
    assert!(
        (number(&soft["switchJoules"]) - 0.0354).abs() < 0.001,
        "{soft}"
    );

    let args = ["coil=L1", "net=+5V", "volts=4.5", "watts=5"];
    let ringing = sheets.json("filter-damping", &args);
    assert_eq!(ringing["ok"], false, "{ringing}");
    assert_eq!(ringing["filter"], serde_json::json!(["L1", "C1"]));
    // Resonance of 2.2 uH and 5 uF.
    assert!(
        (number(&ringing["peakHz"]) / 47_987.0 - 1.0).abs() < 0.02,
        "{ringing}"
    );
    let real = "real={\"C1\":{\"value\":\"47uF\",\"esr\":\"0.3Ω\"}}";
    let damped = sheets.json("filter-damping", &[&args[..], &[real]].concat());
    assert_eq!(damped["ok"], true, "{damped}");

    // 1 Ω, 6.9 Ω of the coil, and 64 mΩ of the capacitor less its 3 mΩ of 1 nH.
    let args = ["coil=L1", "net=/MCU/SENSE", "hz=500kHz"];
    let filter = sheets.json("emi-filter", &args);
    assert_eq!(filter["filter"], serde_json::json!(["L1", "C1"]));
    assert_eq!(filter["notes"], json!([]), "{filter}");
    // The plug is on +5V, so the converter is not.
    let turned = sheets.json("emi-filter", &["coil=L1", "net=+5V", "hz=500kHz"]);
    let note = turned["notes"][0].as_str().unwrap_or_default();
    assert!(
        note.contains("J1") && note.contains("net=/MCU/SENSE"),
        "{turned}"
    );
    let first = number(&filter["harmonics"][0]["db"]);
    assert!((first + 41.1).abs() < 0.3, "{filter}");
    // Next to no resistance on either side: the coil and 100 nF ring at 339 kHz.
    let small =
        "real={\"C1\":{\"value\":\"100nF\",\"esr\":\"10mΩ\"},\"L1\":{\"resistance\":\"50mΩ\"}}";
    let ringing = sheets.json("emi-filter", &[&args[..], &[small]].concat());
    assert!(
        (number(&ringing["worst"]["db"]) - 10.2).abs() < 0.1,
        "{ringing}"
    );
    assert!((number(&ringing["worst"]["hz"]) / 339_000.0 - 1.0).abs() < 0.02);
    assert_eq!(ringing["ok"], false, "{ringing}");

    // The regulator meets 11.1 uF at 30 kHz, with 0.48 Ω.
    let args = ["net=+3V3", "step=0.5A", "ripple=100mV"];
    let weak = sheets.json("pdn", &args);
    assert!(
        (number(&weak["worst"]["ohm"]) - 0.47).abs() < 0.02,
        "{weak}"
    );
    assert_eq!(weak["ok"], false, "{weak}");
    let guessed = &weak["guessed"][0];
    assert!(guessed.as_str().unwrap().starts_with("bandwidth"), "{weak}");
    let faster = sheets.json("pdn", &[&args[..], &["bandwidth=200kHz"]].concat());
    assert_eq!(faster["ok"], true, "{faster}");
    assert_eq!(faster["guessed"], json!([]), "{faster}");
    assert!(number(&faster["dipVolts"]) < 0.03, "{faster}");

    // A surge lifts a ceramic far above the supply, where it has less left than half.
    let surge = r#"events={"surge":{"kind":"surge","level":"500V","ohms":42}}"#;
    let half = sheets.json("port-events", &["pin=J1.1", surge]);
    assert_eq!(half["assumed"]["C1"]["value"], 5e-6, "{half}");
    let curve = sheets.json("port-events", &["pin=J1.1", surge, "supply=5V"]);
    let keeps = json!({ "0V": 1, "5.0V": 0.5, "10.0V": 0.25 });
    assert_eq!(curve["assumed"]["C1"]["keeps"], keeps, "{curve}");
    let lifted = |report: &Value| number(&report["events"]["surge"]["volts"]["/MCU/SENSE"]["max"]);
    assert!(lifted(&curve) > lifted(&half), "{curve} {half}");

    // The pins of U1 stand for a clamp at the plug, 2 nH from the ground.
    let clamp = |more: &str| {
        let text = format!(
            r#"clamps={{"U1":{{"breakdown":6.4,"clamp":9.2,"clamp_at":40,"nh":2{more}}}}}"#
        );
        let events = r#"events={"esd":{"kind":"esd","level":"4kV","time":"1us"}}"#;
        let real = r#"real={"C1":{"value":"10nF"}}"#;
        sheets.json("port-events", &["pin=J1.1", &text, events, real])
    };
    let one = clamp("");
    assert_eq!(one["returns"]["U1"], 2.0, "{one}");
    let volts = |report: &Value, side: &str| number(&report["events"]["esd"]["volts"]["+5V"][side]);
    let behind = &one["events"]["esd"]["volts"]["/MCU/SENSE"];
    assert!(number(&behind["max"]) > 5.0, "{one}");
    let amperes = number(&one["events"]["esd"]["clampAmperes"]["U1"]);
    assert!((5.0..16.0).contains(&amperes), "{one}");
    assert!(volts(&one, "max") + volts(&one, "min") > 1.0, "{one}");
    let both = clamp(r#","both_ways":true"#);
    assert!(
        (volts(&both, "max") + volts(&both, "min")).abs() < 0.1,
        "{both}"
    );
}
