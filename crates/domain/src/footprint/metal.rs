//! The metal that is screwed onto a part: a nut, a washer, the head of a screw,
//! or a metal frame. No board file draws it, so a field of the part says how
//! wide it is.

use std::collections::BTreeSet;

use super::Footprint;
use crate::geometry::Point;

/// The field of a part. Its text is read by [`Metal::parse`].
pub const METAL_FIELD: &str = "Metal-Diameter";

/// A narrower hole is for a pin, not for a screw: M1.6 needs 1.7 mm.
const SCREW_HOLE_MM: f64 = 1.6;
/// Two holes of a part are of the same width.
const SAME_MM: f64 = 0.01;

/// How wide the metal is on each side of the board, in millimetres.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Metal {
    pub front: Option<f64>,
    pub back: Option<f64>,
}

impl Metal {
    /// `8` on both sides, `front 8, back 6`, or `back 6`. The sides are those of
    /// the board, also for a part on the back.
    pub fn parse(text: &str) -> Option<Self> {
        if let Some(both) = millimetres(text) {
            return Some(Self {
                front: Some(both),
                back: Some(both),
            });
        }
        let mut found = Self::default();
        for part in text.split(',') {
            let (side, width) = part.trim().split_once(char::is_whitespace)?;
            let side = match side.to_ascii_lowercase().as_str() {
                "front" => &mut found.front,
                "back" => &mut found.back,
                _ => return None,
            };
            if side.replace(millimetres(width)?).is_some() {
                return None;
            }
        }
        Some(found)
    }

    /// The copper layer under the metal of each side, and how wide the metal is.
    pub fn sides(&self) -> impl Iterator<Item = (&'static str, f64)> {
        let sides = [("F.Cu", self.front), ("B.Cu", self.back)];
        sides
            .into_iter()
            .filter_map(|(layer, width)| Some((layer, width?)))
    }
}

/// `8`, `8.5`, or `8 mm`.
fn millimetres(text: &str) -> Option<f64> {
    let text = text.trim();
    let number = text.strip_suffix("mm").unwrap_or(text).trim_end();
    let is_plain = number.chars().all(|c| c.is_ascii_digit() || c == '.');
    let width = number.parse().ok().filter(|_| is_plain);
    width.filter(|width| *width > 0.0)
}

/// A round place for a screw, on the board.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrewHole {
    pub at: Point,
    pub width: f64,
}

impl Footprint {
    /// The holes that a screw or a threaded neck goes through: the widest ones of
    /// the part, because a connector has narrower ones for its pins.
    pub fn screw_holes(&self) -> Vec<ScrewHole> {
        let holes = self.pads.iter().filter_map(|pad| {
            let (width, height) = pad.drill?;
            Some(ScrewHole {
                at: self.place.on_board(pad.at),
                width: width.min(height),
            })
        });
        let holes: Vec<ScrewHole> = holes.filter(|hole| hole.width >= SCREW_HOLE_MM).collect();
        let widest = holes
            .iter()
            .fold(0.0_f64, |most, hole| most.max(hole.width));
        let is_widest = |hole: &ScrewHole| hole.width > widest - SAME_MM;
        holes.into_iter().filter(is_widest).collect()
    }

    /// Whether the part is nothing but a place for a screw. Copper around the hole,
    /// and the vias in it, are one pad.
    pub fn is_screw_hole(&self) -> bool {
        let numbers = self.pads.iter().map(|pad| pad.number.as_str());
        let numbers: BTreeSet<&str> = numbers.filter(|number| !number.is_empty()).collect();
        numbers.len() < 2 && !self.screw_holes().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Pad, PadKind, Placed};
    use super::*;

    #[test]
    fn one_number_is_for_both_sides_and_a_side_can_be_named() {
        let metal = |front, back| Some(Metal { front, back });
        assert_eq!(Metal::parse("8"), metal(Some(8.0), Some(8.0)));
        assert_eq!(Metal::parse(" 5.5 mm "), metal(Some(5.5), Some(5.5)));
        assert_eq!(
            Metal::parse("front 8, back 6.5mm"),
            metal(Some(8.0), Some(6.5))
        );
        assert_eq!(Metal::parse("Back 6"), metal(None, Some(6.0)));
        let sides: Vec<_> = Metal::parse("back 6").unwrap().sides().collect();
        assert_eq!(sides, [("B.Cu", 6.0)]);
    }

    #[test]
    fn a_text_that_is_not_clear_is_not_guessed() {
        for text in [
            "",
            "M3",
            "5,5",
            "0",
            "-8",
            "8 6",
            "inf",
            "front",
            "front 8, front 6",
            "left 8",
            "front 8 back 6",
        ] {
            assert_eq!(Metal::parse(text), None, "{text}");
        }
    }

    fn drilled(number: &str, x: f64, drill: (f64, f64)) -> Pad {
        Pad {
            number: number.into(),
            kind: if number.is_empty() {
                PadKind::Hole
            } else {
                PadKind::Through
            },
            shape: "circle".into(),
            at: Point::new(x, 0.0),
            turn: 0.0,
            size: drill,
            offset: Point::new(0.0, 0.0),
            drill: Some(drill),
            corner: 0.0,
            layers: vec!["*.Cu".into()],
            parts: Vec::new(),
            net: None,
            pin_name: None,
            pin_type: None,
            usage: None,
        }
    }

    #[test]
    fn the_screws_of_a_connector_go_through_its_widest_holes() {
        let connector = Footprint {
            place: Placed {
                at: Point::new(100.0, 50.0),
                turn: 0.0,
                on_back: true,
            },
            pads: vec![
                drilled("1", 0.0, (1.0, 1.0)),
                drilled("2", 5.0, (3.2, 3.2)),
                drilled("", -5.0, (3.2, 3.2)),
                drilled("", 8.0, (1.7, 1.7)),
            ],
            ..Footprint::default()
        };
        let places: Vec<f64> = connector
            .screw_holes()
            .iter()
            .map(|hole| hole.at.x)
            .collect();
        assert_eq!(places, [105.0, 95.0]);
        assert!(!connector.is_screw_hole());
    }

    #[test]
    fn a_hole_with_a_ring_and_vias_is_one_for_a_screw() {
        let ring = |second| Footprint {
            pads: vec![
                drilled("1", 0.0, (3.2, 3.2)),
                drilled(second, 2.4, (0.5, 0.5)),
            ],
            ..Footprint::default()
        };
        assert!(ring("1").is_screw_hole());
        assert!(!ring("2").is_screw_hole());
    }

    #[test]
    fn a_hole_for_a_peg_is_not_one_for_a_screw() {
        let with = |width| Footprint {
            pads: vec![drilled("", 0.0, (width, width))],
            ..Footprint::default()
        };
        assert!(with(3.2).is_screw_hole());
        assert!(!with(1.0).is_screw_hole());
        assert!(!Footprint::default().is_screw_hole());
    }
}
