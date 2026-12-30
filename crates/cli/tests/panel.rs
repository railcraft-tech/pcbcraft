//! `pcbcraft panel make` against KiCad: the panel says to a fabricator what the
//! board says, once for each copy. They need `kicad-cli` and KiCad's demos, so
//! they are ignored by default: `make test-kicad`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use pcbcraft_application::ports::Fabrication;
use pcbcraft_kicad::KiCad;
use serde_json::Value;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/crosscheck");
const DEMOS: &str = "/usr/share/kicad/demos";
const DATABASE: &str = "\"Footprint pattern\",\"Correction\"\n\"^R_0603\",\"90\"\n";

struct Project(PathBuf);

impl Project {
    fn of(name: &str, folder: &Path) -> Self {
        let dir =
            std::env::temp_dir().join(format!("pcbcraft-panel-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for file in std::fs::read_dir(folder).unwrap() {
            let file = file.unwrap();
            if file.path().is_file() {
                std::fs::copy(file.path(), dir.join(file.file_name())).unwrap();
            }
        }
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap()
    }

    fn run(&self, args: &[&str]) -> Output {
        let run = Command::new(env!("CARGO_BIN_EXE_pcbcraft"))
            .args(args)
            .current_dir(&self.0)
            .output();
        run.unwrap()
    }

    /// What it prints, and what it says beside that.
    fn pcbcraft(&self, args: &[&str]) -> (String, String) {
        let run = self.run(args);
        let [out, err] = [run.stdout, run.stderr].map(|text| String::from_utf8(text).unwrap());
        assert!(run.status.success(), "{args:?}: {out}{err}");
        (out, err)
    }

    fn panel(&self, args: &[&str]) -> Value {
        let (out, _) = self.pcbcraft(&[&["panel", "make"], args].concat());
        serde_json::from_str(&out).unwrap()
    }

    /// How many findings each check of `JLCPCBDFM` has.
    fn dfm(&self, project: &str) -> BTreeMap<String, usize> {
        let mut run = Command::new(env!("CARGO_BIN_EXE_pcbcraft"))
            .args(["tests", "single-run", "JLCPCBDFM", "--format", "json"])
            .current_dir(&self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let spec = serde_json::json!({ "project": project }).to_string();
        let mut stdin = run.stdin.take().unwrap();
        stdin.write_all(spec.as_bytes()).unwrap();
        drop(stdin);
        let out = run.wait_with_output().unwrap().stdout;
        let report: Value = serde_json::from_slice(&out).unwrap();
        let tests = report["tests"].as_array().unwrap().iter();
        let findings = report["findings"].as_array().unwrap();
        tests
            .map(|test| {
                let own = findings
                    .iter()
                    .filter(|own| own["subtest"] == test["subtest"]);
                let name = test["subtest"].as_str().unwrap();
                (name.to_string(), own.count())
            })
            .collect()
    }

    /// The Gerbers of a board by what KiCad calls their layers.
    fn gerbers(&self, board: &str) -> HashMap<String, Gerber> {
        let board = self.path(board);
        let folder = self.path(&format!("gerbers-{}", board.file_stem().unwrap().display()));
        std::fs::create_dir_all(&folder).unwrap();
        KiCad::from_env()
            .export_gerbers(&board, None, &folder)
            .unwrap();
        let files = std::fs::read_dir(&folder).unwrap();
        let files = files.filter_map(|file| {
            let path = file.unwrap().path();
            let text = std::fs::read_to_string(&path).ok()?;
            let of = text.split("%TF.FileFunction,").nth(1)?;
            Some((of.split('*').next()?.to_string(), Gerber::read(&text)))
        });
        files.collect()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What a plot flashes and draws, in nanometres. Areas are left out, because two
/// plots can begin the same one at different corners.
struct Gerber(Vec<(String, Vec<[i64; 2]>)>);

impl Gerber {
    fn read(text: &str) -> Self {
        let (mut forms, mut found) = (HashMap::new(), Vec::new());
        let (mut form, mut at, mut in_area) = (String::new(), [0, 0], false);
        for line in text.lines() {
            if let Some(own) = line.strip_prefix("%ADD") {
                let (number, own) = own.split_at(own.find(|c: char| !c.is_ascii_digit()).unwrap());
                forms.insert(number.to_string(), own.to_string());
            } else if line.starts_with("G36") || line.starts_with("G37") {
                in_area = line.starts_with("G36");
            } else if let Some(own) = line.strip_prefix('D') {
                form = forms[own.trim_end_matches('*')].clone();
            } else if line.starts_with('X') {
                let number = |axis: char| {
                    let own = line.split(axis).nth(1).unwrap();
                    let end = own.find(|c: char| c != '-' && !c.is_ascii_digit());
                    own[..end.unwrap()].parse::<i64>().unwrap()
                };
                let to = [number('X'), number('Y')];
                match line.trim_end_matches('*').rsplit('D').next() {
                    _ if in_area => {}
                    Some("01") => {
                        let mut ends = vec![at, to];
                        ends.sort_unstable();
                        found.push((form.clone(), ends));
                    }
                    Some("03") => found.push((form.clone(), vec![to])),
                    _ => {}
                }
                at = to;
            }
        }
        Self(found)
    }

    /// How many of these are not in `whole`, each at its place in every copy.
    fn missing_in(&self, whole: &Gerber, shifts: &[[i64; 2]]) -> usize {
        let mut there: HashMap<_, usize> = HashMap::new();
        for own in &whole.0 {
            *there.entry(own.clone()).or_default() += 1;
        }
        let copies = shifts.iter().flat_map(|[dx, dy]| {
            let moved = move |[x, y]: &[i64; 2]| [x + dx, y + dy];
            let of_copy = self.0.iter();
            of_copy.map(move |(form, at)| (form.clone(), at.iter().map(moved).collect::<Vec<_>>()))
        });
        let is_missing = |own: &(String, Vec<[i64; 2]>)| match there.get_mut(own) {
            Some(left) if *left > 0 => {
                *left -= 1;
                false
            }
            _ => true,
        };
        copies.filter(is_missing).count()
    }
}

/// How far each copy is from the board in the Gerbers, whose Y goes up. `origin`
/// is what the panel counts from less what the board counts from.
fn shifts(answer: &Value, origin: [f64; 2]) -> Vec<[i64; 2]> {
    let copies = answer["copies"].as_array().unwrap().iter();
    let shift = copies.map(|copy| {
        let [x, y] = ["x", "y"].map(|axis| copy["by"][axis].as_f64().unwrap());
        [x - origin[0], origin[1] - y].map(|mm| (mm * 1e6).round() as i64)
    });
    shift.collect()
}

fn rows(csv: &str) -> Vec<Vec<String>> {
    let mut reader = csv::Reader::from_reader(csv.as_bytes());
    let rows = reader.records().map(|row| row.unwrap());
    rows.map(|row| row.iter().map(str::to_string).collect())
        .collect()
}

#[test]
#[ignore = "needs kicad-cli"]
fn a_panel_with_tabs_is_the_board_once_for_each_copy() {
    let project = Project::of("tabs", Path::new(FIXTURE));
    let board = project.read("board.kicad_pcb");
    let answer = project.panel(&["board.kicad_pro", "--rows", "2", "--columns", "2"]);
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(project.read("board.kicad_pcb"), board);

    // The board counts from (100, 80). The panel is 96 mm by 68 mm, and counts
    // from its lower left corner: 7 mm to the left of the first copy.
    assert_eq!(answer["sizeMm"]["height"], 68.0, "{answer}");
    let shifts = shifts(&answer, [-7.0, 61.0]);
    let own = project.gerbers("board.kicad_pcb");
    let panel = project.gerbers("panel/board-panel.kicad_pcb");
    for (layer, own) in own
        .iter()
        .filter(|(layer, _)| !layer.starts_with("Profile"))
    {
        assert_eq!(own.missing_in(&panel[layer], &shifts), 0, "{layer}");
    }
    assert!(own["Copper,L1,Top"].0.len() > 10);

    let made = "panel/board-panel.kicad_pro";
    // A via in the frozen pour of its net is in its own copper.
    let (own, of_panel) = (project.dfm("board.kicad_pro"), project.dfm(made));
    for check in own.keys().filter(|check| check.contains("to-copper")) {
        assert_eq!(of_panel[check], 4 * own[check], "{check}");
    }
    assert!(own.contains_key("via-hole-to-copper"));

    let bom = |of: &str| rows(&project.pcbcraft(&["export", "bom", of, "-o", "-"]).0);
    let names = |bom: Vec<Vec<String>>| {
        let cells = bom.into_iter().map(|row| row[0].clone());
        cells.collect::<Vec<_>>().join(",")
    };
    let parts = names(bom("board.kicad_pro"));
    let of_panel = names(bom(made));
    let of_panel: BTreeSet<&str> = of_panel.split(',').collect();
    let copies = ["B1", "B2", "B3", "B4"];
    let each = |part: &str| copies.map(|copy| format!("{part}_{copy}"));
    let all: BTreeSet<String> = parts.split(',').flat_map(each).collect();
    assert_eq!(of_panel, all.iter().map(String::as_str).collect());

    // A correction counts for every copy.
    std::fs::write(project.path("db.csv"), DATABASE).unwrap();
    let cpl = |of: &str| project.pcbcraft(&["export", "cpl", of, "--db", "db.csv", "-o", "-"]);
    let own = rows(&cpl("board.kicad_pro").0);
    let of_panel = rows(&cpl(made).0);
    assert_eq!(of_panel.len(), 4 * own.len());
    let mm = |cell: &str| (cell.parse::<f64>().unwrap() * 1e6).round() as i64;
    for row in &own {
        for (copy, [dx, dy]) in copies.iter().zip(&shifts) {
            let name = format!("{}_{copy}", row[0]);
            let there = of_panel.iter().find(|own| own[0] == name).unwrap();
            assert_eq!(there[3..], row[3..], "{name}");
            let [at, from] = [there, row].map(|own| [mm(&own[1]), mm(&own[2])]);
            assert_eq!(at, [from[0] + dx, from[1] + dy], "{name}");
        }
    }

    // Files of an old panel would be of an old board.
    let export = ["export", "gerbers", made, "-o", "p.zip"];
    let said = |(out, err): (String, String)| out + &err;
    assert!(!said(project.pcbcraft(&export)).contains("older"));
    std::fs::write(project.path("board.kicad_pcb"), board + "\n").unwrap();
    let note = said(project.pcbcraft(&export));
    assert!(
        note.contains("older") && note.contains("panel make"),
        "{note}"
    );
}

#[test]
#[ignore = "needs kicad-cli"]
fn a_board_with_round_corners_is_no_board_for_v_cuts() {
    let project = Project::of("round", Path::new(FIXTURE));
    let args = [
        "panel",
        "make",
        "board.kicad_pro",
        "--rows",
        "2",
        "--columns",
        "2",
    ];
    let run = project.run(&[&args[..], &["--cut", "v-cut"]].concat());
    let error = String::from_utf8(run.stderr).unwrap();
    assert!(
        !run.status.success() && error.contains("Use tabs"),
        "{error}"
    );
    assert!(!project.path("panel").exists());
    let trial = project.panel(&[&args[2..], &["--dry-run"]].concat());
    assert_eq!(trial["written"], false);
    assert!(!project.path("panel").exists());
}

#[test]
#[ignore = "needs kicad-cli and the demos of KiCad"]
fn v_cuts_are_in_the_file_of_the_outline() {
    let project = Project::of("v-cut", &Path::new(DEMOS).join("ecc83"));
    let board = "ecc83-pp.kicad_pcb";
    let answer = project.panel(&[
        "--board",
        board,
        "ecc83-pp.kicad_pro",
        "--rows",
        "2",
        "--columns",
        "2",
        "--cut",
        "v-cut",
    ]);
    assert_eq!(answer["ok"], true, "{answer}");
    // Between and beside the columns nothing is cut, and there are two rails.
    assert_eq!(answer["vCuts"], 4, "{answer}");
    let own = project.gerbers(board);
    let panel = project.gerbers("panel/ecc83-pp-panel.kicad_pcb");
    // Its plot settings leave out the outline. A panel always has one.
    assert!(!own.keys().any(|layer| layer.starts_with("Profile")));
    let outline = &panel["Profile,NP"];
    let width = (answer["sizeMm"]["width"].as_f64().unwrap() * 1e6).round() as i64;
    let across = outline.0.iter().filter(|(_, ends)| {
        ends.len() == 2 && ends[0][1] == ends[1][1] && ends[1][0] - ends[0][0] == width
    });
    // Two ends of the panel, and three V-cuts from left to right.
    assert_eq!(across.count(), 5);
    let shifts = shifts(&answer, [0.0, 0.0]);
    for (layer, own) in &own {
        assert_eq!(own.missing_in(&panel[layer], &shifts), 0, "{layer}");
    }
}

#[test]
#[ignore = "needs kicad-cli and the demos of KiCad"]
fn the_drc_finds_nothing_new_in_panels_of_the_demos() {
    let demos = [
        ("complex_hierarchy", "complex_hierarchy", "2", "2"),
        ("interf_u", "interf_u", "2", "1"),
        ("microwave", "microwave", "2", "2"),
        ("multichannel", "multichannel_mixer", "1", "2"),
        ("pic_programmer", "pic_programmer", "1", "2"),
    ];
    std::thread::scope(|scope| {
        for (folder, name, rows, columns) in demos {
            scope.spawn(move || {
                let project = Project::of(name, &Path::new(DEMOS).join(folder));
                let board = format!("{name}.kicad_pcb");
                let answer = project.panel(&[&board, "--rows", rows, "--columns", columns]);
                let drc = &answer["drc"];
                let found = [&drc["errors"], &drc["warnings"]];
                assert_eq!(found, [0, 0], "{name}: {drc}");
            });
        }
    });
}
