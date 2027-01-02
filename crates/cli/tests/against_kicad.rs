//! pcbcraft against KiCad itself, on `fixtures/crosscheck`: the same question
//! put to both, and the answers compared. They need `kicad-cli` 10, so they
//! are ignored by default: `make test-kicad`.
//!
//! The fixture has what went wrong before: a sheet used twice, three names for
//! the LCSC field, net classes set by a regular expression and by a wildcard
//! (one without a clearance), a track over a pad, a track end on a via ring, a
//! T, a pour, a keepout, a mounting hole, a cut-out, an arc in the outline,
//! parts on both faces, and gerbers from the drill/place origin.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

use pcbcraft_kicad::net::{atom_at, children, head, parse_sexp, SExpr};
use serde_json::Value;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/crosscheck");

struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "pcbcraft-against-kicad-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for file in std::fs::read_dir(FIXTURE).unwrap() {
            let file = file.unwrap();
            std::fs::copy(file.path(), dir.join(file.file_name())).unwrap();
        }
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pcbcraft"));
        command.args(args).current_dir(&self.0);
        command
    }

    fn output(&self, args: &[&str]) -> std::process::Output {
        self.command(args).output().unwrap()
    }

    /// Whether it went well, and what it said. The solids that KiCad reads here
    /// are of no use to anybody later, so they stay out of the user's cache.
    fn with_solids(&self, args: &[&str]) -> (bool, String) {
        let mut command = self.command(args);
        let output = command.env("XDG_CACHE_HOME", self.path("cache")).output();
        let output = output.unwrap();
        let said = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8(said).unwrap())
    }

    fn pcbcraft(&self, args: &[&str]) -> String {
        let output = self.output(args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.pcbcraft(args)).unwrap()
    }

    fn kicad(&self, args: &[&str], output: &str) -> String {
        let out = self.path(output);
        let run = Command::new(std::env::var("KICAD_CLI").unwrap_or("kicad-cli".into()))
            .args(args)
            .arg("--output")
            .arg(&out)
            .arg(self.path(if args[0] == "sch" {
                "board.kicad_sch"
            } else {
                "board.kicad_pcb"
            }))
            .output()
            .expect("kicad-cli is installed");
        assert!(
            out.is_file(),
            "{args:?}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        std::fs::read_to_string(&out).unwrap()
    }

    fn drc(&self) -> Value {
        let report = self.kicad(
            &[
                "pcb",
                "drc",
                "--format",
                "json",
                "--severity-all",
                "--all-track-errors",
                "--refill-zones",
            ],
            "drc.json",
        );
        serde_json::from_str(&report).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn field<'a>(expr: &'a SExpr, name: &str) -> Option<&'a str> {
    children(expr)
        .iter()
        .find(|item| head(item) == Some(name))
        .and_then(|item| atom_at(item, 1))
}

fn list<'a>(expr: &'a SExpr, name: &'a str) -> impl Iterator<Item = &'a SExpr> + 'a {
    children(expr)
        .iter()
        .filter(move |item| head(item) == Some(name))
}

type Pins = BTreeSet<(String, String)>;

struct Netlist {
    parts: BTreeSet<String>,
    /// Pins and class names by net.
    nets: BTreeMap<String, (Pins, Vec<String>)>,
}

fn netlist(project: &Project) -> Netlist {
    let text = project.kicad(
        &["sch", "export", "netlist", "--format", "kicadsexpr"],
        "board.net",
    );
    let expr = parse_sexp(&text).unwrap();
    let parts = list(&expr, "components")
        .flat_map(|parts| list(parts, "comp"))
        .map(|part| field(part, "ref").unwrap().to_string())
        .collect();
    let nets = list(&expr, "nets")
        .flat_map(|nets| list(nets, "net"))
        .map(|net| {
            let pins = list(net, "node")
                .map(|node| {
                    let get = |name| field(node, name).unwrap().to_string();
                    (get("ref"), get("pin"))
                })
                .collect();
            let classes = field(net, "class")
                .unwrap()
                .split(',')
                .map(str::to_string)
                .collect();
            (field(net, "name").unwrap().to_string(), (pins, classes))
        })
        .collect();
    Netlist { parts, nets }
}

#[test]
#[ignore = "needs kicad-cli"]
fn every_net_has_the_pins_and_classes_kicad_gives_it() {
    let project = Project::new("nets");
    let netlist = netlist(&project);
    assert_eq!(netlist.nets.len(), 5);
    for (net, (pins, classes)) in &netlist.nets {
        let dump = project.json(&["net", "--format", "json", net, "dump"]);
        let found: Pins = dump[0]["pins"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pin| {
                let get = |key: &str| pin[key].as_str().unwrap().to_string();
                (get("ref"), get("pin"))
            })
            .collect();
        assert_eq!(&found, pins, "{net}");
        let check = project.json(&["geometry", "check", "--net", net, "--via", "120,95"]);
        let found: Vec<&str> = check["netClasses"]
            .as_array()
            .unwrap()
            .iter()
            .map(|class| class.as_str().unwrap())
            .collect();
        assert_eq!(&found, classes, "{net}");
        let rules = project.json(&["board", "rules", "--net", net, "--format", "json"]);
        assert_eq!(rules["netClasses"], check["netClasses"], "{net}");
    }
}

#[test]
#[ignore = "needs kicad-cli"]
fn the_bom_and_the_cpl_have_every_part_and_the_gerber_origin() {
    let project = Project::new("bom");
    let bom = project.pcbcraft(&["export", "bom", "board.kicad_pro", "-o", "-"]);
    let mut reader = csv::Reader::from_reader(bom.as_bytes());
    let mut parts = BTreeSet::new();
    for row in reader.records() {
        let row = row.unwrap();
        assert!(row[3].starts_with('C'), "no LCSC number: {row:?}");
        parts.extend(row[0].split(',').map(str::to_string));
    }
    assert_eq!(parts, netlist(&project).parts);

    let pos = project.pcbcraft(&["export", "pos", "board.kicad_pro", "-o", "-"]);
    let r1 = pos
        .lines()
        .find(|line| line.contains("R1\"") || line.starts_with("R1,"));
    let r1: Vec<&str> = r1.expect("R1 is placed").split(',').collect();
    let at = |index: usize| r1[index].parse::<f64>().unwrap();
    // R1 is at (106, 86) and the drill/place origin at (100, 80), Y up.
    assert_eq!((at(3), at(4)), (6.0, -6.0), "{r1:?}");
}

#[test]
#[ignore = "needs kicad-cli"]
fn unrouted_lists_what_drc_reports_as_unconnected() {
    let project = Project::new("unrouted");
    let drc = project.drc();
    let expected = drc["unconnected_items"].as_array().unwrap().len();
    assert!(expected > 0);
    let found = project.json(&["board", "unrouted", "board.kicad_pro"]);
    assert_eq!(found["unrouted"], expected, "{found}");
    let right = found["nets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|net| net["net"] == "/right/OUT")
        .expect("/right/OUT has no track");
    let ends: BTreeSet<&str> = ["from", "to"]
        .iter()
        .map(|end| right["missing"][0][end]["ref"].as_str().unwrap())
        .collect();
    assert_eq!(ends, BTreeSet::from(["R20", "R21"]));
}

#[test]
#[ignore = "needs kicad-cli"]
fn erc_fails_exactly_when_kicad_reports_an_error() {
    let project = Project::new("erc");
    let report: Value = serde_json::from_str(&project.kicad(
        &["sch", "erc", "--format", "json", "--severity-all"],
        "erc.json",
    ))
    .unwrap();
    let errors = report["sheets"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|sheet| sheet["violations"].as_array().unwrap())
        .filter(|violation| violation["severity"] == "error")
        .count();
    std::fs::create_dir_all(project.path("tests/pcbcraft")).unwrap();
    std::fs::write(
        project.path("tests/pcbcraft/erc.json"),
        r#"{"type": "ERCValidator", "spec": {"project": "../../board.kicad_pro"}}"#,
    )
    .unwrap();
    let run = project.output(&["tests", "run"]);
    assert_eq!(run.status.code(), Some(i32::from(errors > 0)));
}

/// New copper to try: a via, or a track 0.8 mm long.
struct Try {
    uuid: String,
    net: &'static str,
    args: Vec<String>,
    board_line: String,
}

/// Places spread over the board and a little past its edge, always the same,
/// far enough apart not to meet each other.
fn tries() -> Vec<Try> {
    const NETS: [(usize, &str); 5] = [
        (1, "GND"),
        (2, "SIG"),
        (3, "GPIO1"),
        (4, "/left/OUT"),
        (5, "/right/OUT"),
    ];
    const LAYERS: [&str; 4] = ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"];
    let mut seed: u64 = 7;
    let mut random = move |below: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % below
    };
    let mut found = Vec::new();
    for row in 0..11 {
        for column in 0..15 {
            let x = 99.8 + 2.7 * column as f64 + random(80) as f64 / 100.0;
            let y = 79.8 + 2.4 * row as f64 + random(80) as f64 / 100.0;
            let (number, net) = NETS[random(5) as usize];
            let uuid = format!("ffffffff-0000-4000-8000-{:012}", found.len());
            let (args, item) = if random(2) == 0 {
                (
                    vec![
                        "--via".to_string(),
                        format!("{x:.2},{y:.2}"),
                        "--diameter".into(),
                        "0.5".into(),
                        "--drill".into(),
                        "0.25".into(),
                    ],
                    format!("(via (at {x:.2} {y:.2}) (size 0.5) (drill 0.25) (layers \"F.Cu\" \"B.Cu\")"),
                )
            } else {
                let layer = LAYERS[random(4) as usize];
                let end = x + 0.8;
                (
                    vec![
                        "--track".to_string(),
                        format!("{x:.2},{y:.2}"),
                        "--track".into(),
                        format!("{end:.2},{y:.2}"),
                        "--layer".into(),
                        layer.into(),
                        "--width".into(),
                        "0.2".into(),
                    ],
                    format!("(segment (start {x:.2} {y:.2}) (end {end:.2} {y:.2}) (width 0.2) (layer \"{layer}\")"),
                )
            };
            found.push(Try {
                board_line: format!("\t{item} (net {number}) (uuid \"{uuid}\"))\n"),
                uuid,
                net,
                args,
            });
        }
    }
    found
}

#[test]
#[ignore = "needs kicad-cli"]
fn geometry_check_agrees_with_drc_on_new_copper() {
    agree_on_new_copper(&Project::new("check"));
}

/// Two areas without rules of their own, for the conditions of others: one on
/// the front, one on all layers.
const AREAS: &str = r#"
	(zone (net 0) (net_name "") (layer "F.Cu") (uuid "eeeeeeee-0000-4000-8000-000000000001") (name "RF") (hatch edge 0.5) (connect_pads (clearance 0)) (min_thickness 0.25) (keepout (tracks allowed) (vias allowed) (pads allowed) (copperpour allowed) (footprints allowed)) (fill (thermal_gap 0.5) (thermal_bridge_width 0.5)) (polygon (pts (xy 100.5 86) (xy 119 86) (xy 119 97) (xy 112 97) (xy 112 91) (xy 100.5 91))))
	(zone (net 0) (net_name "") (layers "*.Cu") (uuid "eeeeeeee-0000-4000-8000-000000000002") (name "ALL") (hatch edge 0.5) (connect_pads (clearance 0)) (min_thickness 0.25) (keepout (tracks allowed) (vias allowed) (pads allowed) (copperpour allowed) (footprints allowed)) (fill (thermal_gap 0.5) (thermal_bridge_width 0.5)) (polygon (pts (xy 119.5 82) (xy 138 82) (xy 138 104) (xy 116 104) (xy 116 98) (xy 119.5 98))))
"#;

const AREA_RULES: &str = r#"(version 1)
(rule "far" (constraint clearance (min 0.9mm)) (condition "A.intersectsArea('RF')"))
(rule "near" (constraint clearance (min 0.05mm)) (condition "A.enclosedByArea('ALL') && B.enclosedByArea('AL?')"))
(rule "wide" (constraint track_width (min 0.3mm)) (condition "A.NetName == 'GND' && A.enclosedByArea('RF')"))
(rule "out" (constraint disallow track via) (condition "A.NetName == 'SIG' && A.intersectsArea('ALL')"))
(rule "in" (constraint disallow track) (condition "A.NetName == '*OUT' && !A.enclosedByArea('ALL')"))
(rule "in too" (constraint disallow via) (condition "A.NetName == '*OUT' && !A.intersectsArea('ALL')"))
(rule "holes" (constraint hole_clearance (min 0.8mm)) (condition "A.intersectsArea('ALL') && B.Type == 'Track'"))
"#;

#[test]
#[ignore = "needs kicad-cli"]
fn rules_about_areas_agree_with_drc_on_new_copper() {
    let project = Project::new("areas");
    let board = project.path("board.kicad_pcb");
    let mut text = std::fs::read_to_string(&board).unwrap();
    text.truncate(text.trim_end().len() - 1);
    write(&board, &format!("{text}{AREAS})\n"));
    write(&project.path("board.kicad_dru"), AREA_RULES);
    let rules = agree_on_new_copper(&project);
    let own = AREA_RULES.split('"').skip(1).step_by(4);
    for rule in own {
        assert!(rules.contains(rule), "nothing breaks {rule}: {rules:?}");
    }
}

/// Put the same copper to pcbcraft and to KiCad. Gives the custom rules that
/// were broken.
fn agree_on_new_copper(project: &Project) -> BTreeSet<String> {
    let tries = tries();
    let answers: Vec<Value> = tries
        .iter()
        .map(|candidate| {
            let mut args = vec!["geometry", "check", "--net", candidate.net];
            args.extend(candidate.args.iter().map(String::as_str));
            project.json(&args)
        })
        .collect();

    let board = project.path("board.kicad_pcb");
    let mut text = std::fs::read_to_string(&board).unwrap();
    text.truncate(text.trim_end().len() - 1);
    text.extend(tries.iter().map(|candidate| candidate.board_line.as_str()));
    text.push_str(")\n");
    write(&board, &text);
    let report = project.drc();
    // Loose ends say nothing about whether the copper may be there.
    const LOOSE: [&str; 5] = [
        "track_dangling",
        "via_dangling",
        "silk_overlap",
        "silk_over_copper",
        "track_not_centered_on_via",
    ];
    let mut refused: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for violation in report["violations"].as_array().unwrap() {
        let kind = violation["type"].as_str().unwrap();
        if LOOSE.contains(&kind) {
            continue;
        }
        for item in violation["items"].as_array().unwrap() {
            refused
                .entry(item["uuid"].as_str().unwrap())
                .or_default()
                .insert(kind);
        }
    }

    let mut allowed = 0;
    let mut unseen_by_kicad = 0;
    let mut wrong = Vec::new();
    for (candidate, answer) in tries.iter().zip(&answers) {
        let ok = answer["ok"].as_bool().unwrap();
        let kicad = refused.get(candidate.uuid.as_str());
        allowed += usize::from(ok);
        if ok == kicad.is_none() {
            continue;
        }
        // Two things KiCad says nothing about, both with a gap of 0 here:
        // copper laid on that of another net takes over its net when the board
        // is loaded, and copper that lies wholly off the board.
        let unseen = answer["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|violation| {
                (violation["rule"] == "clearance" || violation["rule"] == "board-edge")
                    && violation["gapMm"] == 0.0
            });
        if !ok && unseen {
            unseen_by_kicad += 1;
        } else {
            wrong.push(format!("{:?} KiCad: {kicad:?} {answer}", candidate.args));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // Both answers have to come up, or the comparison proves nothing.
    assert!(allowed > 20 && allowed < tries.len() - 20, "{allowed}");
    assert!(unseen_by_kicad < tries.len() / 10, "{unseen_by_kicad}");
    let broken = answers.iter().flat_map(|own| own["violations"].as_array());
    let rules = broken
        .flatten()
        .filter_map(|own| own["customRule"].as_str());
    rules.map(str::to_string).collect()
}

/// What a draft calls legal and joined is so for KiCad, and what it calls
/// broken comes back from KiCad with the number of the change.
#[test]
#[ignore = "needs kicad-cli"]
fn a_draft_agrees_with_the_drc_of_its_copy() {
    let project = Project::new("draft");
    // A library of the project, without the hole that the board has from it.
    std::fs::create_dir(project.path("fix.pretty")).unwrap();
    write(
        &project.path("fix.pretty/R_0603.kicad_mod"),
        r#"(footprint "R_0603" (version 20241229) (generator "test") (layer "F.Cu"))"#,
    );
    write(
        &project.path("fp-lib-table"),
        r#"(fp_lib_table (version 7) (lib (name "fix")(type "KiCad")(uri "${KIPRJMOD}/fix.pretty")(options "")(descr "")))"#,
    );
    let board = std::fs::read(project.path("board.kicad_pcb")).unwrap();
    let answers = project.json(&[
        "script",
        "run",
        "-e",
        r#"
        let b = board();
        let good = b.draft();
        // The courtyards of R20 and R21 touch.
        good.move("R20", #{ at: [127.04, 98.0] });
        let ends = [good.as_board().pad("R20", 1).at, b.pad("R21", 1).at];
        good.track(#{
            net: "/right/OUT", layer: "B.Cu",
            points: [ends[0], [ends[0][0], 96.0], [ends[1][0], 96.0], ends[1]]
        });
        // Alone in the pour of GND: KiCad would make it GND.
        good.via(#{ net: "/right/OUT", at: [105, 102], diameter: 0.6, drill: 0.3 });
        let bad = b.draft();
        bad.move("R20", #{ at: [127.2, 98.0], force: true });
        bad.track(#{ net: "GND", layer: "F.Cu", points: [[108, 89], [108, 91]], force: true });
        bad.via(#{ net: "/right/OUT", at: [108, 90], diameter: 0.6, drill: 0.3, force: true });
        [
            #{ summary: good.summary(), joined: good.summary("/right/OUT").joined, kicad: good.verify() },
            #{ summary: bad.summary(), kicad: bad.verify() },
        ]
        "#,
    ]);
    let (good, bad) = (&answers[0], &answers[1]);
    assert_eq!(good["summary"]["ok"], true, "{good}");
    assert_eq!(good["joined"]["byTracks"], true, "{good}");
    let kicad = &good["kicad"];
    assert_eq!(
        (&kicad["ok"], &kicad["errors"]),
        (&true.into(), &0.into()),
        "{kicad}"
    );
    let missing = |when: &str| kicad["unrouted"][when].as_u64().unwrap();
    // The track closes one, and the lone via is a new one.
    assert_eq!(missing("after"), missing("before"), "{kicad}");
    let alone = &good["summary"]["freeVias"];
    assert_eq!(alone.as_array().unwrap().len(), 1, "{good}");
    assert_eq!(kicad["netChanged"], serde_json::json!([]), "{kicad}");
    // The copy finds the libraries that the project has.
    let mut own: BTreeMap<String, u64> = BTreeMap::new();
    for finding in project.drc()["violations"].as_array().unwrap() {
        let rule = finding["type"].as_str().unwrap();
        if rule.starts_with("lib_footprint") {
            *own.entry(rule.to_string()).or_default() += 1;
        }
    }
    assert_eq!(own.len(), 2, "one missing, the others different: {own:?}");
    for (rule, count) in &own {
        assert_eq!(kicad["total"]["rules"][rule], *count, "{rule}: {kicad}");
    }

    assert_eq!(bad["summary"]["ok"], false, "{bad}");
    let mut found: BTreeSet<(u64, &str)> = BTreeSet::new();
    for finding in bad["kicad"]["appeared"].as_array().unwrap() {
        for item in finding["items"].as_array().unwrap() {
            if let Some(change) = item["change"].as_u64() {
                found.insert((change, finding["rule"].as_str().unwrap()));
            }
        }
    }
    assert!(found.contains(&(1, "courtyards_overlap")), "{bad}");
    // KiCad gives the crossing track the net of the one it lies on, and says
    // so of a via.
    assert_eq!(bad["kicad"]["keepsRules"], false, "{bad}");
    let changed = &bad["kicad"]["netChanged"];
    assert_eq!(changed.as_array().unwrap().len(), 1, "{changed}");
    assert_eq!(changed[0]["change"], 2, "{changed}");
    assert_ne!(changed[0]["became"], "GND", "{changed}");
    assert!(found.contains(&(3, "shorting_items")), "{bad}");
    assert_eq!(
        std::fs::read(project.path("board.kicad_pcb")).unwrap(),
        board
    );
}

/// pcbcraft and KiCad find the same neck too narrow for a custom rule, and what
/// pcbcraft leaves to KiCad's DRC comes back from there.
#[test]
#[ignore = "needs kicad-cli"]
fn rules_about_necks_and_lengths_hold_for_a_draft() {
    let project = Project::new("necks");
    write(
        &project.path("board.kicad_dru"),
        r#"(version 1)
        (rule "neck" (constraint connection_width (min 0.3mm)) (condition "A.NetName == '/right/OUT'"))
        (rule "slim" (constraint connection_width (min 0.15mm)) (condition "A.NetName == 'GPIO1'"))
        (rule "long" (constraint length (max 10mm)) (condition "A.NetName == '/left/OUT'"))"#,
    );
    let answer = project.json(&[
        "script",
        "run",
        "-e",
        r#"
        let d = board().draft();
        // The round end of the second track dips into the side of the first.
        for own in [["/right/OUT", 103.0], ["GPIO1", 116.5]] {
            let x = own[1];
            d.track(#{ net: own[0], layer: "F.Cu", width: 0.5, points: [[x, 101.5], [x, 104.5]], force: true });
            d.track(#{ net: own[0], layer: "F.Cu", width: 0.5, points: [[x + 0.48, 103.0], [x + 2.0, 103.0]], force: true });
        }
        d.track(#{ net: "/left/OUT", layer: "F.Cu", points: [[109.0, 101.0], [109.0, 104.5], [113.0, 104.5]] });
        #{ own: d.summary(), kicad: d.verify() }
        "#,
    ]);
    let nets = answer["own"]["nets"].as_array().unwrap().iter();
    let broken = nets.flat_map(|net| net["violations"].as_array().unwrap());
    let broken: BTreeSet<(u64, &str)> = broken
        .map(|own| {
            let rule = own["customRule"].as_str().unwrap_or_default();
            (own["change"].as_u64().unwrap(), rule)
        })
        .collect();
    assert_eq!(broken, BTreeSet::from([(1, "neck"), (2, "neck")]));
    let unread = &answer["own"]["unreadRules"];
    assert_eq!(unread.as_array().unwrap().len(), 1, "{unread}");
    assert_eq!(unread[0]["rule"], "long");

    let found = answer["kicad"]["appeared"].as_array().unwrap();
    let necks = found.iter().filter(|own| own["rule"] == "connection_width");
    let necks: Vec<BTreeSet<u64>> = necks
        .map(|own| {
            let items = own["items"].as_array().unwrap().iter();
            items.filter_map(|item| item["change"].as_u64()).collect()
        })
        .collect();
    assert_eq!(necks, [BTreeSet::from([1, 2])], "{found:?}");
    let mut found = found.iter();
    assert!(found.any(|own| own["rule"] == "length_out_of_range"));
    assert_eq!(answer["kicad"]["ok"], false);
}

/// Where KiCad finds that the board and the schematic differ.
fn parity(project: &Project) -> Vec<String> {
    let args = "pcb drc --format json --severity-all --schematic-parity";
    let args: Vec<&str> = args.split(' ').collect();
    let report: Value = serde_json::from_str(&project.kicad(&args, "parity.json")).unwrap();
    let found = report["schematic_parity"].as_array().unwrap().iter();
    found
        .map(|one| format!("{}: {}", one["type"], one["items"]))
        .collect()
}

fn footprint(name: &str, pad_at: &str) -> String {
    let pad = |number: &str, at: &str| {
        format!(
            "(pad \"{number}\" smd rect (at {at} 0) (size 0.8 0.95) (layers \"F.Cu\" \"F.Mask\"))"
        )
    };
    format!(
        "(footprint \"{name}\" (version 20241229) (generator \"pcbcraft-fixture\") (layer \"F.Cu\")
        (property \"Reference\" \"REF**\" (at 0 -1.4 0) (layer \"F.SilkS\") (effects (font (size 1 1) (thickness 0.15))))
        (property \"Value\" \"{name}\" (at 0 1.4 0) (layer \"F.Fab\") (effects (font (size 1 1) (thickness 0.15))))
        (property \"Description\" \"of the library\" (at 0 0 0) (layer \"F.Fab\") (hide yes) (effects (font (size 1 1) (thickness 0.15))))
        (attr smd)
        (fp_rect (start -2 -1) (end 2 1) (stroke (width 0.05) (type solid)) (fill no) (layer \"F.CrtYd\"))
        {} {})",
        pad("1", &format!("-{pad_at}")),
        pad("2", pad_at)
    )
}

#[test]
#[ignore = "needs kicad-cli"]
fn an_updated_board_is_the_one_of_the_schematic() {
    let project = Project::new("update-pcb");
    std::fs::create_dir(project.path("fix.pretty")).unwrap();
    for (name, pad_at) in [("R_0603", "0.825"), ("R_0805", "1")] {
        let file = format!("fix.pretty/{name}.kicad_mod");
        write(&project.path(&file), &footprint(name, pad_at));
    }
    write(
        &project.path("fp-lib-table"),
        "(fp_lib_table (version 7) (lib (name \"fix\") (type \"KiCad\") \
         (uri \"${KIPRJMOD}/fix.pretty\") (options \"\") (descr \"\")))",
    );
    let board = project.path("board.kicad_pcb");
    // The board of the fixture has the numbered nets of KiCad 9.
    let refused = project.output(&["kicad", "update-pcb"]);
    let refused = String::from_utf8(refused.stderr).unwrap();
    assert!(refused.contains("pcb upgrade"), "{refused}");
    let upgrade = Command::new(std::env::var("KICAD_CLI").unwrap_or("kicad-cli".into()))
        .args(["pcb", "upgrade", "--force"])
        .arg(&board)
        .output()
        .unwrap();
    assert!(upgrade.status.success());

    // One part is new, on a sheet that is used twice. One gets another value
    // and footprint, and one a new reference.
    let text = std::fs::read_to_string(&board).unwrap();
    let start = text.find("\t(footprint \"fix:R_0603\"").unwrap();
    let from = |place: usize| place + 1 + text[place + 1..].find("\n\t(footprint ").unwrap() + 1;
    let of_r20 = {
        let mut place = start;
        while !text[place..from(place)].contains("\"R20\"") {
            place = from(place);
        }
        place..from(place)
    };
    let without = format!("{}{}", &text[..of_r20.start], &text[of_r20.end..]);
    write(&board, &without);
    let sheet = project.path("board.kicad_sch");
    let circuit = std::fs::read_to_string(&sheet).unwrap();
    let r2 = circuit.find("\"Reference\" \"R2\"").unwrap();
    let changed = circuit[r2..]
        .replacen("\"4k7\"", "\"5k1\"", 1)
        .replacen("fix:R_0603", "fix:R_0805", 1)
        .replacen("\"R3\"", "\"R30\"", 1)
        .replacen("(reference \"R3\")", "(reference \"R30\")", 1)
        .replacen(
            "(property \"Footprint\"",
            "(property \"Note\" \"\" (at 0 0 0)) (property \"Footprint\"",
            1,
        );
    write(&sheet, &format!("{}{changed}", &circuit[..r2]));
    assert_ne!(parity(&project), Vec::<String>::new());

    let told = project.json(&["kicad", "update-pcb"]);
    assert_eq!(told["add"][0]["ref"], "R20", "{told}");
    assert_eq!(told["add"].as_array().unwrap().len(), 1, "{told}");
    assert_eq!(told["saved"], false, "{told}");
    assert_eq!(std::fs::read_to_string(&board).unwrap(), without);
    let done = project.json(&["kicad", "update-pcb", "--apply"]);
    assert_eq!(
        (&done["ok"], &done["saved"]),
        (&true.into(), &true.into()),
        "{done}"
    );
    let backup = done["backup"].as_str().unwrap();
    assert_eq!(std::fs::read_to_string(backup).unwrap(), without);

    let left = parity(&project);
    assert!(left.iter().all(|one| one.contains("H1")), "{left:#?}");
    let again = project.json(&["kicad", "update-pcb"]);
    assert_eq!(again["upToDate"], true, "{again}");
    // KiCad writes the same board, so it understood every word of it.
    let own = std::fs::read_to_string(&board).unwrap();
    let copper = |text: &str| {
        let lines = text.lines().filter(|line| line.trim().starts_with("(net "));
        lines.count()
    };
    let upgrade = Command::new(std::env::var("KICAD_CLI").unwrap_or("kicad-cli".into()))
        .args(["pcb", "upgrade", "--force"])
        .arg(&board)
        .output()
        .unwrap();
    assert!(upgrade.status.success());
    let kicad = std::fs::read_to_string(&board).unwrap();
    assert_eq!(copper(&own), copper(&kicad));

    let refreshed = project.json(&["kicad", "update-pcb", "--refresh", "R1,R30", "--apply"]);
    assert_eq!(
        refreshed["change"].as_array().unwrap().len(),
        2,
        "{refreshed}"
    );
    assert_eq!(refreshed["saved"], true, "{refreshed}");
    // The description in the library is not that of the symbols.
    let left = parity(&project);
    assert!(left.iter().all(|one| one.contains("H1")), "{left:#?}");

    // What somebody set on a pad in KiCad stays until it is asked to go.
    let text = std::fs::read_to_string(&board).unwrap();
    let part = text.find("\"Reference\" \"R1\"").unwrap();
    let pad = part + text[part..].find("(pad \"1\"").unwrap();
    let id = pad + text[pad..].find("(uuid").unwrap();
    let set = "(zone_connect 2)";
    write(&board, &format!("{}{set} {}", &text[..id], &text[id..]));
    for (words, is_kept) in [(&[][..], true), (&["--reset-pads"][..], false)] {
        let update = ["kicad", "update-pcb", "--refresh", "R1", "--apply"];
        let done = project.json(&[&update[..], words].concat());
        assert_eq!(done["saved"], true, "{done}");
        let own = &done["padSettings"][0];
        assert_eq!(own["pads"][0], "1", "{done}");
        assert_eq!(
            (&own["value"], &own["kept"]),
            (&"solid".into(), &is_kept.into())
        );
        let text = std::fs::read_to_string(&board).unwrap();
        assert_eq!(text.contains(set), is_kept);
    }

    // No symbol says which footprint the hole has.
    let hole = "H1=fix:R_0805";
    let changed = project.json(&["kicad", "update-pcb", "--footprint", hole, "--apply"]);
    assert_eq!(changed["change"][0]["ref"], "H1", "{changed}");
    assert_eq!(changed["saved"], true, "{changed}");
}

/// The two first columns of a list, sorted: one entry for each part.
fn parts_in(list: &str) -> BTreeSet<(String, String)> {
    let mut reader = csv::Reader::from_reader(list.as_bytes());
    let rows = reader.records().map(|row| row.unwrap());
    rows.flat_map(|row| {
        let value = row[1].to_string();
        let names: Vec<String> = row[0].split(',').map(str::to_string).collect();
        names.into_iter().map(move |name| (name, value.clone()))
    })
    .collect()
}

/// A script makes a variant, another one leaves out a whole sheet, and both come
/// to the board and to the lists as KiCad has them.
#[test]
#[ignore = "needs kicad-cli"]
fn the_variants_of_a_schematic_are_those_of_the_board_and_of_the_lists() {
    let project = Project::new("variants");
    let upgrade = |file: &str| {
        let kind = if file.ends_with("sch") { "sch" } else { "pcb" };
        let upgrade = Command::new(std::env::var("KICAD_CLI").unwrap_or("kicad-cli".into()))
            .args([kind, "upgrade", "--force"])
            .arg(project.path(file))
            .output()
            .unwrap();
        assert!(upgrade.status.success());
    };
    for file in ["board.kicad_sch", "channel.kicad_sch", "board.kicad_pcb"] {
        upgrade(file);
    }
    let sheet = project.path("board.kicad_sch");
    let text = std::fs::read_to_string(&sheet).unwrap();
    let sheet_box = text.find("\"Sheetfile\"").unwrap();
    let page = sheet_box + text[sheet_box..].find("(page \"").unwrap();
    let without = text[page..].replacen(")", ") (variant (name \"Bare\") (dnp yes))", 1);
    let text = format!("{}{without}", &text[..page]);
    // The other sheet is there in one variant only.
    let other = text.rfind("\n\t(sheet\n").unwrap();
    let left_out = text[other..].replacen("(dnp no)", "(dnp yes)", 1);
    let page = left_out.find("(page \"").unwrap();
    let back = left_out[page..].replacen(")", ") (variant (name \"Full\") (dnp no))", 1);
    let left_out = &left_out[..page];
    write(&sheet, &format!("{}{left_out}{back}", &text[..other]));
    let script = r#"
        let s = schematic();
        let d = s.draft();
        let bare = d.variant("Bare").isNew;
        let small = d.variant("Small").isNew;
        d.set("R3", #{ dnp: true });
        d.set("R1", #{ variant: "Small", value: "22k" });
        d.set("R2", #{ variant: "Small", in_bom: false, in_pos: false });
        d.set("R3", #{ variant: "Small", dnp: false });
        let done = d.apply();
        #{ bare: bare, small: small, ok: done.ok, problem: done.problem, part: schematic().part("R2") }
    "#;
    write(&project.path("own.rhai"), script);
    let done = project.json(&["script", "run", "own.rhai"]);
    let done = done.get("result").unwrap_or(&done);
    assert_eq!(
        (&done["bare"], &done["small"]),
        (&false.into(), &true.into())
    );
    assert_eq!(done["ok"], true, "{done}");
    let small = serde_json::json!({"Small": {"in_bom": false, "in_pos": false}});
    assert_eq!(done["part"]["variants"], small, "{done}");

    let told = project.json(&["kicad", "update-pcb", "--apply"]);
    assert_eq!(told["saved"], true, "{told}");
    assert_eq!(
        told["variants"],
        serde_json::json!(["Bare", "Full", "Small"])
    );
    let again = project.json(&["kicad", "update-pcb"]);
    assert_eq!(again["upToDate"], true, "{again}");
    // KiCad leaves out what is as usual when it saves a board.
    upgrade("board.kicad_pcb");
    let again = project.json(&["kicad", "update-pcb"]);
    assert_eq!(again["upToDate"], true, "{again}");

    let mut lists = BTreeSet::new();
    for variant in [None, Some("Bare"), Some("Full"), Some("Small")] {
        let with = |args: &[&str]| -> Vec<String> {
            let own = variant.into_iter().flat_map(|name| ["--variant", name]);
            args.iter()
                .copied()
                .chain(own)
                .map(str::to_string)
                .collect()
        };
        let own = |args: &[&str]| {
            let args = with(args);
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            parts_in(&project.pcbcraft(&args))
        };
        let kicad = |args: &[&str], file: &str| {
            let args = with(args);
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            parts_in(&project.kicad(&args, file))
        };
        let bom = own(&["export", "bom", "-o", "-"]);
        let fields = ["--fields", "Reference,Value", "--exclude-dnp"];
        let expected = kicad(
            &[&["sch", "export", "bom"][..], &fields].concat(),
            "bom.csv",
        );
        assert_eq!(bom, expected, "{variant:?}");
        let pos = own(&["export", "cpl", "-o", "-"]);
        let pos: BTreeSet<String> = pos.into_iter().map(|(name, _)| name).collect();
        let args = ["pcb", "export", "pos", "--format", "csv", "--exclude-dnp"];
        let expected = kicad(&args, "pos.csv");
        let expected: BTreeSet<String> = expected.into_iter().map(|(name, _)| name).collect();
        assert_eq!(pos, expected, "{variant:?}");
        lists.insert((bom, pos));
    }
    assert_eq!(lists.len(), 4, "every variant is another board");
    let wrong = project.output(&["export", "bom", "--variant", "small", "-o", "-"]);
    let wrong = String::from_utf8(wrong.stderr).unwrap();
    assert!(wrong.contains("did you mean 'Small'"), "{wrong}");
}

fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
}

/// From nothing to a board with a part on it. Setting the rules of a fabricator
/// lets KiCad load all files of the new project.
#[test]
#[ignore = "needs kicad-cli"]
fn a_new_project_takes_a_schematic_rules_and_a_part() {
    let project = Project::new("new-project");
    let run = |args: &[&str]| {
        let output = project
            .command(args)
            .current_dir(project.path("boards"))
            .output();
        let output = output.unwrap();
        let said = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
        assert!(output.status.success(), "{args:?}: {said}");
        said
    };
    project.pcbcraft(&["project", "new", "boards/lamp"]);
    run(&["board", "setup", "jlcpcb"]);
    let draw = r#"
        let d = schematic().draft();
        d.group("Lamp");
        d.place("R1", #{ symbol: "Device:R", value: "10k", at: [0, 0],
            footprint: "Resistor_SMD:R_0402_1005Metric" });
        d.net("IN", ["R1.1"]);
        d.net("OUT", ["R1.2"]);
        d.apply().saved"#;
    let drawn = run(&["script", "run", "--source", draw]);
    assert_eq!(drawn.trim(), "true");
    let updated = run(&["kicad", "update-pcb", "--apply"]);
    let updated: Value = serde_json::from_str(&updated).unwrap();
    assert_eq!(updated["saved"], true, "{updated}");
    let found = run(&["geometry", "find-symbol", "R1"]);
    assert!(found.contains("R_0402_1005Metric"), "{found}");
}

/// Connectors at the edge, sockets, and pins through the board: every model of
/// this board is right, until two of them are changed.
#[test]
#[ignore = "needs kicad-cli and the demo boards"]
fn the_models_of_a_demo_board_are_where_their_parts_are() {
    let project = Project::new("models");
    let demo = Path::new("/usr/share/kicad/demos/pic_programmer");
    let text = std::fs::read_to_string(demo.join("pic_programmer.kicad_pcb")).unwrap();
    // Two of the models lie beside the board.
    let shapes = project.path("libs/3d_shapes");
    std::fs::create_dir_all(&shapes).unwrap();
    for file in std::fs::read_dir(demo.join("libs/3d_shapes")).unwrap() {
        let file = file.unwrap();
        std::fs::copy(file.path(), shapes.join(file.file_name())).unwrap();
    }
    let test = r#"{"type": "Models3D", "spec": {"project": "../../own.kicad_pro"}}"#;
    std::fs::create_dir_all(project.path("tests/pcbcraft")).unwrap();
    write(&project.path("tests/pcbcraft/models.json"), test);
    write(&project.path("own.kicad_pro"), "{}");
    write(&project.path("own.kicad_pcb"), &text);
    let run = || {
        let mut command = project.command(&["tests", "run", "--name", "models"]);
        // What KiCad reads here is of no use to anybody later.
        let output = command
            .env("XDG_CACHE_HOME", project.path("cache"))
            .output();
        let output = output.unwrap();
        let said = String::from_utf8(output.stdout).unwrap();
        (output.status.success(), said)
    };
    let (is_ok, said) = run();
    assert!(is_ok, "{said}");

    let model_of = |name: &str| {
        let is_it = |line: &&str| line.trim_start().starts_with("(model ") && line.contains(name);
        text.lines().find(is_it).unwrap()
    };
    let (resistor, transistor) = (model_of("R_Axial"), model_of("TO-220"));
    let changed = text
        .replacen(resistor, r#"(model "${KIPRJMOD}/none.step""#, 1)
        .replacen(transistor, r#"(model "${KICAD10_3DMODEL_DIR}/Resistor_THT.3dshapes/R_Axial_DIN0207_L6.3mm_D2.5mm_P10.16mm_Horizontal.step""#, 1);
    write(&project.path("own.kicad_pcb"), &changed);
    let (is_ok, said) = run();
    assert!(!is_ok, "{said}");
    let found = |text: &str| said.matches(text).count();
    assert_eq!(
        found("there is no 3D model ${KIPRJMOD}/none.step: R"),
        1,
        "{said}"
    );
    assert_eq!(found("mm beside the part"), 1, "{said}");
    assert_eq!(found("the board ("), 0, "{said}");
}

/// A block around the zero of a STEP file, made by KiCad from a small board.
fn write_block(step: &Path, size: [f64; 3]) {
    let [x, y, height] = size;
    let (x, y) = (x / 2.0, y / 2.0);
    // The file has the board without the copper on both sides.
    let thickness = height + 0.07;
    let board = step.with_extension("kicad_pcb");
    let text = format!(
        r#"(kicad_pcb (version 20241229) (generator "test") (general (thickness {thickness}))
          (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
          (gr_rect (start -{x} -{y}) (end {x} {y}) (stroke (width 0.1)) (fill no) (layer "Edge.Cuts")))"#
    );
    write(&board, &text);
    let program = std::env::var_os("KICAD_CLI").unwrap_or_else(|| "kicad-cli".into());
    let args = [
        "pcb",
        "export",
        "step",
        "--board-only",
        "--user-origin",
        "0x0mm",
        "--output",
    ];
    let output = Command::new(program)
        .args(args)
        .args([step, &board])
        .output()
        .unwrap();
    assert!(
        step.is_file(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::remove_file(&board).unwrap();
}

/// R1 and R2 are blocks of 1.6 by 0.8 by 0.6 mm, R3 has no model.
#[test]
#[ignore = "needs kicad-cli"]
fn parts_of_a_board_and_of_a_draft_are_measured_against_each_other_and_a_case() {
    let project = Project::new("solids");
    write_block(&project.path("block.step"), [1.6, 0.8, 0.6]);
    write_block(&project.path("lid.step"), [30.0, 30.0, 1.0]);
    let part = |name: &str, x: f64, model: &str| {
        format!(
            r#"(footprint "own:{name}" (layer "F.Cu") (at {x} 20)
              (property "Reference" "{name}" (at 0 0) (layer "F.Fab"))
              (pad "1" smd rect (at 0 0) (size 0.8 0.8) (layers "F.Cu" "F.Mask")) {model})"#
        )
    };
    let model = r#"(model "${KIPRJMOD}/block.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))"#;
    let board = format!(
        r#"(kicad_pcb (version 20241229) (generator "test") (general (thickness 1.6))
          (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
          (gr_rect (start 10 10) (end 40 40) (stroke (width 0.1)) (fill no) (layer "Edge.Cuts"))
          {} {} {})"#,
        part("R1", 20.0, model),
        part("R2", 24.0, model),
        part("R3", 30.0, "")
    );
    std::fs::copy(
        project.path("board.kicad_pro"),
        project.path("own.kicad_pro"),
    )
    .unwrap();
    write(&project.path("own.kicad_pcb"), &board);
    let script = r#"
        fn same(one, other) {
            if one != other { throw `${one} is not ${other}`; }
        }
        let b = board("own.kicad_pro");
        let near = b.clearance_3d(#{ parts: ["R1"], to: ["R2", "R3"] });
        same([near.distanceMm, near.through, near.total], [2.4, false, 1]);
        same(near.pairs[0].from, #{ kind: "part", "ref": "R1" });
        same(near.pairs[0].at[0], 20.8);
        same(near.withoutModel, ["R3"]);
        let d = b.draft();
        d.move("R1", #{ at: [22.6, 20], force: true });
        let own = d.as_board();
        let through = own.clearance_3d(#{ parts: "R1", to: "R2" });
        same([through.distanceMm, through.through], [0.0, true]);
        // The lid hangs 0.2 mm over the parts, and lower when it is turned over.
        let lid = #{ step: "lid.step", at: [25, 25, 0.8] };
        let under = own.clearance_3d(lid + #{ parts: "R1" });
        same([under.distanceMm, under.pairs[0].to], [0.2, #{ kind: "case", name: "lid_PCB" }]);
        let all = b.clearance_3d(lid).pairs.map(|own| [own.from.kind, own.distanceMm]);
        same(all, [["part", 0.2], ["part", 0.2], ["board", 0.8]]);
        let turned = b.clearance_3d(lid + #{ turn: [180, 0, 0], parts: ["R1"] });
        same([turned.through, turned.pairs[0].depthMm > 0.1], [true, true]);
        let wrong = "";
        try { b.clearance_3d(#{ at: [1, 2] }); } catch(err) { wrong = `${err}`; }
        same(wrong.contains("name its file with step"), true);
        try { b.clearance_3d(#{ step: "lid.step", at: [1] }); } catch(err) { wrong = `${err}`; }
        same(wrong.contains("at is [x, y] or [x, y, z]"), true);
    "#;
    write(&project.path("own.rhai"), script);
    let (is_ok, said) = project.with_solids(&["script", "run", "own.rhai"]);
    assert!(is_ok, "{said}");

    std::fs::create_dir_all(project.path("tests/pcbcraft")).unwrap();
    let run = |clearance: f64| {
        let test = format!(
            r#"{{"type": "Models3D", "spec": {{"project": "../../own.kicad_pro", "cases":
              [{{"step": "../../lid.step", "at": [25, 25, 0.8], "clearanceMm": {clearance}}}]}}}}"#
        );
        write(&project.path("tests/pcbcraft/case.json"), &test);
        project.with_solids(&["tests", "run", "--name", "case"])
    };
    let (is_ok, said) = run(0.15);
    assert!(is_ok, "{said}");
    let (is_ok, said) = run(0.25);
    assert!(!is_ok, "{said}");
    assert!(
        said.contains("R1 is 0.20 mm from lid_PCB, less than 0.25 mm"),
        "{said}"
    );
    assert!(!said.contains("the board"), "{said}");
}
