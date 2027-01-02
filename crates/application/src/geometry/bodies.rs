//! Where the bodies of the parts are, and the room that a part takes which has
//! no courtyard.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use pcbcraft_domain::geometry::{
    contains, footprint_motion, map_outline, outline_window, rectangle, window_gap, BoardGeometry,
    ClearanceRules, FootprintName, Outline, Placement, Point, Shape, Source, Window,
};
use serde_json::{json, Value};

use super::draft::{point_json, yard_clash, Draft};

/// What shows the body of each part: the drawings on its fabrication layer, or
/// else its courtyard. Every part here has at least one.
pub(crate) fn body_shapes(board: &BoardGeometry) -> BTreeMap<String, Vec<&Shape>> {
    // Sorted by reference, so the report lists pairs in the same order every run.
    let mut groups: BTreeMap<String, Vec<&Shape>> = BTreeMap::new();
    for shape in &board.shapes {
        let Some(reference) = shape.reference.clone() else {
            continue;
        };
        // A text is as long as its words, whatever the size of the part.
        if shape.text_height_mm.is_some() {
            continue;
        }
        if shape.layer.ends_with(".Fab") || shape.layer.contains("CrtYd") {
            groups.entry(reference).or_default().push(shape);
        }
    }
    for shapes in groups.values_mut() {
        if shapes.iter().any(|shape| shape.layer.ends_with(".Fab")) {
            shapes.retain(|shape| shape.layer.ends_with(".Fab"));
        }
    }
    groups
}

/// The box around what is drawn of each part, and whether the part is on the
/// back. A part that nobody drew is not here: how large it is, nobody knows.
pub(super) fn body_boxes(board: &BoardGeometry) -> Vec<(&str, bool, Outline)> {
    let parts = parts(board).into_iter();
    let boxes = parts.filter_map(|(reference, (part, shapes))| {
        let outline = box_around(part, &drawing(&shapes))?;
        Some((reference, part.back, outline))
    });
    boxes.collect()
}

type Parts<'a> = BTreeMap<&'a str, (&'a FootprintName, Vec<&'a Shape>)>;

/// Every part with its shapes. Those with the same reference are left out,
/// because nobody can tell which shape is of which.
fn parts(board: &BoardGeometry) -> Parts<'_> {
    let mut parts = Parts::new();
    let mut several = Vec::new();
    for own in &board.footprints {
        let other = parts.insert(own.reference.as_str(), (own, Vec::new()));
        several.extend(other.map(|_| own.reference.as_str()));
    }
    for reference in several {
        parts.remove(reference);
    }
    for shape in &board.shapes {
        let reference = shape.reference.as_deref();
        if let Some((_, shapes)) = reference.and_then(|own| parts.get_mut(own)) {
            shapes.push(shape);
        }
    }
    parts
}

/// What is drawn of a part, without its texts: on the fabrication layer, or
/// else on the silkscreen.
fn drawing<'a>(shapes: &[&'a Shape]) -> Vec<&'a Shape> {
    let on = |layer: &str| -> Vec<&'a Shape> {
        let lines = shapes.iter().copied();
        let lines = lines.filter(|own| own.text_height_mm.is_none());
        lines.filter(|own| own.layer.ends_with(layer)).collect()
    };
    let body = on(".Fab");
    if body.is_empty() {
        return on(".SilkS");
    }
    body
}

/// The smallest box around shapes of a part that is turned as the part is.
fn box_around(part: &FootprintName, shapes: &[&Shape]) -> Option<Outline> {
    if shapes.is_empty() {
        return None;
    }
    let now = part.placement();
    let upright = Placement {
        rotation: 0.0,
        ..now
    };
    let turned = footprint_motion(now, upright);
    let corners = shapes.iter().flat_map(|own| {
        let outline = map_outline(&own.occupied, turned);
        outline_window(&outline).corners()
    });
    let window = Window::around(corners);
    let flat = rectangle(window.center(), window.width(), window.height());
    Some(map_outline(&flat, footprint_motion(upright, now)))
}

/// Where a part stands: its courtyards, or what takes their place.
struct Yard<'a> {
    shapes: Vec<Cow<'a, Shape>>,
    /// The footprint has no courtyard, so KiCad does not look at this.
    is_assumed: bool,
}

impl Yard<'_> {
    /// Whether all of the other one is in this one.
    fn holds(&self, other: &Self) -> bool {
        other.shapes.iter().all(|other| {
            let corners = outline_window(&other.occupied).corners();
            self.shapes.iter().any(|own| {
                let is_in = |corner: &Point| contains(&own.occupied, *corner);
                own.layer == other.layer && corners.iter().all(is_in)
            })
        })
    }

    /// Where the two are in each other, if they are.
    fn meets(&self, rules: &ClearanceRules, other: &Self) -> Option<Point> {
        let mut pairs = self.shapes.iter().flat_map(|one| {
            let others = other.shapes.iter();
            others.map(move |other| (&**one, &**other))
        });
        pairs.find_map(|(one, other)| {
            let [near, far] = [one, other].map(|own| outline_window(&own.occupied));
            if window_gap(near, far) > 0.0 {
                return None;
            }
            yard_clash(rules, one, &one.occupied, other).map(|(_, at)| at)
        })
    }
}

fn yards(board: &BoardGeometry) -> BTreeMap<&str, Yard<'_>> {
    let parts = parts(board).into_iter();
    let yards = parts.filter_map(|(reference, (part, shapes))| {
        let own = shapes.iter().copied();
        let own = own.filter(|shape| shape.source == Source::Courtyard);
        let own: Vec<Cow<Shape>> = own.map(Cow::Borrowed).collect();
        let yard = match own.is_empty() {
            false => Yard {
                shapes: own,
                is_assumed: false,
            },
            true => Yard {
                shapes: vec![Cow::Owned(assumed_yard(part, &shapes)?)],
                is_assumed: true,
            },
        };
        Some((reference, yard))
    });
    yards.collect()
}

/// A courtyard for a part that has none: the box of its pads, its holes, and
/// its drawing. A footprint without pads is a picture, and takes no room.
fn assumed_yard(part: &FootprintName, shapes: &[&Shape]) -> Option<Shape> {
    let pads = shapes.iter().copied();
    let pads = pads.filter(|own| matches!(own.source, Source::Pad | Source::Hole));
    let mut all: Vec<&Shape> = pads.collect();
    if all.is_empty() {
        return None;
    }
    all.extend(drawing(shapes));
    let layer = match part.back {
        true => "B.CrtYd",
        false => "F.CrtYd",
    };
    let mut yard = Shape::area(Source::Courtyard, layer, box_around(part, &all)?);
    yard.reference = Some(part.reference.clone());
    Some(yard)
}

impl Draft {
    /// The parts that this one is in the way of without breaking a rule, because
    /// one of the two has no courtyard.
    pub(super) fn overlaps(&self, reference: &str) -> Vec<Value> {
        let yards = yards(self.board());
        let Some(own) = yards.get(reference) else {
            return Vec::new();
        };
        let others = yards
            .iter()
            .filter(|(other, yard)| **other != reference && (own.is_assumed || yard.is_assumed));
        let found = others.filter_map(|(other, yard)| {
            let at = own.meets(self.rules(), yard)?;
            Some(json!({"ref": other, "at": point_json(at)}))
        });
        found.collect()
    }

    /// The draft as a search for the places of some parts sees it: those without
    /// a courtyard have one. A frame around other parts keeps nobody away.
    pub(super) fn with_yards(&self, moving: &[&str]) -> Self {
        let now = yards(self.board());
        let is_frame = |reference: &str, yard: &Yard| {
            let mut others = now
                .iter()
                .filter(|(other, _)| **other != reference && !moving.contains(other));
            others.any(|(_, other)| yard.holds(other))
        };
        let counts = |reference: &str, yard: &Yard| {
            yard.is_assumed && (moving.contains(&reference) || !is_frame(reference, yard))
        };
        let missing = now.iter().filter(|(own, yard)| counts(own, yard));
        let missing: Vec<&str> = missing.map(|(own, _)| *own).collect();
        let mut draft = self.clone();
        if missing.is_empty() {
            return draft;
        }
        let of = |yards: &BTreeMap<&str, Yard>| -> Vec<Shape> {
            let shapes = missing.iter().flat_map(|own| &yards[own].shapes);
            shapes.map(|own| own.clone().into_owned()).collect()
        };
        // Shapes of the base stand before those of the draft.
        let end = self.base.shapes.len();
        let base = Arc::make_mut(&mut draft.base);
        base.shapes.extend(of(&yards(&self.base)));
        base.windows = Default::default();
        let board = draft.board_mut();
        board.shapes.splice(end..end, of(&now));
        board.windows = Default::default();
        draft.base_fills = Arc::default();
        draft
    }
}

#[cfg(test)]
mod tests {
    use super::super::draft::MoveTo;
    use super::super::free::FreeOptions;
    use super::super::place::PlaceOptions;
    use super::super::samples;
    use super::*;

    /// The board of the other drafts, where some of the two parts have no
    /// courtyard.
    fn draft(without: &[&str]) -> Draft {
        let plain = samples::draft();
        let mut board = BoardGeometry::clone(plain.board());
        board.shapes.retain(|shape| {
            let part = shape.reference.as_deref().unwrap_or_default();
            shape.source != Source::Courtyard || !without.contains(&part)
        });
        // The courtyards were before the track of the draft's board.
        let stub = board.shapes.len() - 1;
        board.copper[1].shapes = stub..stub + 1;
        board.windows = Default::default();
        Draft::new(Arc::new(board), Arc::clone(plain.rules()))
    }

    fn shape(source: Source, layer: &str, part: &str, outline: Outline) -> Shape {
        let mut shape = Shape::area(source, layer, outline);
        shape.reference = Some(part.into());
        shape
    }

    fn onto(draft: &mut Draft, part: &str, at: Point) -> Value {
        draft.move_part(part, MoveTo::at(at), false).unwrap()
    }

    #[test]
    fn a_part_without_a_courtyard_says_what_it_lies_on() {
        let home = samples::draft().home("R1").at;
        let middle = Point::new(home.x, home.y + 0.6);
        for without in [&["R2"][..], &["R1"], &["R1", "R2"]] {
            let mut draft = draft(without);
            let answer = onto(&mut draft, "R2", middle);
            assert_eq!(answer["overlaps"][0]["ref"], "R1", "{without:?} {answer}");
            let rules = answer["violations"].as_array().unwrap().iter();
            let mut rules = rules.map(|own| &own["rule"]);
            assert!(rules.all(|rule| rule != "courtyard-overlap"), "{answer}");
            let away = onto(&mut draft, "R2", Point::new(0.0, 9.0));
            assert_eq!(away["overlaps"], json!([]), "{away}");
        }
        // With both of them it is a rule.
        let mut draft = draft(&[]);
        let answer = onto(&mut draft, "R2", middle);
        assert_eq!(answer["overlaps"], json!([]));
        let rules = answer["violations"].as_array().unwrap().iter();
        let mut rules = rules.map(|own| &own["rule"]);
        assert!(rules.any(|rule| rule == "courtyard-overlap"), "{answer}");
    }

    #[test]
    fn a_summary_says_it_as_long_as_it_is_so() {
        let mut draft = draft(&["R2"]);
        let to = Point::new(-5.0, 6.0);
        draft.move_part("R2", MoveTo::at(to), true).unwrap();
        let summary = draft.summary(None).unwrap();
        assert_eq!(summary["parts"][0]["overlaps"][0]["ref"], "R1", "{summary}");
        draft
            .move_part("R1", MoveTo::at(Point::new(-5.0, 9.0)), true)
            .unwrap();
        let summary = draft.summary(None).unwrap();
        assert_eq!(summary["parts"][0]["overlaps"], json!([]), "{summary}");
    }

    #[test]
    fn a_search_for_a_place_keeps_away_from_a_part_without_a_courtyard() {
        let near = Point::new(-5.0, 6.3);
        let options = PlaceOptions {
            near: Some(near),
            search: FreeOptions {
                radius: 3.0,
                step: 0.1,
                count: 4,
                almost: Some(0),
            },
            rotations: Vec::new(),
            back: None,
            over_tracks: false,
            ways: None,
        };
        for without in [&["R2"][..], &["R1"], &["R1", "R2"]] {
            let mut draft = draft(without);
            let found = draft.find_place("R2", &options).unwrap();
            let places = found["places"].as_array().unwrap();
            assert!(!places.is_empty(), "{without:?} {found}");
            for place in places {
                let at = [0, 1].map(|own| place["at"][own].as_f64().unwrap());
                let answer = onto(&mut draft, "R2", Point::new(at[0], at[1]));
                assert_eq!(answer["ok"], true, "{answer}");
                assert_eq!(answer["overlaps"], json!([]), "{without:?} {answer}");
                draft.undo().unwrap();
            }
        }
    }

    #[test]
    fn a_search_without_a_place_says_which_part_is_in_the_way() {
        let options = PlaceOptions {
            near: Some(Point::new(-5.0, 5.0)),
            search: FreeOptions {
                radius: 0.1,
                step: 0.1,
                count: 1,
                almost: Some(0),
            },
            rotations: vec![90.0],
            back: None,
            over_tracks: false,
            ways: None,
        };
        let found = draft(&["R1"]).find_place("R2", &options).unwrap();
        assert_eq!(found["places"], json!([]), "{found}");
        assert_eq!(found["overlaps"][0]["ref"], "R1", "{found}");
    }

    #[test]
    fn a_frame_around_other_parts_and_a_picture_keep_nobody_away() {
        let plain = draft(&["R1"]);
        let mut board = BoardGeometry::clone(plain.board());
        // A frame whose only hole is in a corner, and a picture over everything.
        for (name, source) in [("FRAME", Source::Hole), ("G1", Source::Graphic)] {
            let corner = rectangle(Point::new(-9.0, 9.0), 0.2, 0.2);
            let large = rectangle(Point::new(0.0, 5.0), 18.5, 9.0);
            board.shapes.push(shape(source, "F.SilkS", name, corner));
            board
                .shapes
                .push(shape(Source::Graphic, "F.SilkS", name, large));
            board.footprints.push(FootprintName::named(name, "Other"));
        }
        board.windows = Default::default();
        let draft = Draft::new(Arc::new(board), Arc::clone(plain.rules()));
        let added = |moving: &[&str]| {
            let around = draft.with_yards(moving);
            let (base, now) = (around.base.shapes.len(), around.board.shapes.len());
            assert_eq!(
                base - draft.base.shapes.len(),
                now - draft.board.shapes.len()
            );
            let new = around.base.shapes[draft.base.shapes.len()..].iter();
            let new = new.map(|own| own.reference.clone().unwrap());
            new.collect::<Vec<_>>()
        };
        assert_eq!(added(&["R2"]), ["R1"]);
        assert_eq!(added(&["R1"]), ["R1"]);
        assert_eq!(added(&["FRAME", "G1"]), ["FRAME", "R1"]);
    }

    /// Small footprints often reach a little into the courtyard of another part.
    #[test]
    fn a_part_that_touches_another_one_still_keeps_others_away() {
        let mut draft = draft(&["R1"]);
        let to = MoveTo::at(Point::new(-2.2, 5.0));
        let answer = draft.move_part("R2", to, true).unwrap();
        assert_eq!(answer["overlaps"][0]["ref"], "R1", "{answer}");
        let around = draft.with_yards(&[]);
        let yard = around.base.shapes.last().unwrap();
        assert_eq!(yard.reference.as_deref(), Some("R1"));
        assert_eq!(yard.source, Source::Courtyard);
    }

    #[test]
    fn a_box_turns_with_its_part() {
        let plain = draft(&["R2"]);
        let mut draft = plain.clone();
        let to = MoveTo {
            rotation: Some(45.0),
            ..MoveTo::at(Point::new(0.0, 5.0))
        };
        draft.move_part("R2", to, true).unwrap();
        let area = |draft: &Draft| {
            let yards = yards(draft.board());
            pcbcraft_domain::geometry::outline_area(&yards["R2"].shapes[0].occupied)
        };
        assert!((area(&plain) - 2.8 * 0.8).abs() < 1e-9, "{}", area(&plain));
        assert!((area(&draft) - area(&plain)).abs() < 1e-9);
    }
}
