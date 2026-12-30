//! Small schematics for tests.

use std::sync::Arc;

use super::*;

/// A spot at a multiple of 2.54 mm.
pub fn at(x: i64, y: i64) -> Spot {
    Spot::new(x, y).times(2 * GRID)
}

/// A symbol with pins to the left and the right, 1 is the first on the left:
/// each side is `number:name:kind` for one row after the other, 2.54 mm apart.
pub fn part(id: &str, left: &[&str], right: &[&str]) -> LibSymbol {
    let pin = |spec: &str, spot: Spot, out: Way| {
        let mut words = spec.split(':');
        let number = words.next().unwrap_or_default().to_string();
        let name = words.next().unwrap_or("~").to_string();
        let kind = words.next().and_then(PinKind::parse);
        LibPin {
            number,
            name,
            kind: kind.unwrap_or(PinKind::Passive),
            at: spot,
            out,
            length: 2 * GRID,
            hidden: false,
            portion: Portion::default(),
            name_size: Style::SIZE,
            number_size: Style::SIZE,
            others: Vec::new(),
            usual: None,
        }
    };
    let rows = |specs: &[&str], x: i64, out: Way| {
        let pins = specs.iter().enumerate();
        let pins = pins.map(|(row, spec)| pin(spec, at(x, row as i64), out));
        pins.collect::<Vec<_>>()
    };
    let height = left.len().max(right.len()) as i64;
    let mut pins = rows(left, -2, Way::Left);
    pins.extend(rows(right, 2, Way::Right));
    let area = Area::between(at(-1, 0), at(1, height - 1)).grown(GRID);
    LibSymbol {
        id: id.to_string(),
        pins,
        strokes: vec![Stroke {
            area,
            portion: Portion::default(),
        }],
        name_offset: 5_080,
        shows_names: true,
        shows_numbers: true,
        ..LibSymbol::default()
    }
}

/// A power symbol with its pin at the origin.
pub fn supply(kind: Power) -> LibSymbol {
    let mut lib = part("power:GND", &["1::power_in"], &[]);
    lib.power = Some(kind);
    lib.pins[0].at = Spot::default();
    lib
}

pub fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.to_string(),
        value: value.to_string(),
        at: Spot::default(),
        is_vertical: false,
        style: Style::aligned(Align::Centre, Align::Centre),
        hidden: false,
        shows_name: false,
    }
}

/// A symbol on every page of its sheet. Its reference is the same on all.
pub fn symbol(reference: &str, value: &str, lib: &LibSymbol, spot: Spot) -> Symbol {
    Symbol {
        id: format!("{reference}-{}-{}", spot.x, spot.y),
        lib_id: lib.id.clone(),
        lib: Arc::new(lib.clone()),
        at: spot,
        turn: Turn::default(),
        unit: 1,
        style: 1,
        fields: vec![field("Reference", reference), field("Value", value)],
        uses: Vec::new(),
        dnp: false,
        in_bom: true,
        on_board: true,
        in_pos: true,
    }
}

pub fn wire(from: Spot, to: Spot) -> Wire {
    line(from, to, WireKind::Wire)
}

pub fn line(from: Spot, to: Spot, kind: WireKind) -> Wire {
    Wire {
        id: format!("{}-{}-{}-{}", from.x, from.y, to.x, to.y),
        ends: [from, to],
        kind,
    }
}

pub fn label(kind: LabelKind, text: &str, spot: Spot) -> Label {
    Label {
        id: format!("{text}-{}-{}", spot.x, spot.y),
        kind,
        text: text.to_string(),
        at: spot,
        way: Way::Right,
        shape: LabelShape::Passive,
        size: Style::SIZE,
    }
}

pub fn junction(spot: Spot) -> Mark {
    Mark {
        id: format!("{}-{}", spot.x, spot.y),
        at: spot,
    }
}

/// The box of the page with this name, with pins at the given spots.
pub fn sheet_box(name: &str, pins: &[(&str, Spot)]) -> SheetBox {
    let pins = pins.iter().map(|(name, spot)| SheetPin {
        id: format!("pin-{name}"),
        name: name.to_string(),
        shape: LabelShape::Passive,
        at: *spot,
        out: Way::Left,
        size: Style::SIZE,
    });
    SheetBox {
        id: name.to_lowercase(),
        name: name.to_string(),
        file: format!("{}.kicad_sch", name.to_lowercase()),
        area: Area::between(at(0, 0), at(10, 10)),
        pins: pins.collect(),
        fields: Vec::new(),
        fitting: Fitting::default(),
        variants: BTreeMap::new(),
    }
}

/// A project of a main sheet and the sheets for its boxes, in their order. The
/// last sheet serves all boxes that are left.
pub fn project(main: Sheet, below: Vec<Sheet>) -> Schematic {
    let mut pages = vec![Page {
        path: "/main".to_string(),
        name: "/".to_string(),
        number: "1".to_string(),
        sheet: 0,
        parent: None,
    }];
    for (index, sheet_box) in main.boxes.iter().enumerate() {
        pages.push(Page {
            path: format!("/main/{}", sheet_box.id),
            name: format!("/{}/", sheet_box.name),
            number: (index + 2).to_string(),
            sheet: (index + 1).min(below.len()),
            parent: Some((0, sheet_box.id.clone())),
        });
    }
    let mut sheets = vec![main];
    sheets.extend(below);
    Schematic {
        sheets,
        pages,
        ..Schematic::default()
    }
}
