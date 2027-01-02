//! Whether the pins of a part come to lie on their pads, when the factory puts
//! it where the CPL says.
//!
//! JLCPCB takes the drawing that EasyEDA has for the number, puts its origin at
//! the place of the CPL, and turns it by the angle, seen from the side of the
//! part. A footprint on that side is turned as well, so what counts is only how
//! the one lies against the other. Both are compared in the frame of the
//! footprint, which is the same for the front and the back.

use std::f64::consts::TAU;

use super::correct::Placement;
use super::placement::format_number;
use crate::easyeda::{self, LibraryFootprint, PinNames};
use crate::electrical::{is_called_diode, is_diode, Pole};
use crate::footprint::{Drawing, Footprint, PadKind};
use crate::geometry::{rotate_point, Point, Window};

/// The middles of the pads may be this far from those of the pins, in
/// millimetres. On boards that were ordered they are less than 0.1 apart.
const BESIDE_MM: f64 = 0.2;
/// More ink than this towards one pad, in millimetres from the middle, is a mark.
/// The outlines of a part without one are drawn alike at both ends.
const MARK_MM: f64 = 0.05;
/// How long the strokes of a plus sign are, in millimetres.
const SIGN_MM: std::ops::RangeInclusive<f64> = 0.3..=3.0;
const TURNS: [u16; 4] = [0, 90, 180, 270];

/// How a part lies against its footprint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Laid {
    /// Degrees counter-clockwise, as in the CPL.
    pub turn: f64,
    /// From the origin of the footprint to the one of the part.
    pub shift: Point,
}

/// What comes out when the drawing of a part is laid on a footprint. A `shift` is
/// in the footprint.
#[derive(Debug, Clone, PartialEq)]
pub enum Fit {
    Good,
    /// It fits when it is turned by this many degrees more, and moved.
    Turned {
        by: u16,
        shift: Point,
        reason: Reason,
    },
    /// It fits when it is moved. As it is, some pins miss the pads, or they only
    /// lie beside the middle.
    Moved {
        shift: Point,
        misses: bool,
    },
    /// The footprint fits the other way round only.
    Mirrored,
    /// Each pin lies on a pad, but on one with another number, such as this pin
    /// on this pad.
    Renumbered(String, String),
    /// It fits in more than one way, and no number is in both drawings.
    Ambiguous,
    /// Two pads, and only one drawing says which is which.
    MarkedOnce {
        on_board: bool,
    },
    /// The pins that lie on no pad, however it is turned.
    No(Vec<String>),
}

/// How it is known that a part has to be turned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The pins miss the pads.
    Pads,
    /// The pins lie on pads with other numbers.
    Numbers,
    /// The marked one of two pads is at the other end.
    Mark,
}

/// A rule for the file with the corrections of a project, without the parts that
/// it is for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Correction {
    rotation: i64,
    x: f64,
    y: f64,
}

impl std::fmt::Display for Correction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "rotation: {}", self.rotation)?;
        for (name, way) in [("x", self.x), ("y", self.y)] {
            if way != 0.0 {
                write!(f, ", {name}: {}", format_number(way))?;
            }
        }
        Ok(())
    }
}

impl Placement {
    /// The rule that puts the part as `fit` wants it. It takes the place of the
    /// one that is there, so it has all of the way.
    pub fn correction(&self, fit: &Fit) -> Option<Correction> {
        let (turn, shift) = match fit {
            Fit::Turned { by, shift, .. } => (f64::from(*by), *shift),
            Fit::Moved { shift, .. } => (0.0, *shift),
            _ => return None,
        };
        let shift = self.on_board(shift);
        let round = |way: f64| (way * 100.0).round() / 100.0;
        Some(Correction {
            rotation: ((self.laid().turn + turn).round() as i64).rem_euclid(360),
            x: round(self.x_to - self.x_from + shift.x),
            // The y of a position file points up.
            y: round(self.y_to - self.y_from - shift.y),
        })
    }
}

/// `names` are those of the pins in the schematic.
pub fn fit(footprint: &Footprint, names: &PinNames, own: &LibraryFootprint, laid: Laid) -> Fit {
    let board = Sketch::of_footprint(footprint, names);
    let part = Sketch::of_part(own);
    let ways = ways(&board, &part, laid);
    let Some(first) = ways.first() else {
        if is_mirrored(&board, &part, laid) {
            return Fit::Mirrored;
        }
        let now = part.laid(laid, 0);
        let missed = now.lands.iter().filter(|pin| board.under(pin).is_empty());
        return Fit::No(missed.map(|pin| pin.number.clone()).collect());
    };
    if board.lands.len() == 2 && part.lands.len() == 2 {
        let pins = names.values().chain(own.pin_names.values());
        let pins = pins.map(String::as_str);
        let is_diode =
            is_called_diode(&own.letters) || is_diode(&footprint.reference, &footprint.id, pins);
        return of_two(&board, is_diode, &ways, first);
    }
    if let Some(way) = ways.iter().find(|way| way.numbers.are_same()) {
        let is_on_pads = first.by == 0 && !first.misses;
        return way.wanted(match is_on_pads {
            true => Reason::Numbers,
            false => Reason::Pads,
        });
    }
    let alike = ways.iter().filter(|way| way.misses == first.misses).count();
    // A header or an array of resistors is the same from both ends, so its pins
    // can be numbered in any way.
    let is_same = alike > 1 && footprint.reference.starts_with(['J', 'R']);
    match &first.numbers.other {
        Some(_) if !is_same && is_mirrored(&board, &part, laid) => Fit::Mirrored,
        _ if first.by != 0 => first.wanted(Reason::Pads),
        Some((pin, pad)) => Fit::Renumbered(pin.clone(), pad.clone()),
        None if alike == 1 => first.wanted(Reason::Pads),
        None => Fit::Ambiguous,
    }
}

/// Whether the pins lie on the pads with their numbers when the drawing is the
/// other way round.
fn is_mirrored(board: &Sketch, part: &Sketch, laid: Laid) -> bool {
    let ways = ways(board, &part.mirrored(), laid);
    ways.iter().any(|way| way.numbers.are_same())
}

/// Two pads fit in two ways. Numbers do not help: which end of a diode is the
/// first differs from one library to the next.
fn of_two(board: &Sketch, is_diode: bool, ways: &[Way], first: &Way) -> Fit {
    let part = &first.part;
    // The line on a diode is its cathode. On a capacitor one library fills the half
    // at the minus and the next draws a line at the plus, so there ink says nothing
    // about a pole, and can only be compared with other ink.
    let minus = |own: &Sketch| {
        let by_ink = || own.inked_end().filter(|_| is_diode);
        own.minus_end().or_else(by_ink)
    };
    let both = |ends: (Option<Point>, Option<Point>)| ends.0.zip(ends.1);
    let ends =
        both((minus(board), minus(part))).or_else(|| both((board.inked_end(), part.inked_end())));
    if let Some((own, other)) = ends {
        if own.x * other.x + own.y * other.y >= 0.0 {
            return first.wanted(Reason::Pads);
        }
        let mut ways = ways.iter();
        let other = ways.find(|way| way.by == (first.by + 180) % 360);
        return other.unwrap_or(first).wanted(match first.by {
            0 => Reason::Mark,
            _ => Reason::Pads,
        });
    }
    let is_marked = |own: &Sketch| minus(own).or_else(|| own.inked_end()).is_some();
    let is_known = !is_marked(board) && !is_marked(part);
    match first.by {
        0 if !is_known && !board.is_same_both_ways => Fit::MarkedOnce {
            // When both are marked, it is the one that says a pole.
            on_board: minus(board).is_some() || !is_marked(part),
        },
        _ => first.wanted(Reason::Pads),
    }
}

/// A turn after which every pin lies on a pad.
struct Way {
    by: u16,
    /// How far the part has to be moved then, or nothing.
    shift: Point,
    /// Whether the pins lie beside the pads without that.
    misses: bool,
    part: Sketch,
    numbers: Numbers,
}

impl Way {
    fn wanted(&self, reason: Reason) -> Fit {
        let (by, shift, misses) = (self.by, self.shift, self.misses);
        match by {
            0 if shift == Point::new(0.0, 0.0) => Fit::Good,
            0 => Fit::Moved { shift, misses },
            _ => Fit::Turned { by, shift, reason },
        }
    }
}

/// Those that need no move come first, and the smaller turn.
fn ways(board: &Sketch, part: &Sketch, laid: Laid) -> Vec<Way> {
    let ways = TURNS.into_iter().filter_map(|by| {
        let now = part.laid(laid, by);
        let misses = board.meets(&now).is_none();
        let (to, from) = (board.middle(), now.middle());
        let start = match misses {
            true => Point::new(to.x - from.x, to.y - from.y),
            false => Point::new(0.0, 0.0),
        };
        let part = now.moved(start);
        let numbers = board.meets(&part)?;
        let rest = board.apart(&part);
        let shift = Point::new(start.x + rest.x, start.y + rest.y);
        let is_there = shift.x.hypot(shift.y) <= BESIDE_MM;
        Some(Way {
            by,
            shift: match is_there {
                true => Point::new(0.0, 0.0),
                false => shift,
            },
            misses,
            part,
            numbers,
        })
    });
    let mut ways: Vec<Way> = ways.collect();
    ways.sort_by_key(|way| way.misses);
    ways
}

/// The copper of a pad.
#[derive(Clone)]
struct Land {
    number: String,
    pole: Option<Pole>,
    window: Window,
}

impl Land {
    /// Hand-made pads have another size, and are off by some tenths. So the
    /// middle of one has to lie on the other, which is less than half a pad.
    fn meets(&self, other: &Land) -> bool {
        let holds = |own: &Window, at: Point| own.contains_x(at.x) && own.contains_y(at.y);
        holds(&self.window, other.window.center()) || holds(&other.window, self.window.center())
    }
}

/// How the numbers agree where the pads do.
struct Numbers {
    same: usize,
    /// The first pin that lies on another pad than the one of its number.
    other: Option<(String, String)>,
}

impl Numbers {
    fn are_same(&self) -> bool {
        self.same > 0 && self.other.is_none()
    }
}

/// What is compared of a drawing.
struct Sketch {
    lands: Vec<Land>,
    /// Pieces of lines on the silkscreen: the middle, and the length.
    ink: Vec<(Point, f64)>,
    /// The middle of a plus sign on the silkscreen.
    plus: Option<Point>,
    /// The names of the pins say that it works in both directions.
    is_same_both_ways: bool,
}

impl Sketch {
    fn of_footprint(own: &Footprint, names: &PinNames) -> Self {
        let pads = own.pads.iter();
        let pads = pads.filter(|pad| pad.has_copper() && pad.kind != PadKind::Hole);
        let silk = own.drawings.iter().filter(|own| own.layer == "F.SilkS");
        let is_same_both_ways = names.values().any(|name| name == "A1");
        let pole = |number: &str| {
            let name = names.get(number);
            let named = name.and_then(|name| Pole::of_name(name));
            let by_rule = || Pole::of_pad(&own.id, number).filter(|_| !is_same_both_ways);
            named.or_else(by_rule)
        };
        let silk: Vec<&Drawing> = silk.collect();
        Self {
            plus: plus_sign(silk.iter().flat_map(|own| strokes_of(own)).collect()),
            lands: pads
                .map(|pad| Land {
                    number: pad.number.to_uppercase(),
                    pole: pole(&pad.number),
                    window: pad.window(),
                })
                .collect(),
            ink: silk.into_iter().flat_map(ink_of).collect(),
            is_same_both_ways,
        }
    }

    fn of_part(own: &LibraryFootprint) -> Self {
        let pads = own.pads.iter();
        let pads = pads.filter(|pad| pad.kind != easyeda::PadKind::NpThruHole);
        let on_silk = |layer: easyeda::Layer| layer == easyeda::Layer::FrontSilk;
        let mut ink = Vec::new();
        let mut strokes = Vec::new();
        for line in own.lines.iter().filter(|own| on_silk(own.layer)) {
            let ends = [line.start, line.end].map(point);
            ink.extend(along(&ends));
            strokes.push(ends);
        }
        for circle in own.circles.iter().filter(|own| on_silk(own.layer)) {
            ink.push((point(circle.center), TAU * circle.radius));
        }
        for arc in own.arcs.iter().filter(|own| on_silk(own.layer)) {
            ink.extend(along(&[arc.start, arc.mid, arc.end].map(point)));
        }
        for poly in own.polys.iter().filter(|own| on_silk(own.layer)) {
            let corners: Vec<Point> = poly.points.iter().copied().map(point).collect();
            strokes.extend(bar_of(&corners));
            ink.extend(around(corners));
        }
        Self {
            lands: pads
                .map(|pad| Land {
                    number: pad.number.to_uppercase(),
                    pole: own
                        .pin_names
                        .get(&pad.number)
                        .and_then(|name| Pole::of_name(name)),
                    window: Window::around(pad.bounds().map(point).into_iter()),
                })
                .collect(),
            ink,
            plus: plus_sign(strokes),
            is_same_both_ways: false,
        }
    }

    fn mapped(&self, to: impl Fn(Point) -> Point) -> Self {
        let lands = self.lands.iter().map(|land| {
            let corners = land.window.corners().map(&to);
            Land {
                window: Window::around(corners.into_iter()),
                ..land.clone()
            }
        });
        Self {
            lands: lands.collect(),
            ink: self.ink.iter().map(|(at, len)| (to(*at), *len)).collect(),
            plus: self.plus.map(&to),
            is_same_both_ways: self.is_same_both_ways,
        }
    }

    /// As the factory puts it, and turned by some degrees more.
    fn laid(&self, laid: Laid, by: u16) -> Self {
        let turn = laid.turn + f64::from(by);
        self.mapped(|at| {
            let at = rotate_point(at, Point::new(0.0, 0.0), -turn);
            Point::new(at.x + laid.shift.x, at.y + laid.shift.y)
        })
    }

    fn moved(&self, by: Point) -> Self {
        self.mapped(|at| Point::new(at.x + by.x, at.y + by.y))
    }

    fn mirrored(&self) -> Self {
        self.mapped(|at| Point::new(-at.x, at.y))
    }

    /// The middle of all pads together.
    fn middle(&self) -> Point {
        let corners = self.lands.iter().flat_map(|land| land.window.corners());
        Window::around(corners).center()
    }

    /// The pads that a pin lies on.
    fn under(&self, pin: &Land) -> Vec<&Land> {
        self.lands.iter().filter(|land| land.meets(pin)).collect()
    }

    /// The numbers, when every pin of the part lies on a pad.
    fn meets(&self, part: &Sketch) -> Option<Numbers> {
        let mut numbers = Numbers {
            same: 0,
            other: None,
        };
        for pin in &part.lands {
            let pads = self.under(pin);
            let first = pads.first()?;
            if pads.iter().any(|pad| pad.number == pin.number) {
                numbers.same += 1;
            } else if self.lands.iter().any(|pad| pad.number == pin.number) {
                let other = (pin.number.clone(), first.number.clone());
                numbers.other.get_or_insert(other);
            }
            // A number that the board does not have at all says nothing: the
            // legs of a shield are `SH` for one, and `15` for the other.
        }
        Some(numbers)
    }

    /// From the middles of the pins to those of their pads, on average.
    fn apart(&self, part: &Sketch) -> Point {
        let ways = part.lands.iter().filter_map(|pin| {
            let from = pin.window.center();
            let pads = self.under(pin).into_iter().map(|pad| {
                let to = pad.window.center();
                Point::new(to.x - from.x, to.y - from.y)
            });
            pads.min_by(|a, b| a.x.hypot(a.y).total_cmp(&b.x.hypot(b.y)))
        });
        let ways: Vec<Point> = ways.collect();
        let count = ways.len() as f64;
        let sum = |side: fn(&Point) -> f64| ways.iter().map(side).sum::<f64>();
        Point::new(sum(|way| way.x) / count, sum(|way| way.y) / count)
    }

    /// The middle of two pads, and the way from there to the second one.
    fn axis(&self) -> Option<(Point, Point)> {
        let [first, second] = &self.lands[..] else {
            return None;
        };
        let (from, to) = (first.window.center(), second.window.center());
        let half = Point::new((to.x - from.x) / 2.0, (to.y - from.y) / 2.0);
        Some((Point::new(from.x + half.x, from.y + half.y), half))
    }

    /// The way from the middle to the one of two pads that is the minus, when the
    /// pads or a plus sign on the silkscreen say it.
    fn minus_end(&self) -> Option<Point> {
        let (middle, half) = self.axis()?;
        let back = Point::new(-half.x, -half.y);
        if let (Some(one), Some(other)) = (self.lands[0].pole, self.lands[1].pole) {
            if one != other {
                return Some(if one == Pole::Minus { back } else { half });
            }
        }
        let plus = self.plus?;
        let along = (plus.x - middle.x) * half.x + (plus.y - middle.y) * half.y;
        // One in the middle is at neither end.
        let is_at_end = along.abs() > 0.25 * (half.x * half.x + half.y * half.y);
        is_at_end.then_some(if along > 0.0 { back } else { half })
    }

    /// The way from the middle towards the end that has more ink.
    fn inked_end(&self) -> Option<Point> {
        let (middle, half) = self.axis()?;
        let length = half.x.hypot(half.y);
        let along = |at: &Point| ((at.x - middle.x) * half.x + (at.y - middle.y) * half.y) / length;
        let total: f64 = self.ink.iter().map(|(_, len)| len).sum();
        let sum: f64 = self.ink.iter().map(|(at, len)| along(at) * len).sum();
        let ink = sum / total;
        (ink.abs() > MARK_MM).then(|| Point::new(half.x * ink, half.y * ink))
    }
}

/// The middle of the only plus sign: two strokes across each other that share
/// their middle. EasyEDA draws it from lines or from bars, and one stroke may be
/// longer than the other.
fn plus_sign(mut strokes: Vec<[Point; 2]>) -> Option<Point> {
    let way = |own: &[Point; 2]| Point::new(own[1].x - own[0].x, own[1].y - own[0].y);
    let length = |own: &[Point; 2]| way(own).x.hypot(way(own).y);
    strokes.retain(|own| SIGN_MM.contains(&length(own)));
    let middle = |own: &[Point; 2]| {
        let [a, b] = own;
        Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
    };
    let mut signs = strokes.iter().enumerate().flat_map(|(index, one)| {
        let others = strokes[index + 1..].iter();
        let across = others.filter(move |other| {
            let (own, its) = (length(one), length(other));
            let (from, to) = (middle(one), middle(other));
            let turned = (way(one).x * way(other).x + way(one).y * way(other).y) / (own * its);
            own.max(its) <= 2.0 * own.min(its)
                && turned.abs() < 0.1
                && (from.x - to.x).hypot(from.y - to.y) <= 0.05 * own.min(its)
        });
        across.map(move |_| middle(one))
    });
    let first = signs.next()?;
    let is_same = |own: Point| (own.x - first.x).hypot(own.y - first.y) < MARK_MM;
    signs.all(is_same).then_some(first)
}

fn strokes_of(own: &Drawing) -> Vec<[Point; 2]> {
    match (own.kind.as_str(), &own.points[..]) {
        ("line", [from, to]) => vec![[*from, *to]],
        ("poly", corners) => bar_of(corners).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// The line through the middle of a rectangle that is longer than wide.
fn bar_of(corners: &[Point]) -> Option<[Point; 2]> {
    let corners = match corners {
        [first, rest @ .., last] if first == last => &corners[..=rest.len()],
        _ => corners,
    };
    let [a, b, c, d] = corners else {
        return None;
    };
    let length = |from: &Point, to: &Point| (to.x - from.x).hypot(to.y - from.y);
    let middle =
        |from: &Point, to: &Point| Point::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
    let (one, other) = (length(a, b), length(b, c));
    if one > 2.0 * other {
        return Some([middle(d, a), middle(b, c)]);
    }
    (other > 2.0 * one).then(|| [middle(a, b), middle(c, d)])
}

fn ink_of(own: &Drawing) -> Vec<(Point, f64)> {
    match (own.kind.as_str(), &own.points[..]) {
        ("circle", [middle]) => vec![(*middle, TAU * own.sizes.first().unwrap_or(&0.0))],
        ("rect", [a, b]) => around(vec![*a, Point::new(b.x, a.y), *b, Point::new(a.x, b.y)]),
        ("poly", points) => around(points.to_vec()),
        ("line" | "arc", points) => along(points),
        _ => Vec::new(),
    }
}

fn along(points: &[Point]) -> Vec<(Point, f64)> {
    let pieces = points.windows(2).map(|own| {
        let (a, b) = (own[0], own[1]);
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        (middle, (a.x - b.x).hypot(a.y - b.y))
    });
    pieces.collect()
}

fn around(mut points: Vec<Point>) -> Vec<(Point, f64)> {
    points.extend(points.first().copied());
    along(&points)
}

fn point((x, y): (f64, f64)) -> Point {
    Point::new(x, y)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::json;

    use super::*;
    use crate::cpl::{correct, Database, LocalDb, PosFile};
    use crate::footprint::{Pad, Placed};

    const HERE: Point = Point { x: 0.0, y: 0.0 };
    const SOT23: [(&str, f64, f64); 3] =
        [("1", -0.95, -0.95), ("2", -0.95, 0.95), ("3", 0.95, 0.0)];
    const SO8: [(&str, f64, f64); 4] = [
        ("1", -2.5, -1.9),
        ("4", -2.5, 1.9),
        ("5", 2.5, 1.9),
        ("8", 2.5, -1.9),
    ];
    const TWO: [(&str, f64, f64); 2] = [("1", -1.0, 0.0), ("2", 1.0, 0.0)];

    fn footprint(reference: &str, pads: &[(&str, f64, f64)]) -> Footprint {
        let pads = pads.iter().map(|(number, x, y)| Pad {
            number: number.to_string(),
            kind: PadKind::Smd,
            shape: "roundrect".into(),
            at: Point::new(*x, *y),
            turn: 0.0,
            size: (0.9, 0.6),
            offset: HERE,
            drill: None,
            corner: 0.25,
            layers: vec!["F.Cu".into(), "F.Mask".into()],
            parts: Vec::new(),
            net: None,
            pin_name: None,
            pin_type: None,
            usage: None,
        });
        Footprint {
            reference: reference.into(),
            pads: pads.collect(),
            ..Footprint::default()
        }
    }

    /// A line across the part at `x`, as a footprint marks a pad.
    fn bar(x: f64) -> Drawing {
        Drawing {
            kind: "line".into(),
            layer: "F.SilkS".into(),
            points: vec![Point::new(x, -0.5), Point::new(x, 0.5)],
            sizes: vec![0.12],
            is_filled: false,
            text: String::new(),
        }
    }

    /// As EasyEDA has it, in units of 0.254 mm around 4000, 3000.
    fn part(
        pads: &[(&str, f64, f64)],
        silk: &[String],
        names: &[(&str, &str)],
    ) -> LibraryFootprint {
        let unit = |mm: f64, origin: f64| origin + mm / 0.254;
        let pads = pads.iter().map(|(number, x, y)| {
            let (x, y) = (unit(*x, 4000.0), unit(*y, 3000.0));
            format!("PAD~RECT~{x}~{y}~4~2.4~1~~{number}~0~~0~id~0~~Y~0")
        });
        let shapes: Vec<String> = pads.chain(silk.iter().cloned()).collect();
        let pins = names.iter().map(|(number, name)| {
            format!("P~show~0~{number}~0~0~0~id~0^^0~0^^M 0 0~#8D2323^^1~0~0~0~{name}~end^^1~0~0~0~{number}~end^^0~0~0^^0~M 0 0")
        });
        let drawing = json!({
            "dataStr": {"shape": pins.collect::<Vec<_>>()},
            "packageDetail": {
                "title": "own",
                "dataStr": {"head": {"x": 4000, "y": 3000}, "shape": shapes}
            }
        });
        easyeda::convert("C1", &drawing).unwrap()
    }

    /// The dot that EasyEDA draws at a pad.
    fn dot(x: f64) -> String {
        format!("CIRCLE~{}~3000~0.5~1~3~id~0~~", 4000.0 + x / 0.254)
    }

    fn laid(turn: f64) -> Laid {
        Laid { turn, shift: HERE }
    }

    fn lies(footprint: &Footprint, part: &LibraryFootprint, turn: f64) -> Fit {
        fit(footprint, &PinNames::new(), part, laid(turn))
    }

    fn turned(by: u16, reason: Reason) -> Fit {
        let shift = HERE;
        Fit::Turned { by, shift, reason }
    }

    #[test]
    fn a_part_that_has_to_be_turned_says_by_how_much() {
        let board = footprint("Q1", &SOT23);
        let other_way = SOT23.map(|(number, x, y)| (number, -x, -y));
        assert_eq!(lies(&board, &part(&SOT23, &[], &[]), 0.0), Fit::Good);
        let part = part(&other_way, &[], &[]);
        assert_eq!(lies(&board, &part, 0.0), turned(180, Reason::Pads));
        assert_eq!(lies(&board, &part, 90.0), turned(90, Reason::Pads));
        assert_eq!(lies(&board, &part, 180.0), Fit::Good);
    }

    #[test]
    fn where_the_pads_are_the_same_from_both_ends_the_numbers_count() {
        let board = footprint("U1", &SO8);
        let part = part(&SO8, &[], &[]);
        assert_eq!(lies(&board, &part, 0.0), Fit::Good);
        assert_eq!(lies(&board, &part, 180.0), turned(180, Reason::Numbers));
    }

    #[test]
    fn hand_made_pads_may_be_off_by_a_tenth_but_another_package_is_not_the_same() {
        let own = SO8.map(|(number, x, y)| (number, x * 1.04, y));
        let part = part(&SO8, &[], &[]);
        assert_eq!(lies(&footprint("U1", &own), &part, 0.0), Fit::Good);
        let wide = SO8.map(|(number, x, y)| (number, x * 1.6, y));
        let told = lies(&footprint("U1", &wide), &part, 0.0);
        assert_eq!(told, Fit::No(["1", "4", "5", "8"].map(String::from).into()));
    }

    #[test]
    fn a_drawing_with_another_origin_has_to_be_moved() {
        let board = footprint("J1", &SOT23);
        let far = part(&SOT23.map(|(own, x, y)| (own, x, y + 1.3)), &[], &[]);
        let Fit::Moved { shift, misses } = lies(&board, &far, 0.0) else {
            panic!("it is 1.3 mm away");
        };
        assert!(misses && shift.x.abs() < 0.01 && (shift.y + 1.3).abs() < 0.01);
        let near = part(&SOT23.map(|(own, x, y)| (own, x, y + 0.25)), &[], &[]);
        let told = lies(&board, &near, 0.0);
        assert!(matches!(told, Fit::Moved { misses: false, .. }), "{told:?}");
    }

    #[test]
    fn a_mirrored_footprint_fits_at_no_turn() {
        // As pcbcraft saved them before 2026-12-22.
        let old = SO8.map(|(number, x, y)| (number, -x, y));
        let part = part(&SO8, &[], &[]);
        assert_eq!(lies(&footprint("U1", &old), &part, 0.0), Fit::Mirrored);
        // A key with five pins, whose turn is wrong as well.
        let five = [SO8[0], ("2", -2.5, 0.5), SO8[1], SO8[2], SO8[3]];
        let old = five.map(|(number, x, y)| (number, -x, y));
        let part = self::part(&five, &[], &[]);
        assert_eq!(lies(&footprint("J6", &old), &part, 180.0), Fit::Mirrored);
    }

    #[test]
    fn a_header_may_have_other_numbers_on_its_rows() {
        let own = SO8.map(|(number, x, y)| (number, -x, y));
        let told = lies(&footprint("J1", &own), &part(&SO8, &[], &[]), 0.0);
        assert_eq!(told, Fit::Renumbered("1".into(), "8".into()));
    }

    #[test]
    fn names_that_only_one_drawing_has_say_nothing_where_the_pads_do() {
        let named = [("B", -0.95, -0.95), ("E", -0.95, 0.95), ("C", 0.95, 0.0)];
        let board = footprint("Q1", &named);
        assert_eq!(lies(&board, &part(&SOT23, &[], &[]), 0.0), Fit::Good);
        let named = [
            ("A", -2.5, -1.9),
            ("B", -2.5, 1.9),
            ("C", 2.5, 1.9),
            ("D", 2.5, -1.9),
        ];
        let board = footprint("U1", &named);
        assert_eq!(lies(&board, &part(&SO8, &[], &[]), 0.0), Fit::Ambiguous);
    }

    #[test]
    fn the_dot_of_a_coil_counts_and_not_its_numbers() {
        let mut board = footprint("L301", &TWO);
        let plain = part(&TWO, &[], &[]);
        assert_eq!(lies(&board, &plain, 0.0), Fit::Good, "none has a mark");
        let dotted = part(&TWO, &[dot(1.7)], &[]);
        let once = Fit::MarkedOnce { on_board: false };
        assert_eq!(lies(&board, &dotted, 0.0), once);
        board.drawings = vec![bar(-1.7)];
        assert_eq!(lies(&board, &dotted, 0.0), turned(180, Reason::Mark));
        assert_eq!(lies(&board, &dotted, 180.0), Fit::Good);
        assert_eq!(lies(&board, &dotted, 90.0), turned(90, Reason::Pads));
        assert_eq!(lies(&board, &dotted, 270.0), turned(270, Reason::Pads));
        let once = Fit::MarkedOnce { on_board: true };
        assert_eq!(lies(&board, &plain, 0.0), once);
    }

    #[test]
    fn a_diode_with_other_numbers_fits_when_its_cathode_does() {
        let mut board = footprint("D301", &TWO);
        board.drawings = vec![bar(-1.7)];
        // The first pin is the anode here, and it is on the right.
        let swapped = [("2", -1.0, 0.0), ("1", 1.0, 0.0)];
        let part = part(&swapped, &[], &[("1", "A"), ("2", "K")]);
        assert_eq!(lies(&board, &part, 0.0), Fit::Good);
        assert_eq!(lies(&board, &part, 180.0), turned(180, Reason::Mark));
        // The names in the schematic say the same without any silkscreen.
        board.drawings.clear();
        let names = PinNames::from([("1".into(), "K".into()), ("2".into(), "A".into())]);
        assert_eq!(fit(&board, &names, &part, laid(0.0)), Fit::Good);
        let told = fit(&board, &names, &part, laid(180.0));
        assert_eq!(told, turned(180, Reason::Mark));
    }

    #[test]
    fn a_diode_whose_pins_are_plus_and_minus_has_its_cathode_at_the_minus() {
        let mut board = footprint("D5", &TWO);
        board.id = "LED_SMD:LED_0805_2012Metric".into();
        board.drawings = vec![bar(-1.7)];
        let names = PinNames::from([("1".into(), "K".into()), ("2".into(), "A".into())]);
        // Pin 1 is the plus and lies on the right, as EasyEDA has the LED C2296.
        let swapped = [("2", -1.0, 0.0), ("1", 1.0, 0.0)];
        let part = part(&swapped, &[], &[("1", "+"), ("2", "-")]);
        for names in [names, PinNames::new()] {
            assert_eq!(fit(&board, &names, &part, laid(0.0)), Fit::Good);
            let told = fit(&board, &names, &part, laid(180.0));
            assert_eq!(told, turned(180, Reason::Mark));
        }
    }

    #[test]
    fn a_capacitor_that_is_hatched_at_its_minus_has_the_plus_at_pad_1() {
        let mut board = footprint("C1", &TWO);
        board.id = "Capacitor_THT:CP_Radial_D5.0mm_P2.50mm".into();
        board.drawings = vec![bar(1.2), bar(1.3), bar(1.4)];
        let part = part(&TWO, &[], &[("1", "+"), ("2", "-")]);
        assert_eq!(lies(&board, &part, 0.0), Fit::Good);
        assert_eq!(lies(&board, &part, 180.0), turned(180, Reason::Mark));
    }

    /// Two strokes across each other, each from two corners.
    fn plus_sign(x: f64, y: f64) -> Vec<String> {
        let at = |x: f64, y: f64| format!("{} {}", 4000.0 + x / 0.254, 3000.0 + y / 0.254);
        let track = |from: String, to: String| format!("TRACK~0.6~3~~{from} {to}~id~0");
        vec![
            track(at(x - 0.4, y), at(x + 0.4, y)),
            track(at(x, y - 0.6), at(x, y + 0.6)),
        ]
    }

    /// Its half at the other end is filled, as on the electrolytics of EasyEDA.
    fn filled_half(x: f64) -> String {
        let at = |x: f64, y: f64| format!("{} {}", 4000.0 + x / 0.254, 3000.0 + y / 0.254);
        let (from, to) = (at(x * 0.6, -2.0), at(x * 1.6, 0.0));
        format!(
            "SOLIDREGION~3~~M {from} L {to} L {} Z~solid~id~~~~0",
            at(x * 0.6, 2.0)
        )
    }

    #[test]
    fn an_electrolytic_has_its_plus_at_the_sign_and_not_at_the_ink() {
        let mut named = footprint("C1", &TWO);
        named.id = "Capacitor_THT:CP_Radial_D5.0mm_P2.50mm".into();
        // One of somebody's own library says it with a sign, or only with ink.
        let mut signed = footprint("C1", &TWO);
        let stroke = |from: (f64, f64), to: (f64, f64)| Drawing {
            points: vec![Point::new(from.0, from.1), Point::new(to.0, to.1)],
            ..bar(0.0)
        };
        signed.drawings = vec![
            stroke((-1.9, -1.5), (-1.3, -1.5)),
            stroke((-1.6, -1.8), (-1.6, -1.2)),
            bar(1.2),
            bar(1.3),
            bar(1.4),
        ];
        let mut inked = footprint("C1", &TWO);
        inked.drawings = vec![bar(1.2), bar(1.3)];
        let mut silk = plus_sign(-1.0, -1.5);
        silk.push(filled_half(1.0));
        let own = part(&TWO, &silk, &[("1", "1"), ("2", "2")]);
        for board in [&named, &signed, &inked] {
            assert_eq!(lies(board, &own, 0.0), Fit::Good);
            assert_eq!(lies(board, &own, 180.0), turned(180, Reason::Mark));
        }
        // Without a sign nobody knows which pole the ink is at.
        let own = part(&TWO, &[filled_half(1.0)], &[]);
        let once = Fit::MarkedOnce { on_board: true };
        assert_eq!(lies(&named, &own, 0.0), once);
    }

    #[test]
    fn a_plus_sign_is_two_strokes_with_one_middle() {
        let stroke = |x: f64, y: f64, half: (f64, f64)| {
            [(-1.0), 1.0].map(|way| Point::new(x + way * half.0, y + way * half.1))
        };
        let sign = vec![stroke(2.0, 1.0, (0.5, 0.0)), stroke(2.0, 1.0, (0.0, 0.8))];
        assert_eq!(super::plus_sign(sign.clone()), Some(Point::new(2.0, 1.0)));
        // The symbol of a diode, and a sign at both ends.
        let diode = vec![stroke(0.0, 0.0, (0.5, 0.0)), stroke(-0.2, 0.0, (0.0, 0.4))];
        assert_eq!(super::plus_sign(diode), None);
        let other = vec![stroke(-2.0, 1.0, (0.5, 0.0)), stroke(-2.0, 1.0, (0.0, 0.8))];
        assert_eq!(super::plus_sign([sign, other].concat()), None);
        let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 0.2), (0.0, 0.2), (0.0, 0.0)];
        let bar = super::bar_of(&corners.map(|(x, y)| Point::new(x, y)));
        assert_eq!(bar, Some([Point::new(0.0, 0.1), Point::new(1.0, 0.1)]));
    }

    #[test]
    fn a_diode_is_one_whatever_it_is_called_on_the_board() {
        // As EasyEDA has C8598 and, with a line at the cathode only on the board, C2296.
        for reference in ["TVS1", "ZD1", "DS1", "V3"] {
            let mut board = footprint(reference, &TWO);
            board.drawings = vec![bar(-1.7)];
            let mut own = part(&TWO, &[], &[("1", "-"), ("2", "+")]);
            own.letters = "D".into();
            assert_eq!(lies(&board, &own, 0.0), Fit::Good, "{reference}");
            let told = lies(&board, &own, 180.0);
            assert_eq!(told, turned(180, Reason::Mark), "{reference}");
        }
        // The line on a tantalum capacitor is its plus, and on another one the minus.
        let mut board = footprint("C1", &TWO);
        board.drawings = vec![bar(-1.7)];
        let mut own = part(&TWO, &[], &[("1", "-"), ("2", "+")]);
        own.letters = "C".into();
        let once = Fit::MarkedOnce { on_board: false };
        assert_eq!(lies(&board, &own, 0.0), once);
    }

    #[test]
    fn a_clamp_for_both_directions_has_no_wrong_end() {
        let mut board = footprint("D6", &TWO);
        board.drawings = vec![bar(-1.7)];
        let names = PinNames::from([("1".into(), "A1".into()), ("2".into(), "A2".into())]);
        let part = part(&TWO, &[], &[]);
        assert_eq!(fit(&board, &names, &part, laid(0.0)), Fit::Good);
    }

    /// Where the factory puts a pin: it turns the drawing as seen from the side
    /// of the part, and from below left is right.
    fn soldered(placement: &Placement, pin: (f64, f64)) -> Point {
        let own = Point::new(pin.0, pin.1);
        let turned = rotate_point(own, HERE, -placement.rotation_to);
        let x = if placement.bottom {
            -turned.x
        } else {
            turned.x
        };
        Point::new(placement.x_to + x, -placement.y_to + turned.y)
    }

    #[test]
    fn the_correction_brings_every_pin_onto_its_pad_on_both_sides() {
        // Turned and off its origin, so nothing is right by chance.
        let drawn = SOT23.map(|(number, x, y)| (number, y + 1.0, -x));
        let part = part(&drawn, &[], &[]);
        let board = footprint("Q1", &SOT23);
        for (side, turn) in [
            ("top", 0.0),
            ("top", -90.0),
            ("bottom", 0.0),
            ("bottom", 37.0),
        ] {
            let line = format!("Q1,x,SOT-23,10,-20,{turn},{side}");
            let placed = |rule: &str| {
                let pos = PosFile::parse(&format!("Ref,Val,Package,PosX,PosY,Rot,Side\n{line}\n"));
                let table = Database::parse("pattern,rotation\n^none,0\n").unwrap();
                let local = LocalDb::parse(&format!("transformations:\n  - {rule}\n")).unwrap();
                let bom = HashMap::new();
                let (_, mut report) = correct(&table, &local, &pos.unwrap(), &bom).unwrap();
                report.placements.remove(0)
            };
            let first = placed("{ref: [Q1], rotation: 0}");
            let told = fit(&board, &PinNames::new(), &part, first.laid());
            assert!(
                matches!(told, Fit::Turned { .. }),
                "{side} {turn}: {told:?}"
            );
            let correction = first.correction(&told).unwrap();
            let then = placed(&format!("{{ref: [Q1], {correction}}}"));
            assert_eq!(fit(&board, &PinNames::new(), &part, then.laid()), Fit::Good);
            let place = Placed {
                at: Point::new(10.0, 20.0),
                turn,
                on_back: side == "bottom",
            };
            for ((_, x, y), pad) in drawn.iter().zip(&board.pads) {
                let (is, wanted) = (soldered(&then, (*x, *y)), place.on_board(pad.at));
                let apart = (is.x - wanted.x).hypot(is.y - wanted.y);
                assert!(apart < 0.02, "{side} {turn} pad {}: {apart}", pad.number);
            }
        }
    }
}
