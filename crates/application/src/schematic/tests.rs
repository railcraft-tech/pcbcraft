use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;

use anyhow::{bail, Context, Result};
use pcbcraft_domain::overlay::MarkShape;
use pcbcraft_domain::schematic::{
    Align, Area, Field, LibFootprint, LibPin, LibSymbol, Nets, Page, PinKind, Portion, Power,
    Schematic, Sheet, Spot, Stroke, Style, Way, GRID,
};
use pcbcraft_domain::validate::{Severity, Violation, ViolationItem};
use serde_json::{json, Value};

use super::{Basis, Draft, Libraries, Show, View};
use crate::ports::{
    ErcFinding, FootprintLibrary, SchematicFiles, SchematicTrial, SheetFile, SymbolEntry,
    SymbolLibrary, TrialNet,
};

pub(super) fn at(x: i64, y: i64) -> Spot {
    Spot::new(x, y).times(GRID)
}

/// A symbol with pins to the left and the right, two steps apart: `number`,
/// `name`, and `kind`. A unit follows after another colon.
fn part(id: &str, prefix: &str, left: &[&str], right: &[&str]) -> LibSymbol {
    let pin = |spec: &str, spot: Spot, out: Way| {
        let words: Vec<&str> = spec.split(':').collect();
        let word = |index: usize| words.get(index).copied().unwrap_or_default();
        LibPin {
            number: word(0).to_string(),
            name: word(1).to_string(),
            kind: PinKind::parse(word(2)).unwrap_or(PinKind::Passive),
            at: spot,
            out,
            length: 2 * GRID,
            hidden: false,
            portion: Portion {
                unit: word(3).parse().unwrap_or(0),
                style: 0,
            },
            name_size: Style::SIZE,
            number_size: Style::SIZE,
            others: Vec::new(),
            usual: None,
        }
    };
    let rows = |specs: &[&str], x: i64, out: Way| {
        let pins = specs.iter().enumerate();
        let pins = pins.map(|(row, spec)| pin(spec, at(x, 2 * row as i64), out));
        pins.collect::<Vec<_>>()
    };
    let mut pins = rows(left, -6, Way::Left);
    pins.extend(rows(right, 6, Way::Right));
    let height = 2 * left.len().max(right.len()) as i64;
    let field = |name: &str, value: &str, y: i64| Field {
        name: name.to_string(),
        value: value.to_string(),
        at: at(0, y),
        is_vertical: false,
        style: Style::aligned(Align::Centre, Align::Centre),
        hidden: false,
        shows_name: false,
    };
    let name = id.rsplit(':').next().unwrap_or_default();
    LibSymbol {
        id: id.to_string(),
        pins,
        strokes: vec![Stroke {
            area: Area::between(at(-4, -2), at(4, height)),
            portion: Portion::default(),
        }],
        fields: vec![
            field("Reference", prefix, -4),
            field("Value", name, height + 2),
        ],
        shows_numbers: true,
        ..LibSymbol::default()
    }
}

/// A symbol with its only pin at zero.
fn supply(id: &str, prefix: &str, kind: &str) -> LibSymbol {
    let mut lib = part(id, prefix, &[&format!("1::{kind}")], &[]);
    lib.power = (kind == "power_in").then_some(Power::Global);
    lib.pins[0].at = Spot::default();
    lib.pins[0].length = 0;
    lib.pins[0].out = Way::Up;
    lib.strokes[0].area = Area::between(at(-1, 0), at(1, 2));
    lib.fields[0].hidden = true;
    lib.fields[1].at = at(0, 3);
    lib.shows_numbers = false;
    lib
}

struct Shelf;

impl SymbolLibrary for Shelf {
    fn symbol(&self, _: &Path, id: &str) -> Result<LibSymbol> {
        Ok(match id {
            "Device:R" => part(id, "R", &["1"], &["2"]),
            "Lib:LDO" => {
                let left = ["1:VI:power_in", "2:EN:input"];
                part(id, "U", &left, &["3:VO:power_out", "4:GND:power_in"])
            }
            // The LDO with other pins.
            "Lib:LDO2" => {
                let left = ["1:VIN:power_in", "5:PG:open_collector"];
                part(id, "U", &left, &["3:VO:power_out", "4:GND:power_in"])
            }
            "Lib:MCU" => {
                let left = ["1:VDD:power_in", "2:VDD:power_in", "3:VSS:power_in"];
                part(id, "U", &left, &["4:TX:output", "5:RX:input", "6:PB6"])
            }
            "Lib:DUAL" => {
                let left = ["1:A:input:1", "2:B:input:2"];
                part(id, "U", &left, &["3:Y:output:1", "4:Z:output:2"])
            }
            "power:GND" | "power:VCC" | "power:+5V" => supply(id, "#PWR", "power_in"),
            "power:PWR_FLAG" => supply(id, "#FLG", "power_out"),
            _ => bail!("no symbol {id}"),
        })
    }

    fn search(&self, _: &Path, words: &str) -> Result<Vec<SymbolEntry>> {
        Ok(vec![SymbolEntry {
            id: "Device:R".to_string(),
            description: words.to_string(),
        }])
    }
}

impl FootprintLibrary for Shelf {
    fn footprint(&self, _: &Path, id: &str) -> Result<Option<LibFootprint>> {
        let pads = match id {
            "R:0603" => "1 2",
            "SOT:SOT-23" => "1 2 3",
            "SOT:SOT-223" => "1 2 3 4",
            _ if id.starts_with("Away:") => return Ok(None),
            _ => bail!("no footprint {id}"),
        };
        Ok(Some(LibFootprint {
            id: id.to_string(),
            description: "small".to_string(),
            pads: pads.split(' ').map(str::to_string).collect(),
        }))
    }

    fn find(&self, _: &Path, _: &str) -> Result<Vec<String>> {
        Ok(["SOT:SOT-23", "SOT:broken"].map(str::to_string).to_vec())
    }
}

pub(super) fn basis_of(schematic: Schematic) -> Rc<Basis> {
    let libraries = Libraries::new(Box::new(Shelf), Box::new(Shelf), PathBuf::from("/project"));
    Rc::new(Basis::new(schematic, Rc::new(libraries)))
}

/// A main sheet with nothing on it.
pub(super) fn empty() -> Rc<Basis> {
    basis_of(Schematic {
        sheets: vec![Sheet {
            id: "main".to_string(),
            file: "demo.kicad_sch".to_string(),
            paper: Spot::from_mm(297.0, 210.0),
            ..Sheet::default()
        }],
        pages: vec![Page {
            path: "/main".to_string(),
            name: "/".to_string(),
            number: "1".to_string(),
            sheet: 0,
            parent: None,
        }],
        ..Schematic::default()
    })
}

pub(super) fn draft() -> Draft {
    Draft::new(empty())
}

/// Adds a step as a script does.
pub(super) fn try_step(draft: &mut Draft, step: Value) -> Result<Value> {
    draft.add(serde_json::from_value(step)?)
}

/// Adds a step that has to work.
pub(super) fn step(draft: &mut Draft, step: Value) -> Value {
    let answer = try_step(draft, step.clone()).unwrap_or_else(|err| panic!("{step}: {err:#}"));
    assert_eq!(answer["ok"], true, "{step}: {answer}");
    answer
}

pub(super) fn refused(draft: &mut Draft, step: Value) -> String {
    let before = draft.items();
    let err = try_step(draft, step).unwrap_err();
    assert_eq!(draft.items(), before);
    format!("{err:#}")
}

/// A supply on a sheet of its own.
pub(crate) fn supply_sheet() -> Draft {
    let mut draft = draft();
    let steps = [
        json!({"kind": "sheet", "name": "Power supply"}),
        json!({"kind": "group", "name": "LDO", "title": "3.3 V supply"}),
        json!({"kind": "place", "ref": "U?", "symbol": "Lib:LDO", "value": "AMS1117", "at": [0, 0]}),
        json!({"kind": "place", "ref": "R?", "symbol": "Device:R", "value": "10k", "pin": "2", "from": "U1.EN", "by": [-6, 0]}),
        json!({"kind": "connect", "pins": ["R1.2", "U1.EN"]}),
        json!({"kind": "power", "name": "+5V", "pins": ["U1.VI", "R1.1"]}),
        json!({"kind": "power", "name": "VDD_3V3", "pins": ["U1.VO"]}),
        json!({"kind": "power", "name": "GND", "pins": ["U1.GND"]}),
        json!({"kind": "source", "pins": ["U1.VI", "U1.GND"]}),
    ];
    for own in steps {
        step(&mut draft, own);
    }
    draft
}

#[test]
fn a_supply_is_described_and_drawn() {
    let draft = supply_sheet();
    let summary = draft.summary();
    assert_eq!(summary["ok"], true, "{summary:#}");
    let sheets = summary["sheets"].as_array().unwrap();
    let names: Vec<&str> = sheets
        .iter()
        .map(|own| own["sheet"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["/", "/Power supply/"]);
    assert_eq!(sheets[1]["file"], "power-supply.kicad_sch");
    assert_eq!(sheets[1]["groups"][0]["parts"], json!(["R1", "U1"]));
    let report = draft.report();
    assert!(
        report.starts_with("9 steps, complete. Not checked by KiCad yet."),
        "{report}"
    );
    assert!(report.contains("LDO at ["), "{report}");
    assert_eq!(sheets[0]["boxes"][0]["sheet"], "/Power supply/");
    assert!(report.contains("box of /Power supply/ at ["), "{report}");

    let drawn = draft.as_basis();
    let net = drawn.net("VDD_3V3").unwrap();
    assert_eq!(
        (&net["isGlobal"], &net["pins"]),
        (&json!(true), &json!(["U1.3"]))
    );
    let enable = drawn.part("R1").unwrap();
    assert_eq!(enable["pins"][0]["net"], "+5V");
    assert_eq!(enable["value"], "10k");
}

#[test]
fn a_list_of_steps_makes_the_same_draft() {
    let draft = supply_sheet();
    let items = draft.items();
    assert_eq!(
        items[1],
        json!({"id": 2, "kind": "group", "name": "LDO", "title": "3.3 V supply", "sheet": "/Power supply/"})
    );
    assert_eq!(items[2]["ref"], "U1", "what was chosen is written out");
    assert_eq!(
        (&items[3]["group"], &items[3]["from"]),
        (&json!("LDO"), &json!("U1.EN"))
    );
    assert_eq!(items[6]["symbol"], "power:VCC");
    let again = Draft::of(empty(), &items).unwrap();
    assert_eq!(again.items(), items);
    assert!(again.drawn().drawing == draft.drawn().drawing);

    let refused = |changes: &[Value]| match Draft::of(empty(), changes) {
        Ok(_) => panic!("{changes:?}"),
        Err(err) => format!("{err:#}"),
    };
    let typo = json!({"kind": "group", "name": "a", "titel": "b"});
    assert!(refused(&[typo]).contains("step 1: unknown field `titel`"));
    let group = json!({"kind": "group", "name": "a", "id": 4});
    let mut twice = [group.clone(), group];
    assert!(refused(&twice).contains("two steps have the id 4"));
    twice[1]["id"] = json!(5);
    twice[1]["title"] = json!("b");
    let error = refused(&twice);
    assert!(
        error.contains("step 5, group a: the group a is there already, with the title 'a'"),
        "{error}"
    );
    let part = json!({"kind": "place", "ref": "R1", "symbol": "Device:R", "at": [20, 20]});
    let mut near = part.clone();
    (near["ref"], near["at"]) = (json!("R2"), json!([20, 25]));
    assert!(refused(&[part, near]).contains("step 2, place R2: too near to something"));
}

#[test]
fn a_part_that_is_too_near_is_not_placed() {
    let mut draft = draft();
    let first = step(
        &mut draft,
        json!({"kind": "place", "ref": "R1", "symbol": "Device:R", "at": [40, 40]}),
    );
    assert_eq!(
        first["area"],
        json!({"xMin": 34, "yMin": 38, "xMax": 46, "yMax": 42})
    );
    assert_eq!(
        first["pins"][1],
        json!({"pin": "2", "name": "", "at": [46, 40], "way": "right"})
    );
    let mut near = json!({"kind": "place", "ref": "R2", "symbol": "Device:R", "at": [40, 45]});
    let answer = try_step(&mut draft, near.clone()).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["added"]),
        (&json!(false), &json!(false))
    );
    assert_eq!(
        answer["violations"],
        json!([{"what": "R1", "gapMm": 1.27, "requiredMm": 2.54}])
    );
    assert_eq!(draft.len(), 1);
    // A script that did not look at the answer learns it later.
    let summary = draft.summary();
    assert_eq!(
        (&summary["ok"], &summary["refused"]),
        (
            &json!(false),
            &json!([{"ref": "R2", "step": "place", "near": "R1"}])
        )
    );
    let report = draft.report();
    let line = "R2 is not placed, it would be too near to R1. Choose another place";
    assert!(report.contains(line), "{report}");
    let missing = refused(
        &mut draft,
        json!({"kind": "connect", "pins": ["R1.1", "R2.1"]}),
    );
    assert!(
        missing.starts_with("R2 was not placed, because it would be too near to R1. no part 'R2'"),
        "{missing}"
    );
    near["force"] = json!(true);
    let answer = try_step(&mut draft, near).unwrap();
    assert_eq!(draft.summary()["refused"], json!([]));
    assert_eq!(
        (&answer["ok"], &answer["added"], &answer["id"]),
        (&json!(false), &json!(true), &json!(2))
    );
    let summary = draft.summary();
    assert_eq!(summary["violations"][0]["rule"], "near");
    assert!(draft.report().contains("near: "), "{}", draft.report());
    // The same on the list keeps its force.
    assert_eq!(Draft::of(empty(), &draft.items()).unwrap().len(), 2);
}

#[test]
fn places_are_whole_steps() {
    let mut draft = draft();
    let mm = json!({"kind": "place", "ref": "R1", "symbol": "Device:R", "at": [50.8, 25.4]});
    let error = refused(&mut draft, mm);
    assert!(error.contains("50.8 mm are about 40 steps"), "{error}");
    let mut part =
        json!({"kind": "place", "ref": "R1", "symbol": "Device:R", "at": [40, 20], "rotation": 45});
    assert!(refused(&mut draft, part.clone()).contains("90 degrees"));
    part["rotation"] = json!(90);
    let answer = step(&mut draft, part);
    assert_eq!(answer["pins"][0]["at"], json!([40, 26]));
    // It keeps what is not said.
    let moved = step(
        &mut draft,
        json!({"kind": "move", "ref": "R1", "at": [60, 20]}),
    );
    assert_eq!(moved["pins"][0]["at"], json!([60, 26]));
    let turned = step(
        &mut draft,
        json!({"kind": "move", "ref": "R1", "mirror": "x"}),
    );
    assert_eq!(turned["pins"][0]["at"], json!([60, 14]));
    let nothing = refused(&mut draft, json!({"kind": "move", "ref": "R1"}));
    assert!(nothing.contains("a move needs"), "{nothing}");
}

#[test]
fn a_place_can_be_counted_from_a_pin() {
    let mut draft = draft();
    step(&mut draft, json!({"kind": "group", "name": "a"}));
    step(
        &mut draft,
        json!({"kind": "place", "ref": "U1", "symbol": "Lib:MCU", "at": [0, 0]}),
    );
    step(&mut draft, json!({"kind": "group", "name": "b"}));
    // Without a group it goes to where the pin is.
    let near = json!({"kind": "place", "ref": "R1", "symbol": "Device:R", "pin": "1", "from": "U1.TX", "by": [8, 0]});
    let answer = step(&mut draft, near.clone());
    assert_eq!(
        (&answer["group"], &answer["pins"][0]["at"]),
        (&json!("a"), &json!([14, 0]))
    );
    let mut other = near.clone();
    (other["ref"], other["group"]) = (json!("R2"), json!("b"));
    let error = refused(&mut draft, other);
    assert!(
        error.contains("U1.TX is in the group a, and this part in the group b"),
        "{error}"
    );
    let mut two = near.clone();
    (two["ref"], two["from"]) = (json!("R2"), json!("U1.VDD"));
    let error = refused(&mut draft, two);
    assert!(
        error.contains("U1.VDD are several pins: U1.1, U1.2"),
        "{error}"
    );
    let mut half = near;
    half.as_object_mut().unwrap().remove("by");
    half["ref"] = json!("R2");
    assert!(refused(&mut draft, half).contains("say how far from U1.TX"));
}

#[test]
fn a_step_that_another_one_needs_stays() {
    let mut draft = draft();
    for own in [
        json!({"kind": "place", "ref": "R1", "symbol": "Device:R", "at": [40, 40]}),
        json!({"kind": "place", "ref": "R2", "symbol": "Device:R", "at": [60, 40]}),
        json!({"kind": "connect", "pins": ["R1.2", "R2.1"]}),
    ] {
        step(&mut draft, own);
    }
    let error = draft.remove(1).unwrap_err();
    let error = format!("{error:#}");
    assert!(
        error.starts_with(
            "step 1, place R1, stays: step 3, connect R1.2, R2.1, needs it: no part 'R1'"
        ),
        "{error}"
    );
    assert!(draft.remove(7).is_err());
    let copy = draft.clone();
    assert_eq!(draft.undo().unwrap(), Some(3));
    draft.remove(1).unwrap();
    let left: Vec<Value> = draft
        .items()
        .iter()
        .map(|item| item["id"].clone())
        .collect();
    assert_eq!(left, [json!(2)]);
    assert_eq!(copy.len(), 3, "a copy goes its own way");
    // Numbers are not used again.
    let next = step(
        &mut draft,
        json!({"kind": "place", "ref": "R?", "symbol": "Device:R", "at": [40, 40]}),
    );
    assert_eq!((&next["id"], &next["ref"]), (&json!(4), &json!("R3")));
    draft.undo().unwrap();
    assert_eq!(draft.undo().unwrap(), Some(2));
    assert_eq!(draft.undo().unwrap(), None);
}

#[test]
fn the_report_says_what_is_left_to_do() {
    let mut draft = draft();
    for own in [
        json!({"kind": "group", "name": "mcu", "title": "Microcontroller"}),
        json!({"kind": "place", "ref": "U1", "symbol": "Lib:MCU", "at": [0, 0]}),
        json!({"kind": "place", "ref": "U2", "symbol": "Lib:DUAL", "at": [0, 90]}),
        json!({"kind": "place", "ref": "R1", "symbol": "Device:R", "sheet": "/", "at": [120, 120]}),
        json!({"kind": "power", "name": "GND", "pins": ["U1.VSS", "R1.1"]}),
        json!({"kind": "connect", "pins": ["U1.PB6", "U2.A"]}),
        json!({"kind": "connect", "pins": ["U1.VDD"]}),
    ] {
        step(&mut draft, own);
    }
    let summary = draft.summary();
    assert_eq!(summary["ok"], false);
    assert_eq!(summary["openPins"], json!(["R1.2", "U1.4", "U1.5", "U2.3"]));
    assert_eq!(
        summary["withoutSource"].as_array().unwrap().len(),
        2,
        "{summary:#}"
    );
    assert_eq!(summary["withoutGroup"], json!(["R1"]));
    assert_eq!(summary["missingUnits"], json!(["U2B"]));
    assert_eq!(summary["madeUpNames"], json!(["U1_PB6"]));
    // The symbols of GND are not instead of a line.
    assert_eq!(
        summary["labels"],
        json!([{"net": "U1_PB6", "sheet": "/", "why": "far"}])
    );
    let report = draft.report();
    for text in [
        "left to do: 4 open pins, 2 nets without a source",
        "open pins: R1.2, U1.4, U1.5, U2.3. Connect them",
        "units that are not placed: U2B",
        "labels instead of lines: U1_PB6 (too far, or around too many corners)",
    ] {
        assert!(report.contains(text), "{text} in:\n{report}");
    }
    // The rest of a part is left open at once, and a second time there is nothing.
    let all = json!({"kind": "no_connect", "pins": ["U1", "R1", "U2.Y"]});
    assert_eq!(
        step(&mut draft, all)["pins"],
        json!(["U1.4", "U1.5", "R1.2", "U2.3"])
    );
    let again = step(&mut draft, json!({"kind": "no_connect", "pins": ["U1"]}));
    assert_eq!(
        (&again["added"], &again["pins"]),
        (&json!(false), &json!([]))
    );
    assert_eq!(draft.summary()["openPins"], json!([]));
}

#[test]
fn footprints_have_to_fit_the_symbols() {
    let part = |reference: &str, symbol: &str, footprint: Option<&str>, x: i64| {
        let mut step = json!({"kind": "place", "ref": reference, "symbol": symbol, "at": [x, 40]});
        if let Some(footprint) = footprint {
            step["footprint"] = json!(footprint);
        }
        step
    };
    let mut first = draft();
    for own in [
        part("U1", "Lib:LDO", Some("SOT:SOT-23"), 20),
        part("U2", "Lib:LDO", Some("SOT:SOT-23"), 50),
        part("R1", "Device:R", Some("R:0630"), 80),
        part("R2", "Device:R", Some("R:0603"), 110),
        // Nobody can tell.
        part("R3", "Device:R", Some("Away:R"), 140),
        part("R4", "Device:R", None, 170),
        json!({"kind": "power", "name": "GND", "pins": ["U1.GND"]}),
    ] {
        step(&mut first, own);
    }
    let summary = first.summary();
    assert_eq!(summary["withoutFootprint"], json!(["R4"]));
    let no_pad = "no pad for pin 4. Its pads are 1, 2, 3";
    assert_eq!(
        summary["badFootprints"],
        json!([
            {"footprint": "R:0630", "parts": ["R1"], "what": "no footprint R:0630"},
            {"footprint": "SOT:SOT-23", "parts": ["U1", "U2"], "what": no_pad},
        ])
    );
    let report = first.report();
    for text in [
        "2 footprints that do not fit",
        "footprint SOT:SOT-23 of U1, U2: no pad for pin 4. Its pads are 1, 2, 3",
        "parts without a footprint: R4. Give them one",
    ] {
        assert!(report.contains(text), "{text} in:\n{report}");
    }

    // Only what is different counts, and a footprint that is in use exists.
    let mut second = Draft::new(Rc::new(first.as_basis()));
    let change = |reference: &str, footprint: &str| json!({"kind": "set", "ref": reference, "footprint": footprint});
    step(
        &mut second,
        json!({"kind": "set", "ref": "U1", "value": "AMS1117"}),
    );
    step(&mut second, change("R2", "R:0630"));
    let bad = |draft: &Draft| draft.summary()["badFootprints"].clone();
    assert_eq!(bad(&second), json!([]));
    assert_eq!(second.summary()["withoutFootprint"], json!([]));
    step(&mut second, change("U2", "R:0603"));
    assert_eq!(
        bad(&second)[0]["what"],
        "no pad for pins 3, 4. Its pads are 1, 2"
    );
    step(&mut second, change("U2", "SOT:SOT-223"));
    assert_eq!(bad(&second), json!([]));
}

#[test]
fn one_more_unit_is_like_the_first() {
    let mut draft = draft();
    let first = json!({"kind": "place", "ref": "U1", "symbol": "Lib:DUAL", "value": "LM358", "fields": {"MPN": "LM358D"}, "at": [40, 40]});
    assert_eq!(step(&mut draft, first)["unit"], 1);
    let error = refused(
        &mut draft,
        json!({"kind": "connect", "pins": ["U1.A", "U1.B"]}),
    );
    assert!(error.contains("belongs to unit 2"), "{error}");
    let second = step(
        &mut draft,
        json!({"kind": "place", "ref": "U1", "unit": 2, "at": [40, 60]}),
    );
    assert_eq!(
        (&second["unit"], &second["pins"][0]["pin"]),
        (&json!(2), &json!("2"))
    );
    let part = draft.as_basis().part("U1").unwrap();
    assert_eq!(part["units"].as_array().unwrap().len(), 2);
    assert_eq!(part["units"][1]["value"], "LM358");
    assert_eq!(part["fields"], json!({ "MPN": "LM358D" }));
    assert_eq!(draft.as_basis().parts()[0]["fields"], part["fields"]);
    // A value may come as a number.
    let set = step(&mut draft, json!({"kind": "set", "ref": "U1", "value": 47}));
    assert_eq!(set["value"], "47");
    let list = json!({"kind": "set", "ref": "U1", "value": ["47"]});
    let error = serde_json::from_value::<super::Step>(list).unwrap_err();
    assert!(error.to_string().contains("a value is a text"), "{error}");
    step(
        &mut draft,
        json!({"kind": "set", "ref": "U1", "value": "TLV2372", "dnp": true}),
    );
    let part = draft.as_basis().part("U1").unwrap();
    assert_eq!(
        (&part["units"][1]["value"], &part["dnp"]),
        (&json!("TLV2372"), &json!(true))
    );
    let bare = json!({"kind": "set", "ref": "U1", "in_bom": false, "in_pos": false});
    let set = step(&mut draft, bare);
    assert_eq!((&set["in_bom"], &set["dnp"]), (&json!(false), &json!(true)));
    let part = draft.as_basis().part("U1").unwrap();
    for unit in part["units"].as_array().unwrap() {
        assert_eq!(
            (&unit["in_bom"], &unit["in_pos"]),
            (&json!(false), &json!(false))
        );
    }
    step(&mut draft, json!({"kind": "delete", "ref": "U1"}));
    assert_eq!(draft.as_basis().parts(), json!([]));
    let other = refused(
        &mut draft,
        json!({"kind": "place", "ref": "U7", "at": [40, 40]}),
    );
    assert!(other.contains("say which symbol U7 has"), "{other}");
}

#[test]
fn a_variant_is_made_first_and_then_parts_differ_in_it() {
    let mut draft = supply_sheet();
    let set = json!({"kind": "set", "ref": "R1", "variant": "Lite", "dnp": true, "value": "1M"});
    let error = refused(&mut draft, set.clone());
    assert!(
        error.contains("Make a new one with variant first"),
        "{error}"
    );
    let new = step(&mut draft, json!({"kind": "variant", "name": "Lite"}));
    assert_eq!(
        (&new["variant"], &new["isNew"]),
        (&json!("Lite"), &json!(true))
    );
    let summary = draft.summary();
    assert_eq!(summary["unusedVariants"], json!(["Lite"]));
    assert_eq!(summary["ok"], false);
    assert!(draft.report().contains("1 variant without a part"));

    let answer = step(&mut draft, set);
    assert_eq!(answer["differs"], json!({"dnp": true, "value": "1M"}));
    assert_eq!(draft.summary()["unusedVariants"], json!([]));
    let basis = draft.as_basis();
    assert_eq!(
        basis.variants(),
        json!([{"name": "Lite", "description": ""}])
    );
    let part = basis.part("R1").unwrap();
    assert_eq!(part["dnp"], false);
    assert_eq!(
        part["variants"],
        json!({"Lite": {"dnp": true, "value": "1M"}})
    );
    assert_eq!(basis.part("U1").unwrap()["variants"], json!({}));

    for (wrong, why) in [
        (
            json!({"symbol": "Device:C"}),
            "the same symbol in every variant",
        ),
        (json!({"footprint": "a:b"}), "the same board"),
        (json!({}), "needs value, fields, dnp"),
    ] {
        let mut set = json!({"kind": "set", "ref": "R1", "variant": "Lite"});
        for (key, value) in wrong.as_object().unwrap() {
            set[key] = value.clone();
        }
        let error = refused(&mut draft, set);
        assert!(error.contains(why), "{error}");
    }
}

#[test]
fn the_sheets_and_the_libraries_answer() {
    let drawn = supply_sheet().as_basis();
    let sheets = drawn.sheets();
    let group = &sheets[1]["groups"][0];
    assert_eq!(group["group"], "3.3 V supply");
    assert_eq!(group["parts"], json!(["R1", "U1"]));
    assert_eq!(sheets[1]["frames"], json!([]));
    assert_eq!(
        (&sheets[1]["parts"], &sheets[1]["isShared"]),
        (&json!(2), &json!(false))
    );
    let nets = drawn.nets();
    let names: BTreeSet<&str> = nets
        .as_array()
        .unwrap()
        .iter()
        .map(|net| net["net"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 4);
    assert!(names.is_superset(&["+5V", "GND", "VDD_3V3"].into()));
    assert!(format!("{:#}", drawn.net("VDD").unwrap_err()).contains("VDD_3V3"));
    assert_eq!(drawn.pins("U1").unwrap()[2]["kind"], "power_out");
    assert_eq!(drawn.problems(), json!([]));

    let basis = empty();
    let symbol = basis.symbol("Lib:DUAL").unwrap();
    assert_eq!(
        symbol["units"][1]["pins"][0],
        json!({"pin": "2", "name": "B", "kind": "input", "at": [-6, 2], "way": "left"})
    );
    assert_eq!(
        basis.symbol("Device:R").unwrap()["pins"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        basis.find_symbol("resistor").unwrap()[0]["symbol"],
        "Device:R"
    );
    assert_eq!(
        basis.find_footprint("sot").unwrap(),
        json!([{"footprint": "SOT:SOT-23", "pads": 3, "description": "small"}])
    );
    for found in [basis.find_symbol(" "), basis.find_footprint("")] {
        assert_eq!(found.unwrap_err().to_string(), "say what to look for");
    }
    // A symbol that no library has any more is copied from a sheet.
    let mut old = (*drawn.schematic).clone();
    let resistor = &mut old.sheets[1].symbols;
    let resistor = resistor
        .iter_mut()
        .find(|own| own.lib_id == "Device:R")
        .unwrap();
    resistor.lib_id = "Gone:R".to_string();
    let old = basis_of(old);
    assert!(old.symbol("Gone:R").is_ok());
    assert!(old.symbol("Gone:C").is_err());
}

fn show(value: Value) -> Show {
    serde_json::from_value(value).unwrap()
}

/// The edges of a window in steps from its zero.
fn edges(view: &View) -> [f64; 4] {
    let (window, zero) = (view.window, view.zero);
    let steps = |value: f64, zero: f64| ((value - zero) / 1.27).round();
    [
        steps(window.x_min, zero.x),
        steps(window.y_min, zero.y),
        steps(window.x_max, zero.x),
        steps(window.y_max, zero.y),
    ]
}

#[test]
fn a_picture_of_a_group_counts_from_its_zero() {
    let mut draft = supply_sheet();
    let whole = draft.view(&Show::default()).unwrap();
    assert_eq!(
        (whole.name.as_str(), whole.page.as_str()),
        ("schematic-power-supply", "/Power supply/")
    );
    assert_eq!((whole.zero.x, whole.zero.y), (0.0, 0.0));
    let group = draft.view(&show(json!({"group": "LDO"}))).unwrap();
    let title = draft.view(&show(json!({"group": "3.3 V supply"}))).unwrap();
    assert_eq!(group, title);
    // Only the group is on the sheet, so both show the same.
    assert_eq!(group.window, whole.window);
    let summary = draft.summary();
    let (area, zero) = (
        &summary["sheets"][1]["groups"][0]["area"],
        &summary["sheets"][1]["groups"][0]["zero"],
    );
    let from_zero =
        |edge: &str, axis: usize| area[edge].as_f64().unwrap() - zero[axis].as_f64().unwrap();
    assert_eq!(
        edges(&group),
        [
            from_zero("xMin", 0) - 3.0,
            from_zero("yMin", 1) - 3.0,
            from_zero("xMax", 0) + 3.0,
            from_zero("yMax", 1) + 3.0
        ]
    );
    // R1 has its body from -23 to -12 there.
    let part = draft.view(&show(json!({"around": "R1"}))).unwrap();
    assert_eq!(part.zero, group.zero);
    assert_eq!(edges(&part)[0], -24.0 - 14.0, "{:?}", edges(&part));
    let window = json!({"group": "LDO", "window": {"xMin": 0, "yMin": -5, "xMax": 10, "yMax": 5}});
    let window = draft.view(&show(window)).unwrap();
    assert_eq!(edges(&window), [0.0, -5.0, 10.0, 5.0]);

    for (wanted, message) in [
        (json!({"group": "LDA"}), "did you mean 'LDO'?"),
        (json!({"around": "R9"}), "no part 'R9'"),
        (json!({"sheet": "Radio"}), "no sheet 'Radio'"),
        (
            json!({"window": {"xMin": 5, "yMin": 0, "xMax": 5, "yMax": 1}}),
            "has no size",
        ),
        (json!({"group": "LDO", "around": "R1"}), "not both"),
    ] {
        let error = format!("{:#}", draft.view(&show(wanted)).unwrap_err());
        assert!(error.contains(message), "{error}");
    }

    // What stands too near is marked, and counted from the same zero.
    assert!(group.marks.is_empty());
    step(
        &mut draft,
        json!({"kind": "group", "name": "leds", "title": "Status"}),
    );
    for (part, y) in [("R7", 0), ("R8", 5)] {
        let own = json!({"kind": "place", "ref": part, "symbol": "Device:R", "at": [0, y], "force": true});
        try_step(&mut draft, own).unwrap();
    }
    let summary = draft.summary();
    let violation = &summary["violations"][0];
    assert_eq!(
        (&violation["group"], &violation["rule"]),
        (&json!("leds"), &json!("near"))
    );
    let view = draft.view(&show(json!({"group": "leds"}))).unwrap();
    let MarkShape::Circle { centre, .. } = &view.marks[0].shape else {
        panic!("{:?}", view.marks);
    };
    assert_eq!(violation["at"], json!([centre.x.round() as i64, centre.y]));
    let ground = draft.view(&show(json!({"sheet": "/"}))).unwrap();
    assert!(ground.marks.is_empty());

    // A schematic without a draft has frames with titles.
    let drawn = draft.as_basis();
    let frame = drawn.view(&show(json!({"group": "Status"}))).unwrap();
    assert_eq!(frame.window, view.window);
    assert_eq!((frame.zero.x, frame.marks.len()), (0.0, 0));
    assert_eq!(drawn.view(&Show::default()).unwrap().name, "schematic");
    let empty = empty().view(&Show::default()).unwrap().window;
    assert!(empty.width() > 297.0 && empty.height() > 210.0);
}

#[test]
fn a_sheet_needs_a_file_of_its_own() {
    let mut draft = draft();
    let mut sheet = json!({"kind": "sheet", "name": "Radio", "file": "../radio.kicad_sch"});
    assert!(refused(&mut draft, sheet.clone()).contains("in the folder of the project"));
    sheet["file"] = json!("sheets/radio.kicad_sch");
    step(&mut draft, sheet);
    let below = step(
        &mut draft,
        json!({"kind": "sheet", "name": "Antenna 2.4 GHz", "parent": "Radio"}),
    );
    assert_eq!(below["file"], "sheets/antenna-2-4-ghz.kicad_sch");
    assert_eq!(below["sheet"], "/Radio/Antenna 2.4 GHz/");
    let groups = json!({"kind": "group", "name": "a"});
    assert_eq!(step(&mut draft, groups)["sheet"], "/Radio/Antenna 2.4 GHz/");
    let other = json!({"kind": "place", "ref": "R1", "symbol": "Device:R", "group": "a", "sheet": "/Radio/", "at": [0, 0]});
    assert!(refused(&mut draft, other).contains("the group a is on the sheet"));
    // With several sheets one has to be named.
    let again = Rc::new(draft.as_basis());
    let mut next = Draft::new(again);
    let part = json!({"kind": "place", "ref": "R1", "symbol": "Device:R", "at": [40, 40]});
    let error = refused(&mut next, part);
    assert!(
        error.contains("say on which sheet with sheet: /, /Radio/"),
        "{error}"
    );
}

/// KiCad, which connects what the drawing says, except for one pin.
pub(super) struct Kicad {
    /// A pin that KiCad has in a net of its own.
    pub lost: Option<(&'static str, &'static str)>,
    /// A pin that is not in KiCad's netlist.
    pub unknown: Option<(&'static str, &'static str)>,
    /// What the ERC says about any schematic, and about one with steps on it.
    pub old: Vec<ErcFinding>,
    pub new: Vec<ErcFinding>,
    pub copies: Mutex<usize>,
    /// What the project is read as, the next one last.
    pub states: Mutex<Vec<Schematic>>,
}

struct Copy {
    nets: Vec<TrialNet>,
    erc: Vec<ErcFinding>,
    sheets: Vec<SheetFile>,
}

impl SchematicTrial for Copy {
    fn nets(&self) -> Result<Vec<TrialNet>> {
        Ok(self.nets.clone())
    }

    fn erc(&self) -> Result<Vec<ErcFinding>> {
        Ok(self.erc.clone())
    }

    fn svg(&self, _: &str) -> Result<String> {
        bail!("not drawn")
    }

    fn sheets(&self) -> &[SheetFile] {
        &self.sheets
    }

    fn keep(&self) -> Result<PathBuf> {
        Ok(PathBuf::from("/project/copy/demo.kicad_sch"))
    }
}

impl SchematicFiles for Kicad {
    fn read(&self, _: &Path) -> Result<Schematic> {
        let state = self.states.lock().unwrap().pop();
        state.context("not read")
    }

    fn can_change(&self, _: &Path, _: &Schematic) -> Result<()> {
        Ok(())
    }

    fn trial(&self, _: &Path, old: &Schematic, new: &Schematic) -> Result<Box<dyn SchematicTrial>> {
        *self.copies.lock().unwrap() += 1;
        let found = Nets::of(new);
        let mut nets: Vec<TrialNet> = Vec::new();
        for (index, net) in found.nets.iter().enumerate() {
            let pins = found.pins(index).filter_map(|(page, symbol, pin)| {
                let page = &new.pages[page];
                let symbol = &new.sheets[page.sheet].symbols[symbol];
                let reference = symbol.reference(&page.path).to_string();
                symbol
                    .is_part()
                    .then(|| (reference, symbol.lib.pins[pin].number.clone()))
            });
            let is = |one: Option<_>, (part, pin): &(String, String)| {
                one.is_some_and(|one| one == (part.as_str(), pin.as_str()))
            };
            let pins = pins.filter(|pin| !is(self.unknown, pin));
            let (lost, pins): (BTreeSet<_>, BTreeSet<_>) = pins.partition(|pin| is(self.lost, pin));
            for (name, pins) in [(&*net.name, pins), ("lost", lost)] {
                nets.push(TrialNet {
                    name: name.to_string(),
                    pins,
                });
            }
        }
        let mut erc = self.old.clone();
        if old != new {
            erc.clone_from(&self.new);
        }
        let sheets = new.sheets.iter().enumerate().map(|(index, sheet)| {
            let before = old.sheets.get(index);
            SheetFile {
                file: sheet.file.clone(),
                before: before.map(text_of),
                after: (before != Some(sheet)).then(|| text_of(sheet)),
            }
        });
        let sheets = sheets.collect();
        Ok(Box::new(Copy { nets, erc, sheets }))
    }
}

/// A sheet as a file of this KiCad.
pub(super) fn text_of(sheet: &Sheet) -> String {
    format!("{sheet:?}")
}

pub(super) fn finding(kind: &str, uuid: &str, at: Spot) -> ErcFinding {
    let [x, y] = at.mm();
    ErcFinding {
        sheet: "/".to_string(),
        violation: Violation {
            check: "erc".to_string(),
            severity: Severity::Error,
            kind: kind.to_string(),
            description: format!("{kind} text"),
            items: vec![ViolationItem {
                description: format!("Symbol {uuid}"),
                uuid: Some(uuid.to_string()),
                x_mm: Some(x),
                y_mm: Some(y),
            }],
        },
    }
}

#[test]
fn kicad_has_the_last_word() {
    let main = Path::new("/project/demo.kicad_sch");
    let mut first = draft();
    for own in [
        json!({"kind": "place", "ref": "R1", "symbol": "Device:R", "at": [40, 40]}),
        json!({"kind": "place", "ref": "R2", "symbol": "Device:R", "at": [60, 40]}),
        json!({"kind": "net", "name": "SIG", "pins": ["R1.2", "R2.1"]}),
    ] {
        step(&mut first, own);
    }
    let basis = Rc::new(first.as_basis());
    let mut draft = Draft::new(basis);
    let mut kicad = Kicad {
        lost: None,
        unknown: None,
        // The same net, named after another pin of it, and another one that goes.
        old: vec![
            finding("pin_not_driven", "a", at(46, 40)),
            finding("pin_not_connected", "b", at(34, 40)),
        ],
        new: vec![finding("pin_not_driven", "c", at(54, 40))],
        copies: Mutex::default(),
        states: Mutex::default(),
    };
    assert!(
        draft.verify(&kicad, main).is_err(),
        "there is nothing to check"
    );
    step(
        &mut draft,
        json!({"kind": "power", "name": "GND", "pins": ["R1.1"]}),
    );
    let answer = draft.verify(&kicad, main).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["errors"]),
        (&json!(true), &json!(0)),
        "{answer:#}"
    );
    assert_eq!(answer["gone"][0]["rule"], "pin_not_connected");
    assert_eq!(draft.summary()["verified"], true);
    assert!(draft.report().contains("KiCad found nothing wrong"));
    // The state before is checked once, and so is a draft that did not change.
    draft.verify(&kicad, main).unwrap();
    assert_eq!(*kicad.copies.lock().unwrap(), 2);

    // A second finding on the same net is a new one.
    kicad.new.push(finding("pin_not_driven", "d", at(46, 40)));
    kicad.lost = Some(("R2", "1"));
    step(
        &mut draft,
        json!({"kind": "power", "name": "GND", "pins": ["R2.2"]}),
    );
    assert_eq!(draft.summary()["verified"], json!(null));
    let answer = draft.verify(&kicad, main).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["errors"]),
        (&json!(false), &json!(1))
    );
    assert_eq!(
        answer["appeared"][0]["items"][0],
        json!({"what": "Symbol d", "at": [46, 40], "atMm": [58.42, 50.8]})
    );
    assert_eq!(
        answer["wrong"],
        json!([{"what": "not connected", "pins": ["R1.2", "R2.1"]}])
    );
    assert!(draft.report().contains("KiCad found errors"));

    // A pin that KiCad knew before. The net is whole without it.
    kicad.lost = None;
    kicad.unknown = Some(("R2", "1"));
    step(
        &mut draft,
        json!({"kind": "text", "text": "Load", "at": [70, 60]}),
    );
    assert_eq!(
        draft.verify(&kicad, main).unwrap()["wrong"],
        json!([{"what": "not in KiCad's netlist", "pins": ["R2.1"]}])
    );
}

/// The supply once it is saved.
fn saved_supply() -> Rc<Basis> {
    Rc::new(supply_sheet().as_basis())
}

#[test]
fn a_saved_group_takes_more_parts() {
    let basis = saved_supply();
    let was = basis.sheets()[1]["groups"][0]["area"].clone();
    let mut draft = Draft::new(basis);
    let opened = step(&mut draft, json!({"kind": "group", "name": "3.3 V supply"}));
    assert_eq!(
        (&opened["isNew"], &opened["sheet"]),
        (&json!(false), &json!("/Power supply/"))
    );
    assert_eq!(
        draft.summary()["sheets"],
        json!([]),
        "nothing is different yet"
    );
    // Beyond the frame, in the places of the sheet.
    let load = json!({"kind": "place", "ref": "R?", "symbol": "Device:R", "value": "1k", "pin": "1", "from": "U1.VO", "by": [14, 0]});
    let load = step(&mut draft, load);
    assert_eq!(
        (&load["ref"], &load["group"]),
        (&json!("R2"), &json!("3.3 V supply"))
    );
    step(
        &mut draft,
        json!({"kind": "power", "name": "VDD_3V3", "pins": ["R2.1"]}),
    );
    step(
        &mut draft,
        json!({"kind": "power", "name": "GND", "pins": ["R2.2"]}),
    );
    let summary = draft.summary();
    assert_eq!(summary["ok"], true, "{summary:#}");
    let sheets = summary["sheets"].as_array().unwrap();
    assert_eq!(sheets.len(), 1, "the main sheet is as it was");
    let group = &sheets[0]["groups"][0];
    assert_eq!(
        (&group["isNew"], &group["zero"], &group["parts"]),
        (&json!(false), &json!([0, 0]), &json!(["R1", "R2", "U1"]))
    );
    assert_eq!(group["area"]["xMin"], was["xMin"]);
    assert!(group["area"]["xMax"].as_i64() > was["xMax"].as_i64());
    // The step says where the part is, whatever was opened before.
    assert_eq!(draft.items()[1]["group"], "3.3 V supply");
    draft.remove(1).unwrap();
    assert_eq!(draft.summary()["sheets"], summary["sheets"]);
    // Pictures know it by the same name.
    let view = |name: &str| draft.view(&show(json!({"group": name}))).unwrap();
    assert_eq!(view("3.3 V supply").page, "/Power supply/");
}

#[test]
fn what_goes_into_a_frame_belongs_to_the_group() {
    let part = |more: Value| {
        let mut own = json!({"kind": "place", "ref": "R?", "symbol": "Device:R"});
        for (name, value) in more.as_object().unwrap() {
            own[name] = value.clone();
        }
        own
    };
    // R1 and R2 with room for more between them.
    let mut first = draft();
    step(&mut first, json!({"kind": "sheet", "name": "Sub"}));
    step(&mut first, json!({"kind": "group", "name": "Load"}));
    step(&mut first, part(json!({"at": [0, 0]})));
    step(&mut first, part(json!({"at": [0, 40]})));
    let mut draft = Draft::new(Rc::new(first.as_basis()));

    // The pin that is counted from says where, and the sheet has to be the same.
    let near = part(json!({"sheet": "Sub", "pin": "1", "from": "R1.2", "by": [6, 0]}));
    assert_eq!(step(&mut draft, near)["group"], "Load");
    let wrong = part(json!({"sheet": "/", "from": "R1.2", "by": [6, 0]}));
    assert_eq!(
        refused(&mut draft, wrong),
        "R1.2 is on the sheet /Sub/. Leave out sheet"
    );
    let first = draft.basis().part("R1").unwrap()["at"].clone();
    let [x, y] = [0, 1].map(|index| first[index].as_i64().unwrap());
    let inside = part(json!({"sheet": "Sub", "at": [x, y + 20]}));
    assert_eq!(step(&mut draft, inside)["group"], "Load");
    let bottom = &draft.basis().sheets()[1]["groups"][0]["area"]["yMax"];
    let edge = part(json!({"sheet": "Sub", "at": [x, bottom.as_i64().unwrap() + 1]}));
    let edge = try_step(&mut draft, edge).unwrap();
    assert_eq!(edge["violations"][0]["what"], "the group Load");
    let outside = part(json!({"sheet": "Sub", "at": [x, y + 60]}));
    assert!(step(&mut draft, outside)["group"].is_null());
    // A part stays in its group when it moves, or goes into the frame of one.
    let further = json!({"kind": "move", "ref": "R4", "at": [x + 30, y + 90]});
    assert_eq!(step(&mut draft, further)["group"], "Load");
    let into = json!({"kind": "move", "ref": "R5", "at": [x, y + 20]});
    assert_eq!(step(&mut draft, into)["group"], "Load");
    let out = json!({"kind": "move", "ref": "R5", "at": [x, y + 60], "sheet": "Sub"});
    assert!(step(&mut draft, out)["group"].is_null());
    let text = json!({"kind": "text", "text": "5 V", "sheet": "Sub", "at": [x, y + 20]});
    assert_eq!(step(&mut draft, text)["group"], "Load");
    let parts = &draft.summary()["sheets"][0]["groups"][0]["parts"];
    assert_eq!(*parts, json!(["R1", "R2", "R3", "R4"]));
}

#[test]
fn a_saved_sheet_is_opened_and_its_box_moves() {
    let basis = saved_supply();
    let mut draft = Draft::new(basis);
    let opened = step(&mut draft, json!({"kind": "sheet", "name": "power supply"}));
    assert_eq!(
        opened,
        json!({"sheet": "/Power supply/", "file": "power-supply.kicad_sch", "isNew": false, "ok": true, "added": true, "id": 1})
    );
    step(
        &mut draft,
        json!({"kind": "place", "ref": "R2", "symbol": "Device:R", "at": [100, 100]}),
    );
    assert_eq!(draft.items()[1]["sheet"], "/Power supply/");
    let other = refused(
        &mut draft,
        json!({"kind": "sheet", "name": "/Power supply/", "file": "supplies.kicad_sch"}),
    );
    assert_eq!(
        other,
        "the sheet /Power supply/ is there already, with the file 'power-supply.kicad_sch'. Leave out file, or give the new sheet another name"
    );
    // What it is called and what it says can change.
    for named in [
        json!({"kind": "sheet", "name": "/", "title": "Logger"}),
        json!({"kind": "sheet", "name": "/Power supply/", "title": "Supplies", "description": "3.3 V from USB-C"}),
    ] {
        step(&mut draft, named);
    }
    let sheets = draft.as_basis().sheets();
    let words = |index: usize| ["title", "description"].map(|key| sheets[index][key].clone());
    assert_eq!(words(0), ["Logger", ""]);
    assert_eq!(words(1), ["Supplies", "3.3 V from USB-C"]);
    let moved = json!({"kind": "sheet", "name": "/Power supply/", "at": [100, 40], "paper": "A3"});
    step(&mut draft, moved);
    let sheets = &draft.drawn().schematic.sheets;
    assert_eq!(sheets[0].boxes[0].area.min, at(100, 40));
    assert_eq!(sheets[1].paper, Spot::from_mm(420.0, 297.0));
    let error = refused(
        &mut draft,
        json!({"kind": "sheet", "name": "/", "paper": "A9"}),
    );
    assert!(error.starts_with("no paper 'A9'"), "{error}");
    // The same name below another sheet is a new one.
    let below = json!({"kind": "sheet", "name": "Power supply", "parent": "/Power supply/", "file": "b.kicad_sch"});
    assert_eq!(step(&mut draft, below)["isNew"], true);
}

#[test]
fn a_group_without_room_is_reported() {
    let mut draft = Draft::new(saved_supply());
    let sheet = "Power supply";
    step(
        &mut draft,
        json!({"kind": "sheet", "name": sheet, "paper": "A5"}),
    );
    let far = json!({"kind": "place", "ref": "R2", "symbol": "Device:R", "group": "3.3 V supply", "at": [30, 200]});
    step(&mut draft, far);
    step(&mut draft, json!({"kind": "no_connect", "pins": ["R2"]}));
    let summary = draft.summary();
    assert_eq!(
        summary["noRoom"],
        json!([{"what": "the group 3.3 V supply", "sheet": "/Power supply/"}])
    );
    step(
        &mut draft,
        json!({"kind": "sheet", "name": sheet, "paper": "A3"}),
    );
    assert_eq!(draft.summary()["noRoom"], json!([]));
}
