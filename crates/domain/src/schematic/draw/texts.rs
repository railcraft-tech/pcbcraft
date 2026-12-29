//! Places for the reference and the value of a symbol.

use super::super::drawn::{drawn, Drawn, Owner};
use super::super::font::Align;
use super::super::place::{Area, Spot, Way, GRID};
use super::super::rules::{clash, Tie, TEXT_GAP, WIDE_GAP};
use super::super::Symbol;
use super::Canvas;

/// From one line of text to the next.
const LINE: i64 = 2 * GRID;

/// Puts the visible fields of symbols beside them, where nothing else is or will
/// be drawn.
pub(super) fn place(canvas: &mut Canvas, kept_free: &[Drawn]) {
    let Canvas {
        sheet, path, fresh, ..
    } = canvas;
    let mut things = drawn(sheet, path);
    things
        .retain(|thing| !matches!(thing.owner, Owner::Field(symbol, _) if fresh.contains(&symbol)));
    things.extend(kept_free.iter().cloned());
    // The second time round, all others have their place.
    for _ in 0..2 {
        for index in fresh.iter() {
            things.retain(
                |thing| !matches!(thing.owner, Owner::Field(symbol, _) if symbol == *index),
            );
            let best = best(&sheet.symbols[*index], *index, path, &things);
            if let Some((symbol, texts)) = best {
                sheet.symbols[*index] = symbol;
                things.extend(texts);
            }
        }
    }
}

/// The symbol with its texts at the best place, and these texts.
fn best(
    symbol: &Symbol,
    index: usize,
    path: &str,
    things: &[Drawn],
) -> Option<(Symbol, Vec<Drawn>)> {
    let fields = symbol.fields.iter().enumerate();
    let shown = fields.filter_map(|(field, own)| Some((field, symbol.shown_text(own, path)?)));
    let shown: Vec<(usize, String)> = shown.collect();
    if shown.is_empty() {
        return None;
    }
    let mut best: Option<(u32, Symbol, Vec<Drawn>)> = None;
    for (cost, rows) in arrangements(symbol, shown.len()) {
        if best.as_ref().is_some_and(|(least, ..)| *least <= cost) {
            continue;
        }
        let mut moved = symbol.clone();
        for ((field, text), row) in shown.iter().zip(rows) {
            put(&mut moved, *field, text, row);
        }
        let mut texts = moved.drawn(index, path);
        texts.remove(0);
        let clashes = texts
            .iter()
            .map(|text| clashes(text, index, things))
            .sum::<u32>();
        let cost = cost + 100 * clashes;
        if best.as_ref().is_none_or(|(least, ..)| cost < *least) {
            best = Some((cost, moved, texts));
        }
    }
    best.map(|(_, symbol, texts)| (symbol, texts))
}

fn clashes(text: &Drawn, index: usize, things: &[Drawn]) -> u32 {
    let Some(area) = text.area() else {
        return 0;
    };
    let near = area.grown(WIDE_GAP);
    let is_near = |thing: &&Drawn| {
        thing
            .area()
            .is_some_and(|area| near.overlaps(area.grown(1)))
    };
    let found = things.iter().filter(is_near).filter(|thing| {
        let is_own = thing.owner == Owner::Symbol(index);
        clash(text, thing, if is_own { Tie::Own } else { Tie::None }).is_some()
    });
    found.count() as u32
}

/// Where a line of text starts, ends, or has its middle.
#[derive(Debug, Clone, Copy)]
struct Row {
    at: Spot,
    across: Align,
}

/// Ways to put a number of lines around a symbol, and how good they are.
fn arrangements(symbol: &Symbol, count: usize) -> Vec<(u32, Vec<Row>)> {
    let pins: Vec<_> = symbol.pins().filter(|pin| !pin.pin.hidden).collect();
    let body = symbol.lib.body(symbol.unit, symbol.style);
    let body = body.map(|body| symbol.turn.area(body).moved(symbol.at));
    let body = body.or_else(|| Area::around(pins.iter().map(|pin| pin.at)));
    let body = body.unwrap_or(Area::between(symbol.at, symbol.at));
    let on = |way: Way| pins.iter().filter(|pin| pin.out == way).count();
    // A side with pins is for wires.
    let side = |way: Way, cost: u32| if on(way) == 0 { cost } else { cost + 20 };
    let is_upright = on(Way::Up) + on(Way::Down) > on(Way::Left) + on(Way::Right);
    let (beside, over) = if is_upright { (0, 4) } else { (6, 0) };

    // Whole steps from the symbol, at least `room` away from the body.
    let out = |edge: i64, origin: i64, room: i64, sign: i64| {
        let distance = (edge - origin) * sign + room;
        origin + sign * (distance + GRID - 1).div_euclid(GRID) * GRID
    };
    let half_line = 7_200;
    let left = out(body.min.x, symbol.at.x, TEXT_GAP, -1);
    let right = out(body.max.x, symbol.at.x, TEXT_GAP, 1);
    let top = out(body.min.y, symbol.at.y, half_line + TEXT_GAP, -1);
    let bottom = out(body.max.y, symbol.at.y, half_line + TEXT_GAP, 1);
    let middle = symbol.at + (body.centre() - symbol.at).on_grid();

    let last = count as i64 - 1;
    let rows = |x: i64, first: i64, across: Align| {
        let row = |line: i64| Row {
            at: Spot::new(x, first + line * LINE),
            across,
        };
        (0..=last).map(row).collect::<Vec<_>>()
    };
    let centred = middle.y - last * LINE / 2;
    let above = top - last * LINE;
    let mut found = vec![
        (side(Way::Right, beside), rows(right, centred, Align::Start)),
        (side(Way::Left, beside + 1), rows(left, centred, Align::End)),
        (side(Way::Up, over), rows(middle.x, above, Align::Centre)),
        (
            side(Way::Down, over + 2),
            rows(middle.x, bottom, Align::Centre),
        ),
        // Corners, where a side has pins only in the middle.
        (over + 5, rows(body.max.x, above, Align::Start)),
        (over + 6, rows(body.min.x, above, Align::End)),
        (over + 7, rows(body.max.x, bottom, Align::Start)),
        (over + 8, rows(body.min.x, bottom, Align::End)),
        (over + 9, rows(right, above, Align::Start)),
        (over + 10, rows(left, above, Align::End)),
        (over + 11, rows(right, bottom, Align::Start)),
        (over + 12, rows(left, bottom, Align::End)),
    ];
    if count > 1 {
        // The reference above, the rest below.
        let mut split = rows(middle.x, bottom - LINE, Align::Centre);
        split[0].at.y = top;
        found.push((side(Way::Up, side(Way::Down, over + 1)), split));
    }
    found.sort_by_key(|(cost, _)| *cost);
    found
}

/// Puts the visible fields of a symbol that lies on its side beyond its body.
pub(super) fn beyond(symbol: &mut Symbol, way: Way) {
    let Some(body) = symbol.lib.body(symbol.unit, symbol.style) else {
        return;
    };
    let body = symbol.turn.area(body).moved(symbol.at);
    let (edge, across) = match way {
        Way::Right => (body.max.x + TEXT_GAP, Align::Start),
        _ => (body.min.x - TEXT_GAP, Align::End),
    };
    let fields = symbol.fields.iter().enumerate();
    let shown = fields.filter_map(|(field, own)| Some((field, symbol.shown_text(own, "")?)));
    let shown: Vec<(usize, String)> = shown.collect();
    for (line, (field, text)) in shown.iter().enumerate() {
        let at = Spot::new(edge, symbol.at.y + line as i64 * LINE);
        put(symbol, *field, text, Row { at, across });
    }
}

/// Writes a field from left to right at a place, however the symbol is turned.
fn put(symbol: &mut Symbol, field: usize, text: &str, row: Row) {
    let mut own = symbol.fields[field].clone();
    own.at = row.at;
    own.is_vertical = symbol.turn.is_sideways();
    own.style.down = Align::Centre;
    own.style.across = Align::Centre;
    if row.across != Align::Centre {
        for across in [Align::Start, Align::End] {
            own.style.across = across;
            let (_, area) = symbol.drawn_field(&own, text);
            if (area.centre().x > row.at.x) == (row.across == Align::Start) {
                break;
            }
        }
    }
    symbol.fields[field] = own;
}
