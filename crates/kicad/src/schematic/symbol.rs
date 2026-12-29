//! The definition of a symbol, as a library has it and as sheets keep it.

use std::hash::{DefaultHasher, Hash, Hasher};

use pcbcraft_domain::schematic::{
    units, Align, Area, Field, LibPin, LibSymbol, PinKind, Portion, Power, Spot, Stroke, Style, Way,
};

use crate::net::{atom_at, children, head, SExpr};
use crate::sexp_util::{child, child_atom, number_at};

/// A definition that does not extend another one. `id` is what it is called.
pub(crate) fn lib_symbol(expr: &SExpr, id: &str) -> LibSymbol {
    let names = child(expr, "pin_names");
    let offset = names.and_then(|names| number_at(child(names, "offset")?, 1));
    let hides = |form: Option<&SExpr>| form.is_some_and(|form| flag(form, "hide") == Some(true));
    let mut lib = LibSymbol {
        id: id.to_string(),
        power: child(expr, "power").map(|form| match atom_at(form, 1) {
            Some("local") => Power::Local,
            _ => Power::Global,
        }),
        name_offset: units(offset.unwrap_or(0.508)),
        shows_names: !hides(names),
        shows_numbers: !hides(child(expr, "pin_numbers")),
        joins_same_numbers: flag(expr, "duplicate_pin_numbers_are_jumpers") == Some(true),
        is_not_in_bom: flag(expr, "in_bom") == Some(false),
        is_not_on_board: flag(expr, "on_board") == Some(false),
        is_not_in_pos: flag(expr, "in_pos_files") == Some(false),
        jumpers: child(expr, "jumper_pin_groups").map_or(Vec::new(), |groups| {
            let groups = children(groups).iter().skip(1);
            groups
                .map(words)
                .filter(|group| !group.is_empty())
                .collect()
        }),
        ..LibSymbol::default()
    };
    let mut look = DefaultHasher::new();
    for item in children(expr) {
        match head(item) {
            Some("property") => lib.fields.extend(field(item, true)),
            Some("symbol") => {
                let portion = portion(atom_at(item, 1).unwrap_or_default());
                for item in children(item) {
                    draw(item, portion, &mut lib);
                    look_of(item, &mut look);
                }
            }
            _ => {
                draw(item, Portion::default(), &mut lib);
                look_of(item, &mut look);
            }
        }
    }
    lib.look = look.finish();
    lib
}

/// What is drawn, but for what [`LibSymbol`] has already.
fn look_of(item: &SExpr, look: &mut DefaultHasher) {
    fn whole(item: &SExpr, look: &mut DefaultHasher) {
        match item {
            // Different programs write 2.540 and 2.54.
            SExpr::Atom(word) => match word.parse::<f64>() {
                Ok(number) => (number + 0.0).to_bits().hash(look),
                Err(_) => word.hash(look),
            },
            SExpr::List(items) => {
                items.len().hash(look);
                items.iter().for_each(|item| whole(item, look));
            }
        }
    }
    match head(item) {
        Some("pin") => atom_at(item, 2).hash(look),
        Some(
            "arc" | "bezier" | "circle" | "polyline" | "rectangle" | "text" | "text_box" | "image",
        ) => whole(item, look),
        _ => {}
    }
}

/// `R_1_2` is unit 1 in body style 2.
fn portion(name: &str) -> Portion {
    let mut numbers = name.rsplit('_').map(|number| number.parse().unwrap_or(0));
    let style = numbers.next().unwrap_or(0);
    Portion {
        unit: numbers.next().unwrap_or(0),
        style,
    }
}

fn draw(item: &SExpr, portion: Portion, lib: &mut LibSymbol) {
    if head(item) == Some("pin") {
        lib.pins.extend(pin(item, portion));
        return;
    }
    let pieces = open_line(item).unwrap_or_else(|| drawn_area(item, true).into_iter().collect());
    let pieces = pieces.into_iter().map(|area| Stroke { area, portion });
    lib.strokes.extend(pieces);
}

/// The pieces of a line that does not close, such as the arrow of a LED. There
/// is room beside them.
fn open_line(item: &SExpr) -> Option<Vec<Area>> {
    if head(item) != Some("polyline") {
        return None;
    }
    let points = children(child(item, "pts")?).iter();
    let points: Vec<Spot> = points.filter_map(|point| spot(point, true)).collect();
    let is_closed = points.first() == points.last();
    let pieces = points.windows(2);
    let pieces = pieces.map(|ends| Area::between(ends[0], ends[1]));
    (!is_closed).then(|| pieces.collect())
}

fn pin(expr: &SExpr, portion: Portion) -> Option<LibPin> {
    let at = child(expr, "at")?;
    let into = Way::at_angle(number_at(at, 3).unwrap_or(0.0));
    let named = |name: &str| child(expr, name);
    let size = |form: Option<&SExpr>| style(form.and_then(|form| child(form, "effects"))).size;
    Some(LibPin {
        number: child_atom(expr, "number").unwrap_or_default().to_string(),
        name: child_atom(expr, "name").unwrap_or_default().to_string(),
        kind: PinKind::parse(atom_at(expr, 1)?)?,
        at: spot(at, true)?,
        out: into.back(),
        length: units(number_at(child(expr, "length")?, 1)?),
        hidden: flag(expr, "hide") == Some(true),
        portion,
        name_size: size(named("name")),
        number_size: size(named("number")),
        others: others(expr),
        usual: None,
    })
}

/// The other uses that a pin can be set to: their names, and what it is then.
fn others(pin: &SExpr) -> Vec<(String, PinKind)> {
    let items = children(pin).iter();
    let items = items.filter(|item| head(item) == Some("alternate"));
    let others = items.filter_map(|item| {
        let kind = PinKind::parse(atom_at(item, 2)?);
        Some((
            atom_at(item, 1)?.to_string(),
            kind.unwrap_or(PinKind::Unspecified),
        ))
    });
    others.collect()
}

/// `(property "Name" "Value" …)`. Libraries have y up, sheets have it down.
pub(crate) fn field(expr: &SExpr, y_up: bool) -> Option<Field> {
    let at = child(expr, "at")?;
    let effects = child(expr, "effects");
    let hides = |form: Option<&SExpr>| form.is_some_and(|form| flag(form, "hide") == Some(true));
    // Before KiCad 8 the name can be `private "Name"`.
    let first = 1 + usize::from(atom_at(expr, 1) == Some("private"));
    Some(Field {
        name: atom_at(expr, first)?.to_string(),
        value: atom_at(expr, first + 1).unwrap_or_default().to_string(),
        at: spot(at, y_up)?,
        is_vertical: !Way::at_angle(number_at(at, 3).unwrap_or(0.0)).is_horizontal(),
        style: style(effects),
        hidden: child_atom(expr, "hide") == Some("yes") || hides(effects),
        shows_name: child_atom(expr, "show_name") == Some("yes"),
    })
}

/// How `(effects …)` lets a text look.
pub(super) fn style(effects: Option<&SExpr>) -> Style {
    let mut style = Style::aligned(Align::Centre, Align::Centre);
    let Some(effects) = effects else {
        return style;
    };
    if let Some(font) = child(effects, "font") {
        let size = child(font, "size").and_then(|size| number_at(size, 1));
        style.size = size.map_or(style.size, units);
        style.bold = flag(font, "bold") == Some(true);
    }
    for word in child(effects, "justify").map(words).unwrap_or_default() {
        match word.as_str() {
            "left" => style.across = Align::Start,
            "right" => style.across = Align::End,
            "top" => style.down = Align::Start,
            "bottom" => style.down = Align::End,
            _ => {}
        }
    }
    style
}

/// The extent of a line, an arc, a circle, a rectangle, a text, or a picture.
pub(super) fn drawn_area(expr: &SExpr, y_up: bool) -> Option<Area> {
    let named = |name: &str| spot(child(expr, name)?, y_up);
    match head(expr)? {
        "rectangle" => Some(Area::between(named("start")?, named("end")?)),
        "polyline" | "bezier" | "rule_area" => {
            let line = child(expr, "polyline").unwrap_or(expr);
            let points = children(child(line, "pts")?).iter();
            Area::around(points.filter_map(|point| spot(point, y_up)))
        }
        "circle" => {
            let radius = units(number_at(child(expr, "radius")?, 1)?);
            let centre = named("center")?;
            Some(Area::between(centre, centre).grown(radius))
        }
        "arc" => Some(arc_area(named("start")?, named("mid")?, named("end")?)),
        "text" => {
            let at = child(expr, "at")?;
            let angle = number_at(at, 3).unwrap_or(0.0);
            let is_vertical = !Way::at_angle(angle).is_horizontal();
            let text = atom_at(expr, 1)?;
            let ink = style(child(expr, "effects")).ink(text);
            let ink = if is_vertical { ink.turned() } else { ink };
            Some(ink.moved(spot(at, y_up)?))
        }
        "text_box" | "table_cell" => {
            let at = named("at")?;
            let size = child(expr, "size").and_then(|size| spot(size, y_up));
            Some(Area::between(
                at,
                size.map_or_else(|| named("end"), |size| Some(at + size))?,
            ))
        }
        "table" => {
            let cells = children(child(expr, "cells")?).iter();
            cells
                .filter_map(|cell| drawn_area(cell, y_up))
                .reduce(Area::with)
        }
        _ => None,
    }
}

/// The box around an arc through three points.
fn arc_area(start: Spot, mid: Spot, end: Spot) -> Area {
    let ends = Area::between(start, end).with(Area::between(mid, mid));
    let (ax, ay) = ((mid.x - start.x) as f64, (mid.y - start.y) as f64);
    let (bx, by) = ((end.x - start.x) as f64, (end.y - start.y) as f64);
    let twice = 2.0 * (ax * by - ay * bx);
    if twice.abs() < 1.0 {
        return ends;
    }
    let (a, b) = (ax * ax + ay * ay, bx * bx + by * by);
    let centre = ((by * a - ay * b) / twice, (ax * b - bx * a) / twice);
    let radius = centre.0.hypot(centre.1);
    // The side of the line from the start to the end that the arc is on.
    let side = |x: f64, y: f64| (bx * y - by * x).signum();
    let far = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)]
        .map(|(x, y)| (centre.0 + x * radius, centre.1 + y * radius));
    let far = far
        .into_iter()
        .filter(|(x, y)| side(*x, *y) == side(ax, ay));
    let far = far.map(|(x, y)| start + Spot::new(x.round() as i64, y.round() as i64));
    Area::around(far).map_or(ends, |area| ends.with(area))
}

/// `(name x y …)`. Libraries have y up, sheets have it down.
pub(super) fn spot(expr: &SExpr, y_up: bool) -> Option<Spot> {
    let (x, y) = (number_at(expr, 1)?, number_at(expr, 2)?);
    Some(Spot::from_mm(x, if y_up { -y } else { y }))
}

/// `(name yes)`, `(name no)`, or the bare word of older files.
pub(super) fn flag(expr: &SExpr, name: &str) -> Option<bool> {
    let is_word = |item: &SExpr| matches!(item, SExpr::Atom(word) if word == name);
    match child(expr, name) {
        Some(form) => Some(atom_at(form, 1) != Some("no")),
        None => children(expr).iter().skip(1).any(is_word).then_some(true),
    }
}

/// The bare words and strings of a form, without its name.
pub(super) fn words(expr: &SExpr) -> Vec<String> {
    let skip = usize::from(matches!(head(expr), Some("justify" | "members")));
    let items = children(expr).iter().skip(skip);
    let words = items.filter_map(|item| match item {
        SExpr::Atom(word) => Some(word.clone()),
        SExpr::List(_) => None,
    });
    words.collect()
}
