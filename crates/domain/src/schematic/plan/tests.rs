use std::sync::Arc;

use super::super::draw::tests::{ground_symbol, Dice};
use super::super::test_sheet::*;
use super::super::{
    clusters, flaws, frame, new_flaws, Align, Area, Flaw, FlawKind, Item, LibSymbol, Note,
    NoteKind, Owner, Placed, Sheet, SheetBox, Sign, Style, Turn, Way, WireKind, GRID,
};
use super::*;

pub(super) fn chip() -> LibSymbol {
    let left = ["1:VIN:power_in", "2:EN:input", "3:FB:input"];
    let right = [
        "4:SW:output",
        "5:BOOT",
        "6:PG:open_collector",
        "7:NC:no_connect",
    ];
    LibSymbol {
        fields: fields("U"),
        ..part("Lib:CHIP", &left, &right)
    }
}

pub(super) fn resistor() -> LibSymbol {
    LibSymbol {
        fields: fields("R"),
        ..part("Device:R", &["1"], &["2"])
    }
}

pub(super) fn fields(prefix: &str) -> Vec<super::super::Field> {
    vec![field("Reference", prefix), field("Value", "?")]
}

pub(super) fn new(reference: &str, lib: LibSymbol, spot: Spot) -> NewSymbol {
    NewSymbol {
        lib: Arc::new(lib),
        reference: reference.to_string(),
        at: spot,
        turn: Turn::default(),
        unit: 1,
        fields: vec![("Value".to_string(), "10k".to_string())],
        marks: Marks::default(),
    }
}

/// A main sheet with nothing on it.
pub(super) fn empty() -> Plan {
    let main = Sheet {
        paper: Spot::from_mm(297.0, 210.0),
        file: "main.kicad_sch".to_string(),
        ..Sheet::default()
    };
    Plan::new(project(main, Vec::new()))
}

pub(super) fn supply_sign(name: &str) -> GlobalSign {
    let Sign::Supply(symbol) = ground_symbol(name) else {
        unreachable!()
    };
    GlobalSign::supply(&symbol).unwrap()
}

/// Adds a part that has to fit.
pub(super) fn add(plan: &mut Plan, part: NewSymbol, place: Place) {
    assert!(plan.place(part, place, false).unwrap().is_ok());
}

pub(super) fn ends(plan: &Plan, pins: &str) -> Vec<End> {
    let pins = pins.split_whitespace();
    pins.flat_map(|pin| plan.ends(pin).unwrap()).collect()
}

pub(super) fn connect(plan: &mut Plan, pins: &str) {
    plan.connect(&ends(plan, pins), false).unwrap();
}

pub(super) fn name(plan: &mut Plan, name: &str, pins: &str) -> Result<usize, PlanError> {
    plan.name(&ends(plan, pins), name, None, false)
}

pub(super) fn power(plan: &mut Plan, name: &str, pins: &str) {
    let sign = Some(supply_sign(name));
    plan.name(&ends(plan, pins), name, sign, false).unwrap();
}

/// Draws the plan and looks at the result: everything is connected as planned,
/// and nothing breaks a rule.
pub(super) fn drawn(plan: &Plan) -> Drawing {
    let count = plan.schematic().sheets.len();
    drawn_well(plan, count)
}

/// The same for the first sheets. The others are not nice to look at.
pub(super) fn drawn_well(plan: &Plan, count: usize) -> Drawing {
    let drawing = plan.draw();
    assert_eq!(drawing.mistakes, []);
    for net in &drawing.nets {
        assert_eq!(net.missed, [], "{}", net.name);
    }
    let sheets = drawing.schematic.sheets.iter().take(count);
    for (index, sheet) in sheets.enumerate() {
        let page = drawing.schematic.pages.iter();
        let page = page.clone().find(|page| page.sheet == index).unwrap();
        assert_eq!(flaws(sheet, &page.path), [], "{}", page.name);
    }
    drawing
}

/// The parts on the net of a pin, by their references.
pub(super) fn net(drawing: &Drawing, pin: &str) -> (String, Vec<String>) {
    let plan = Plan::new(drawing.schematic.clone());
    let own = plan.net_of(&ends(&plan, pin)[0]).unwrap();
    let pins = plan.net_ends(own).filter(|end| !end.is_port);
    let mut pins: Vec<String> = pins.map(|end| plan.end_name(end)).collect();
    pins.retain(|pin| !pin.starts_with('#'));
    pins.sort();
    (plan.net_name(own), pins)
}

#[test]
fn a_new_circuit_gets_a_frame_labels_and_supply_symbols() {
    let mut plan = empty();
    let group = plan.add_group(0, "buck", "Buck converter", None).unwrap();
    let here = Place::Group(group);
    add(&mut plan, new("U1", chip(), at(0, 0)), here);
    add(&mut plan, new("R?", resistor(), at(-10, 2)), here);
    add(&mut plan, new("R?", resistor(), at(-10, 8)), here);
    connect(&mut plan, "R1.2 U1.FB");
    connect(&mut plan, "R2.2 U1.3");
    name(&mut plan, "SW", "U1.4").unwrap();
    power(&mut plan, "GND", "R2.1 R1.1");
    let open = |plan: &Plan| -> Vec<String> {
        let ends = plan.open_ends();
        ends.iter().map(|end| plan.end_name(end)).collect()
    };
    // A pin with a name goes somewhere, and one that is made to stay open is fine.
    assert_eq!(open(&plan), ["U1.1", "U1.2", "U1.5", "U1.6"]);
    let left = ends(&plan, "U1.BOOT U1.PG");
    plan.leave_open(&left).unwrap();
    assert_eq!(open(&plan), ["U1.1", "U1.2"]);
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "U1.3").1, ["R1.2", "R2.2", "U1.3"]);
    assert_eq!(net(&drawing, "U1.4"), ("/SW".into(), vec!["U1.4".into()]));
    assert_eq!(net(&drawing, "R1.1").0, "GND");
    let sheet = &drawing.schematic.sheets[0];
    assert_eq!(sheet.no_connects.len(), 2);
    let supplies = sheet.symbols.iter().filter(|own| !own.is_part());
    let supplies: Vec<&str> = supplies.map(|own| own.reference("/main")).collect();
    assert_eq!(supplies, ["#PWR01"], "both are near enough for one");
    let group = drawing.groups[0].unwrap();
    assert!(group.has_room);
    assert!(matches!(sheet.notes[0].kind, NoteKind::Frame));
    assert_eq!(sheet.notes[0].area, group.area);
    // The same plan looks the same again.
    assert!(drawing == plan.draw());
}

#[test]
fn a_net_between_sheets_gets_pins_on_their_boxes() {
    let mut plan = empty();
    let mcu = plan.add_sheet(0, "MCU", "mcu.kicad_sch", "", None).unwrap();
    let usb = plan.add_sheet(0, "USB", "usb.kicad_sch", "", None).unwrap();
    let port = plan
        .add_sheet(usb, "Port", "port.kicad_sch", "", None)
        .unwrap();
    let group = plan.add_group(mcu, "chip", "Chip", None).unwrap();
    add(&mut plan, new("U1", chip(), at(0, 0)), Place::Group(group));
    let group = plan.add_group(port, "plug", "Plug", None).unwrap();
    add(
        &mut plan,
        new("R1", resistor(), at(0, 0)),
        Place::Group(group),
    );
    name(&mut plan, "USB_DP", "U1.SW R1.1").unwrap();
    connect(&mut plan, "U1.EN R1.2");
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R1.1").1, ["R1.1", "U1.4"]);
    assert_eq!(net(&drawing, "R1.2").1, ["R1.2", "U1.2"]);
    let boxes = &drawing.schematic.sheets[0].boxes;
    let pins = |own: &SheetBox| {
        let pins = own
            .pins
            .iter()
            .map(|pin| (pin.name.clone(), pin.shape.as_str()));
        pins.collect::<Vec<_>>()
    };
    // A net without a name is called after a pin that has one.
    assert_eq!(
        pins(&boxes[0]),
        [("U1_EN".into(), "input"), ("USB_DP".into(), "output")]
    );
    assert_eq!(boxes[1].pins.len(), 2);
    // Straight lines join the boxes on the main sheet.
    let wires = &drawing.schematic.sheets[0].wires;
    assert_eq!(
        (wires.len(), drawing.schematic.sheets[0].labels.len()),
        (2, 0)
    );
    assert_eq!(drawing.schematic.sheets[usb].boxes[0].pins.len(), 2);
    let labels = &drawing.schematic.sheets[usb].labels;
    assert!(labels.iter().all(|label| label.kind == LabelKind::Sheet));
}

/// R1 and R2 joined by a line, R3 and R4 by a label, and a ground at R4.
pub(super) fn old() -> Schematic {
    let resistor = |reference: &str, spot: Spot| {
        let mut own = symbol(reference, "10k", &resistor(), spot);
        own.id = format!("old-{reference}");
        own.fields[0].at = spot + Spot::from_mm(0.0, -3.81);
        own.fields[1].at = spot + Spot::from_mm(0.0, 3.81);
        own
    };
    let Sign::Supply(mut ground) = ground_symbol("GND") else {
        unreachable!()
    };
    *ground = ground.moved(at(43, 40));
    ground.id = "old-ground".to_string();
    ground.fields[0].value = "#PWR7".to_string();
    let main = Sheet {
        paper: Spot::from_mm(297.0, 210.0),
        file: "main.kicad_sch".to_string(),
        symbols: vec![
            resistor("R1", at(20, 20)),
            resistor("R2", at(40, 20)),
            resistor("R3", at(20, 40)),
            resistor("R4", at(40, 40)),
            *ground,
        ],
        wires: vec![
            wire(at(22, 20), at(38, 20)),
            wire(at(22, 40), at(25, 40)),
            wire(at(35, 40), at(38, 40)),
            wire(at(42, 40), at(43, 40)),
        ],
        labels: vec![
            label(LabelKind::Local, "MID", at(22, 40)),
            label(LabelKind::Local, "MID", at(35, 40)),
        ],
        no_connects: vec![junction(at(18, 20))],
        ..Sheet::default()
    };
    project(main, Vec::new())
}

#[test]
fn old_and_new_parts_are_joined_and_the_rest_stays_as_it_was() {
    let mut plan = Plan::new(old());
    assert!(plan.draw().schematic == old());
    add(
        &mut plan,
        new("R?", resistor(), at(60, 40)),
        Place::Sheet(0),
    );
    let group = plan.add_group(0, "more", "More", None).unwrap();
    add(
        &mut plan,
        new("R?", resistor(), at(0, 0)),
        Place::Group(group),
    );
    name(&mut plan, "MID", "R5.1 R6.1").unwrap();
    power(&mut plan, "GND", "R6.2");
    let drawing = drawn(&plan);
    let (name, pins) = net(&drawing, "R3.2");
    assert_eq!(
        (&*name, pins),
        (
            "/MID",
            ["R3.2", "R4.1", "R5.1", "R6.1"].map(String::from).to_vec()
        )
    );
    assert_eq!(net(&drawing, "R6.2").1, ["R4.2", "R6.2"]);
    let (old, new) = (&old().sheets[0], &drawing.schematic.sheets[0]);
    assert_eq!(new.symbols[..5], old.symbols[..]);
    assert_eq!(new.wires[..4], old.wires[..]);
    // The next number after that of the old one.
    assert_eq!(new.symbols.last().unwrap().reference("/main"), "#PWR08");
}

#[test]
fn a_part_that_moves_takes_its_connections_along() {
    let mut plan = Plan::new(old());
    let to = Moving {
        at: Some(at(30, 30)),
        turn: Some(Turn::new(90.0, None)),
        place: None,
    };
    let moved = plan.move_part("R1", None, to, false).unwrap();
    assert!(moved.is_ok());
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R1.2").1, ["R1.2", "R2.1"]);
    // The mark goes with its pin.
    assert_eq!(drawing.schematic.sheets[0].no_connects.len(), 1);
    let mark = drawing.schematic.sheets[0].no_connects[0].at;
    assert_eq!(mark, at(30, 32));

    // To a sheet of its own.
    let sheet = plan.add_sheet(0, "Sub", "sub.kicad_sch", "", None).unwrap();
    let group = plan.add_group(sheet, "all", "All", None).unwrap();
    for (reference, x) in [("R2", 0), ("R4", 20)] {
        let to = Moving {
            at: Some(at(x, 0)),
            place: Some(Place::Group(group)),
            ..Moving::default()
        };
        assert!(plan.move_part(reference, None, to, false).unwrap().is_ok());
    }
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R1.2").1, ["R1.2", "R2.1"]);
    assert_eq!(net(&drawing, "R3.2").1, ["R3.2", "R4.1"]);
    assert_eq!(net(&drawing, "R4.2").0, "GND");
    assert_eq!(
        drawing.schematic.sheets[0].symbols.len(),
        2,
        "the ground went too"
    );
}

#[test]
fn the_others_stay_connected_when_a_part_goes() {
    let mut plan = Plan::new(old());
    add(
        &mut plan,
        new("R5", resistor(), at(30, 26)),
        Place::Sheet(0),
    );
    connect(&mut plan, "R5.1 R1.2");
    let plan_with = Plan::new(drawn(&plan).schematic);
    let mut plan = plan_with.clone();
    plan.remove_part("R2", None).unwrap();
    assert_eq!(net(&drawn(&plan), "R1.2").1, ["R1.2", "R5.1"]);
    plan.remove_part("R4", None).unwrap();
    let drawing = drawn(&plan);
    let sheet = &drawing.schematic.sheets[0];
    assert!(sheet.symbols.iter().all(Symbol::is_part));
    assert_eq!(net(&drawing, "R3.2"), ("/MID".into(), vec!["R3.2".into()]));
    let mut plan = plan_with;
    let pins = ends(&plan, "R1.2");
    plan.disconnect(&pins).unwrap();
    plan.leave_open(&pins).unwrap();
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R2.1").1, ["R2.1", "R5.1"]);
    assert_eq!(net(&drawing, "R1.2").1, ["R1.2"]);
}

#[test]
fn names_say_which_net_is_meant() {
    let mut plan = Plan::new(old());
    let sheet = plan.add_sheet(0, "Sub", "sub.kicad_sch", "", None).unwrap();
    let group = plan.add_group(sheet, "sub", "Sub", None).unwrap();
    add(
        &mut plan,
        new("R5", resistor(), at(0, 0)),
        Place::Group(group),
    );
    add(
        &mut plan,
        new("R6", resistor(), at(10, 0)),
        Place::Group(group),
    );
    let error =
        |plan: &mut Plan, own: &str, pins: &str| name(plan, own, pins).unwrap_err().to_string();
    assert_eq!(
        error(&mut plan, "MID", "R5.1"),
        "MID is a net on another sheet: /MID. Use that name to join it, or /Sub/MID for a net of its own on this sheet"
    );
    assert_eq!(
        error(&mut plan, "OUT", "R3.2 R5.1"),
        "R3.2 is on /MID. Take the pin off its net with disconnect first, or join the two nets with force: true"
    );
    assert!(error(&mut plan, "/Sub/IN", "R1.2").starts_with("there is no net /Sub/IN"));
    assert!(error(&mut plan, "D[0..3]", "R5.1").contains("a bus"));
    name(&mut plan, "/Sub/MID", "R5.1").unwrap();
    name(&mut plan, "/MID", "R6.1").unwrap();
    // The other net has the name on that sheet, so this one gets another there.
    let drawing = drawn(&plan);
    assert_eq!(
        net(&drawing, "R5.1"),
        ("/Sub/MID".into(), vec!["R5.1".into()])
    );
    assert_eq!(net(&drawing, "R6.1").1, ["R3.2", "R4.1", "R6.1"]);
    let error = plan.connect(&ends(&plan, "R5.1 R6.1"), false).unwrap_err();
    assert!(error
        .to_string()
        .contains("R6.1 is on /MID, and R5.1 is on /Sub/MID"));
    plan.connect(&ends(&plan, "R5.1 R6.1"), true).unwrap();
    assert_eq!(net(&drawn(&plan), "R5.1").1.len(), 4);
    assert_eq!(
        plan.ends("R9.1").unwrap_err().to_string(),
        "no part 'R9'; known: 'R1', 'R2', 'R3', 'R4', 'R5', 'R6'"
    );
    assert!(plan
        .ends("R1.7")
        .unwrap_err()
        .to_string()
        .starts_with("no pin of R1 '7'"));
}

#[test]
fn a_part_is_not_placed_where_something_is() {
    let mut plan = Plan::new(old());
    let mut place = |part: NewSymbol, force: bool| plan.place(part, Place::Sheet(0), force);
    let crowd = place(new("R7", resistor(), at(20, 21)), false)
        .unwrap()
        .unwrap_err();
    assert_eq!(crowd[0].what, "R1");
    // The pin of one on the line of another would be connected to it.
    let mut upright = new("R7", resistor(), at(30, 22));
    upright.turn = Turn::new(90.0, None);
    let error = place(upright, true).unwrap_err().to_string();
    assert!(error.contains("would lie on a line"), "{error}");
    let error = place(new("R7", resistor(), at(16, 40)), true)
        .unwrap_err()
        .to_string();
    assert!(error.contains("would lie on pin 1 of R3"), "{error}");
    let error = place(new("R4", resistor(), at(60, 60)), true)
        .unwrap_err()
        .to_string();
    assert_eq!(error, "there is a R4 already, Device:R on /");
    assert!(place(new("R7", resistor(), at(20, 21)), true)
        .unwrap()
        .is_ok());
}

/// The sheet Ch is shown twice, with R1 on one page and R2 on the other.
pub(super) fn twice() -> Schematic {
    let mut own = symbol("R1", "10k", &resistor(), at(30, 30));
    own.fields.retain(|field| field.name == "Value");
    own.fields[0].at = at(30, 28);
    own.uses = ["R1", "R2"]
        .iter()
        .zip(["/main/ch1", "/main/ch2"])
        .map(|(reference, path)| super::super::Use::new(path, reference, 1))
        .collect();
    let below = Sheet {
        file: "ch.kicad_sch".to_string(),
        paper: Spot::from_mm(297.0, 210.0),
        symbols: vec![own],
        ..Sheet::default()
    };
    let mut first = sheet_box("Ch1", &[]);
    first.area = first.area.moved(at(10, 10));
    let mut second = sheet_box("Ch2", &[]);
    second.area = second.area.moved(at(40, 10));
    let main = Sheet {
        file: "main.kicad_sch".to_string(),
        paper: Spot::from_mm(297.0, 210.0),
        boxes: vec![first, second],
        ..Sheet::default()
    };
    project(main, vec![below])
}

#[test]
fn a_variant_changes_a_part_on_its_own_page_only() {
    let mut plan = Plan::new(twice());
    let unfitted = Marks {
        dnp: Some(true),
        ..Marks::default()
    };
    let value = |value: &str| vec![("Value".to_string(), value.to_string())];
    let error = plan
        .vary("R1", "Lite", unfitted, &[])
        .unwrap_err()
        .to_string();
    assert!(error.contains("no variant 'Lite'"), "{error}");
    assert!(plan.add_variant("Lite").unwrap());
    assert!(!plan.add_variant("Lite").unwrap());
    assert_eq!(plan.unused_variants(), ["Lite"]);
    for name in ["lite", "", " Lite", "<default>"] {
        assert!(plan.add_variant(name).is_err(), "{name}");
    }
    plan.vary("R2", "Lite", unfitted, &value("22k")).unwrap();
    assert!(plan.unused_variants().is_empty());
    let uses = |plan: &Plan| plan.part("R1").unwrap()[0].symbol.uses.clone();
    let own = uses(&plan);
    assert!(own[0].variants.is_empty());
    assert_eq!(own[1].variants["Lite"].in_words(), "dnp: yes, Value: 22k");

    for (field, why) in [("Footprint", "the same board"), ("MPN", "has no field MPN")] {
        let fields = [(field.to_string(), "x".to_string())];
        let error = plan.vary("R2", "Lite", Marks::default(), &fields);
        let error = error.unwrap_err().to_string();
        assert!(error.contains(why), "{error}");
    }

    // What becomes usual is no difference any more.
    plan.set_fields("R1", &value("22k")).unwrap();
    assert_eq!(uses(&plan)[1].variants["Lite"].in_words(), "dnp: yes");
    let fitted = Marks {
        dnp: Some(false),
        ..Marks::default()
    };
    plan.vary("R2", "Lite", fitted, &[]).unwrap();
    assert!(uses(&plan)[1].variants.is_empty());
    // Nothing in the files would say that there is such a variant.
    assert_eq!(plan.unused_variants(), ["Lite"]);
}

#[test]
fn a_sheet_that_is_shown_twice_has_every_part_twice() {
    let mut plan = Plan::new(twice());
    add(
        &mut plan,
        new("R?", resistor(), at(50, 30)),
        Place::Sheet(1),
    );
    add(
        &mut plan,
        new("R?", resistor(), at(60, 60)),
        Place::Sheet(0),
    );
    connect(&mut plan, "R1.2 R3.1");
    power(&mut plan, "GND", "R3.2");
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R1.2").1, ["R1.2", "R3.1"]);
    assert_eq!(net(&drawing, "R2.2").1, ["R2.2", "R4.1"]);
    assert_eq!(net(&drawing, "R4.2").1, ["R3.2", "R4.2"]);
    let error = plan.connect(&ends(&plan, "R1.1 R5.1"), false).unwrap_err();
    assert!(error.to_string().contains("has to be global"), "{error}");
}

#[test]
fn a_source_gets_its_symbol() {
    let mut plan = empty();
    add(
        &mut plan,
        new("R1", resistor(), at(40, 30)),
        Place::Sheet(0),
    );
    power(&mut plan, "VBUS", "R1.1");
    let open = |plan: &Plan| {
        let own = plan.draw().schematic;
        let nets = Nets::of(&own);
        let open = nets.without_source(&own).into_iter();
        open.map(|net| net.name.clone()).collect::<Vec<_>>()
    };
    assert_eq!(open(&plan), ["VBUS"]);
    let Sign::Supply(mut flag) = ground_symbol("PWR_FLAG") else {
        unreachable!()
    };
    let lib = Arc::make_mut(&mut flag.lib);
    lib.pins[0].kind = PinKind::PowerOut;
    flag.set("Reference", "#FLG");
    // Two pins of one net get one source, as for a name that several pins have.
    let pins = ends(&plan, "R1.1");
    let twice = [pins.clone(), pins.clone()].concat();
    let (chosen, already) = plan.add_sources(&twice, (*flag).clone());
    assert_eq!((chosen, already), (pins.clone(), Vec::new()));
    assert!(open(&plan).is_empty());
    // KiCad does not allow a second one.
    let (chosen, already) = plan.add_sources(&pins, *flag);
    assert_eq!((chosen, already), (Vec::new(), vec!["VBUS".to_string()]));
    let drawing = drawn(&plan);
    let sheet = &drawing.schematic.sheets[0];
    let flag = sheet
        .symbols
        .iter()
        .find(|own| own.value() == "PWR_FLAG")
        .unwrap();
    assert_eq!(flag.reference("/main"), "#FLG01");
    let nets = Nets::of(&drawing.schematic);
    let of = |symbol: usize, pin: usize| nets.net_of(0, Item::Pin(symbol, pin));
    assert_eq!(of(0, 0), of(2, 0));
    assert!(sheet.wires.iter().all(|wire| wire.kind == WireKind::Wire));

    // The part takes it along, but not to another net.
    let mut plan = Plan::new(saved(&drawing));
    let to = Moving {
        at: Some(at(60, 40)),
        ..Moving::default()
    };
    plan.move_part("R1", None, to, false).unwrap().unwrap();
    let count = |plan: &Plan| {
        let own = drawn(plan).schematic.sheets.remove(0).symbols;
        own.iter().filter(|own| own.value() == "PWR_FLAG").count()
    };
    assert_eq!((count(&plan), open(&plan).len()), (1, 0));
    let pin = ends(&plan, "R1.1");
    let error = plan.leave_open(&pin).unwrap_err().to_string();
    assert!(error.contains("R1.1 is connected to VBUS"), "{error}");
    plan.disconnect(&pin).unwrap();
    assert_eq!(count(&plan), 0);
    assert!(plan.disconnect(&pin).is_err(), "it has no net any more");
}

#[test]
fn hidden_supply_pins_join_their_net_without_a_line() {
    let mut lib = chip();
    lib.pins[0].hidden = true;
    lib.pins[0].name = "VCC".to_string();
    let mut plan = empty();
    add(
        &mut plan,
        new("U1", lib.clone(), at(30, 30)),
        Place::Sheet(0),
    );
    add(&mut plan, new("U2", lib, at(60, 30)), Place::Sheet(0));
    let pins = ends(&plan, "U1.1 U2.1");
    assert_eq!(plan.net_of(&pins[0]), plan.net_of(&pins[1]));
    let drawing = drawn(&plan);
    assert_eq!(
        net(&drawing, "U1.1"),
        ("VCC".into(), vec!["U1.1".into(), "U2.1".into()])
    );
}

/// A circuit on several sheets, with parts in groups and at fixed places, and nets
/// that lead anywhere.
fn any_circuit(dice: &mut Dice) -> Plan {
    let mut plan = Plan::new(old());
    let mut places = vec![Place::Sheet(0)];
    let mut pages = vec![0];
    for index in 0..4 {
        let above = pages[dice.below(pages.len() as i64) as usize];
        let (name, file) = (format!("Sheet{index}"), format!("{index}.kicad_sch"));
        pages.push(plan.add_sheet(above, &name, &file, "", None).unwrap());
    }
    for (index, page) in pages.iter().chain(&pages[..2]).enumerate() {
        let group = plan.add_group(*page, &format!("G{index}"), "Group", None);
        places.push(Place::Group(group.unwrap()));
    }
    let pins = any_parts(&mut plan, dice, &places, 24);
    any_nets(&mut plan, dice, pins, "").unwrap();
    plan
}

/// Places parts somewhere, and returns their pins.
fn any_parts(plan: &mut Plan, dice: &mut Dice, places: &[Place], count: i64) -> Vec<End> {
    let mut pins = Vec::new();
    for index in 0..count {
        let place = places[dice.below(places.len() as i64) as usize];
        let spot = Spot::new(20 + dice.below(80), 20 + dice.below(60)).times(GRID);
        let (own, count) = if index % 6 == 0 {
            (new("U?", chip(), spot), 6)
        } else {
            (new("R?", resistor(), spot), 2)
        };
        if let Ok(Ok(id)) = plan.place(own, place, false) {
            let page = plan.first_page(plan.sheet_of(place));
            pins.extend((0..count).map(|pin| End::of(page, &id, pin)));
        }
    }
    pins
}

/// Joins pins with each other, all but the last ones.
fn any_nets(plan: &mut Plan, dice: &mut Dice, mut pins: Vec<End>, prefix: &str) -> Fallible<()> {
    let mut names = 0;
    while pins.len() > 6 {
        let count = 1 + dice.below(4) as usize;
        let own: Vec<End> = (0..count)
            .map(|_| pins.remove(dice.below(pins.len() as i64) as usize))
            .collect();
        names += 1;
        match dice.below(4) {
            0 => plan.name(&own, "GND", Some(supply_sign("GND")), false),
            1 => plan.name(&own, &format!("{prefix}NET{names}"), None, false),
            2 => {
                let sign = GlobalSign::Label(LabelShape::Input);
                plan.name(&own, &format!("{prefix}ALL{names}"), Some(sign), false)
            }
            _ => plan.connect(&own, false),
        }?;
    }
    Ok(())
}

/// A drawing that says what the plan says and breaks no rule, except where a part
/// is placed too near to what is there already.
fn checked(plan: &Plan, seed: u64) -> Drawing {
    let drawing = plan.draw();
    assert_eq!(drawing.mistakes, [], "{seed}");
    let none = Sheet::default();
    for (sheet, own) in drawing.schematic.sheets.iter().enumerate() {
        let before = plan.original().sheets.get(sheet).unwrap_or(&none);
        let (flaws, _) = new_flaws(before, own, plan.path(plan.first_page(sheet)));
        let is_placed_so = |flaw: &Flaw| {
            let owners = [Some(flaw.owner), flaw.other];
            let mut owners = owners.into_iter().flatten();
            let is_drawn = |owner| own.id_of(owner).starts_with("drawn-");
            let is_part = |owner| matches!(owner, Owner::Symbol(_) | Owner::Field(..));
            !owners.clone().any(is_drawn) && owners.any(is_part)
        };
        let flaws: Vec<_> = flaws
            .into_iter()
            .filter(|flaw| flaw.kind != FlawKind::Outside && !is_placed_so(flaw))
            .collect();
        assert_eq!(flaws, [], "{seed}");
    }
    drawing
}

/// A drawing as it comes back from its files.
fn saved(drawing: &Drawing) -> Schematic {
    let mut ids = (1..).map(|id| format!("saved-{id}"));
    let new_id = || ids.next().unwrap_or_default();
    drawing.schematic.with_ids(&old(), new_id).0
}

/// How many lines, signs, and pins without room are in the drawings.
fn counted(drawings: &[Drawing]) -> (usize, usize, usize) {
    let nets = || drawings.iter().flat_map(|drawing| &drawing.nets);
    (
        nets().map(|net| net.lines).sum(),
        nets().map(|net| net.signs).sum(),
        nets().map(|net| net.missed.len()).sum(),
    )
}

#[test]
fn whatever_is_planned_is_connected_as_planned() {
    let drawings = (1..=12).map(|seed| {
        let mut dice = Dice(0x2545_f491_4f6c_dd1d ^ (seed << 24));
        checked(&any_circuit(&mut dice), seed)
    });
    let (lines, signs, missed) = counted(&drawings.collect::<Vec<_>>());
    assert!(
        lines > 50 && signs > 200 && missed < 15,
        "{lines} lines, {signs} signs, {missed} missed"
    );
}

/// The same once more, with the drawing as what is there already.
#[test]
fn whatever_is_added_to_a_drawing_is_connected_as_planned() {
    let drawings = (1..=12).map(|seed| {
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15 ^ (seed << 24));
        let saved = saved(&any_circuit(&mut dice).draw());
        let mut plan = Plan::new(saved.clone());
        assert!(plan.draw().schematic == saved, "{seed}");
        if seed % 2 == 0 {
            let own = plan.add_sheet(0, "Added", "added.kicad_sch", "", None);
            plan.add_group(own.unwrap(), "added", "Added", None)
                .unwrap();
        }
        let groups = (0..plan.groups().len()).map(Place::Group);
        let sheets = (0..plan.schematic().sheets.len()).map(Place::Sheet);
        let places: Vec<Place> = groups.chain(sheets).collect();
        let mut pins = any_parts(&mut plan, &mut dice, &places, 12);
        // The new pins are joined with old ones as well. That is refused for some
        // that have names already.
        let is_old = |end: &&End| {
            let found = plan.symbol_of(end).filter(|_| !pins.contains(end));
            found.is_some_and(|own| own.symbol.lib.pins[end.pin].kind != PinKind::NoConnect)
        };
        let mut old: Vec<End> = plan.net_of.keys().filter(is_old).cloned().collect();
        old.sort_unstable();
        for _ in 0..pins.len().min(12) {
            let pair = [&mut pins, &mut old].map(|ends| {
                let index = dice.below(ends.len() as i64) as usize;
                ends.remove(index)
            });
            let _ = plan.connect(&pair, false);
        }
        for reference in ["R2", "R5", "R7"] {
            let _ = plan.remove_part(reference, None);
        }
        checked(&plan, seed)
    });
    let (lines, signs, missed) = counted(&drawings.collect::<Vec<_>>());
    assert!(
        lines > 10 && signs > 100 && missed < 15,
        "{lines} lines, {signs} signs, {missed} missed"
    );
}

/// The same with what is there: parts move, go, and are taken off their nets.
#[test]
fn whatever_is_changed_in_a_drawing_is_connected_as_planned() {
    let drawings = (1..=12).map(|seed| {
        let mut dice = Dice(0xd1b5_4a32_d192_ed03 ^ (seed << 24));
        let mut plan = Plan::new(saved(&any_circuit(&mut dice).draw()));
        let mut parts: Vec<(String, String, Spot, usize)> = plan
            .symbols()
            .filter(|found| found.symbol.is_part())
            .map(|found| {
                let symbol = found.symbol;
                let reference = symbol.reference(plan.path(found.page)).to_string();
                (reference, symbol.id.clone(), symbol.at, found.page)
            })
            .collect();
        for turn in 0..9 {
            let index = dice.below(parts.len() as i64) as usize;
            let (reference, id, at, page) = parts.remove(index);
            let _ = match turn % 3 {
                0 => plan.disconnect(&[End::of(page, &id, 1)]),
                1 => plan.remove_part(&reference, None),
                _ => {
                    let by = Spot::new(dice.below(16) - 8, dice.below(16) - 8);
                    let to = Moving {
                        at: Some(at + by.times(GRID)),
                        ..Moving::default()
                    };
                    plan.move_part(&reference, None, to, false).map(drop)
                }
            };
        }
        checked(&plan, seed)
    });
    let (lines, signs, missed) = counted(&drawings.collect::<Vec<_>>());
    assert!(
        lines > 5 && signs > 20 && missed < 10,
        "{lines} lines, {signs} signs, {missed} missed"
    );
}

/// The sheet Ch is shown twice, with R1 and R2 on it. On the first page both have
/// the net N of the main sheet, on the second they have one each.
fn joined_once() -> Schematic {
    let mut schematic = twice();
    let below = &mut schematic.sheets[1];
    let mut second = below.symbols[0].clone();
    second.id = "second".to_string();
    second.at = at(30, 40);
    second.fields[0].at = at(30, 38);
    for (used, name) in second.uses.iter_mut().zip(["R3", "R4"]) {
        used.reference = name.to_string();
    }
    below.symbols.push(second);
    for (name, y) in [("A", 30), ("B", 40)] {
        below.wires.push(wire(at(32, y), at(36, y)));
        below.labels.push(label(LabelKind::Sheet, name, at(36, y)));
    }
    let main = &mut schematic.sheets[0];
    for (own, names) in main.boxes.iter_mut().zip([["N", "N"], ["X", "Y"]]) {
        for ((pin, name), row) in ["A", "B"].into_iter().zip(names).zip([2, 5]) {
            let spot = own.area.min + at(0, row);
            own.pins.push(super::super::SheetPin {
                id: format!("{}-{pin}", own.id),
                name: pin.to_string(),
                shape: LabelShape::Passive,
                at: spot,
                out: super::super::Way::Left,
                size: super::super::Style::SIZE,
            });
            main.wires.push(wire(spot - at(4, 0), spot));
            main.labels
                .push(label(LabelKind::Local, name, spot - at(4, 0)));
        }
    }
    schematic
}

#[test]
fn a_sheet_that_is_shown_twice_is_drawn_for_both_pages() {
    let schematic = joined_once();
    let mut plan = Plan::new(schematic.clone());
    // Both are on one net on the first page, which asks for no line below.
    assert_eq!(
        plan.net_of(&ends(&plan, "R1.2")[0]),
        plan.net_of(&ends(&plan, "R3.2")[0])
    );
    add(
        &mut plan,
        new("R?", resistor(), at(70, 60)),
        Place::Sheet(0),
    );
    name(&mut plan, "N", "R5.1").unwrap();
    let drawing = drawn(&plan);
    assert!(drawing.schematic.sheets[1] == schematic.sheets[1]);
    assert_eq!(net(&drawing, "R5.1").1, ["R1.2", "R3.2", "R5.1"]);

    // A part on the sheet joins what it is connected to on the other page too.
    for spot in [at(60, 40), at(60, 60)] {
        add(&mut plan, new("R?", resistor(), spot), Place::Sheet(1));
    }
    let group = plan.add_group(1, "more", "More", None).unwrap();
    let here = Place::Group(group);
    add(&mut plan, new("R?", resistor(), at(0, 0)), here);
    connect(&mut plan, "R3.2 R6.1 R10.1");
    connect(&mut plan, "R1.1 R8.1");
    let drawing = drawn(&plan);
    assert_eq!(
        net(&drawing, "R3.2").1,
        ["R1.2", "R10.1", "R3.2", "R5.1", "R6.1"]
    );
    assert_eq!(net(&drawing, "R4.2").1, ["R11.1", "R4.2", "R7.1"]);
    assert_eq!(net(&drawing, "R2.2").1, ["R2.2"]);
    assert_eq!(net(&drawing, "R2.1").1, ["R2.1", "R9.1"]);
}

#[test]
fn a_pin_without_room_is_reported_for_all_pages_at_once() {
    let mut schematic = twice();
    // A frame of lines around the pin, with no room for a label in it.
    let corners = [at(31, 29), at(34, 29), at(34, 31), at(31, 31)];
    let lines = (0..4).map(|index| wire(corners[index], corners[(index + 1) % 4]));
    schematic.sheets[1].wires.extend(lines);
    let mut plan = Plan::new(schematic);
    add(
        &mut plan,
        new("R?", resistor(), at(60, 30)),
        Place::Sheet(1),
    );
    connect(&mut plan, "R1.2 R3.1");
    let drawing = plan.draw();
    let missed: Vec<String> = drawing
        .nets
        .iter()
        .flat_map(|net| &net.missed)
        .map(|own| own.name.clone())
        .collect();
    assert_eq!(missed, ["R1.2"]);
    assert_eq!(drawing.mistakes, []);
}

#[test]
fn a_net_with_two_names_is_found_by_both() {
    let mut schematic = old();
    let main = &mut schematic.sheets[0];
    main.wires.push(wire(at(25, 40), at(25, 44)));
    main.labels.push(label(LabelKind::Local, "OUT", at(25, 44)));
    // The ground is called VSS as well.
    main.wires.push(wire(at(43, 40), at(48, 40)));
    main.labels
        .push(label(LabelKind::Global, "VSS", at(48, 40)));
    let mut plan = Plan::new(schematic);
    for x in [60, 70, 80] {
        add(&mut plan, new("R?", resistor(), at(x, 40)), Place::Sheet(0));
    }
    name(&mut plan, "OUT", "R5.1").unwrap();
    power(&mut plan, "VSS", "R6.1");
    power(&mut plan, "GND", "R7.1");
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R5.1").1, ["R3.2", "R4.1", "R5.1"]);
    assert_eq!(net(&drawing, "R6.1").1, ["R4.2", "R6.1", "R7.1"]);

    // A name that is forced onto a named net is written there too.
    let pins = ends(&plan, "R4.1");
    assert!(plan.name(&pins, "SUM", None, false).is_err());
    plan.name(&pins, "SUM", None, true).unwrap();
    let drawing = drawn(&plan);
    let labels = drawing.schematic.sheets[0].labels.iter();
    assert_eq!(labels.filter(|label| label.text == "SUM").count(), 1);
    let mut again = Plan::new(drawing.schematic);
    let pins = ends(&again, "R1.2");
    assert_eq!(again.net("SUM"), again.net("/MID"));
    again.name(&pins, "SUM", None, false).unwrap();
}

#[test]
fn a_net_of_one_sheet_becomes_one_of_the_project() {
    let mut plan = Plan::new(old());
    power(&mut plan, "MID", "R3.2");
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R3.2").0, "MID", "the label alone is /MID");
    let supplies = drawing.schematic.sheets[0].symbols.iter();
    let supplies = supplies.filter(|own| own.value() == "MID");
    assert_eq!(supplies.count(), 1, "one for all that is connected");
}

#[test]
fn a_sheet_that_has_a_net_already_is_left_alone() {
    // R1 on the sheet below has its ground through a pin of the box.
    let mut schematic = joined_once();
    schematic.sheets[1].boxes.clear();
    schematic.pages.truncate(2);
    let main = &mut schematic.sheets[0];
    main.boxes.truncate(1);
    main.labels.truncate(1);
    main.wires.truncate(1);
    main.labels[0].kind = LabelKind::Global;
    main.labels[0].way = super::super::Way::Up;
    main.labels[0].text = "GND".to_string();
    let mut plan = Plan::new(schematic.clone());
    add(
        &mut plan,
        new("R?", resistor(), at(70, 60)),
        Place::Sheet(0),
    );
    power(&mut plan, "GND", "R4.1");
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R1.2").1, ["R1.2", "R4.1"]);
    assert!(drawing.schematic.sheets[1] == schematic.sheets[1]);
}

/// Three groups on one sheet: R1 and R2 on the line MID in `Divider`, R3 beside
/// it in `Load`, and R4 below in another `Load`. L1 stands alone.
pub(super) fn grouped() -> Schematic {
    let resistor = |reference: &str, spot: Spot| {
        let mut own = symbol(reference, "10k", &resistor(), spot);
        own.id = format!("old-{reference}");
        own.fields[0].at = spot + Spot::from_mm(0.0, -3.81);
        own.fields[1].at = spot + Spot::from_mm(0.0, 3.81);
        own
    };
    let framed = |name: &str, title: &str, from: Spot, to: Spot| {
        let style = Style::aligned(Align::Start, Align::Centre);
        let frame = Note {
            id: format!("frame-{name}"),
            area: Area::between(from, to),
            kind: NoteKind::Frame,
        };
        let at = from + at(1, 1);
        [frame, Note::text(format!("title-{name}"), title, at, style)]
    };
    let mut notes = framed("one", "Divider", at(8, 8), at(32, 20)).to_vec();
    notes.extend(framed("two", "Load", at(36, 8), at(50, 20)));
    notes.extend(framed("three", "Load", at(8, 26), at(32, 38)));
    let main = Sheet {
        paper: Spot::from_mm(297.0, 210.0),
        file: "main.kicad_sch".to_string(),
        symbols: vec![
            resistor("R3", at(43, 15)),
            resistor("R1", at(13, 15)),
            resistor("L1", at(80, 40)),
            resistor("R2", at(25, 15)),
            resistor("R4", at(20, 33)),
        ],
        wires: vec![wire(at(45, 15), at(48, 15)), wire(at(15, 15), at(23, 15))],
        labels: vec![
            label(LabelKind::Local, "MID", at(17, 15)),
            label(LabelKind::Local, "OUT", at(45, 15)),
        ],
        notes,
        ..Sheet::default()
    };
    project(main, Vec::new())
}

fn frame_of(drawing: &Drawing, id: &str) -> Area {
    let mut notes = drawing.schematic.sheets[0].notes.iter();
    notes.find(|note| note.id == id).unwrap().area
}

#[test]
fn a_frame_on_a_sheet_is_a_group() {
    let schematic = grouped();
    let plan = Plan::new(schematic.clone());
    let names: Vec<&str> = plan.groups().iter().map(|own| own.name.as_str()).collect();
    assert_eq!(names, ["Divider", "Load", "Load (2)"]);
    let parts = |group: &str| {
        let content = plan.content(Place::Group(plan.group(group).unwrap()));
        let symbols = content.symbols.iter().map(|own| own.reference("/main"));
        symbols.collect::<Vec<_>>()
    };
    assert_eq!(parts("Divider"), ["R1", "R2"]);
    assert_eq!(parts("Load (2)"), ["R4"]);
    assert_eq!(plan.content(Place::Sheet(0)).symbols.len(), 1);
    // Nothing changes by that, not even the order of the things.
    let drawing = drawn(&plan);
    assert!(drawing.schematic == schematic);
    assert!(drawing
        .groups
        .iter()
        .flatten()
        .all(|own| own.zero == at(0, 0)));
    // What is put into the frame is in the group.
    assert_eq!(plan.place_at(Place::Sheet(0), at(20, 36)), Place::Group(2));
    assert_eq!(plan.place_at(Place::Sheet(0), at(20, 23)), Place::Sheet(0));
}

#[test]
fn a_frame_grows_and_the_others_give_way() {
    let mut plan = Plan::new(grouped());
    let divider = Place::Group(plan.group("Divider").unwrap());
    // Beyond the edge of the frame, where the next group is.
    add(&mut plan, new("R5", resistor(), at(37, 15)), divider);
    connect(&mut plan, "R5.1 R2.2");
    name(&mut plan, "OUT", "R5.2").unwrap();
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R2.2").1, ["R2.2", "R5.1"]);
    assert_eq!(net(&drawing, "R3.2").1, ["R3.2", "R5.2"]);
    let [divider, load, below] = [0, 1, 2].map(|group| drawing.groups[group].unwrap());
    assert_eq!(divider.area.min, at(8, 8));
    assert!(divider.area.max.x > at(39, 0).x && divider.area.max.y == at(0, 20).y);
    // The next one goes on with everything in it, and the one below stays.
    assert!(load.zero.x > 0 && load.zero.y == 0, "{:?}", load.zero);
    assert_eq!((load.zero.x % (2 * GRID), below.zero), (0, at(0, 0)));
    assert!(load.area.min.x - divider.area.max.x >= 100_000);
    let part = |plan: &Plan| plan.unit("R3", None).unwrap().symbol.at;
    assert_eq!(
        part(&Plan::new(drawing.schematic.clone())),
        at(43, 15) + load.zero
    );
    assert_eq!(frame_of(&drawing, "frame-two"), load.area);
    // The frames and the titles are the ones from before.
    assert_eq!(drawing.schematic.sheets[0].notes.len(), 6);
    assert_eq!(Plan::new(drawing.schematic).groups().len(), 3);
}

#[test]
fn a_part_in_a_group_does_not_touch_the_next_group() {
    let mut plan = Plan::new(grouped());
    let divider = Place::Group(plan.group("Divider").unwrap());
    // Its second pin is where R3 has one until the next group gives way.
    add(&mut plan, new("R5", resistor(), at(43, 15)), divider);
    power(&mut plan, "GND", "R5.2 R2.2");
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R5.2").1, ["R2.2", "R5.2"]);
    assert_eq!(net(&drawing, "R3.2"), ("/OUT".into(), vec!["R3.2".into()]));
}

#[test]
fn a_part_over_the_title_moves_the_title() {
    let mut plan = Plan::new(grouped());
    let place = plan.place_at(Place::Sheet(0), at(12, 9));
    assert!(matches!(place, Place::Group(_)));
    add(&mut plan, new("R5", resistor(), at(12, 9)), place);
    let drawing = drawn(&plan);
    let [own, below] = [0, 2].map(|group| drawing.groups[group].unwrap());
    // It needs a row above, and up to the border there is none, so all of the
    // group goes down.
    assert!(own.area.height() > at(0, 14).y);
    assert_eq!((own.area.min.y, own.zero.x), (at(0, 5).y, 0));
    assert!(own.zero.y > 0);
    assert!(below.area.min.y - own.area.max.y >= 100_000);
    let title = frame_of(&drawing, "title-one");
    assert_eq!(own.area.shared(title), title);
}

#[test]
fn an_empty_group_goes() {
    let mut plan = Plan::new(grouped());
    plan.remove_part("R4", None).unwrap();
    let drawing = drawn(&plan);
    assert_eq!(drawing.groups[2], None);
    assert_eq!(drawing.schematic.sheets[0].notes.len(), 4);
    // A text is still something.
    let text = "Not fitted".to_string();
    plan.write(&text, at(12, 33), 1.27, Place::Group(2));
    assert_eq!(drawn(&plan).schematic.sheets[0].notes.len(), 7);
}

#[test]
fn a_group_is_put_somewhere_else() {
    let mut plan = Plan::new(grouped());
    plan.move_group(1, at(60, 50));
    let drawing = drawn(&plan);
    assert_eq!(drawing.groups[1].unwrap().area.min, at(60, 50));
    assert_eq!(net(&drawing, "R3.2").0, "/OUT");
    let wires = &drawing.schematic.sheets[0].wires;
    assert_eq!(wires[0].ends[0], at(45, 15) + at(24, 42));
}

#[test]
fn a_frame_with_a_line_through_its_edge_is_no_group() {
    let mut schematic = grouped();
    // From R2 to L1, through the edge of the first frame.
    let ends = [at(27, 15), at(27, 18), at(60, 18), at(60, 40), at(78, 40)];
    let lines = ends.windows(2).map(|ends| wire(ends[0], ends[1]));
    schematic.sheets[0].wires.extend(lines.collect::<Vec<_>>());
    let plan = Plan::new(schematic.clone());
    let names: Vec<&str> = plan.groups().iter().map(|own| own.name.as_str()).collect();
    assert_eq!(names, ["Load"], "the line goes through two of them");
    let error = plan.group("Divider").unwrap_err().to_string();
    assert!(error.contains("because a line is over its edge"), "{error}");
    assert!(plan.draw().schematic == schematic);
}

#[test]
fn a_part_beside_the_groups_keeps_away_from_them() {
    let mut plan = Plan::new(grouped());
    let mut place = |spot: Spot| plan.place(new("R?", resistor(), spot), Place::Sheet(0), false);
    let crowd = place(at(51, 15)).unwrap().unwrap_err();
    assert_eq!(crowd[0].what, "the group Load");
    assert!(place(at(60, 15)).unwrap().is_ok());
    // With a group between them, two parts get labels and no line.
    assert!(place(at(20, 23)).unwrap().is_ok());
    assert!(place(at(20, 45)).unwrap().is_ok());
    connect(&mut plan, "R6.1 R7.1");
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R6.1").1, ["R6.1", "R7.1"]);
    let group = frame_of(&drawing, "frame-three");
    let mut wires = drawing.schematic.sheets[0].wires.iter();
    assert!(wires.all(|wire| !Area::between(wire.ends[0], wire.ends[1]).overlaps(group)));
}

#[test]
fn a_net_goes_from_a_group_to_the_sheet_above() {
    let mut schematic = grouped();
    let mut below = std::mem::take(&mut schematic.sheets[0]);
    below.file = "sub.kicad_sch".to_string();
    let mut main = Sheet {
        paper: Spot::from_mm(297.0, 210.0),
        file: "main.kicad_sch".to_string(),
        boxes: vec![sheet_box("Sub", &[])],
        ..Sheet::default()
    };
    main.boxes[0].shift(at(20, 20));
    let mut plan = Plan::new(project(main, vec![below]));
    add(
        &mut plan,
        new("R9", resistor(), at(60, 40)),
        Place::Sheet(0),
    );
    connect(&mut plan, "R9.1 R3.2");
    connect(&mut plan, "R9.2 R1.2");
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R9.1").1, ["R3.2", "R9.1"]);
    assert_eq!(net(&drawing, "R9.2").1, ["R1.2", "R2.1", "R9.2"]);
    // The box can stand in a group as well.
    let mut again = drawing.schematic;
    let area = Area::between(at(12, 14), at(45, 34));
    again.sheets[0].notes.extend(frame(area, "All", "box-"));
    let mut plan = Plan::new(again);
    assert_eq!(plan.groups()[0].name, "All");
    connect(&mut plan, "R9.2 R4.1");
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R4.1").1.len(), 4);
}

#[test]
fn a_box_moves_with_its_connections() {
    let mut schematic = grouped();
    let main = &mut schematic.sheets[0];
    main.boxes
        .push(sheet_box("Sub", &[("IN", at(0, 2)), ("OUT", at(0, 4))]));
    main.boxes[0].shift(at(70, 20));
    let area = main.boxes[0].area;
    // A line to L1 with a label on it, and one that only has a label.
    let [first, second] = [0, 1].map(|pin| main.boxes[0].pins[pin].at);
    main.wires.push(wire(first - at(4, 0), first));
    main.wires.push(wire(first - at(4, 0), at(66, 40)));
    main.wires.push(wire(at(66, 40), at(78, 40)));
    main.wires.push(wire(second - at(2, 0), second));
    main.labels
        .push(label(LabelKind::Local, "OUT", second - at(2, 0)));
    let mut below = Sheet {
        file: "sub.kicad_sch".to_string(),
        paper: Spot::from_mm(297.0, 210.0),
        ..Sheet::default()
    };
    below.labels.push(label(LabelKind::Sheet, "IN", at(10, 10)));
    let mut plan = Plan::new(project(schematic.sheets.remove(0), vec![below]));
    // The parts on the nets of the two pins of the box.
    let nets = |drawing: &Drawing| {
        let nets = Nets::of(&drawing.schematic);
        let symbols = &drawing.schematic.sheets[0].symbols;
        [0, 1].map(|pin| {
            let net = nets.net_of(0, Item::Port(0, pin)).unwrap();
            let pins = nets.pins(net).map(|(_, symbol, _)| symbol);
            let pins = pins.map(|symbol| symbols[symbol].reference("/main").to_string());
            pins.collect::<Vec<String>>()
        })
    };
    let before = nets(&plan.draw());
    assert_eq!(before, [["L1"], ["R3"]]);
    plan.move_box(1, at(100, 50)).unwrap();
    let drawing = drawn(&plan);
    assert_eq!(nets(&drawing), before);
    let own = &drawing.schematic.sheets[0];
    assert_eq!(own.boxes[0].area, area.moved(at(30, 30)));
    let mut wires = own.wires.iter();
    let old = Area::between(at(60, 21), at(69, 39));
    assert!(wires.all(|wire| !Area::between(wire.ends[0], wire.ends[1]).overlaps(old)));
    // In the frame of a group it belongs to the group, which needs more room then.
    plan.move_box(1, at(30, 30)).unwrap();
    let drawing = drawn(&plan);
    assert_eq!(nets(&drawing), before);
    let group = drawing.groups[2].unwrap().area;
    let own = drawing.schematic.sheets[0].boxes[0].area;
    assert_eq!(group.shared(own), own);
    let error = plan.move_box(0, at(1, 1)).unwrap_err().to_string();
    assert_eq!(error, "the main sheet has no box");
}

/// Adds a sheet with one resistor on it, between two pins of `U1`.
fn add_resistor_sheet(plan: &mut Plan, reference: &str, at_: Option<Spot>, pins: [&str; 2]) {
    let file = format!("{reference}.kicad_sch");
    let page = plan.add_sheet(0, reference, &file, "", at_).unwrap();
    let group = plan.add_group(page, reference, "Resistor", None).unwrap();
    let part = new(reference, resistor(), at(0, 0));
    add(plan, part, Place::Group(group));
    for (index, pin) in pins.into_iter().enumerate() {
        let net = format!("{reference}_{index}");
        let ends = format!("U1.{pin} {reference}.{}", index + 1);
        name(plan, &net, &ends).unwrap();
    }
}

#[test]
fn a_new_sheet_stands_beside_the_one_it_is_connected_to() {
    let mut plan = empty();
    let page = plan.add_sheet(0, "MCU", "mcu.kicad_sch", "", None).unwrap();
    let group = plan.add_group(page, "mcu", "MCU", None).unwrap();
    add(&mut plan, new("U1", chip(), at(0, 0)), Place::Group(group));
    let old = saved(&drawn(&plan));
    let area = |drawing: &Drawing, name: &str| {
        let mut boxes = drawing.schematic.sheets[0].boxes.iter();
        boxes.find(|own| own.name == name).unwrap().area
    };

    let mut plan = Plan::new(old.clone());
    add_resistor_sheet(&mut plan, "R1", None, ["4", "6"]);
    let drawing = drawn(&plan);
    assert_eq!(between_boxes(&drawing), [(1, 0), (1, 0)]);
    let (mcu, own) = (area(&drawing, "MCU"), area(&drawing, "R1"));
    assert!(own.min.x > mcu.max.x && own.min.y == mcu.min.y);

    // A place to the left of it is good for straight lines, too.
    let mut plan = Plan::new(old.clone());
    plan.move_box(1, at(50, 20)).unwrap();
    add_resistor_sheet(&mut plan, "R1", Some(at(20, 20)), ["4", "6"]);
    let drawing = drawn(&plan);
    assert_eq!(between_boxes(&drawing), [(1, 0), (1, 0)]);
    assert_eq!(area(&drawing, "R1").min, at(20, 20));

    // Beside a box at the edge of the paper is no room.
    let mut plan = Plan::new(old);
    plan.move_box(1, at(95, 20)).unwrap();
    add_resistor_sheet(&mut plan, "R1", None, ["4", "6"]);
    let drawing = drawn(&plan);
    assert_eq!(between_boxes(&drawing), [(0, 1), (0, 1), (0, 1), (0, 1)]);
}

#[test]
fn a_box_says_what_its_sheet_is_for() {
    let mut plan = empty();
    let power = plan
        .add_sheet(0, "Power", "power.kicad_sch", "", None)
        .unwrap();
    plan.add_sheet(0, "MCU", "mcu.kicad_sch", "", None).unwrap();
    plan.describe(power, "3.3 V from USB-C").unwrap();
    let old = drawn(&plan);
    let said = |drawing: &Drawing| {
        let boxes = drawing.schematic.sheets[0].boxes.iter();
        boxes
            .map(|own| own.description().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(said(&old), ["3.3 V from USB-C", ""]);
    // The same for boxes that are there already.
    let mut plan = Plan::new(saved(&old));
    plan.describe(1, "3.3 V from a battery").unwrap();
    plan.describe(2, "Reads the sensor").unwrap();
    plan.set_title(0, "Logger");
    let new = drawn(&plan);
    assert_eq!(said(&new), ["3.3 V from a battery", "Reads the sensor"]);
    assert_eq!(new.schematic.sheets[0].title, "Logger");
    let error = plan.describe(0, "All of it").unwrap_err().to_string();
    assert_eq!(error, "the main sheet has no box");
    let error = plan.describe(1, &"long ".repeat(13)).unwrap_err();
    assert!(error.to_string().contains("one line of at most 60"));
}

/// The number of lines and labels for each net on the main sheet.
fn between_boxes(drawing: &Drawing) -> Vec<(usize, usize)> {
    let nets = drawing.nets.iter().filter(|net| net.page == 0);
    nets.map(|net| (net.lines, net.signs)).collect()
}

#[test]
fn boxes_in_a_row_face_each_other_in_any_order() {
    // R1 left of U1, and R2 right of it.
    let row = [("R1", 16), ("U1", 50), ("R2", 84)];
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    for order in orders {
        let mut plan = empty();
        for (reference, x) in order.map(|index| row[index]) {
            let file = format!("{reference}.kicad_sch");
            let place = Some(at(x, 20));
            let page = plan.add_sheet(0, reference, &file, "", place).unwrap();
            let group = plan.add_group(page, reference, "Part", None).unwrap();
            let lib = if reference == "U1" {
                chip()
            } else {
                resistor()
            };
            add(
                &mut plan,
                new(reference, lib, at(0, 0)),
                Place::Group(group),
            );
        }
        // The kinds of the pins would put EN and FB to the left, and SW and PG to
        // the right.
        for pins in ["U1.EN R1.1", "U1.SW R1.2", "U1.FB R2.1", "U1.PG R2.2"] {
            connect(&mut plan, pins);
        }
        let drawing = drawn(&plan);
        assert_eq!(between_boxes(&drawing), [(1, 0); 4], "{order:?}");
    }
}

/// The boxes of the sheets between two parts are on the way from one to the other, and
/// nobody can name their pins before they are there.
#[test]
fn a_style_for_pins_on_two_sheets_goes_for_the_boxes_between_them() {
    let two_sheets = || {
        let mut plan = empty();
        for reference in ["R1", "R2"] {
            let file = format!("{reference}.kicad_sch");
            let page = plan.add_sheet(0, reference, &file, "", None).unwrap();
            let place = Place::Sheet(plan.schematic().pages[page].sheet);
            add(&mut plan, new(reference, resistor(), at(20, 20)), place);
        }
        name(&mut plan, "A", "R1.1 R2.1").unwrap();
        name(&mut plan, "B", "R1.2 R2.2").unwrap();
        plan
    };
    let (line, labels) = ((1, 0), (0, 2));
    let mut plan = two_sheets();
    assert_eq!(between_boxes(&drawn(&plan)), [line, line]);
    let old = saved(&drawn(&plan));
    plan.set_style(&ends(&plan, "R1.1 R2.1"), LineStyle::Label);
    assert_eq!(between_boxes(&drawn(&plan)), [labels, line]);
    // What is said of one of them goes for its own sheet.
    let mut plan = two_sheets();
    plan.set_style(&ends(&plan, "R1.1"), LineStyle::Label);
    assert_eq!(between_boxes(&drawn(&plan)), [line, line]);
    // A line that is there already goes.
    let mut plan = Plan::new(old);
    plan.set_style(&ends(&plan, "R1.1 R2.1"), LineStyle::Label);
    let drawing = drawn(&plan);
    assert_eq!(between_boxes(&drawing), [labels]);
    assert_eq!(drawing.schematic.sheets[0].wires.len(), 3);
}

#[test]
fn the_paper_grows_although_a_text_came_with_the_boxes() {
    let with_sheets = |mut plan: Plan| {
        for index in 1..=12 {
            let file = format!("{index}.kicad_sch");
            let own = format!("S{index}");
            plan.add_sheet(0, &own, &file, "", None).unwrap();
            let page = plan.page(&own).unwrap();
            let name = format!("R{index}");
            let sheet = plan.schematic().pages[page].sheet;
            add(
                &mut plan,
                new(&name, resistor(), at(20, 20)),
                Place::Sheet(sheet),
            );
        }
        let drawing = plan.draw();
        let main = &drawing.schematic.sheets[0];
        let page = Area::between(Spot::new(0, 0), main.paper);
        let mut boxes = main.boxes.iter();
        let is_inside = boxes.all(|own| page.holds(own.area.min) && page.holds(own.area.max));
        (main.paper.mm(), is_inside)
    };
    let text = "A legend\n".repeat(20);
    let mut plan = empty();
    plan.write(&text, at(60, 40), 1.27, Place::Sheet(0));
    assert_eq!(with_sheets(plan), ([420.0, 297.0], true));
    // Somebody chose the paper of a sheet with something on it.
    let mut plan = empty();
    plan.write(&text, at(60, 40), 1.27, Place::Sheet(0));
    let plan = Plan::new(saved(&drawn(&plan)));
    assert_eq!(with_sheets(plan).0, [297.0, 210.0]);
}

#[test]
fn a_larger_paper_has_room() {
    let mut schematic = grouped();
    schematic.sheets[0].paper = Spot::from_mm(148.0, 105.0);
    let mut plan = Plan::new(schematic);
    let divider = Place::Group(0);
    add(&mut plan, new("R5", resistor(), at(20, 50)), divider);
    connect(&mut plan, "R5.1 R4.2");
    // The one that has grown stands below the paper, with everything connected.
    let drawing = plan.draw();
    let own = drawing.groups[0].unwrap();
    assert!(!own.has_room && own.area.min.y > Spot::from_mm(0.0, 105.0).y);
    assert_eq!(drawing.mistakes, []);
    assert!(drawing.nets.iter().all(|net| net.missed.is_empty()));
    assert!(drawing.groups[1..]
        .iter()
        .flatten()
        .all(|own| own.zero == at(0, 0)));
    plan.set_paper(0, "A3").unwrap();
    let drawing = drawn(&plan);
    assert!(drawing.groups.iter().flatten().all(|own| own.has_room));
    let error = plan.set_paper(0, "A7").unwrap_err().to_string();
    assert!(error.starts_with("no paper 'A7'"), "{error}");
    // A new sheet has it although less would be enough.
    let page = plan.add_sheet(0, "Sub", "sub.kicad_sch", "", None).unwrap();
    plan.set_paper(page, "A3 portrait").unwrap();
    let group = plan.add_group(page, "G", "Group", None).unwrap();
    add(
        &mut plan,
        new("R6", resistor(), at(0, 0)),
        Place::Group(group),
    );
    let paper = drawn(&plan).schematic.sheets[1].paper;
    assert_eq!(paper, Spot::from_mm(297.0, 420.0));
}

/// A box with a ground pin over a supply pin. Both nets are in the whole project,
/// from symbols on the sheet below too.
fn supplied_box() -> Schematic {
    let ground = |name: &str, at_: Spot| {
        let Sign::Supply(lib) = ground_symbol(name) else {
            unreachable!()
        };
        let mut own = lib.moved(at_);
        own.id = format!("{name}-{}-{}", at_.x, at_.y);
        own
    };
    let mut main = Sheet {
        paper: Spot::from_mm(297.0, 210.0),
        file: "main.kicad_sch".to_string(),
        boxes: vec![sheet_box("Sub", &[("GND", at(0, 2)), ("VCC", at(0, 3))])],
        ..Sheet::default()
    };
    main.boxes[0].shift(at(40, 20));
    let [first, second] = [0, 1].map(|pin| main.boxes[0].pins[pin].at);
    main.wires.push(wire(first - at(4, 0), first));
    main.wires.push(wire(second - at(8, 0), second));
    main.symbols.push(ground("GND", first - at(4, 0)));
    main.symbols.push(ground("VCC", second - at(8, 0)));
    let mut below = Sheet {
        paper: Spot::from_mm(297.0, 210.0),
        file: "sub.kicad_sch".to_string(),
        ..Sheet::default()
    };
    for (name, row) in [("GND", 10), ("VCC", 20)] {
        below.symbols.push(ground(name, at(20, row)));
        below.wires.push(wire(at(12, row), at(20, row)));
        below
            .labels
            .push(label(LabelKind::Sheet, name, at(16, row)));
        let mut part = symbol(&format!("R{row}"), "10k", &resistor(), at(10, row));
        part.id = format!("r{row}");
        below.symbols.push(part);
    }
    project(main, vec![below])
}

#[test]
fn a_supply_pin_of_a_box_keeps_its_symbol_when_the_box_moves() {
    let mut plan = Plan::new(supplied_box());
    plan.move_box(1, at(60, 40)).unwrap();
    let drawing = drawn_well(&plan, 1);
    let sheet = &drawing.schematic.sheets[0];
    for (pin, name) in ["GND", "VCC"].into_iter().enumerate() {
        let port = Item::Port(0, pin);
        let clusters = clusters(sheet, "/main");
        let own = clusters.iter().find(|own| own.contains(&port)).unwrap();
        let mut symbols = own.iter().filter_map(|item| match item {
            Item::Pin(symbol, _) => Some(sheet.symbols[*symbol].value()),
            _ => None,
        });
        assert_eq!(symbols.next(), Some(name));
    }
}

/// The clusters of a sheet that have a pin of its first box in them, as the
/// names of their labels and supply symbols.
fn at_ports(sheet: &Sheet) -> Vec<Vec<String>> {
    let clusters = clusters(sheet, "/main");
    let ports = 0..sheet.boxes[0].pins.len();
    let at_port = ports.map(|pin| {
        let mut own = clusters.iter();
        let own = own.find(|own| own.contains(&Item::Port(0, pin))).unwrap();
        let names = own.iter().filter_map(|item| match item {
            Item::Pin(symbol, _) => Some(sheet.symbols[*symbol].value().to_string()),
            Item::Label(label) => Some(sheet.labels[*label].text.clone()),
            _ => None,
        });
        names.collect()
    });
    at_port.collect()
}

#[test]
fn a_box_loses_a_pin_whose_label_is_gone() {
    // Nothing is left on the ground net of the sheet below.
    let mut plan = Plan::new(supplied_box());
    plan.remove_part("R10", None).unwrap();
    // The steps after it can still use the pin.
    assert_eq!(plan.end_name(&ends(&plan, "Sub.GND")[0]), "Sub.GND");
    let drawing = drawn_well(&plan, 1);
    let sheet = &drawing.schematic.sheets[0];
    assert_eq!(at_ports(sheet), [["VCC"]]);
    assert_eq!((sheet.symbols.len(), sheet.wires.len()), (1, 1));

    // A part that comes back finds the pin where it was.
    let below = Place::Sheet(1);
    add(&mut plan, new("R11", resistor(), at(40, 10)), below);
    power(&mut plan, "GND", "R11.1");
    plan.net_of(&ends(&plan, "Sub.GND")[0]).unwrap();
    assert_eq!(
        drawn_well(&plan, 1).schematic.sheets[0].boxes[0].pins.len(),
        1
    );

    // A pin that had no label before the plan is no work of the plan.
    let mut old = supplied_box();
    old.sheets[1].labels.remove(0);
    let mut plan = Plan::new(old);
    plan.remove_part("R20", None).unwrap();
    let own = &drawn_well(&plan, 1).schematic.sheets[0].boxes[0].pins;
    assert_eq!(
        own.iter().map(|pin| &*pin.name).collect::<Vec<_>>(),
        ["GND"]
    );
}

/// Two parts on the main sheet and one below, on one net through a box.
fn led_through() -> Schematic {
    let mut plan = empty();
    let page = plan.add_sheet(0, "Sub", "sub.kicad_sch", "", None).unwrap();
    let group = plan.add_group(page, "sub", "Below", None).unwrap();
    let above = plan.add_group(0, "main", "Above", None).unwrap();
    for (reference, group, row) in [("R1", above, 0), ("R2", above, 8), ("R3", group, 0)] {
        add(
            &mut plan,
            new(reference, resistor(), at(0, row)),
            Place::Group(group),
        );
    }
    add(
        &mut plan,
        new("R4", resistor(), at(0, 8)),
        Place::Group(group),
    );
    name(&mut plan, "SDA", "R1.1 R2.1 R3.1").unwrap();
    connect(&mut plan, "R4.1 R3.1");
    connect(&mut plan, "R1.2 R3.2");
    saved(&drawn(&plan))
}

#[test]
fn the_pin_of_a_box_has_a_name_and_can_go() {
    let old = led_through();
    let mut plan = Plan::new(old.clone());
    let error = plan.ends("Sub.SCL").unwrap_err().to_string();
    assert!(error.contains("no pin of the box of /Sub/"), "{error}");
    let error = plan.ends("Sup.SDA").unwrap_err().to_string();
    assert!(error.contains("no part 'Sup'"), "{error}");
    let port = ends(&plan, "Sub.SDA");
    let error = plan.disconnect(&port).unwrap_err().to_string();
    assert!(error.contains("delete(\"Sub.SDA\")"), "{error}");
    assert!(plan.leave_open(&port).is_err());

    plan.remove_port(&port[0]).unwrap();
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R1.1").1, ["R1.1", "R2.1"]);
    assert_eq!(
        net(&drawing, "R3.1"),
        ("/Sub/SDA".into(), vec!["R3.1".into(), "R4.1".into()])
    );
    let [main, below] = [0, 1].map(|sheet| &drawing.schematic.sheets[sheet]);
    assert_eq!(main.boxes[0].pins.len(), 1);
    let up = below
        .labels
        .iter()
        .filter(|label| label.kind == LabelKind::Sheet);
    assert_eq!(up.count(), 1);
    // The other net still goes through the box.
    assert_eq!(net(&drawing, "R1.2").1, ["R1.2", "R3.2"]);

    // The pin of a box can be put on a net like any other.
    let mut plan = Plan::new(old);
    add(
        &mut plan,
        new("R5", resistor(), at(60, 60)),
        Place::Sheet(0),
    );
    connect(&mut plan, "Sub.SDA R5.2");
    let drawing = drawn(&plan);
    assert_eq!(net(&drawing, "R5.2").1.len(), 5);
}

#[test]
fn a_new_sheet_has_no_pins_to_name_yet() {
    let mut plan = empty();
    plan.add_sheet(0, "Sub", "sub.kicad_sch", "", None).unwrap();
    let error = plan.ends("Sub.SDA").unwrap_err().to_string();
    assert!(error.contains("is a new sheet"), "{error}");
}

#[test]
fn a_box_gets_another_size_and_other_places_for_its_pins() {
    let shape = |size: Option<Spot>, left: &[&str], right: &[&str]| BoxShape {
        size,
        sides: [left, right].map(|names| names.iter().map(|name| name.to_string()).collect()),
    };
    let sides = |own: &SheetBox| {
        [Way::Left, Way::Right].map(|way| {
            let mut pins: Vec<_> = own.pins.iter().filter(|pin| pin.out == way).collect();
            pins.sort_by_key(|pin| pin.at.y);
            pins.iter().map(|pin| pin.name.clone()).collect::<Vec<_>>()
        })
    };
    let old = supplied_box();
    let mut plan = Plan::new(old.clone());
    let corner = old.sheets[0].boxes[0].area.min;
    plan.shape_box(1, shape(Some(at(20, 8)), &["VCC"], &["GND"]))
        .unwrap();
    let drawing = drawn_well(&plan, 1);
    let sheet = &drawing.schematic.sheets[0];
    let own = &sheet.boxes[0];
    assert_eq!(own.area, Area::between(corner, corner + at(20, 8)));
    assert_eq!(sides(own), [["VCC"], ["GND"]]);
    assert_eq!(own.pins[0].at, corner + at(20, 1));
    assert_eq!(at_ports(sheet), [["GND"], ["VCC"]]);

    // Only another order, and a size that is too small for the pins.
    let mut plan = Plan::new(old.clone());
    plan.shape_box(1, shape(Some(at(1, 1)), &["VCC"], &[]))
        .unwrap();
    let drawing = drawn_well(&plan, 1);
    let own = &drawing.schematic.sheets[0].boxes[0];
    assert_eq!(sides(own), [vec!["VCC", "GND"], vec![]]);
    assert!(own.area.width() > at(2, 0).x && own.area.height() == at(0, 4).y);

    let mut plan = Plan::new(old);
    assert!(plan.shape_box(1, shape(None, &["SDA"], &[])).is_err());
    assert!(plan.shape_box(1, shape(None, &["GND"], &["GND"])).is_err());

    // A new box takes the size when it is drawn.
    let mut plan = empty();
    let page = plan
        .add_sheet(0, "Sub", "sub.kicad_sch", "", Some(at(20, 20)))
        .unwrap();
    plan.shape_box(page, shape(Some(at(20, 12)), &[], &[]))
        .unwrap();
    add(
        &mut plan,
        new("R1", resistor(), at(60, 20)),
        Place::Sheet(0),
    );
    let group = plan.add_group(page, "sub", "Below", None).unwrap();
    add(
        &mut plan,
        new("R2", resistor(), at(0, 0)),
        Place::Group(group),
    );
    connect(&mut plan, "R1.1 R2.1");
    let own = drawn(&plan).schematic.sheets[0].boxes[0].area;
    assert_eq!(own, Area::between(at(20, 20), at(40, 32)));
    let mut plan = empty();
    let page = plan.add_sheet(0, "Sub", "sub.kicad_sch", "", None).unwrap();
    assert!(plan.shape_box(page, BoxShape::default()).is_err());
}
