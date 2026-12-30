//! Changes of files without KiCad. What KiCad makes of them is in `kicad_tests`.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use pcbcraft_application::ports::{SchematicFiles, SchematicTrial, SheetStore, SymbolLibrary};
use pcbcraft_domain::schematic::{
    units, Label, LabelKind, LabelShape, Note, NoteKind, PinMatch, Placed, Plan, Spot, Stamp,
    Style, Turn, Use, Way, Wire,
};
use pcbcraft_domain::variant::Variation;

use super::trial::Copy;
use super::*;
use crate::schematic::read;
use crate::scratch::ScratchDir;
use crate::{KiCad, KiCadCli};

/// A resistor with pins that are this long, as a library has it.
fn resistor(name: &str, length: f64) -> String {
    format!(
        r#"(symbol "{name}" (pin_numbers (hide yes)) (in_bom yes) (on_board yes)
            (property "Reference" "R" (at 0 2 0) (effects (font (size 1.27 1.27))))
            (property "Value" "R" (at 0 -2 0) (effects (font (size 1.27 1.27))))
            (symbol "R_0_1" (rectangle (start -2.54 1) (end 2.54 -1)
                (stroke (width 0) (type default)) (fill (type none))))
            (symbol "R_1_1"
                (pin passive line (at -3.81 0 0) (length {length}) (name "~") (number "1"))
                (pin passive line (at 3.81 0 180) (length {length}) (name "~") (number "2"))))"#
    )
}

/// R1 at a place, with a colour that pcbcraft does not know.
const PART: &str = r#"(symbol (lib_id "own:R") (at 50.8 50.8 0) (unit 1) (body_style 1)
    (exclude_from_sim no) (in_bom yes) (on_board yes) (in_pos_files yes) (dnp no) (uuid "part")
    (property "Reference" "R1" (at 50.8 45.72 0) (show_name no) (do_not_autoplace no)
        (effects (font (size 1.27 1.27) (color 1 2 3 1))))
    (property "Value" "10k" (at 50.8 55.88 0) (show_name no) (do_not_autoplace no)
        (effects (font (size 1.27 1.27))))
    (pin "1" (uuid "pin-1")) (pin "2" (uuid "pin-2"))
    (instances (project "demo" (path "/main" (reference "R1") (unit 1)))))"#;

const WIRE: &str = r#"(wire (pts (xy 54.61 50.8) (xy 63.5 50.8))
    (stroke (width 0) (type default)) (uuid "line"))"#;

/// The box of the sheet in a file.
fn sub_sheet(file: &str) -> String {
    format!(
        r#"(sheet (at 101.6 50.8) (size 25.4 12.7) (exclude_from_sim no) (in_bom yes)
            (on_board yes) (dnp no) (stroke (width 0) (type solid)) (fill (color 0 0 0 0))
            (uuid "box")
            (property "Sheetname" "Sub" (at 101.6 50.0884 0) (show_name no) (do_not_autoplace no)
                (effects (font (size 1.27 1.27)) (justify left bottom)))
            (property "Sheetfile" "{file}" (at 101.6 64.0846 0) (show_name no)
                (do_not_autoplace no) (effects (font (size 1.27 1.27)) (justify left top)))
            (instances (project "demo" (path "/main" (page "2")))))"#
    )
}

fn sheet(id: &str, symbols: &str, content: &str) -> String {
    let text = format!(
        r#"(kicad_sch (version 20260306) (generator "eeschema") (generator_version "10.0")
            (uuid "{id}") (paper "A4") (lib_symbols {symbols}) {content} (embedded_fonts no))"#
    );
    laid_out(&text, 0) + "\n"
}

/// A project with these files, and a library `own` with a resistor.
fn project(files: &[(&str, String)]) -> (ScratchDir, PathBuf) {
    let folder = ScratchDir::new("schematic-files");
    let home = folder.join("project");
    fs::create_dir(&home).unwrap();
    for (file, text) in files {
        let path = home.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let table = r#"(sym_lib_table (lib (name "own")(type "KiCad")(uri "${KIPRJMOD}/own.kicad_sym")(options "")(descr "")))"#;
    fs::write(home.join("sym-lib-table"), table).unwrap();
    let library = format!(
        "(kicad_symbol_lib (version 20251024) {})",
        resistor("R", 1.27)
    );
    fs::write(home.join("own.kicad_sym"), library).unwrap();
    fs::write(home.join("demo.kicad_pro"), "{}").unwrap();
    let main = home.join("demo.kicad_sch");
    (folder, main)
}

/// The main sheet with R1, a line, and things that pcbcraft does not know.
fn main_sheet(own_length: f64) -> String {
    let content = format!(
        r#"(text "Supply" (exclude_from_sim no) (at 40 40 0) (effects (font (size 1.27 1.27)))
            (uuid "words"))
        {WIRE}
        (image (at 20 20) (uuid "picture") (data "iVBORw0KGgo="))
        {PART}
        (group "" (uuid "group") (members "line" "picture"))
        (from_the_future (uuid "future") (deep (er "(" 1 2)))
        (sheet_instances (path "/" (page "1")))"#
    );
    sheet("main", &resistor("own:R", own_length), &content)
}

/// The change of a file that is made with a change of what is on the sheets.
fn changed(main: &Path, change: impl FnOnce(&mut Schematic)) -> BTreeMap<String, String> {
    let old = read(main).unwrap();
    let mut new = old.clone();
    change(&mut new);
    let sheets = write(main, &old, &new).unwrap();
    let copy = Copy::of(main, &new, sheets, &KiCadCli::from_env()).unwrap();
    same(&new, &read(&copy.main).unwrap()).unwrap();
    let sheets = copy.sheets().iter().cloned();
    let written = sheets.filter_map(|sheet| Some((sheet.file, sheet.after?)));
    written.collect()
}

/// The lines that one text has and the other has not, without those that only
/// close a form.
fn only_in<'a>(one: &'a str, other: &str) -> Vec<&'a str> {
    let mut others: Vec<&str> = other.lines().collect();
    let lines = one.lines().filter(|line| {
        let same = others.iter().position(|other| other == line);
        same.map(|place| others.remove(place)).is_none()
    });
    lines.map(str::trim).filter(|line| *line != ")").collect()
}

#[test]
fn everything_else_stays_as_it_is() {
    let before = main_sheet(1.27);
    let (_folder, main) = project(&[("demo.kicad_sch", before.clone())]);
    assert!(changed(&main, |_| {}).is_empty());

    let written = changed(&main, |new| {
        let own = &mut new.sheets[0];
        own.symbols[0].set("Value", "4k7 \"1 %\"");
        own.symbols[0].dnp = true;
        own.wires.clear();
        own.groups[0].members.retain(|id| id != "line");
    });
    let after = &written["demo.kicad_sch"];
    let gone = only_in(&before, after);
    let expected = [
        "(wire",
        "(pts",
        "(xy 54.61 50.8) (xy 63.5 50.8)",
        "(stroke",
        "(width 0)",
        "(type default)",
        "(uuid \"line\")",
        "(dnp no)",
        "(property \"Value\" \"10k\"",
        "(members \"line\" \"picture\")",
    ];
    assert_eq!(gone, expected);
    let new = [
        "(dnp yes)",
        r#"(property "Value" "4k7 \"1 %\"""#,
        "(members \"picture\")",
    ];
    assert_eq!(only_in(after, &before), new);

    // The opposite change gives the file from before.
    let old = read(&main).unwrap();
    fs::write(&main, after).unwrap();
    let written = changed(&main, |new| *new = old);
    assert_eq!(written["demo.kicad_sch"], before);
}

#[test]
fn a_moved_part_keeps_what_is_not_understood() {
    let (_folder, main) = project(&[("demo.kicad_sch", main_sheet(1.27))]);
    let written = changed(&main, |new| {
        let own = &mut new.sheets[0].symbols[0];
        *own = own.turned(Spot::from_mm(76.2, 76.2), Turn::new(90.0, None));
    });
    let text = &written["demo.kicad_sch"];
    assert!(text.contains("(at 76.2 76.2 90)"), "{text}");
    assert!(text.contains("(color 1 2 3 1)"), "{text}");
    assert!(text.contains("(uuid \"pin-1\")"), "{text}");
}

#[test]
fn a_text_with_other_words_keeps_its_font_and_its_colour() {
    let content = r#"(text "Sense 8.3 V" (exclude_from_sim yes) (at 80 40 0)
            (effects (font (face "Serif") (size 2 2) (bold yes) (color 1 2 3 1)) (justify left))
            (uuid "words"))"#;
    let before = sheet("main", &resistor("own:R", 1.27), content);
    let (_folder, main) = project(&[("demo.kicad_sch", before)]);
    let written = changed(&main, |new| {
        let note = &mut new.sheets[0].notes[0];
        let NoteKind::Text { style, .. } = &note.kind else {
            panic!("{note:?}");
        };
        let style = Style {
            size: units(2.5),
            ..*style
        };
        let at = Spot::from_mm(80.01, 50.8);
        *note = Note::text(note.id.clone(), "Sense \"7.9 V\"", at, style);
    });
    let text = &written["demo.kicad_sch"];
    for own in [
        r#"(text "Sense \"7.9 V\""#,
        "(exclude_from_sim yes)",
        "(at 80.01 50.8 0)",
        r#"(face "Serif")"#,
        "(size 2.5 2.5)",
        "(bold yes)",
        "(color 1 2 3 1)",
        "(justify left)",
    ] {
        assert!(text.contains(own), "no {own} in {text}");
    }
}

#[test]
fn what_moves_looks_as_before() {
    // Things with a look of their own, and some that pcbcraft does not draw.
    let look = "(stroke (width 0.5) (type dash_dot) (color 1 2 3 1))";
    let font = r#"(effects (font (face "Serif") (size 2 2) (italic yes)) (justify left))"#;
    let content = format!(
        r#"(rectangle (start 30 30) (end 200 90) {look} (fill (type none)) (uuid "frame"))
        (circle (center 40 40) (radius 5) {look} (fill (type none)) (uuid "circle"))
        (arc (start 50 40) (mid 52.5 42.5) (end 55 40) {look} (fill (type none)) (uuid "arc"))
        (polyline (pts (xy 60 40) (xy 65 45) (xy 70 40)) {look} (uuid "zigzag"))
        (text "Supply" (exclude_from_sim no) (at 80 40 0) {font} (uuid "words"))
        (text_box "In a box" (exclude_from_sim no) (at 90 40 0) (size 20 10)
            (margins 1 1 1 1) {look} (fill (type none)) {font} (uuid "words-in-a-box"))
        (junction (at 60.96 50.8) (diameter 1.5) (color 1 2 3 1) (uuid "dot"))
        (no_connect (at 76.2 50.8) (uuid "open"))
        (bus_entry (at 60.96 60.96) (size 2.54 2.54) {look} (uuid "entry"))
        (bus (pts (xy 63.5 63.5) (xy 76.2 63.5)) {look} (uuid "bus"))
        (wire (pts (xy 54.61 50.8) (xy 63.5 50.8)) {look} (uuid "line"))
        (image (at 120 40) (scale 0.5) (uuid "picture") (data "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAAAAADhZOFXAAAADklEQVR4nGP4DwUMlDEA98A/wbI0QbsAAAAASUVORK5CYII="))
        (label "OUT" (at 63.5 50.8 0) {font} (uuid "label"))
        (global_label "VBUS" (shape input) (at 54.61 76.2 180) {font} (uuid "global")
            (property "Intersheetrefs" "${{INTERSHEET_REFS}}" (at 45 76.2 0) (hide yes) {font}))
        (netclass_flag "" (length 2.54) (shape round) (at 58.42 50.8 0) {font} (uuid "rule")
            (property "Netclass" "Power" (at 59 48 0) {font}))
        {PART}
        {}"#,
        sub_sheet("sub.kicad_sch").replace(
            "(instances",
            &format!("(pin \"EN\" input (at 101.6 55.88 180) (uuid \"port\") {font}) (instances"),
        ),
    );
    let before = sheet("main", &resistor("own:R", 1.27), &content);
    let (_folder, main) = project(&[
        ("demo.kicad_sch", before.clone()),
        ("sub.kicad_sch", sheet("sub", "", "")),
    ]);
    let written = changed(&main, |new| {
        fn shift<T: Placed>(things: &mut [T]) {
            let by = Spot::from_mm(12.7, 25.4);
            things.iter_mut().for_each(|thing| thing.shift(by));
        }
        let own = &mut new.sheets[0];
        assert_eq!(
            (own.notes.len(), own.wires.len(), own.labels.len()),
            (7, 3, 3)
        );
        shift(&mut own.symbols);
        shift(&mut own.wires);
        shift(&mut own.junctions);
        shift(&mut own.no_connects);
        shift(&mut own.labels);
        shift(&mut own.boxes);
        shift(&mut own.notes);
    });
    let after = &written["demo.kicad_sch"];
    let gone = only_in(&before, after);
    let new = only_in(after, &before);
    let is_place = |line: &&str| {
        let places = ["(at ", "(xy ", "(start ", "(mid ", "(end ", "(center "];
        places.iter().any(|place| line.contains(place))
    };
    assert_eq!(gone.len(), new.len());
    assert!(gone.iter().chain(&new).all(is_place), "{gone:#?} {new:#?}");
    assert!(new.contains(&"(mid 65.2 67.9)"), "{new:#?}");
    assert!(after.contains("(at 114.3 81.28 180)"), "the pin of the box");

    // The opposite change gives the file from before.
    let old = read(&main).unwrap();
    fs::write(&main, after).unwrap();
    let written = changed(&main, |new| *new = old);
    assert!(written["demo.kicad_sch"] == before);

    // A frame that grows keeps its line.
    fs::write(&main, &before).unwrap();
    let written = changed(&main, |new| {
        let mut notes = new.sheets[0].notes.iter_mut();
        let frame = notes.find(|note| note.id == "frame").unwrap();
        frame.area.max.x += 25_400;
    });
    let after = &written["demo.kicad_sch"];
    assert_eq!(only_in(after, &before), ["(end 202.54 90)"]);
}

#[test]
fn a_title_and_a_description_are_written() {
    let content = laid_out(&sub_sheet("sub.kicad_sch"), 1);
    let plain = sheet("main", "", &content);
    let titled = |block: &str| {
        let paper = "(paper \"A4\")";
        let block = laid_out(&format!("(title_block {block})"), 1);
        plain.replace(paper, &format!("{paper}\n\t{block}"))
    };
    let own = "(title \"Logger \\\"2\\\"\")";
    let date = "(date \"2026-12-22\")";
    for (before, after) in [
        (plain.clone(), titled(own)),
        (titled(date), titled(&format!("{own} {date}"))),
        (
            titled(&format!("(title \"Old\") {date}")),
            titled(&format!("{own} {date}")),
        ),
    ] {
        let (_folder, main) = project(&[
            ("demo.kicad_sch", before),
            ("sub.kicad_sch", sheet("sub", "", "")),
        ]);
        let written = changed(&main, |new| new.sheets[0].title = "Logger \"2\"".into());
        assert_eq!(written["demo.kicad_sch"], after);
        let written = changed(&main, |new| {
            new.sheets[0].title = "Logger \"2\"".into();
            new.sheets[0].paper = Spot::from_mm(420.0, 297.0);
            new.sheets[0].boxes[0].describe("Reads the sensor");
        });
        let text = &written["demo.kicad_sch"];
        assert!(text.contains(&after[after.find("(title_block").unwrap()..][..60]));
        assert!(text.contains("(paper \"A3\")"), "{text}");
        let place = "(property \"Description\" \"Reads the sensor\"\n\t\t\t(at 101.6 66.1293 0)";
        assert!(text.contains(place), "{text}");
    }
}

#[test]
fn a_part_takes_its_text_to_another_sheet() {
    let content = main_sheet(1.27);
    let place = content.rfind("\t(from_the_future").unwrap();
    let (head, tail) = content.split_at(place);
    let below = laid_out(&sub_sheet("sub.kicad_sch"), 1);
    let content = format!("{head}\t{below}\n{tail}");
    let (_folder, main) = project(&[
        ("demo.kicad_sch", content),
        ("sub.kicad_sch", sheet("sub", "", "")),
    ]);
    let written = changed(&main, |new| {
        let mut own = new.sheets[0].symbols.remove(0);
        own.uses = vec![Use::new("/main/box", "R1", 1)];
        new.sheets[1].symbols.push(own);
    });
    let (above, below) = (&written["demo.kicad_sch"], &written["sub.kicad_sch"]);
    assert!(above.contains("(lib_symbols)"), "nothing uses it: {above}");
    assert!(below.contains("(symbol \"own:R\""), "{below}");
    assert!(below.contains("(color 1 2 3 1)"), "{below}");
    assert!(below.contains("(path \"/main/box\""), "{below}");
}

#[test]
fn a_symbol_unlike_the_one_of_the_sheet_gets_a_name_of_its_own() {
    // The library has shorter pins than the copy on the sheet.
    let (_folder, main) = project(&[("demo.kicad_sch", main_sheet(1.0))]);
    let lib = Libraries::of(main.parent().unwrap(), Table::Symbols).unwrap();
    let lib = lib_symbol(
        &parse_sexp(&lib.definition("own:R").unwrap()).unwrap(),
        "own:R",
    );
    let lib = Arc::new(lib);
    let place = |id: &str, x: f64| {
        let at = Spot::from_mm(x, 101.6);
        let mut own = Symbol::new(id.to_string(), lib.clone(), at, Turn::default(), 1);
        own.set("Reference", id);
        own.uses = vec![Use::new("/main", id, 1)];
        own
    };
    let written = changed(&main, |new| {
        let symbols = &mut new.sheets[0].symbols;
        symbols.extend([place("R2", 50.8), place("R3", 76.2)]);
    });
    let text = &written["demo.kicad_sch"];
    // One copy for both.
    assert_eq!(text.matches("(lib_name \"R_1\")").count(), 2, "{text}");
    assert_eq!(text.matches("\t\t(symbol \"R_1\"").count(), 1, "{text}");
    assert!(text.contains("\t\t\t(symbol \"R_1_1_1\""), "{text}");

    // It leaves with the last part that uses it.
    let old = read(&main).unwrap();
    let before = fs::read_to_string(&main).unwrap();
    fs::write(&main, text).unwrap();
    let written = changed(&main, |new| *new = old);
    assert!(written["demo.kicad_sch"] == before);
}

#[test]
fn only_sheets_of_kicad_10_and_11_are_written() {
    let own = main_sheet(1.27);
    for (format, words) in [
        ("20250114", "older KiCad"),
        ("20260512", "older KiCad"),
        ("20270101", "newer KiCad"),
    ] {
        let text = own.replace("20260306", format);
        let (_folder, main) = project(&[("demo.kicad_sch", text)]);
        let old = read(&main).unwrap();
        let mut new = old.clone();
        new.sheets[0].wires.clear();
        let error = format!("{:#}", write(&main, &old, &new).unwrap_err());
        assert!(error.contains(words), "{error}");
    }
    // A new sheet has the format of the others.
    for format in ["20260306", "20261130"] {
        let text = own.replace("20260306", format);
        let (_folder, main) = project(&[("demo.kicad_sch", text)]);
        let mut plan = Plan::new(read(&main).unwrap());
        let title = "Power supply";
        plan.add_sheet(0, "Power", "power.kicad_sch", title, None)
            .unwrap();
        let mut ids = 0..;
        let new = || format!("new-{}", ids.next().unwrap());
        let (new, _) = plan.draw().schematic.with_ids(plan.original(), new);
        let written = changed(&main, |schematic| *schematic = new);
        assert_eq!(written.len(), 2);
        for text in written.values() {
            let head = format!("(kicad_sch\n\t(version {format})\n");
            assert!(text.starts_with(&head), "{text}");
        }
    }
}

#[cfg(unix)]
#[test]
fn sheets_of_kicad_11_need_its_program() {
    let text = main_sheet(1.27).replace("20260306", "20261130");
    let (folder, main) = project(&[("demo.kicad_sch", text)]);
    let bin = folder.join("kicad-cli");
    let can_change = |version: &str| {
        crate::scratch::write_program(&bin, &format!("#!/bin/sh\necho {version}\n"));
        let kicad = KiCad {
            cli: KiCadCli::at(bin.clone()),
        };
        kicad.can_change(&main, &read(&main).unwrap())
    };
    can_change("11.0.0-rc1").unwrap();
    let error = can_change("10.0.8").unwrap_err().to_string();
    assert!(
        error.contains("is that of KiCad 10.0. Set KICAD_CLI"),
        "{error}"
    );
}

#[test]
fn a_draft_of_an_old_state_is_refused() {
    let (_folder, main) = project(&[("demo.kicad_sch", main_sheet(1.27))]);
    let kicad = KiCad::from_env();
    let old = kicad.read(&main).unwrap();
    let text = fs::read_to_string(&main).unwrap();
    fs::write(&main, text.replace("\"10k\"", "\"220k\"")).unwrap();
    let error = kicad.trial(&main, &old, &old).err().unwrap();
    assert!(error.to_string().contains("was saved since"), "{error}");
}

#[test]
fn a_difference_between_the_draft_and_the_files_is_found() {
    let (_folder, main) = project(&[("demo.kicad_sch", main_sheet(1.27))]);
    let own = read(&main).unwrap();
    let error = |change: fn(&mut Sheet)| {
        let mut other = own.clone();
        change(&mut other.sheets[0]);
        format!("{:#}", same(&own, &other).unwrap_err())
    };
    assert!(error(|sheet| sheet.wires.clear()).contains("line is not there"));
    let moved = error(|sheet| sheet.symbols[0].at.x += 1);
    assert!(moved.contains("part is different"), "{moved}");
    let more = error(|sheet| {
        let mut own = sheet.wires[0].clone();
        own.id = "more".to_string();
        sheet.wires.push(own);
    });
    assert!(more.contains("more is there"), "{more}");
    // The order does not count.
    let mut other = own.clone();
    other.sheets[0].groups[0].members.reverse();
    same(&own, &other).unwrap();
}

#[test]
fn a_copy_of_the_project_has_all_that_kicad_reads() {
    let content = format!(
        "{} (sheet_instances (path \"/\" (page \"1\")))",
        sub_sheet("../shared/sub.kicad_sch")
    );
    let (folder, main) = project(&[
        ("demo.kicad_sch", sheet("main", "", &content)),
        ("../shared/sub.kicad_sch", sheet("sub", "", "")),
    ]);
    let old = read(&main).unwrap();
    let mut new = old.clone();
    let line = Wire {
        id: "line".to_string(),
        ends: [Spot::from_mm(50.8, 50.8), Spot::from_mm(63.5, 50.8)],
        kind: pcbcraft_domain::schematic::WireKind::Wire,
    };
    let label = Label {
        id: "name".to_string(),
        kind: LabelKind::Local,
        text: "A".to_string(),
        at: line.ends[0],
        way: Way::Right,
        shape: LabelShape::Passive,
        size: 12_700,
    };
    new.sheets[1].wires.push(line);
    new.sheets[1].labels.push(label);
    let sheets = write(&main, &old, &new).unwrap();
    let is_changed: Vec<_> = sheets
        .iter()
        .map(|own| (own.file.as_str(), own.after.is_some()))
        .collect();
    assert_eq!(
        is_changed,
        [("demo.kicad_sch", false), ("../shared/sub.kicad_sch", true)]
    );
    let copy = Copy::of(&main, &new, sheets, &KiCadCli::from_env()).unwrap();
    same(&new, &read(&copy.main).unwrap()).unwrap();
    let home = copy.main.parent().unwrap();
    assert!(home.join("demo.kicad_pro").is_file());
    // Libraries are found at their old place.
    let table = fs::read_to_string(home.join("sym-lib-table")).unwrap();
    let place = fs::canonicalize(folder.join("project")).unwrap();
    assert!(
        table.contains(&format!("{}/own", place.display())),
        "{table}"
    );
    // The files of the project are as they were.
    assert!(read(&main).unwrap() == old);

    // A person can open the copy after this call.
    let kicad = KiCad::from_env();
    assert_eq!(kicad.kept(&main), None);
    let kept = copy.keep().unwrap();
    drop(copy);
    assert_eq!(kicad.kept(&main).as_ref(), Some(&kept));
    assert!(kept.starts_with(folder.join("project/.pcbcraft/kicad/demo-schematic")));
    same(&new, &read(&kept).unwrap()).unwrap();
    kicad.drop_kept(&main).unwrap();
    kicad.drop_kept(&main).unwrap();
    assert_eq!(kicad.kept(&main), None);
}

#[test]
fn a_copy_that_somebody_may_need_is_not_replaced() {
    let (_folder, main) = project(&[("demo.kicad_sch", main_sheet(1.27))]);
    let old = read(&main).unwrap();
    let sheets = write(&main, &old, &old).unwrap();
    let copy = Copy::of(&main, &old, sheets, &KiCadCli::from_env()).unwrap();
    copy.keep().unwrap();
    let error = copy.keep().unwrap_err();
    assert!(error.to_string().contains("is still there"), "{error}");
    assert!(KiCad::from_env().kept(&main).is_some());
}

/// The library `own` with these symbols.
fn library(main: &Path, symbols: &[String]) {
    let text = format!(
        "(kicad_symbol_lib (version 20251024) {})",
        symbols.join(" ")
    );
    fs::write(main.with_file_name("own.kicad_sym"), text).unwrap();
}

/// R1 with another symbol, or with what is new in its own.
fn exchanged(main: &Path, id: &str) -> impl FnOnce(&mut Schematic) {
    let lib = KiCad::from_env().symbol(main.parent().unwrap(), id);
    let lib = Arc::new(lib.unwrap());
    move |new| {
        let mut plan = Plan::new(new.clone());
        let answer = plan.exchange("R1", &lib, PinMatch::Number, false);
        answer.unwrap().unwrap();
        *new = plan.draw().schematic;
    }
}

#[test]
fn a_part_gets_what_is_new_in_its_symbol() {
    let (_folder, main) = project(&[("demo.kicad_sch", main_sheet(1.27))]);
    library(&main, &[resistor("R", 1.27)]);
    let same = changed(&main, exchanged(&main, "own:R"));
    assert!(same.is_empty(), "nothing is new");

    library(&main, &[resistor("R", 0.635)]);
    let written = changed(&main, exchanged(&main, "own:R"));
    let after = &written["demo.kicad_sch"];
    let before = main_sheet(1.27);
    assert_eq!(only_in(&before, after), ["(length 1.27)"; 2]);
    assert_eq!(only_in(after, &before), ["(length 0.635)"; 2]);

    // Only the drawing is new.
    let filled = resistor("R", 1.27).replace("(type none)", "(type background)");
    library(&main, &[filled]);
    let written = changed(&main, exchanged(&main, "own:R"));
    let filled = &written["demo.kicad_sch"];
    assert_eq!(only_in(filled, &before), ["(type background)"]);
    library(&main, &[resistor("R", 0.635)]);

    // Another part still needs the symbol as it was.
    let second = PART.replace("\"part\"", "\"other\"").replace("R1", "R2");
    let second = second
        .replace(" 50.8 0)", " 76.2 0)")
        .replace("pin-", "pad-");
    let place = before.rfind("\t(group").unwrap();
    let (head, tail) = before.split_at(place);
    fs::write(&main, format!("{head}\t{}\n{tail}", laid_out(&second, 1))).unwrap();
    let written = changed(&main, exchanged(&main, "own:R"));
    let after = &written["demo.kicad_sch"];
    assert!(after.contains("(symbol \"R_1\""), "{after}");
    assert_eq!(after.matches("(lib_name \"R_1\")").count(), 1);
}

/// What the project lists stays when no part differs in it. A sheet box names one as
/// well as a symbol does.
#[test]
fn a_sheet_can_be_there_in_one_variant_only() {
    let folder = ScratchDir::new("variant-of-a-sheet");
    let below = r#"(kicad_sch (version 20260306) (uuid "below") (lib_symbols)
      (symbol (lib_id "Device:R") (at 10 10 0) (unit 1) (in_bom yes) (on_board yes) (dnp no) (uuid "r")
        (property "Reference" "R1" (at 10 9 0)) (property "Value" "10k" (at 10 11 0))
        (instances (project "a" (path "/main/box" (reference "R1") (unit 1))))))"#;
    let main = r#"(kicad_sch (version 20260306) (uuid "main") (lib_symbols)
      (sheet (at 10 10) (size 10 10) (in_bom no) (on_board yes) (dnp yes) (uuid "box")
        (property "Sheetname" "Radio" (at 10 9 0)) (property "Sheetfile" "b.kicad_sch" (at 10 21 0))
        (instances (project "a" (path "/main" (page "2") (variant (name "Full") (dnp no)))))))"#;
    let project = r#"{"schematic": {"variants": [{"name": "Lite", "description": "no radio"}]}}"#;
    for (file, text) in [
        ("a.kicad_sch", main),
        ("b.kicad_sch", below),
        ("a.kicad_pro", project),
    ] {
        std::fs::write(folder.join(file), text).unwrap();
    }
    let own = crate::schematic::read(&folder.join("a.kicad_sch")).unwrap();
    let names: Vec<&str> = own.variants.iter().map(|own| own.name.as_str()).collect();
    assert_eq!(names, ["Lite", "Full"]);
    assert_eq!(own.unlisted_variants, ["Full".to_string()].into());
    let part = &own.fitted_parts()["R1"];
    assert!(part.usual.dnp && !part.usual.in_bom);
    assert_eq!(part.variants.len(), 1);
    assert_eq!(part.variants["Full"].in_words(), "dnp: no");
}

#[test]
fn variants_of_a_part_are_written_for_this_project_only() {
    let full = r#"(variant (name "Full") (in_bom no) (exclude_from_sim yes))"#;
    let other =
        r#"(project "other" (path "/x" (reference "R9") (unit 1) (variant (name "Lite"))))"#;
    let before = main_sheet(1.27);
    let sheet = before.replace(
        "(reference \"R1\")\n\t\t\t\t\t(unit 1)",
        &format!("(reference \"R1\")\n\t\t\t\t\t(unit 1) {full}"),
    );
    let sheet = sheet.replace(
        "(instances\n\t\t\t(project \"demo\"",
        &format!("(instances {other} (project \"demo\""),
    );
    assert!(sheet.contains(full) && sheet.contains(other), "{sheet}");
    let (_folder, main) = project(&[("demo.kicad_sch", sheet.clone())]);
    let old = read(&main).unwrap();
    let names: Vec<&str> = old.variants.iter().map(|own| own.name.as_str()).collect();
    assert_eq!(names, ["Full"]);
    let full = &old.sheets[0].symbols[0].uses[0].variants["Full"];
    assert_eq!(full.in_words(), "in BOM: no, in simulation: no");

    let written = changed(&main, |new| {
        let mut lite = Variation::new("Lite");
        lite.dnp = Some(true);
        lite.fields.insert("Value".into(), "2\"k".into());
        let used = &mut new.sheets[0].symbols[0].uses[0];
        used.variants.insert("Lite".into(), lite);
    });
    let after = &written["demo.kicad_sch"];
    let new = "(variant\n\t\t\t\t\t\t(name \"Lite\")\n\t\t\t\t\t\t(dnp yes)\n\t\t\t\t\t\t(field\n\
               \t\t\t\t\t\t\t(name \"Value\")\n\t\t\t\t\t\t\t(value \"2\\\"k\")\n\t\t\t\t\t\t)";
    assert!(after.contains(new), "{after}");
    assert_eq!(after.matches("(name \"Full\")").count(), 1, "{after}");
    assert_eq!(after.matches("(reference \"R9\")").count(), 1, "{after}");

    // Before the release of KiCad 10, the mark for the BOM was the wrong way round.
    let early = sheet.replace("20260306", "20260101");
    fs::write(&main, early).unwrap();
    let old = read(&main).unwrap();
    let full = &old.sheets[0].symbols[0].uses[0].variants["Full"];
    assert_eq!(full.in_words(), "in BOM: yes, in simulation: no");
}

#[test]
fn the_marks_of_a_part_are_written_and_stay_with_another_symbol() {
    // KiCad 9 has no mark for the position files.
    let sheet = main_sheet(1.27).replace("\t\t(in_pos_files yes)\n", "");
    let (_folder, main) = project(&[("demo.kicad_sch", sheet.clone())]);
    let written = changed(&main, |new| {
        let part = &mut new.sheets[0].symbols[0];
        (part.in_bom, part.in_pos) = (false, false);
    });
    let after = &written["demo.kicad_sch"];
    assert_eq!(only_in(&sheet, after), ["(in_bom yes)"]);
    let new = only_in(after, &sheet);
    assert_eq!(new.len(), 2, "{new:?}");
    assert!(["(in_bom no)", "(in_pos_files no)"]
        .iter()
        .all(|own| new.contains(own)));

    fs::write(&main, after).unwrap();
    library(&main, &[resistor("Trimmer", 1.27)]);
    let written = changed(&main, exchanged(&main, "own:Trimmer"));
    let after = &written["demo.kicad_sch"];
    assert!(after.contains("(lib_id \"own:Trimmer\")"), "{after}");
    assert!(after.contains("(in_pos_files no)"), "{after}");
    assert!(after.contains("(in_bom no)"), "{after}");
}

#[test]
fn a_part_gets_another_symbol() {
    // The text of a pin says what it is set to.
    let other = resistor("Trimmer", 1.27).replace(
        r#"(name "~") (number "2")"#,
        r#"(name "END") (number "3") (alternate "TAP" output line)"#,
    );
    let first = resistor("R", 1.27).replace(
        r#"(name "~") (number "1")"#,
        r#"(name "A") (number "1") (alternate "SENSE" input line)"#,
    );
    let other = other.replace(
        r#"(name "~") (number "1")"#,
        r#"(name "A") (number "1") (alternate "SENSE" input line)"#,
    );
    let text = main_sheet(1.27);
    let part = laid_out(PART, 1);
    let used = PART.replace("(uuid \"pin-1\")", "(uuid \"pin-1\") (alternate \"SENSE\")");
    let text = text.replace(&part, &laid_out(&used, 1));
    let sheet_copy = first.replacen("\"R\"", "\"own:R\"", 1);
    let start = text.find("(symbol \"own:R\"").unwrap();
    let end = start + Form::first(&text[start..]).unwrap().end;
    let text = format!(
        "{}{}{}",
        &text[..start],
        laid_out(&sheet_copy, 2),
        &text[end..]
    );
    let (_folder, main) = project(&[("demo.kicad_sch", text)]);
    library(&main, &[first, other]);
    let written = changed(&main, exchanged(&main, "own:Trimmer"));
    let after = &written["demo.kicad_sch"];
    assert!(after.contains("(lib_id \"own:Trimmer\")"), "{after}");
    assert!(!after.contains("\"own:R\""), "nothing uses it: {after}");
    assert!(after.contains("(uuid \"pin-1\")"), "{after}");
    assert!(after.contains("(alternate \"SENSE\")"), "{after}");
    assert!(!after.contains("\"pin-2\""), "{after}");
    assert!(after.contains("(pin \"3\"\n"), "{after}");
    // What pcbcraft does not know about the part stays.
    assert!(after.contains("(color 1 2 3 1)"), "{after}");
    assert!(after.contains("(uuid \"line\")") || after.matches("(wire").count() < 2);
}

#[test]
fn the_rest_of_the_title_block_is_written() {
    let (_folder, main) = project(&[("demo.kicad_sch", main_sheet(1.27))]);
    let stamp = Stamp {
        date: "2026-12-28".to_string(),
        revision: "B".to_string(),
        company: "Lab \"2\"".to_string(),
        comments: vec!["One".to_string(), String::new(), "Three".to_string()],
    };
    let written = changed(&main, |new| new.sheets[0].stamp = stamp.clone());
    let after = &written["demo.kicad_sch"];
    let new = [
        "(title_block",
        "(date \"2026-12-28\")",
        "(rev \"B\")",
        r#"(company "Lab \"2\"")"#,
        "(comment 1 \"One\")",
        "(comment 3 \"Three\")",
    ];
    assert_eq!(only_in(after, &main_sheet(1.27)), new);
    fs::write(&main, after).unwrap();
    assert_eq!(read(&main).unwrap().sheets[0].stamp, stamp);
    let written = changed(&main, |new| new.sheets[0].stamp = Stamp::default());
    assert_eq!(written["demo.kicad_sch"], main_sheet(1.27));
}

#[test]
fn the_pins_of_a_box_move_and_go() {
    let pin = |name: &str, y: &str| {
        format!(
            r#"(pin "{name}" input (at 101.6 {y} 180) (uuid "port-{name}")
                (effects (font (size 1.27 1.27)) (justify left)))"#
        )
    };
    let pins = format!("{} {} (instances", pin("EN", "53.34"), pin("PG", "55.88"));
    let content = laid_out(&sub_sheet("sub.kicad_sch").replace("(instances", &pins), 1);
    let before = sheet("main", "", &content);
    let (_folder, main) = project(&[
        ("demo.kicad_sch", before.clone()),
        ("sub.kicad_sch", sheet("sub", "", "")),
    ]);
    let written = changed(&main, |new| {
        let own = &mut new.sheets[0].boxes[0];
        own.pins.remove(0);
        own.pins[0].at.y += 2 * 12_700;
    });
    let after = &written["demo.kicad_sch"];
    assert!(!after.contains("port-EN"), "{after}");
    assert!(after.contains("(at 101.6 58.42 180)"), "{after}");
    assert_eq!(only_in(after, &before), ["(at 101.6 58.42 180)"]);
}

#[test]
fn a_rule_area_is_no_drawing() {
    let area = r#"(rule_area (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no)
        (polyline (pts (xy 60 60) (xy 90 60) (xy 90 90) (xy 60 60))
            (stroke (width 0) (type dash)) (fill (type none)) (uuid "area")))"#;
    let (_folder, main) = project(&[("demo.kicad_sch", sheet("main", "", area))]);
    let plan = Plan::new(read(&main).unwrap());
    assert_eq!(plan.schematic().sheets[0].notes[0].kind, NoteKind::RuleArea);
    assert_eq!(plan.decorations(0).count(), 0);
}
