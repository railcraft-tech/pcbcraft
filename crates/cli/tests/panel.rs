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
/// A board with one of each kind of item that has an angle.
const EVERY_ITEM: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/every-item");
const DEMOS: &str = "/usr/share/kicad/demos";
const DATABASE: &str = "\"Footprint pattern\",\"Correction\"\n\"^R_0603\",\"90\"\n";

struct Project(PathBuf);

impl Project {
    fn of(name: &str, folder: &Path) -> Self {
        let dir =
            std::env::temp_dir().join(format!("pcbcraft-panel-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir).and(folder)
    }

    /// With the files of another project beside its own.
    fn and(self, folder: &Path) -> Self {
        for file in std::fs::read_dir(folder).unwrap() {
            let file = file.unwrap();
            if file.path().is_file() {
                std::fs::copy(file.path(), self.0.join(file.file_name())).unwrap();
            }
        }
        self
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

    /// The rows of a BOM or a CPL. The parts of the demos have no LCSC numbers, so
    /// for them the command ends with a complaint.
    fn list(&self, kind: &str, of: &str) -> Vec<Vec<String>> {
        let args = ["export", kind, of, "-o", "-"];
        let database: &[&str] = if kind == "cpl" {
            &["--db", "db.csv"]
        } else {
            &[]
        };
        let run = self.run(&[&args, database].concat());
        rows(std::str::from_utf8(&run.stdout).unwrap())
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

    /// The CPL of the panel has each part of the board once for each copy, at its
    /// place there, on the same face, and turned with it.
    fn each_part_is_placed(&self, board: &str, panel: &str, spots: &[Spot]) {
        let [own, mut of_panel] = [board, panel].map(|of| self.list("cpl", of));
        assert!(!own.is_empty());
        let copies: Vec<&str> = spots.iter().map(|spot| spot.copy.as_str()).collect();
        of_panel.retain(|row| copies.contains(&row[0].rsplit_once('_').unwrap().1));
        assert_eq!(of_panel.len(), spots.len() * own.len());
        let mm = |cell: &str| (cell.parse::<f64>().unwrap() * 1e6).round() as i64;
        for row in &own {
            for spot in spots {
                let name = format!("{}_{}", row[0], spot.copy);
                let there = of_panel.iter().find(|own| own[0] == name).unwrap();
                let [at, from] = [there, row].map(|own| [mm(&own[1]), mm(&own[2])]);
                assert_eq!(at, spot.place(from), "{name}");
                assert_eq!(there[3], row[3], "{name}");
                let [to, from] = [there, row].map(|own| own[4].parse::<f64>().unwrap());
                let turn = if spot.is_turned { 180.0 } else { 0.0 };
                assert_eq!((from + turn - to).rem_euclid(360.0), 0.0, "{name}");
            }
        }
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
    fn missing_in(&self, whole: &Gerber, spots: &[Spot]) -> usize {
        let mut there: HashMap<_, usize> = HashMap::new();
        for own in &whole.0 {
            *there.entry(own.clone()).or_default() += 1;
        }
        let mut missing = 0;
        for spot in spots {
            for (form, at) in &self.0 {
                let mut at: Vec<[i64; 2]> = at.iter().map(|at| spot.place(*at)).collect();
                at.sort_unstable();
                let own = (form.clone(), at);
                match there.get_mut(&own) {
                    Some(left) if *left > 0 => *left -= 1,
                    _ if spot.is_turned => {
                        let left = there
                            .iter_mut()
                            .find(|(it, left)| **left > 0 && alike(it, &own));
                        match left {
                            Some((_, left)) => *left -= 1,
                            None => missing += 1,
                        }
                    }
                    _ => missing += 1,
                }
            }
        }
        missing
    }
}

/// KiCad rounds the letters and the ends of arcs in another way on a turned board,
/// and says the form of a pad by its corners.
fn alike(one: &(String, Vec<[i64; 2]>), other: &(String, Vec<[i64; 2]>)) -> bool {
    const NM: i64 = 200;
    let kind = |form: &str| match form.split_once(',') {
        Some((kind @ ("C" | "R" | "O"), sizes)) => format!("{kind},{sizes}"),
        Some((kind, _)) => kind.to_string(),
        // The name of a form that only one pad has ends with a number.
        None => form
            .trim_end_matches(|c: char| c.is_ascii_digit() || c == '*' || c == '%')
            .into(),
    };
    let near = |(one, other): (&[i64; 2], &[i64; 2])| {
        (one[0] - other[0]).abs() <= NM && (one[1] - other[1]).abs() <= NM
    };
    let is_near = |other: &mut dyn Iterator<Item = &[i64; 2]>| one.1.iter().zip(other).all(near);
    one.1.len() == other.1.len()
        && (is_near(&mut other.1.iter()) || is_near(&mut other.1.iter().rev()))
        && kind(&one.0) == kind(&other.0)
}

/// Where a copy is in the Gerbers, whose Y goes up.
struct Spot {
    /// `B2`
    copy: String,
    is_turned: bool,
    by: [i64; 2],
}

impl Spot {
    fn place(&self, [x, y]: [i64; 2]) -> [i64; 2] {
        match self.is_turned {
            true => [self.by[0] - x, self.by[1] - y],
            false => [self.by[0] + x, self.by[1] + y],
        }
    }
}

/// `board` and `panel` are what the Gerbers of each count from.
fn spots(answer: &Value, board: [f64; 2], panel: [f64; 2]) -> Vec<Spot> {
    let copies = answer["copies"].as_array().unwrap().iter();
    let spots = copies.map(|copy| {
        let is_turned = copy["turn"] == 180;
        let [x, y] = ["x", "y"].map(|axis| copy["by"][axis].as_f64().unwrap());
        let [from_x, from_y] = match is_turned {
            true => board.map(|own| -own),
            false => board,
        };
        let by = [x + from_x - panel[0], panel[1] - y - from_y];
        let by = by.map(|mm| (mm * 1e6).round() as i64);
        Spot {
            copy: copy["name"].as_str().unwrap().into(),
            is_turned,
            by,
        }
    });
    spots.collect()
}

/// The copies of one of several boards, and what the Gerbers count from, from the
/// files themselves.
fn spots_of(answer: &Value, name: &str, [board, panel]: [String; 2]) -> Vec<Spot> {
    let origin = |text: &str| {
        let own = text.split_once("(aux_axis_origin ");
        let Some((_, own)) = own.filter(|_| text.contains("(useauxorigin yes)")) else {
            return [0.0, 0.0];
        };
        let mut own = own.split([' ', ')']).map(|own| own.parse().unwrap());
        [own.next().unwrap(), own.next().unwrap()]
    };
    let mut answer = answer.clone();
    let copies = answer["copies"].as_array_mut().unwrap();
    copies.retain(|copy| copy["board"] == name);
    spots(&answer, origin(&board), origin(&panel))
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
    let spots = spots(&answer, [100.0, 80.0], [93.0, 141.0]);
    let own = project.gerbers("board.kicad_pcb");
    let panel = project.gerbers("panel/board-panel.kicad_pcb");
    for (layer, own) in own
        .iter()
        .filter(|(layer, _)| !layer.starts_with("Profile"))
    {
        assert_eq!(own.missing_in(&panel[layer], &spots), 0, "{layer}");
    }
    assert!(own["Copper,L1,Top"].0.len() > 10);

    let made = "panel/board-panel.kicad_pro";
    // A via in the frozen pour of its net is in its own copper.
    let (own, of_panel) = (project.dfm("board.kicad_pro"), project.dfm(made));
    for check in own.keys().filter(|check| check.contains("to-copper")) {
        assert_eq!(of_panel[check], 4 * own[check], "{check}");
    }
    assert!(own.contains_key("via-hole-to-copper"));

    let names = |bom: Vec<Vec<String>>| {
        let cells = bom.into_iter().map(|row| row[0].clone());
        cells.collect::<Vec<_>>().join(",")
    };
    let parts = names(project.list("bom", "board.kicad_pro"));
    let of_panel = names(project.list("bom", made));
    let of_panel: BTreeSet<&str> = of_panel.split(',').collect();
    let copies = ["B1", "B2", "B3", "B4"];
    let each = |part: &str| copies.map(|copy| format!("{part}_{copy}"));
    let all: BTreeSet<String> = parts.split(',').flat_map(each).collect();
    assert_eq!(of_panel, all.iter().map(String::as_str).collect());

    // A correction counts for every copy.
    std::fs::write(project.path("db.csv"), DATABASE).unwrap();
    project.each_part_is_placed("board.kicad_pro", made, &spots);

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
fn a_turned_copy_is_the_board_upside_down() {
    let turned = ["--rows", "1", "--columns", "2", "--outside", "left"];
    let boards = [
        (FIXTURE, [100.0, 80.0], [93.0, 113.0]),
        (EVERY_ITEM, [0.0, 0.0], [0.0, 0.0]),
    ];
    for (folder, board, panel) in boards {
        let project = Project::of("turned", Path::new(folder));
        let answer = project.panel(&[&["board.kicad_pro"][..], &turned].concat());
        assert_eq!(answer["drc"]["new"], serde_json::json!([]), "{answer}");
        let spots = spots(&answer, board, panel);
        assert_eq!([spots[0].is_turned, spots[1].is_turned], [false, true]);
        let own = project.gerbers("board.kicad_pcb");
        let panel = project.gerbers("panel/board-panel.kicad_pcb");
        for (layer, own) in &own {
            if !layer.starts_with("Profile") {
                assert_eq!(own.missing_in(&panel[layer], &spots), 0, "{layer}");
            }
        }
        if folder == EVERY_ITEM {
            assert!(own["Legend,Top"].0.len() > 500);
            continue;
        }
        std::fs::write(project.path("db.csv"), DATABASE).unwrap();
        // Corrections of the project, on both sides of the board.
        let own =
            "transformations:\n  - ref: R1\n    x: 0.5\n    y: 1.3\n  - ref: R20\n    y: -0.7\n";
        std::fs::write(project.path("corrections.yaml"), own).unwrap();
        let settings = "export:\n  corrections: corrections.yaml\n";
        std::fs::write(project.path("pcbcraft.yaml"), settings).unwrap();
        let made = "panel/board-panel.kicad_pro";
        project.each_part_is_placed("board.kicad_pro", made, &spots);
    }
}

#[test]
#[ignore = "needs kicad-cli and the demos of KiCad"]
fn different_boards_are_each_what_they_are_alone() {
    let folder = |name: &str| Path::new(DEMOS).join(name);
    let project = Project::of("different", &folder("ecc83")).and(&folder("interf_u"));
    let names = ["ecc83-pp", "interf_u"];
    let boards = names.map(|name| format!("{name}.kicad_pcb"));
    // The rows of the second are turned to each other, those of the first are not.
    let args = ["--rows", "interf_u:2", "--outside", "interf_u:top"];
    let more = ["--columns", "ecc83-pp:2"];
    let answer = project.panel(&[&[&*boards[0], &*boards[1]], &args[..], &more[..]].concat());
    let drc = &answer["drc"];
    assert_eq!([&drc["errors"], &drc["warnings"]], [0, 0], "{drc}");
    assert!(answer["fabricator"]["cost"].is_string(), "{answer}");

    let made = "panel/ecc83-pp-interf_u-panel";
    let [board, sheet] = ["kicad_pcb", "kicad_pro"].map(|kind| format!("{made}.{kind}"));
    let panel = project.gerbers(&board);
    let values = |bom: Vec<Vec<String>>| -> BTreeMap<String, String> {
        let rows = bom.into_iter().flat_map(|row| {
            let names: Vec<String> = row[0].split(',').map(str::to_string).collect();
            names.into_iter().map(move |name| (name, row[1].clone()))
        });
        rows.collect()
    };
    let of_panel = values(project.list("bom", &sheet));
    std::fs::write(project.path("db.csv"), DATABASE).unwrap();
    let mut parts = 0;
    for (name, file) in names.iter().zip(&boards) {
        let texts = [project.read(file), project.read(&board)];
        let spots = spots_of(&answer, name, texts);
        assert_eq!(spots.len(), 2);
        assert_eq!(spots[1].is_turned, *name == "interf_u");
        for (layer, own) in project.gerbers(file) {
            if !layer.starts_with("Profile") {
                assert_eq!(own.missing_in(&panel[&layer], &spots), 0, "{name}: {layer}");
            }
        }
        let own = format!("{name}.kicad_pro");
        project.each_part_is_placed(&own, &sheet, &spots);
        // Both have an R1, and each has its own value.
        for (part, value) in values(project.list("bom", &own)) {
            for spot in &spots {
                assert_eq!(of_panel[&format!("{part}_{}", spot.copy)], value, "{name}");
                parts += 1;
            }
        }
    }
    assert_eq!(of_panel.len(), parts);

    // One of four layers cannot be in one piece with one of two.
    let project = project.and(Path::new(FIXTURE));
    let run = project.run(&["panel", "make", &boards[0], "board.kicad_pcb"]);
    let error = String::from_utf8(run.stderr).unwrap();
    let is_refused = !run.status.success() && error.contains("2 and 4 copper layers");
    assert!(is_refused, "{error}");
}

#[test]
#[ignore = "needs kicad-cli"]
fn a_variant_is_that_of_the_boards_that_have_it() {
    let project = Project::of("variants", Path::new(FIXTURE));
    for kind in ["sch", "pcb", "pro"] {
        let other = project.path(&format!("other.kicad_{kind}"));
        std::fs::copy(project.path(&format!("board.kicad_{kind}")), other).unwrap();
    }
    for file in ["board.kicad_sch", "channel.kicad_sch", "board.kicad_pcb"] {
        let kind = if file.ends_with("sch") { "sch" } else { "pcb" };
        let upgrade = Command::new(std::env::var("KICAD_CLI").unwrap_or("kicad-cli".into()))
            .args([kind, "upgrade", "--force"])
            .arg(project.path(file))
            .output();
        assert!(upgrade.unwrap().status.success());
    }
    let script = r#"
        let d = schematic("board.kicad_pro").draft();
        d.variant("Small");
        d.set("R1", #{ variant: "Small", value: "22k" });
        d.set("R2", #{ variant: "Small", dnp: true });
        d.apply();
    "#;
    std::fs::write(project.path("own.rhai"), script).unwrap();
    project.pcbcraft(&["script", "run", "own.rhai"]);
    project.pcbcraft(&["kicad", "update-pcb", "board.kicad_pro", "--apply"]);
    project.panel(&["board.kicad_pro", "other.kicad_pro"]);

    let made = "panel/board-other-panel.kicad_pro";
    let run = project.run(&["export", "bom", made, "--variant", "Small", "-o", "-"]);
    let [bom, said] = [run.stdout, run.stderr].map(|text| String::from_utf8(text).unwrap());
    let value = |part: &str| {
        let row = rows(&bom).into_iter();
        let mut row = row.filter(|row| row[0].split(',').any(|own| own == part));
        row.next().map(|row| row[1].clone())
    };
    assert_eq!(value("R1_B1").as_deref(), Some("22k"));
    assert_eq!(value("R1_B2").as_deref(), Some("10k"));
    assert_eq!(value("R2_B1"), None);
    assert!(value("R2_B2").is_some());
    assert!(said.contains("other has no variant Small"), "{said}");
    // The two lists agree about what is not fitted.
    assert!(run.status.success(), "{said}");

    // So do the files that are not made from the schematics.
    for kind in ["pos", "gerbers"] {
        let run = project.run(&["export", kind, made, "--variant", "Small", "-o", "out"]);
        let said = String::from_utf8(run.stderr).unwrap();
        assert!(
            said.contains("other has no variant Small"),
            "{kind}: {said}"
        );
    }

    let wrong = project.run(&["export", "bom", made, "--variant", "small"]);
    let wrong = String::from_utf8(wrong.stderr).unwrap();
    assert!(wrong.contains("did you mean 'Small'"), "{wrong}");
}

#[test]
#[ignore = "needs kicad-cli"]
fn a_panel_of_the_project_is_made_by_its_name() {
    let project = Project::of("named", Path::new(FIXTURE));
    let panels = "panels:\n  order:\n    input: board.kicad_pro\n    rows: 2\n    columns: 2\n    tab_sides: left-right\n";
    std::fs::write(project.path("pcbcraft.yaml"), panels).unwrap();
    // A flag goes before what the file says.
    let answer = project.panel(&["order", "--columns", "1"]);
    assert_eq!(answer["copies"].as_array().unwrap().len(), 2, "{answer}");
    let sides = answer["tabs"]["onEachBoard"].as_object().unwrap().keys();
    assert_eq!(sides.collect::<Vec<_>>(), ["left", "right"]);
    assert!(project.path("panel/order-panel.kicad_pcb").is_file());

    for (args, expected) in [
        (&["ordr"][..], "did you mean 'order'"),
        (&[], "which panel of pcbcraft.yaml to make: order"),
    ] {
        let run = project.run(&[&["panel", "make"], args].concat());
        let error = String::from_utf8(run.stderr).unwrap();
        assert!(!run.status.success() && error.contains(expected), "{error}");
    }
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
    let spots = spots(&answer, [0.0, 0.0], [0.0, 0.0]);
    for (layer, own) in &own {
        assert_eq!(own.missing_in(&panel[layer], &spots), 0, "{layer}");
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
