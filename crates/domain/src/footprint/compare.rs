//! What a footprint has in another way than the one it was made from: one on
//! the board and that of the library, or a copy and its original.

use std::collections::{BTreeMap, BTreeSet};

use super::{Drawing, Footprint, Pad, PadKind};
use crate::geometry::{rotate_point, Point};
use crate::names::natural;

/// KiCad rounds what it writes, and more so after it turned a part. No factory
/// sees anything this small.
const SAME_MM: f64 = 0.005;
const SAME_DEGREES: f64 = 0.05;
const SAME_CORNER: f64 = 0.005;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Differences {
    /// How all pads lie when each is at a wrong place, such as "mirrored".
    pub whole: Option<String>,
    /// Pads that a part would not fit on, one text each.
    pub pads: Vec<String>,
    /// The first of these pads, in the footprint that is looked at.
    pub first_pad: Option<(String, Point)>,
    /// What changes only the look, or the solder: one text each.
    pub looks: Vec<String>,
}

impl Differences {
    pub fn is_empty(&self) -> bool {
        self.pads.is_empty() && self.looks.is_empty()
    }
}

/// Where the two footprints are, as the texts say it.
struct Places {
    own: &'static str,
    wanted: &'static str,
}

/// `board` and `library` are the same footprint, as each of the two has it.
pub fn differences(board: &Footprint, library: &Footprint) -> Differences {
    let places = Places {
        own: "on the board",
        wanted: "in the library",
    };
    compare(board, library, &places)
}

/// What was changed in a copy of a footprint.
pub fn changes(copy: &Footprint, original: &Footprint) -> Differences {
    let places = Places {
        own: "in the copy",
        wanted: "in the original",
    };
    compare(copy, original, &places)
}

/// How many drawings a copy has on each layer that the original does not have.
pub fn added_drawings(copy: &Footprint, original: &Footprint) -> BTreeMap<String, usize> {
    let mut layers = BTreeMap::new();
    for (drawing, is_of_copy) in unmatched(&copy.drawings, &original.drawings) {
        if is_of_copy {
            *layers.entry(drawing.layer.clone()).or_default() += 1;
        }
    }
    layers
}

/// Which of the footprints are drawn the same, by their places in the list. The
/// largest group comes first.
pub fn alike(footprints: &[&Footprint]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (index, own) in footprints.iter().enumerate() {
        let is_same = |group: &&mut Vec<usize>| changes(own, footprints[group[0]]).is_empty();
        match groups.iter_mut().find(is_same) {
            Some(group) => group.push(index),
            None => groups.push(vec![index]),
        }
    }
    groups.sort_by_key(|group| std::cmp::Reverse(group.len()));
    groups
}

/// What `one` has in another way than `other`.
fn compare(one: &Footprint, other: &Footprint, places: &Places) -> Differences {
    let mut found = Differences::default();
    let pairs = paired(&one.pads, &other.pads, &|at| at);
    for (own, wanted) in &pairs {
        match (own, wanted) {
            (Some(own), Some(wanted)) => {
                let fit = fit_of(own, wanted);
                if !fit.is_empty() {
                    found.add_pad(own, format!("{} {}", name(own), fit.join(", ")));
                }
                let look = look_of(one, own, wanted, places);
                if !look.is_empty() {
                    let text = format!("{} {}", name(own), look.join(", "));
                    found.looks.push(text);
                }
            }
            (Some(own), None) => {
                found.add_pad(own, format!("{} is not {}", name(own), places.wanted));
            }
            (None, Some(wanted)) => {
                let text = format!("{} is missing {}", name(wanted), places.own);
                found.add_pad(wanted, text);
            }
            (None, None) => {}
        }
    }
    found.whole = moved_as_a_whole(&one.pads, &other.pads);
    found.looks.extend(drawings(one, other, places));
    found
}

impl Differences {
    fn add_pad(&mut self, pad: &Pad, text: String) {
        if self.first_pad.is_none() {
            self.first_pad = Some((pad.number.clone(), pad.at));
        }
        self.pads.push(text);
    }
}

/// What a text calls a pad. Not every one has a number.
pub(super) fn name(pad: &Pad) -> String {
    let at = place(pad.at);
    match (pad.number.is_empty(), pad.kind) {
        (false, _) => format!("pad {}", pad.number),
        (true, PadKind::Hole) => format!("the hole at {at}"),
        (true, _) => format!("the pad without a number at {at}"),
    }
}

fn place(at: Point) -> String {
    // Not "-0.00".
    let round = |mm: f64| (mm * 100.0).round() / 100.0 + 0.0;
    format!("{:.2},{:.2}", round(at.x), round(at.y))
}

type Pair<'a> = (Option<&'a Pad>, Option<&'a Pad>);

/// The pads with the same number, each with the closest one. `on_board` says
/// where a pad of the library is expected.
fn paired<'a>(
    board: &'a [Pad],
    library: &'a [Pad],
    on_board: &dyn Fn(Point) -> Point,
) -> Vec<Pair<'a>> {
    let numbers: BTreeSet<&str> = board
        .iter()
        .chain(library)
        .map(|pad| pad.number.as_str())
        .collect();
    let mut numbers: Vec<&str> = numbers.into_iter().collect();
    numbers.sort_by_cached_key(|number| natural(number));
    let mut pairs = Vec::new();
    for number in numbers {
        // A hole never stands for a pad with paste, though both have no number.
        for is_hole in [false, true] {
            let is_wanted =
                |pad: &&Pad| pad.number == number && (pad.kind == PadKind::Hole) == is_hole;
            let mut left: Vec<&Pad> = board.iter().filter(is_wanted).collect();
            for wanted in library.iter().filter(is_wanted) {
                let expected = on_board(wanted.at);
                let distance = |own: &&Pad| far(own.at, expected);
                let closest = (0..left.len())
                    .min_by(|&a, &b| distance(&left[a]).total_cmp(&distance(&left[b])));
                pairs.push((closest.map(|index| left.remove(index)), Some(wanted)));
            }
            pairs.extend(left.into_iter().map(|own| (Some(own), None)));
        }
    }
    pairs
}

fn far(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn is_same(a: f64, b: f64) -> bool {
    (a - b).abs() <= SAME_MM
}

/// What decides whether the part fits: the place, the copper, and the hole.
fn fit_of(own: &Pad, wanted: &Pad) -> Vec<String> {
    let mut texts = Vec::new();
    if far(own.middle(), wanted.middle()) > SAME_MM || far(own.at, wanted.at) > SAME_MM {
        let (mut is, mut should) = (own.at, wanted.at);
        if far(is, should) <= SAME_MM {
            (is, should) = (own.middle(), wanted.middle());
        }
        texts.push(format!("is at {} instead of {}", place(is), place(should)));
    }
    let Lying {
        is_across,
        is_upright,
    } = lying(own, wanted);
    // Width and height the way they lie in the other pad.
    let turned = |(width, height): (f64, f64)| match is_across {
        true => (height, width),
        false => (width, height),
    };
    let size = turned(own.size);
    let same_size = is_same(size.0, wanted.size.0) && is_same(size.1, wanted.size.1);
    if !same_size {
        let of = |(width, height): (f64, f64)| format!("{width:.2} x {height:.2} mm");
        let text = format!("is {} instead of {}", of(size), of(wanted.size));
        texts.push(text);
    }
    if !is_upright {
        let text = format!(
            "is turned by {:.0}° instead of {:.0}°",
            own.turn.rem_euclid(360.0),
            wanted.turn.rem_euclid(360.0)
        );
        texts.push(text);
    }
    if (own.shape == "custom" || wanted.shape == "custom")
        && (own.shape != wanted.shape || !unmatched(&own.parts, &wanted.parts).is_empty())
    {
        texts.push("has another shape".into());
    }
    let own_drill = own.drill.map(turned);
    let hole = |drill: Option<(f64, f64)>| match drill {
        None => "no hole".to_string(),
        Some((width, height)) if is_same(width, height) => format!("a {width:.2} mm hole"),
        Some((width, height)) => format!("a {width:.2} x {height:.2} mm hole"),
    };
    let same_drill = match (own_drill, wanted.drill) {
        (Some(own), Some(wanted)) => is_same(own.0, wanted.0) && is_same(own.1, wanted.1),
        (own, wanted) => own.is_some() == wanted.is_some(),
    };
    if !same_drill {
        texts.push(format!(
            "has {} instead of {}",
            hole(own_drill),
            hole(wanted.drill)
        ));
    }
    let faces = |pad: &Pad| ["F.Cu", "B.Cu"].map(|layer| pad.is_on(layer));
    if faces(own) != faces(wanted) {
        texts.push("has its copper on another side".into());
    }
    texts
}

/// How a pad lies beside the other one.
struct Lying {
    /// A quarter turn away, so its width is the height of the other.
    is_across: bool,
    /// It can be the same shape. A quarter turn and a swapped size are the same
    /// rectangle.
    is_upright: bool,
}

fn lying(own: &Pad, wanted: &Pad) -> Lying {
    let straight = |is_upright: bool| Lying {
        is_across: false,
        is_upright,
    };
    let more = own.turn - wanted.turn;
    let is_turn = |by: f64, period: f64| {
        let left = (more - by).rem_euclid(period);
        left.min(period - left) <= SAME_DEGREES
    };
    let is_round = |pad: &Pad| {
        let has_slot = pad.drill.is_some_and(|(a, b)| !is_same(a, b));
        pad.shape == "circle" && is_same(pad.offset.x, 0.0) && !has_slot
    };
    if is_round(own) && is_round(wanted) {
        return straight(true);
    }
    if ["custom", "trapezoid"].contains(&wanted.shape.as_str()) {
        return straight(is_turn(0.0, 360.0));
    }
    if is_turn(0.0, 180.0) {
        return straight(true);
    }
    let is_across = is_turn(90.0, 180.0);
    Lying {
        is_across,
        is_upright: is_across,
    }
}

/// The rounding of the corners, the mask, and the paste.
fn look_of(board: &Footprint, own: &Pad, wanted: &Pad, places: &Places) -> Vec<String> {
    let mut texts = Vec::new();
    // A rounded rectangle with sharp corners is a rectangle.
    let shape = |pad: &Pad| match pad.shape.as_str() {
        "roundrect" if pad.corner <= SAME_CORNER => "rect".to_string(),
        other => other.to_string(),
    };
    let is_custom = own.shape == "custom" || wanted.shape == "custom";
    if shape(own) != shape(wanted) && !is_custom {
        texts.push(format!("is {} instead of {}", shape(own), shape(wanted)));
    } else if (own.corner - wanted.corner).abs() > SAME_CORNER {
        texts.push("has other corners".into());
    }
    for layer in ["F.Mask", "B.Mask", "F.Paste", "B.Paste"] {
        let on_board = board.place.layer(layer);
        match (own.is_on(layer), wanted.is_on(layer)) {
            (true, false) => texts.push(format!("has {on_board}, unlike {}", places.wanted)),
            (false, true) => texts.push(format!("has no {on_board}, unlike {}", places.wanted)),
            _ => {}
        }
    }
    texts
}

/// One text for each layer with other drawings.
fn drawings(board: &Footprint, library: &Footprint, places: &Places) -> Vec<String> {
    let mut layers: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for (drawing, is_on_board) in unmatched(&board.drawings, &library.drawings) {
        let count = layers.entry(&drawing.layer).or_default();
        if is_on_board {
            count.0 += 1;
        } else {
            count.1 += 1;
        }
    }
    let texts = layers.into_iter().map(|(layer, (own, wanted))| {
        let layer = board.place.layer(layer);
        let counts = [(own, places.own), (wanted, places.wanted)];
        let counts = counts.iter().filter(|(count, _)| *count > 0);
        let counts: Vec<String> = counts
            .map(|(n, place)| format!("{n} only {place}"))
            .collect();
        format!("{layer} has other drawings: {}", counts.join(", "))
    });
    texts.collect()
}

/// The drawings without a partner, and whether each is one of the board.
fn unmatched<'a>(board: &'a [Drawing], library: &'a [Drawing]) -> Vec<(&'a Drawing, bool)> {
    let mut left: Vec<&Drawing> = library.iter().collect();
    let mut found = Vec::new();
    for own in board {
        match left.iter().position(|wanted| is_same_drawing(own, wanted)) {
            Some(index) => {
                left.swap_remove(index);
            }
            None => found.push((own, true)),
        }
    }
    found.extend(left.into_iter().map(|wanted| (wanted, false)));
    found
}

fn is_same_drawing(own: &Drawing, wanted: &Drawing) -> bool {
    let same_points = |points: &mut dyn Iterator<Item = &Point>| {
        points
            .zip(&wanted.points)
            .all(|(a, b)| far(*a, *b) <= SAME_MM)
    };
    own.kind == wanted.kind
        && own.layer == wanted.layer
        && own.is_filled == wanted.is_filled
        && own.text == wanted.text
        && own.points.len() == wanted.points.len()
        && own.sizes.len() == wanted.sizes.len()
        && (own.sizes.iter().zip(&wanted.sizes)).all(|(a, b)| is_same(*a, *b))
        // KiCad turns the direction of an arc around when it turns a part over.
        && (same_points(&mut own.points.iter()) || same_points(&mut own.points.iter().rev()))
}

/// Pads that are all wrong in the same way have one reason: the footprint in
/// the library was mirrored or turned since then, or the one on the board was.
fn moved_as_a_whole(board: &[Pad], library: &[Pad]) -> Option<String> {
    let fits = |way: &dyn Fn(Point) -> Point| {
        paired(board, library, way).iter().all(|pair| match pair {
            (Some(own), Some(wanted)) => far(own.at, way(wanted.at)) <= SAME_MM,
            _ => false,
        })
    };
    if fits(&|at| at) {
        return None;
    }
    let turned = |at: Point, by: f64| rotate_point(at, Point::new(0.0, 0.0), by);
    let turns = [90.0, 180.0, 270.0];
    let turn = turns.into_iter().find(|by| fits(&|at| turned(at, *by)));
    if let Some(by) = turn {
        return Some(format!("turned by {by:.0}°"));
    }
    let mirrored = [0.0, 90.0, 180.0, 270.0]
        .into_iter()
        .any(|by| fits(&|at| turned(Point::new(-at.x, at.y), by)));
    mirrored.then(|| "mirrored".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(number: &str, x: f64, y: f64) -> Pad {
        Pad {
            number: number.into(),
            kind: PadKind::Smd,
            shape: "roundrect".into(),
            at: Point::new(x, y),
            turn: 0.0,
            size: (1.6, 1.3),
            offset: Point::new(0.0, 0.0),
            drill: None,
            corner: 0.25,
            layers: ["F.Cu", "F.Mask", "F.Paste"].map(String::from).to_vec(),
            parts: Vec::new(),
            net: None,
            pin_name: None,
            pin_type: None,
            usage: None,
        }
    }

    /// A joystick with three pads at each side.
    fn joystick() -> Footprint {
        Footprint {
            pads: vec![
                pad("1", -5.9, 3.25),
                pad("2", -5.9, -0.45),
                pad("3", -5.9, -3.25),
                pad("4", 5.9, -3.25),
            ],
            drawings: vec![line("F.SilkS", 1.0), line("F.Fab", 2.0)],
            ..Footprint::default()
        }
    }

    fn line(layer: &str, x: f64) -> Drawing {
        Drawing {
            kind: "line".into(),
            layer: layer.into(),
            points: vec![Point::new(x, 0.0), Point::new(x, 5.0)],
            sizes: vec![0.12],
            is_filled: false,
            text: String::new(),
        }
    }

    /// What is found after `change` to the footprint on the board.
    fn found(change: impl FnOnce(&mut Footprint)) -> Differences {
        let library = joystick();
        let mut board = joystick();
        change(&mut board);
        differences(&board, &library)
    }

    #[test]
    fn footprints_that_are_drawn_the_same_belong_together() {
        let (own, mut other) = (joystick(), joystick());
        other.pads[0].at.x += 1.0;
        assert_eq!(alike(&[&other, &own, &own]), [vec![1, 2], vec![0]]);
        assert!(alike(&[]).is_empty());
    }

    #[test]
    fn rounding_and_the_direction_of_a_line_are_no_difference() {
        let same = found(|board| {
            board.pads[0].at.x += 0.000_9;
            board.pads[1].turn = 180.0;
            board.pads[2].turn = 90.0;
            board.pads[2].size = (1.3, 1.6);
            board.pads.swap(0, 3);
            board.drawings[0].points.reverse();
            board.drawings.swap(0, 1);
        });
        assert!(same.is_empty(), "{same:?}");
        assert_eq!(same.whole, None);
    }

    #[test]
    fn a_mirrored_footprint_is_called_so() {
        let mirrored = found(|board| {
            for pad in &mut board.pads {
                pad.at.y = -pad.at.y;
            }
        });
        assert_eq!(mirrored.whole.as_deref(), Some("mirrored"));
        assert_eq!(
            mirrored.pads[0],
            "pad 1 is at -5.90,-3.25 instead of -5.90,3.25"
        );
        assert_eq!(mirrored.pads.len(), 4);
        let turned = found(|board| {
            for pad in &mut board.pads {
                pad.at = Point::new(-pad.at.x, -pad.at.y);
            }
        });
        assert_eq!(turned.whole.as_deref(), Some("turned by 180°"));
    }

    #[test]
    fn a_pad_differs_by_its_number_size_and_hole() {
        let other = found(|board| {
            board.pads[0].number = "7".into();
            board.pads[1].size.0 = 1.5;
            board.pads[2].drill = Some((0.8, 0.8));
            board.pads[3].layers = vec!["B.Cu".into()];
        });
        assert_eq!(
            other.pads,
            [
                "pad 1 is missing on the board",
                "pad 2 is 1.50 x 1.30 mm instead of 1.60 x 1.30 mm",
                "pad 3 has a 0.80 mm hole instead of no hole",
                "pad 4 has its copper on another side",
                "pad 7 is not in the library",
            ]
        );
        assert_eq!(other.whole, None);
        assert_eq!(other.first_pad.unwrap().0, "1");
    }

    /// Of a pad that is written with a quarter turn and the other way round.
    #[test]
    fn a_slot_lies_as_its_pad_does() {
        let mut library = joystick();
        library.pads[0].size = (1.6, 2.0);
        library.pads[0].drill = Some((0.8, 1.2));
        let with = |shape: &str, drill| {
            let mut library = library.clone();
            library.pads[0].shape = shape.into();
            let mut board = library.clone();
            board.pads[0].turn = 90.0;
            board.pads[0].size = (2.0, 1.6);
            board.pads[0].drill = Some(drill);
            differences(&board, &library).pads
        };
        assert!(with("oval", (1.2, 0.8)).is_empty());
        assert_eq!(
            with("oval", (0.8, 1.2)),
            ["pad 1 has a 1.20 x 0.80 mm hole instead of a 0.80 x 1.20 mm hole"]
        );
        // A round pad has no direction, but its slot has one.
        library.pads[0].size = (2.0, 2.0);
        let round = |turn, drill| {
            let mut library = library.clone();
            library.pads[0].shape = "circle".into();
            let mut board = library.clone();
            board.pads[0].turn = turn;
            board.pads[0].drill = Some(drill);
            differences(&board, &library).pads.len()
        };
        assert_eq!(round(90.0, (1.2, 0.8)), 0);
        assert_eq!(round(90.0, (0.8, 1.2)), 1);
        assert_eq!(round(0.0, (0.8, 1.2)), 0);
    }

    #[test]
    fn paste_corners_and_drawings_are_only_looks() {
        let other = found(|board| {
            board.place.on_back = true;
            board.pads[0].layers.pop();
            board.pads[1].corner = 0.1;
            board.pads[2].shape = "oval".into();
            board.drawings[0].points[0].x += 0.1;
            board.drawings.push(line("F.SilkS", 9.0));
        });
        assert!(other.pads.is_empty(), "{:?}", other.pads);
        assert_eq!(
            other.looks,
            [
                "pad 1 has no B.Paste, unlike in the library",
                "pad 2 has other corners",
                "pad 3 is oval instead of roundrect",
                "B.SilkS has other drawings: 2 only on the board, 1 only in the library",
            ]
        );
    }

    #[test]
    fn a_copy_is_told_apart_from_its_original() {
        let original = joystick();
        let mut copy = joystick();
        copy.pads[0].number = "MP".into();
        copy.pads[1].layers.pop();
        copy.drawings.pop();
        let found = changes(&copy, &original);
        assert_eq!(
            found.pads,
            [
                "pad 1 is missing in the copy",
                "pad MP is not in the original"
            ]
        );
        assert_eq!(
            found.looks,
            [
                "pad 2 has no F.Paste, unlike in the original",
                "F.Fab has other drawings: 1 only in the original",
            ]
        );
    }

    #[test]
    fn a_hole_and_an_opening_without_a_number_are_not_one_another() {
        let nameless = |kind: PadKind| Pad {
            kind,
            ..pad("", 0.0, 2.2)
        };
        let mut library = joystick();
        library.pads.push(nameless(PadKind::Hole));
        let mut board = joystick();
        board.pads.push(nameless(PadKind::Smd));
        assert_eq!(
            differences(&board, &library).pads,
            [
                "the pad without a number at 0.00,2.20 is not in the library",
                "the hole at 0.00,2.20 is missing on the board",
            ]
        );
    }
}
