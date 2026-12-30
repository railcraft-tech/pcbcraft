use super::super::test_sheet::*;
use super::super::{LibSymbol, WireKind};
use super::*;

/// The nets with more than one pin, as `name: pins`.
fn joined(schematic: &Schematic) -> Vec<String> {
    let nets = Nets::of(schematic);
    let mut found = Vec::new();
    for index in 0..nets.nets.len() {
        let pins = nets.pins(index).filter_map(|(page, symbol, pin)| {
            let page = &schematic.pages[page];
            let symbol = &schematic.sheets[page.sheet].symbols[symbol];
            let number = &symbol.lib.pins[pin].number;
            let reference = symbol.reference(&page.path);
            symbol.is_part().then(|| format!("{reference}.{number}"))
        });
        let mut pins: Vec<String> = pins.collect();
        pins.sort();
        if pins.len() > 1 {
            found.push(format!("{}: {}", nets.nets[index].name, pins.join(" ")));
        }
    }
    found.sort();
    found
}

fn resistor() -> LibSymbol {
    part("Device:R", &["1"], &["2"])
}

/// Resistors in a row, 10 steps apart. Pin 2 of each is 6 steps before pin 1
/// of the next.
fn row(count: i64) -> Sheet {
    let symbols = (0..count).map(|index| {
        symbol(
            &format!("R{}", index + 1),
            "1k",
            &resistor(),
            at(10 * index, 0),
        )
    });
    Sheet {
        symbols: symbols.collect(),
        ..Sheet::default()
    }
}

#[test]
fn wires_connect_where_they_end() {
    let mut sheet = row(3);
    sheet.wires = vec![
        wire(at(2, 0), at(5, 0)),
        wire(at(5, 0), at(8, 0)),
        // This one ends in the middle of another wire and passes a pin.
        wire(at(12, 0), at(12, 5)),
        wire(at(10, 3), at(20, 3)),
        wire(at(18, 0), at(18, 3)),
    ];
    assert_eq!(
        joined(&project(sheet.clone(), vec![])),
        ["Net-(R1-Pad2): R1.2 R2.1"]
    );
    sheet.junctions = vec![junction(at(12, 3)), junction(at(18, 3))];
    assert_eq!(
        joined(&project(sheet, vec![])),
        ["Net-(R1-Pad2): R1.2 R2.1", "Net-(R2-Pad2): R2.2 R3.1"]
    );
}

#[test]
fn a_name_connects_on_its_sheet_and_a_global_one_everywhere() {
    let mut main = row(2);
    main.labels = vec![
        label(LabelKind::Local, "A", at(-2, 0)),
        label(LabelKind::Local, "A", at(12, 0)),
        label(LabelKind::Global, "BUSY", at(2, 0)),
    ];
    main.boxes = vec![sheet_box("One", &[])];
    let mut below = row(2);
    for (index, name) in ["R11", "R12"].into_iter().enumerate() {
        below.symbols[index].fields[0].value = name.to_string();
    }
    below.labels = vec![
        label(LabelKind::Local, "A", at(-2, 0)),
        label(LabelKind::Global, "BUSY", at(12, 0)),
    ];
    let ground = supply(Power::Global);
    main.symbols.push(symbol("#PWR1", "GND", &ground, at(8, 0)));
    below
        .symbols
        .push(symbol("#PWR2", "GND", &ground, at(2, 0)));
    below
        .symbols
        .push(symbol("#PWR3", "GND", &supply(Power::Local), at(8, 0)));
    assert_eq!(
        joined(&project(main, vec![below])),
        ["/A: R1.1 R2.2", "BUSY: R1.2 R12.2", "GND: R11.2 R12.1 R2.1"]
    );
}

#[test]
fn a_sheet_pin_goes_with_the_label_of_its_name() {
    let mut main = row(1);
    main.boxes = vec![
        sheet_box("One", &[("OUT", at(5, 0)), ("EN", at(5, 1))]),
        sheet_box("Two", &[("OUT", at(5, 2)), ("EN", at(5, 1))]),
    ];
    main.wires = vec![wire(at(2, 0), at(5, 0))];
    let mut below = row(2);
    below.labels = vec![
        label(LabelKind::Sheet, "OUT", at(-2, 0)),
        label(LabelKind::Sheet, "EN", at(12, 0)),
    ];
    for symbol in &mut below.symbols {
        let name = symbol.fields[0].value.clone();
        symbol.uses = ["one", "two"]
            .into_iter()
            .enumerate()
            .map(|(index, page)| {
                let (path, name) = (format!("/main/{page}"), format!("{name}0{}", index + 1));
                super::super::Use::new(&path, &name, 1)
            })
            .collect();
    }
    assert_eq!(
        joined(&project(main, vec![below])),
        ["/One/EN: R201.2 R202.2", "/One/OUT: R1.2 R101.1"]
    );
}

#[test]
fn a_bus_leads_its_members_into_a_sheet() {
    let mut main = row(3);
    main.boxes = vec![sheet_box("One", &[("D[0..1]", at(5, 9))])];
    main.wires = vec![
        line(at(5, 9), at(20, 9), WireKind::Bus),
        line(at(2, 9), at(2, 8), WireKind::Entry),
        line(at(7, 9), at(8, 8), WireKind::Entry),
        wire(at(8, 8), at(8, 0)),
    ];
    main.labels = vec![
        label(LabelKind::Local, "DATA[4..5]", at(20, 9)),
        label(LabelKind::Local, "DATA5", at(8, 4)),
        // Not on the bus.
        label(LabelKind::Local, "D0", at(18, 0)),
    ];
    let mut below = row(2);
    below.symbols[0].fields[0].value = "R11".to_string();
    below.symbols[1].fields[0].value = "R12".to_string();
    below.labels = vec![
        label(LabelKind::Sheet, "D[0..1]", at(3, 5)),
        label(LabelKind::Local, "D0", at(-2, 0)),
        label(LabelKind::Local, "D1", at(12, 0)),
    ];
    below.wires = vec![line(at(3, 5), at(9, 5), WireKind::Bus)];
    assert_eq!(joined(&project(main, vec![below])), ["/DATA5: R12.2 R2.1"]);
}

#[test]
fn pins_of_one_part_can_be_joined_inside() {
    let mut lib = part("Switch:SW", &["1:A", "2:B"], &["1:A", "3:NC:no_connect"]);
    let sheet = |lib: &LibSymbol| {
        let mut sheet = row(1);
        sheet.symbols.push(symbol("SW1", "", lib, at(4, 0)));
        // Pin 3 is on the wire but stays open.
        sheet.wires = vec![wire(at(6, 1), at(6, 9)), wire(at(2, 0), at(6, 1))];
        sheet.labels = vec![label(LabelKind::Local, "X", at(6, 0))];
        sheet
    };
    let nets = |lib: &LibSymbol| joined(&project(sheet(lib), vec![]));
    assert_eq!(nets(&lib), ["Net-(SW1-A): R1.2 SW1.1"]);
    lib.joins_same_numbers = true;
    assert_eq!(nets(&lib), ["/X: R1.2 SW1.1 SW1.1"]);
    lib.joins_same_numbers = false;
    lib.jumpers = vec![vec!["1".to_string(), "2".to_string()]];
    assert_eq!(nets(&lib), ["/X: R1.2 SW1.1 SW1.1 SW1.2"]);
}

#[test]
fn nets_without_a_name_are_called_after_a_pin() {
    let mut lib = part("X:U", &["1:IN", "2:IN"], &["[3-5]:OUT", "6"]);
    lib.pins[0].portion.unit = 1;
    lib.pins[2].portion.unit = 2;
    let mut sheet = row(1);
    sheet.symbols.push(symbol("U1", "", &lib, at(4, 0)));
    let names = |sheet: Sheet| {
        let nets = Nets::of(&project(sheet, vec![])).nets;
        nets.into_iter().map(|net| net.name).collect::<Vec<_>>()
    };
    assert_eq!(
        names(sheet.clone()),
        [
            "unconnected-(R1-Pad1)",
            "Net-(R1-Pad2)",
            "unconnected-(U1A-IN-Pad2)",
            "unconnected-(U1-Pad6)",
        ]
    );
    sheet.symbols[1].unit = 2;
    assert!(names(sheet).contains(&"unconnected-(U1B-OUT-Pad3)".to_string()));
    assert_eq!(unit_letter(28), "AB");
}
