//! Steps that change what is there: another symbol, the title block, the pins of
//! sheet boxes, and what is taken away beside parts.

use std::sync::Arc;

use pcbcraft_domain::schematic::{
    Align, Area, Label, LabelKind, LabelShape, Note, NoteKind, Style, Way,
};
use serde_json::{json, Value};

use super::tests::{at, basis_of, draft, refused, step, supply_sheet, try_step};
use super::Draft;

/// A draft on the sheets that a supply is on already.
fn supplied() -> Draft {
    Draft::new(std::rc::Rc::new(supply_sheet().as_basis()))
}

#[test]
fn a_part_gets_another_symbol() {
    let mut draft = supplied();
    let answer = step(
        &mut draft,
        json!({"kind": "set", "ref": "U1", "symbol": "Lib:LDO2", "value": "AP2112"}),
    );
    assert_eq!(answer["symbol"], "Lib:LDO2");
    assert_eq!(
        answer["gonePins"],
        json!([{"pin": "2", "net": "Net-(U1-EN)"}])
    );
    assert_eq!(answer["newPins"], json!(["5"]));
    let renamed = json!([{"pin": "1", "was": "VI", "is": "VIN"}]);
    assert_eq!(answer["renamedPins"], renamed);
    let summary = draft.summary();
    assert_eq!(summary["openPins"], json!(["R1.2", "U1.5"]), "{summary:#}");
    let part = draft.as_basis().part("U1").unwrap();
    assert_eq!(
        (&part["value"], &part["symbol"]),
        (&json!("AP2112"), &json!("Lib:LDO2"))
    );
    let nets = part["pins"].as_array().unwrap().iter();
    let nets: Vec<&Value> = nets.map(|pin| &pin["net"]).collect();
    assert_eq!(
        nets,
        [
            &json!("+5V"),
            &Value::Null,
            &json!("VDD_3V3"),
            &json!("GND")
        ]
    );

    let error = refused(
        &mut draft,
        json!({"kind": "set", "ref": "U1", "symbol": "power:GND"}),
    );
    assert!(error.contains("is a supply symbol"), "{error}");
    let error = refused(
        &mut draft,
        json!({"kind": "set", "ref": "U1", "value": "1", "pins_by": "name"}),
    );
    assert!(error.contains("go with symbol"), "{error}");
}

#[test]
fn a_symbol_is_refreshed_from_its_library() {
    let mut old = (*supply_sheet().as_basis().schematic).clone();
    // The copy on the sheet is from before pin 4 was called GND.
    let mut symbols = old.sheets[1].symbols.iter_mut();
    let own = symbols.find(|own| own.lib_id == "Lib:LDO").unwrap();
    Arc::make_mut(&mut own.lib).pins[3].name = "VSS".to_string();
    let mut draft = Draft::new(basis_of(old.clone()));
    let answer = step(
        &mut draft,
        json!({"kind": "set", "ref": "U1", "refresh": true}),
    );
    let renamed = json!([{"pin": "4", "was": "VSS", "is": "GND"}]);
    assert_eq!(answer["renamedPins"], renamed);
    assert_eq!(draft.items()[0]["symbol"], "Lib:LDO", "it is written out");
    assert_eq!(draft.summary()["ok"], true);

    let mut symbols = old.sheets[1].symbols.iter_mut();
    let own = symbols.find(|own| own.lib_id == "Lib:LDO").unwrap();
    own.lib_id = "Gone:LDO".to_string();
    let mut draft = Draft::new(basis_of(old));
    let error = refused(
        &mut draft,
        json!({"kind": "set", "ref": "U1", "refresh": true}),
    );
    assert!(error.contains("not installed here"), "{error}");
}

#[test]
fn a_symbol_without_room_is_reported() {
    let mut draft = draft();
    for (reference, y) in [("R1", 40), ("R2", 46)] {
        step(
            &mut draft,
            json!({"kind": "place", "ref": reference, "symbol": "Device:R", "at": [40, y]}),
        );
    }
    let other = json!({"kind": "set", "ref": "R1", "symbol": "Lib:MCU"});
    let answer = try_step(&mut draft, other.clone()).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["added"]),
        (&json!(false), &json!(false))
    );
    let refused = json!([{"ref": "R1", "step": "set", "near": "R2"}]);
    assert_eq!(draft.summary()["refused"], refused);
    let line = "R1 did not get its symbol, it would be too near to R2. Move the part first";
    assert!(draft.report().contains(line), "{}", draft.report());
    let mut forced = other;
    forced["force"] = json!(true);
    assert_eq!(try_step(&mut draft, forced).unwrap()["added"], true);
}

#[test]
fn the_title_block_is_filled_in() {
    let mut draft = supplied();
    step(
        &mut draft,
        json!({"kind": "sheet", "name": "/", "rev": 2, "date": "2026-12-28", "all_sheets": true}),
    );
    let comments = json!(["Checked", "", ""]);
    step(
        &mut draft,
        json!({"kind": "sheet", "name": "Power supply", "company": "Lab", "comments": comments}),
    );
    let sheets = draft.as_basis().sheets();
    for (sheet, company, comments) in [(0, "", json!([])), (1, "Lab", json!(["Checked"]))] {
        let own = &sheets[sheet];
        assert_eq!(
            (&own["rev"], &own["date"]),
            (&json!("2"), &json!("2026-12-28"))
        );
        assert_eq!(
            (&own["company"], &own["comments"]),
            (&json!(company), &comments)
        );
    }
    let error = refused(
        &mut draft,
        json!({"kind": "sheet", "name": "/", "title": "Logger", "all_sheets": true}),
    );
    assert!(error.contains("all_sheets is for rev"), "{error}");
}

#[test]
fn a_sheet_that_comes_later_gets_what_all_sheets_say() {
    let mut draft = supplied();
    for own in [
        json!({"name": "/", "rev": "A", "company": "Lab", "all_sheets": true}),
        json!({"name": "/", "rev": "B", "all_sheets": true}),
        json!({"name": "Sensors"}),
        json!({"name": "Motor", "rev": "C"}),
    ] {
        let mut own = own;
        own["kind"] = json!("sheet");
        step(&mut draft, own);
    }
    let sheets = draft.as_basis().sheets();
    let of = |name: &str| {
        let mut sheets = sheets.as_array().unwrap().iter();
        let own = sheets.find(|own| own["sheet"] == name).unwrap();
        (own["rev"].clone(), own["company"].clone())
    };
    assert_eq!(of("/Sensors/"), (json!("B"), json!("Lab")));
    assert_eq!(of("/Motor/"), (json!("C"), json!("Lab")));
}

/// A supply on the main sheet, joined with a load on another one.
fn with_port() -> Draft {
    let mut own = draft();
    for item in [
        json!({"kind": "place", "ref": "R1", "symbol": "Device:R", "sheet": "/", "at": [40, 40]}),
        json!({"kind": "sheet", "name": "Load"}),
        json!({"kind": "place", "ref": "R2", "symbol": "Device:R", "at": [40, 40]}),
        json!({"kind": "net", "name": "EN", "pins": ["R1.2", "R2.1"]}),
        json!({"kind": "net", "name": "PG", "pins": ["R1.1", "R2.2"]}),
    ] {
        step(&mut own, item);
    }
    assert_eq!(own.summary()["noRoom"], json!([]));
    assert_eq!(own.summary()["wrong"], json!([]));
    Draft::new(std::rc::Rc::new(own.as_basis()))
}

#[test]
fn the_pins_of_a_box_are_named_like_those_of_parts() {
    let mut draft = with_port();
    let near = json!({"kind": "place", "ref": "R3", "symbol": "Device:R", "pin": "1", "from": "Load.EN", "by": [30, 30]});
    step(&mut draft, near);
    step(
        &mut draft,
        json!({"kind": "connect", "pins": ["R3.1", "Load.EN"]}),
    );
    let net = draft.as_basis().net("EN").unwrap();
    assert_eq!(net["pins"], json!(["R1.2", "R2.1", "R3.1"]));

    let mut draft = with_port();
    let error = refused(&mut draft, json!({"kind": "delete", "ref": "R1.2"}));
    assert!(error.contains("disconnect takes it off its net"), "{error}");
    step(&mut draft, json!({"kind": "delete", "ref": "Load.EN"}));
    let drawn = draft.as_basis();
    let pins = &drawn.schematic.sheets[0].boxes[0].pins;
    assert_eq!(pins.len(), 1);
    assert_eq!(pins[0].name, "PG");

    let mut draft = with_port();
    let error = refused(
        &mut draft,
        json!({"kind": "sheet", "name": "Load", "pins": {"left": ["XY"]}}),
    );
    assert!(error.contains("XY"), "{error}");
    step(
        &mut draft,
        json!({"kind": "sheet", "name": "Load", "size": [40, 30], "pins": {"right": ["PG", "EN"]}}),
    );
    let drawn = draft.as_basis();
    let own = &drawn.schematic.sheets[0].boxes[0];
    let size = at(40, 30);
    assert_eq!((own.area.width(), own.area.height()), (size.x, size.y));
    assert!(own.pins.iter().all(|pin| pin.at.x == own.area.max.x));
    assert_eq!(draft.summary()["noRoom"], json!([]));
}

#[test]
fn a_connection_has_the_style_that_is_asked_for() {
    let signs = |style: Option<&str>| {
        let mut draft = draft();
        for (reference, x) in [("R1", 40), ("R2", 60)] {
            step(
                &mut draft,
                json!({"kind": "place", "ref": reference, "symbol": "Device:R", "at": [x, 40]}),
            );
        }
        let mut own = json!({"kind": "connect", "pins": ["R1.2", "R2.1"]});
        if let Some(style) = style {
            own["style"] = json!(style);
        }
        step(&mut draft, own);
        draft.summary()["sheets"][0]["signs"].clone()
    };
    assert_eq!((signs(None), signs(Some("label"))), (json!(0), json!(2)));
    assert_eq!(signs(Some("line")), json!(0));
    let mut other = draft();
    let error = try_step(
        &mut other,
        json!({"kind": "source", "pins": ["R1.1"], "style": "line"}),
    );
    assert!(error.unwrap_err().to_string().contains("unknown field"));
}

#[test]
fn texts_drawings_and_leftovers_go() {
    let mut schematic = (*supply_sheet().as_basis().schematic).clone();
    let main = &mut schematic.sheets[0];
    let style = Style::aligned(Align::Start, Align::Centre);
    let mut old = Note::text("old".to_string(), "Old block diagram", at(20, 100), style);
    old.id = "old".to_string();
    main.notes.push(old);
    main.notes.push(Note {
        id: "arrow".to_string(),
        area: Area::between(at(20, 110), at(40, 112)),
        kind: NoteKind::Shape,
    });
    main.labels.push(Label {
        id: "left".to_string(),
        kind: LabelKind::Local,
        text: "LX".to_string(),
        at: at(60, 100),
        way: Way::Right,
        shape: LabelShape::Passive,
        size: Style::SIZE,
    });
    let basis = basis_of(schematic);
    let notes = &basis.sheets()[0]["notes"];
    assert_eq!(notes[0]["text"], "Old block diagram", "{notes:#}");
    let kinds: Vec<&Value> = notes
        .as_array()
        .unwrap()
        .iter()
        .map(|own| &own["kind"])
        .collect();
    assert_eq!(kinds, [&json!("text"), &json!("graphics")]);
    let problems = basis.problems();
    let orphans = problems.as_array().unwrap().iter();
    let orphans: Vec<&Value> = orphans.filter(|own| own["rule"] == "orphan").collect();
    assert_eq!(orphans.len(), 1, "{problems:#}");
    assert_eq!(orphans[0]["what"], "the label LX");

    let mut draft = Draft::new(basis);
    let gone = step(&mut draft, json!({"kind": "sweep"}));
    assert_eq!(gone["gone"][0]["at"], json!([60, 100]));
    let again = step(&mut draft, json!({"kind": "sweep", "sheet": "/"}));
    assert_eq!(
        (&again["added"], &again["gone"]),
        (&json!(false), &json!([]))
    );
    let mut by_id = draft.clone();
    let words = json!({"kind": "set_text", "id": "old", "text": "New block diagram"});
    let answer = step(&mut by_id, words);
    assert_eq!(
        (&answer["ok"], &answer["sheet"]),
        (&json!(true), &json!("/"))
    );
    let look = json!({"kind": "set_text", "id": "old", "at": [30, 100], "size": 2});
    step(&mut by_id, look);
    let note = by_id.as_basis().sheets()[0]["notes"][0].clone();
    assert_eq!(note["text"], "New block diagram");
    assert_eq!(
        (&note["at"], &note["size"]),
        (&json!([30, 100]), &json!(2.0))
    );
    let mistakes = [
        (
            json!({"kind": "set_text", "id": "old"}),
            "say what is to be different",
        ),
        (
            json!({"kind": "set_text", "id": "old", "text": " "}),
            "the text is empty",
        ),
        (
            json!({"kind": "set_text", "id": "arrow", "size": 2}),
            "is a drawing",
        ),
        (
            json!({"kind": "set_text", "id": "none", "size": 2}),
            "no text and no drawing",
        ),
    ];
    for (own, why) in mistakes {
        let err = refused(&mut by_id, own);
        assert!(err.contains(why), "{err}");
    }
    step(&mut by_id, json!({"kind": "clear", "ids": ["arrow"]}));
    let answer = step(&mut by_id, json!({"kind": "clear", "sheet": "/"}));
    assert_eq!(answer["count"], 1);
    let answer = step(&mut draft, json!({"kind": "clear", "sheet": "/"}));
    assert_eq!(answer["count"], 2);
    assert_eq!(draft.as_basis().problems(), json!([]));
    assert_eq!(draft.as_basis().sheets()[0]["notes"], json!([]));
    // The list makes the same draft, also without what the sweep was for.
    assert_eq!(
        Draft::of(draft.basis().clone(), &draft.items())
            .unwrap()
            .items(),
        draft.items()
    );
    let both = json!({"kind": "clear", "sheet": "/", "ids": ["old"]});
    assert!(refused(&mut draft, both).contains("ids say all"));
}
