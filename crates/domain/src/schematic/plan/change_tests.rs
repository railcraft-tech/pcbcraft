//! Parts that get another symbol, lines that are drawn another way, and what is
//! taken away beside parts.

use std::sync::Arc;

use super::super::draw::tests::ground_symbol;
use super::super::test_sheet::*;
use super::super::{Align, Area, LabelKind, LibSymbol, Note, NoteKind, Sign, Spot, Style, Way};
use super::tests::*;
use super::*;

fn exchange(plan: &mut Plan, reference: &str, lib: LibSymbol, by: PinMatch) -> Exchanged {
    let answer = plan.exchange(reference, &Arc::new(lib), by, false);
    answer.unwrap().unwrap()
}

/// The chip with R1 at its output, R2 at an input, and a ground at another.
fn wired() -> Plan {
    let mut plan = empty();
    let group = plan.add_group(0, "buck", "Buck", None).unwrap();
    let here = Place::Group(group);
    add(&mut plan, new("U?", chip(), at(20, 20)), here);
    add(&mut plan, new("R?", resistor(), at(35, 20)), here);
    add(&mut plan, new("R?", resistor(), at(5, 21)), here);
    connect(&mut plan, "U1.SW R1.1");
    name(&mut plan, "EN", "U1.EN R2.2").unwrap();
    power(&mut plan, "GND", "U1.FB");
    plan.leave_open(&ends(&plan, "U1.PG")).unwrap();
    Plan::new(drawn(&plan).schematic)
}

#[test]
fn a_part_gets_another_symbol_and_keeps_its_nets() {
    let mut plan = wired();
    let was = plan.draw().schematic;
    let id = plan.part("U1").unwrap()[0].symbol.id.clone();
    // Pin 2 has another name, 3 another place, 6 is gone, 8 is new.
    let left = ["1:VIN:power_in", "2:ENABLE:input", "8:SS:input"];
    let right = ["4:SW:output", "5:BOOT", "3:FB:input", "7:NC:no_connect"];
    let lib = LibSymbol {
        fields: fields("U"),
        ..part("Lib:OTHER", &left, &right)
    };
    let answer = exchange(&mut plan, "U1", lib, PinMatch::Number);
    assert_eq!(answer.gone, [("6".to_string(), None)]);
    assert_eq!(answer.new, ["8"]);
    let names = ["2", "EN", "ENABLE"].map(str::to_string);
    let [number, before, now] = names;
    assert_eq!(answer.renamed, [(number, before, now)]);

    let drawing = drawn(&plan);
    let own = Plan::new(drawing.schematic.clone());
    let own = own.part("U1").unwrap()[0].symbol.clone();
    assert_eq!((own.id, own.lib_id.as_str()), (id, "Lib:OTHER"));
    assert_eq!(net(&drawing, "U1.SW").1, ["R1.1", "U1.4"]);
    assert_eq!(net(&drawing, "U1.ENABLE").1, ["R2.2", "U1.2"]);
    assert_eq!(net(&drawing, "U1.FB").0, "GND");
    assert_eq!(net(&drawing, "U1.SS").1, ["U1.8"]);
    // The line at a pin that did not move is the one that was there.
    let lines = |sheet: &Sheet| {
        sheet
            .wires
            .iter()
            .map(|own| own.id.clone())
            .collect::<Vec<_>>()
    };
    let now = lines(&drawing.schematic.sheets[0]);
    let at_output = |sheet: &Sheet| {
        let pin = sheet
            .symbols
            .iter()
            .find(|own| own.reference("/main") == "U1")
            .unwrap();
        pin.pins().find(|pin| pin.pin.number == "4").unwrap().at
    };
    let spot = at_output(&was.sheets[0]);
    let kept = was.sheets[0]
        .wires
        .iter()
        .find(|own| own.ends.contains(&spot));
    assert!(now.contains(&kept.unwrap().id));
}

#[test]
fn pins_are_matched_by_their_names_when_asked() {
    let left = ["9:VIN:power_in", "8:EN:input", "7:FB:input"];
    let lib = || LibSymbol {
        fields: fields("U"),
        ..part("Lib:OTHER", &left, &["4:PG", "5:BOOT", "6:SW:output"])
    };
    let mut plan = wired();
    let answer = exchange(&mut plan, "U1", lib(), PinMatch::Name);
    assert_eq!((answer.new, answer.renamed), (Vec::new(), Vec::new()));
    assert_eq!(answer.gone, [("7".to_string(), None)]);
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "U1.SW").1, ["R1.1", "U1.6"]);
    assert_eq!(net(&drawing, "U1.EN").1, ["R2.2", "U1.8"]);

    let mut plan = wired();
    exchange(&mut plan, "U1", lib(), PinMatch::Number);
    assert_eq!(net(&drawn(&plan), "R1.1").1, ["R1.1", "U1.4"]);
}

#[test]
fn a_symbol_that_is_the_same_changes_nothing() {
    let mut plan = wired();
    let was = plan.draw().schematic;
    let answer = exchange(&mut plan, "U1", chip(), PinMatch::Number);
    assert_eq!(answer, Exchanged::default());
    assert!(plan.draw().schematic == was);
}

#[test]
fn a_supply_symbol_at_a_pin_is_not_in_the_way_of_the_new_symbol() {
    let mut schematic = old();
    let main = &mut schematic.sheets[0];
    let pin = main.symbols[0].pins().next().unwrap().at;
    main.wires.retain(|own| !own.ends.contains(&pin));
    main.labels.retain(|own| own.at != pin);
    let Sign::Supply(ground) = ground_symbol("GND") else {
        unreachable!()
    };
    main.symbols.push(ground.moved(pin));
    let reference = main.symbols[0].reference("/main").to_string();
    let mut lib = (*main.symbols[0].lib).clone();
    lib.fields.push(field("Datasheet", "https://new"));
    let mut plan = Plan::new(schematic);
    let answer = exchange(&mut plan, &reference, lib.clone(), PinMatch::Number);
    assert!(answer.is_changed);
    // A body that grows over it is.
    let grown = lib.strokes[0].area.grown(at(4, 4).x);
    lib.strokes[0].area = grown;
    let near = plan.exchange(&reference, &Arc::new(lib), PinMatch::Number, false);
    assert!(near.unwrap().is_err());
}

#[test]
fn pins_with_another_number_or_type_are_named() {
    let lib = LibSymbol {
        fields: fields("U"),
        ..part(
            "Lib:OTHER",
            &["1:VIN:power_in", "9:EN:no_connect", "3:FB:input"],
            &["4:SW:output", "5:BOOT", "6:PG"],
        )
    };
    let answer = exchange(&mut wired(), "U1", lib, PinMatch::Name);
    assert_eq!(answer.renumbered, [("2".to_string(), "9".to_string())]);
    let retyped: Vec<_> = answer.retyped.iter().map(|own| (&*own.0, own.2)).collect();
    assert!(retyped.contains(&("9", PinKind::NoConnect)), "{retyped:?}");
}

#[test]
fn another_unit_on_a_sheet_that_is_shown_twice_is_of_the_same_parts() {
    let mut two = part("Lib:DUAL", &["1", "2"], &["3", "4"]);
    for (pin, unit) in two.pins.iter_mut().zip([1, 2, 1, 2]) {
        pin.portion.unit = unit;
    }
    let mut schematic = twice();
    let own = &mut schematic.sheets[1].symbols[0];
    (own.lib_id, own.lib) = (two.id.clone(), Arc::new(two.clone()));
    // Either of its names will do.
    for name in ["R1", "R2"] {
        let mut plan = Plan::new(schematic.clone());
        let unit = NewSymbol {
            unit: 2,
            ..new(name, two.clone(), at(50, 30))
        };
        let id = plan.place(unit, Place::Sheet(1), false).unwrap().unwrap();
        let sheet = &plan.draw().schematic.sheets[1];
        let own = sheet.symbols.iter().find(|own| own.id == id).unwrap();
        let names: Vec<&str> = own.uses.iter().map(|own| own.reference.as_str()).collect();
        assert_eq!(names, ["R1", "R2"]);
        assert_eq!(own.field("Reference"), Some("R1"));
    }
}

#[test]
fn a_box_with_a_bus_is_left_alone() {
    let mut schematic = old();
    let pins = [("D[0..7]", at(60, 60))];
    schematic.sheets[0].boxes.push(sheet_box("Ram", &pins));
    let below = Sheet {
        file: "ram.kicad_sch".to_string(),
        ..Sheet::default()
    };
    let mut plan = Plan::new(project(schematic.sheets.remove(0), vec![below]));
    let error = plan.move_box(1, at(80, 60)).unwrap_err().to_string();
    assert!(error.contains("D[0..7] for a bus"), "{error}");
}

#[test]
fn the_main_sheet_is_not_the_one_without_a_name() {
    let plan = Plan::new(old());
    assert_eq!(plan.page("/").unwrap(), 0);
    assert!(plan.page("").is_err());
}

#[test]
fn fields_that_somebody_wrote_stay_with_another_symbol() {
    let mut plan = wired();
    let mut lib = chip();
    lib.fields.push(field("Datasheet", "https://new"));
    lib.fields[1].value = "TPS1".to_string();
    exchange(&mut plan, "U1", lib, PinMatch::Number);
    let own = plan.part("U1").unwrap()[0].symbol.clone();
    assert_eq!(own.value(), "10k");
    assert_eq!(own.field("Datasheet"), Some("https://new"));
}

#[test]
fn a_symbol_without_room_changes_nothing() {
    let mut plan = Plan::new(old());
    let left: Vec<String> = (1..21).map(|pin| (pin + pin / 2).to_string()).collect();
    let left: Vec<&str> = left.iter().map(String::as_str).collect();
    let tall = part("Lib:TALL", &left, &["2"]);
    let answer = plan.exchange("R1", &Arc::new(tall), PinMatch::Number, false);
    assert!(!answer.unwrap().unwrap_err().is_empty());
    assert!(plan.draw().schematic == old());
}

#[test]
fn texts_and_drawings_go_and_groups_stay() {
    let mut schematic = grouped();
    let style = Style::aligned(Align::Start, Align::Centre);
    let main = &mut schematic.sheets[0];
    let note = |id: &str, area: Area, kind: NoteKind| Note {
        id: id.to_string(),
        area,
        kind,
    };
    let area = Area::between(at(60, 10), at(70, 15));
    let other = Area::between(at(75, 10), at(85, 15));
    main.notes
        .push(Note::text("old-text".to_string(), "Old", at(60, 30), style));
    main.notes.push(note("shape", area, NoteKind::Shape));
    main.notes.push(note("rule", area, NoteKind::RuleArea));
    main.notes.push(note("logo", other, NoteKind::Picture));
    let count = main.notes.len();
    let mut plan = Plan::new(schematic);
    let ids = |plan: &Plan| {
        let own = plan.decorations(0).map(|own| own.note.id.clone());
        own.collect::<Vec<_>>()
    };
    assert_eq!(ids(&plan), ["old-text", "shape", "logo"]);
    assert_eq!(plan.clear(Place::Sheet(0), &[Decoration::Graphics]), 1);
    plan.remove_notes(&["old-text".to_string()]).unwrap();
    assert_eq!(ids(&plan), ["logo"]);
    assert!(plan.remove_notes(&["frame-one".to_string()]).is_err());
    let drawing = drawn(&plan);
    assert_eq!(drawing.schematic.sheets[0].notes.len(), count - 2);
}

#[test]
fn what_no_part_is_connected_to_is_swept_away() {
    let mut schematic = old();
    let main = &mut schematic.sheets[0];
    let Sign::Supply(ground) = ground_symbol("GND") else {
        unreachable!()
    };
    let mut ground = ground.moved(at(60, 62));
    ground.id = "lost-ground".to_string();
    main.symbols.push(ground);
    main.wires.push(wire(at(60, 60), at(60, 62)));
    main.labels.push(label(LabelKind::Local, "LX", at(70, 60)));
    let mut plan = Plan::new(schematic);
    let found: Vec<String> = plan.sweepings(0).into_iter().map(|own| own.what).collect();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.contains(&"the label LX".to_string()), "{found:?}");
    assert_eq!(plan.sweep(0).len(), 2);
    assert_eq!(plan.sweepings(0), []);
    assert!(plan.draw().schematic == old());
}

#[test]
fn what_is_left_when_something_was_swept_away_goes_too() {
    // A label for the sheet above, and one with its name in another group.
    let mut schematic = grouped();
    let main = &mut schematic.sheets[0];
    let frames = main.notes.iter().filter(|own| own.kind == NoteKind::Frame);
    let corners: Vec<Spot> = frames.map(|own| own.area.min).collect();
    for (kind, corner) in [LabelKind::Sheet, LabelKind::Local]
        .into_iter()
        .zip(corners)
    {
        main.labels.push(label(kind, "LOST", corner + at(1, 3)));
    }
    let mut plan = Plan::new(schematic);
    assert_eq!(plan.sweep(0).len(), 2);
    assert_eq!(plan.sweepings(0), []);
}

#[test]
fn a_connection_gets_labels_or_lines_as_asked() {
    let joined = |plan: &Plan| {
        let drawing = drawn(plan);
        assert_eq!(net(&drawing, "R1.2").1, ["R1.2", "R2.1"]);
        drawing.schematic.sheets[0].labels.len()
    };
    let pair = |far: i64| {
        let mut plan = empty();
        for x in [20, 20 + far] {
            add(&mut plan, new("R?", resistor(), at(x, 20)), Place::Sheet(0));
        }
        connect(&mut plan, "R1.2 R2.1");
        plan
    };
    // Near parts have a line, unless somebody wants labels.
    let mut plan = pair(10);
    assert_eq!(joined(&plan), 0);
    plan.set_style(&ends(&plan, "R1.2 R2.1"), LineStyle::Label);
    assert_eq!(joined(&plan), 2);
    // Also when the line is there already.
    let mut plan = Plan::new(pair(10).draw().schematic);
    plan.set_style(&ends(&plan, "R1.2 R2.1"), LineStyle::Label);
    assert_eq!(joined(&plan), 2);
    // Parts far away have labels, unless somebody wants a line.
    let mut plan = pair(60);
    assert_eq!(joined(&plan), 2);
    plan.set_style(&ends(&plan, "R1.2 R2.1"), LineStyle::Line);
    assert_eq!(joined(&plan), 0);
}

/// R1 with walls of parts above and below its second pin.
#[test]
fn a_supply_symbol_lies_on_its_side_where_it_cannot_stand() {
    let mut plan = empty();
    let here = Place::Sheet(0);
    add(&mut plan, new("R?", resistor(), at(20, 20)), here);
    let main = &mut plan.schematic.sheets[0];
    // No room below, enough to the right.
    let shape = |id: &str, from: Spot, to: Spot| Note {
        id: id.to_string(),
        area: Area::between(from, to),
        kind: NoteKind::Picture,
    };
    main.notes.push(shape("below", at(10, 21), at(60, 40)));
    main.notes.push(shape("above", at(22, 2), at(60, 19)));
    power(&mut plan, "GND", "R1.2");
    let drawing = plan.draw();
    assert_eq!(drawing.mistakes, []);
    assert!(drawing.nets.iter().all(|net| net.missed.is_empty()));
    let sheet = &drawing.schematic.sheets[0];
    let ground = sheet.symbols.iter().find(|own| own.lib.power.is_some());
    let pin = ground.unwrap().pins().next().unwrap();
    assert_eq!(pin.out.back(), Way::Right);
}

#[test]
fn a_pin_without_room_says_what_is_in_the_way() {
    let mut schematic = old();
    let main = &mut schematic.sheets[0];
    main.wires.clear();
    main.labels.clear();
    // A frame of lines around the pin at the right.
    let corners = [at(21, 19), at(24, 19), at(24, 21), at(21, 21)];
    let lines = (0..4).map(|index| wire(corners[index], corners[(index + 1) % 4]));
    main.wires.extend(lines);
    main.labels
        .push(label(LabelKind::Local, "GUARD", at(24, 19)));
    let mut plan = Plan::new(schematic);
    name(&mut plan, "SIGNAL_NAME", "R1.2").unwrap();
    let drawing = plan.draw();
    let missed = drawing.nets.iter().flat_map(|net| &net.missed);
    let missed: Vec<(&str, &[String])> = missed.map(|own| (&*own.name, &*own.near)).collect();
    assert_eq!(missed, [("R1.2", &["the line GUARD".to_string()][..])]);
}

#[test]
fn parts_beside_the_groups_of_a_new_sheet_get_their_labels() {
    let mut plan = empty();
    let here = Place::Sheet(0);
    add(&mut plan, new("R?", resistor(), at(20, 20)), here);
    let page = plan.add_sheet(0, "Load", "load.kicad_sch", "Load", None);
    let there = Place::Sheet(plan.schematic().pages[page.unwrap()].sheet);
    add(&mut plan, new("R?", resistor(), at(20, 20)), there);
    name(&mut plan, "EN", "R1.2 R2.1").unwrap();
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R2.1").1, ["R1.2", "R2.1"]);
    assert_eq!(drawing.schematic.sheets[1].labels.len(), 1);
}
