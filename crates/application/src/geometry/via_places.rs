//! How many places for a via each pad has. With parts on both sides of a board
//! these run out before the layers do, so the answer compares placements.
//! It looks at every pad in one go, over the cells that the router has.
//! `escape` asks the same of one part more thoroughly.

use std::collections::{BTreeMap, BTreeSet};

use pcbcraft_domain::geometry::{
    distance, occupied_window, GeometryError, Outline, PadForm, PixelFrame, Point, Shape, Source,
};
use pcbcraft_domain::names::natural;
use pcbcraft_domain::overlay::{Length, Mark, MarkShape, Rgba};
use serde_json::{json, Value};

use super::check::{near, place, reach, size, Candidate};
use super::draft::{point_json, Draft, PadId};
use super::draft_marks::{outline, solid, stroke, tag, text_px};
use super::dump::round_mm;
use super::escape::is_alone;
use super::route::RouteOptions;

/// Places that a row of the answer names.
const NAMED: usize = 3;
/// The colours of pads with no place, with one, with two, and with more.
const COLORS: [Rgba; 4] = [
    Rgba(225, 0, 40, 255),
    Rgba(240, 130, 0, 255),
    Rgba(205, 180, 0, 255),
    Rgba(70, 150, 190, 255),
];

#[derive(Debug, Clone, PartialEq)]
pub struct ViaPlaceOptions {
    /// Only the pads of these parts and nets. Empty means all.
    pub parts: Vec<String>,
    pub nets: Vec<String>,
    /// Of the track. Without it, as narrow as the rules allow.
    pub width: Option<f64>,
    /// Omitted sizes come from the net class.
    pub diameter: Option<f64>,
    pub drill: Option<f64>,
    /// Whether a via may touch pads that are soldered.
    pub via_in_pad: bool,
    /// From the edge of the pad to the middle of the via, at most.
    pub distance: f64,
    /// Whether the tracks and vias of the board count. Without them only the
    /// placement does, and no pad is connected.
    pub tracks: bool,
}

impl Default for ViaPlaceOptions {
    fn default() -> Self {
        Self {
            parts: Vec::new(),
            nets: Vec::new(),
            width: None,
            diameter: None,
            drill: None,
            via_in_pad: false,
            distance: 1.0,
            tracks: true,
        }
    }
}

/// The pads that were asked about, those with the fewest places first.
#[derive(Debug, Clone, PartialEq)]
pub struct ViaPlaces {
    pads: Vec<PadPlaces>,
    left_out: LeftOut,
}

#[derive(Debug, Clone, PartialEq)]
struct PadPlaces {
    pad: PadId,
    net: String,
    layer: String,
    copper: Vec<Outline>,
    middle: Point,
    /// So far apart that vias of different nets fit in all of them.
    places: Vec<Point>,
    diameter: f64,
}

/// Pads that need no via, by the reason.
#[derive(Debug, Clone, Default, PartialEq)]
struct LeftOut {
    alone: BTreeSet<PadId>,
    through: BTreeSet<PadId>,
    connected: BTreeSet<PadId>,
    with_via: BTreeSet<PadId>,
}

/// The open places for the middle of a via of this size, the nearest first.
pub(super) struct Reached {
    pub diameter: f64,
    pub drill: f64,
    pub clearance: f64,
    pub places: Vec<Point>,
}

/// A pad on a layer, as indexes of its shapes.
struct Asked<'a> {
    pad: PadId,
    net: &'a str,
    layer: &'a str,
    shapes: Vec<usize>,
}

/// Whether a shape is of a track or a via, its hole included.
fn is_routed(shape: &Shape) -> bool {
    shape.reference.is_none() && matches!(shape.source, Source::Track | Source::Via | Source::Hole)
}

impl Draft {
    /// For each pad that has to be left, the places for a via of its net that a
    /// track of its net reaches without going farther away than `distance`.
    pub fn via_places(&self, options: &ViaPlaceOptions) -> Result<ViaPlaces, GeometryError> {
        size("distance", Some(options.distance), None)?;
        let (asked, left_out) = self.pads_to_leave(options)?;
        let mut pads = self.places_of(&asked, options)?;
        pads.sort_by_cached_key(|own| {
            let pad = &own.pad;
            (own.places.len(), natural(&pad.part), natural(&pad.number))
        });
        Ok(ViaPlaces { pads, left_out })
    }

    fn pads_to_leave(
        &self,
        options: &ViaPlaceOptions,
    ) -> Result<(Vec<Asked<'_>>, LeftOut), GeometryError> {
        let board = self.board();
        for part in &options.parts {
            self.footprint(part)?;
        }
        for net in &options.nets {
            board.known_net(net)?;
        }
        let mut nets: BTreeMap<&str, BTreeMap<(PadId, &str), Vec<usize>>> = BTreeMap::new();
        for (index, shape) in board.shapes.iter().enumerate() {
            let is_copper = shape.source == Source::Pad && shape.layer.ends_with(".Cu");
            let (Some(net), Some(part)) = (&shape.net, &shape.reference) else {
                continue;
            };
            let named = |names: &[String], own| names.is_empty() || names.contains(own);
            if is_copper && named(&options.parts, part) && named(&options.nets, net) {
                let pads = nets.entry(net).or_default();
                let pad = (PadId::of(shape), shape.layer.as_str());
                pads.entry(pad).or_default().push(index);
            }
        }
        let mut left_out = LeftOut::default();
        let mut asked = Vec::new();
        for (net, pads) in nets {
            if is_alone(board, net) {
                left_out.alone.extend(pads.into_keys().map(|pad| pad.0));
                continue;
            }
            let groups = if options.tracks {
                self.connected_groups(net)
            } else {
                Vec::new()
            };
            let is_way_down = |&index: &usize| {
                let shape = &board.shapes[index];
                shape.source == Source::Via || shape.pad_form == Some(PadForm::Through)
            };
            for ((pad, layer), shapes) in pads {
                let group = groups.iter().find(|group| group.pads.contains(&pad));
                if shapes.iter().any(is_way_down) {
                    left_out.through.insert(pad);
                } else if groups.len() == 1 && group.is_some() {
                    left_out.connected.insert(pad);
                } else if group.is_some_and(|group| group.shapes.iter().any(is_way_down)) {
                    left_out.with_via.insert(pad);
                } else {
                    asked.push(Asked {
                        pad,
                        net,
                        layer,
                        shapes,
                    });
                }
            }
        }
        Ok((asked, left_out))
    }

    fn places_of(
        &self,
        asked: &[Asked],
        options: &ViaPlaceOptions,
    ) -> Result<Vec<PadPlaces>, GeometryError> {
        let board = self.board();
        let nets: BTreeSet<&str> = asked.iter().map(|own| own.net).collect();
        let layers: BTreeSet<&str> = asked.iter().map(|own| own.layer).collect();
        let layers: Vec<String> = layers.into_iter().map(str::to_string).collect();
        let sizes = RouteOptions {
            width: options.width,
            neck: options.width,
            diameter: options.diameter,
            drill: options.drill,
            via_in_pad: options.via_in_pad,
            ..RouteOptions::default()
        };
        let skip = |index: usize| !options.tracks && is_routed(&board.shapes[index]);
        let Some(mut cells) = self.net_cells(nets.into_iter(), &layers, &sizes, &skip)? else {
            return Ok(Vec::new());
        };
        let reach = reach(board, self.rules());
        let pads = asked.iter().map(|own| {
            let shapes: Vec<&Shape> = own.shapes.iter().map(|&at| &board.shapes[at]).collect();
            let copper: Vec<_> = shapes.iter().map(|own| own.occupied.clone()).collect();
            let window = occupied_window(&shapes).expect("a pad has a shape");
            let on = (own.net, own.layer);
            let vias = cells.vias_from(on, &copper, options.distance);
            let (mut places, mut diameter) = (Vec::new(), 0.0);
            if let Some(vias) = vias {
                diameter = vias.diameter;
                let mut among = near(board, window.grown(options.distance + diameter), reach);
                among.retain(|&index| !skip(index));
                places = self.apart(own.net, &vias, &among, reach)?;
            }
            Ok(PadPlaces {
                pad: own.pad.clone(),
                net: own.net.into(),
                layer: own.layer.into(),
                copper,
                middle: window.center(),
                places,
                diameter,
            })
        });
        pads.collect()
    }

    /// Those of the places that pass the check and are far enough from the ones
    /// before them for vias of different nets.
    fn apart(
        &self,
        net: &str,
        vias: &Reached,
        among: &[usize],
        reach: f64,
    ) -> Result<Vec<Point>, GeometryError> {
        let (board, rules) = (self.board(), self.rules());
        let mut found: Vec<Point> = Vec::new();
        let Some(&first) = vias.places.first() else {
            return Ok(found);
        };
        let via = Candidate::Via {
            at: first,
            diameter: Some(vias.diameter),
            drill: Some(vias.drill),
        };
        let (mut placed, small, _) = place(board, rules, net, &via)?;
        if !small.is_empty() {
            return Ok(found);
        }
        let apart = (vias.diameter + vias.clearance).max(vias.drill + rules.min_hole_to_hole);
        for at in &vias.places {
            let at = Point::new(round_mm(at.x), round_mm(at.y));
            if found.iter().any(|have| distance(*have, at) < apart) {
                continue;
            }
            placed.move_via(at);
            if placed.fits(board, among, rules, reach) {
                found.push(at);
            }
        }
        Ok(found)
    }
}

impl PadPlaces {
    /// Which of the colours it has.
    fn grade(&self) -> usize {
        self.places.len().min(COLORS.len() - 1)
    }

    fn json(&self) -> Value {
        let places = self.places.iter().take(NAMED);
        json!({
            "ref": self.pad.part,
            "pad": self.pad.number,
            "net": self.net,
            "layer": self.layer,
            "at": point_json(self.middle),
            "places": self.places.len(),
            "vias": places.map(|at| point_json(*at)).collect::<Vec<_>>(),
        })
    }
}

/// How many pads have no place, one, two, and more.
fn grades<'a>(pads: impl Iterator<Item = &'a PadPlaces>) -> [usize; COLORS.len()] {
    let mut grades = [0; COLORS.len()];
    for pad in pads {
        grades[pad.grade()] += 1;
    }
    grades
}

impl ViaPlaces {
    /// The totals, and the first `limit` pads.
    pub fn json(&self, limit: usize) -> Value {
        let [none, one, two, more] = grades(self.pads.iter());
        let rows = self.pads.iter().take(limit).map(PadPlaces::json);
        json!({
            "unit": "mm",
            "total": {
                "pads": self.pads.len(),
                "none": none,
                "one": one,
                "two": two,
                "more": more,
            },
            "notAsked": {
                "alone": self.left_out.alone.len(),
                "through": self.left_out.through.len(),
                "connected": self.left_out.connected.len(),
                "withVia": self.left_out.with_via.len(),
            },
            "pads": rows.collect::<Vec<_>>(),
        })
    }

    /// The pads in the colour of how many places they have, with the places of
    /// those that have only one or two, and a ring around those without any.
    pub(super) fn marks(&self, frame: &PixelFrame, layers: Option<&[String]>) -> Vec<Mark> {
        let shown = |pad: &&PadPlaces| layers.is_none_or(|layers| layers.contains(&pad.layer));
        let shown = || self.pads.iter().filter(shown);
        let circle = |centre: Point, radius: Length, style| Mark {
            shape: MarkShape::Circle { centre, radius },
            style,
        };
        let mut marks = Vec::new();
        // Those with the fewest places lie on top.
        for pad in shown().rev() {
            let color = COLORS[pad.grade()];
            let copper = pad.copper.iter();
            marks.extend(copper.map(|copper| outline(copper, solid(color, 0.9))));
            match pad.places.len() {
                0 => {
                    let radius = Length::Px(text_px(frame));
                    marks.push(circle(pad.middle, radius, stroke(color, 2.5)));
                }
                1 | 2 => marks.extend(pad.places.iter().map(|&at| {
                    let radius = Length::Mm(pad.diameter / 2.0);
                    circle(at, radius, stroke(color, 1.5))
                })),
                _ => {}
            }
        }
        let names = ["no place for a via", "one place", "two places", "more"];
        let size = text_px(frame);
        for (row, ((count, name), color)) in
            grades(shown()).iter().zip(names).zip(COLORS).enumerate()
        {
            let y = (row as f64 + 1.3) * size * 1.9;
            let text = format!("{count} {name}");
            marks.push(tag(frame, size * 2.5, y, &text, color));
        }
        marks
    }
}

#[cfg(test)]
mod tests {
    use super::super::draft::tests::{at, draft as unsoldered, track};
    use super::super::{DraftPicture, MoveTo};
    use super::*;
    use std::sync::Arc;

    fn draft() -> Draft {
        let mut board = pcbcraft_domain::geometry::BoardGeometry::clone(unsoldered().base());
        for pad in board.shapes.iter_mut().filter(|shape| shape.pad.is_some()) {
            pad.pad_form = Some(PadForm::Smd);
        }
        Draft::new(Arc::new(board), Arc::clone(unsoldered().rules()))
    }

    fn asked(draft: &Draft, options: ViaPlaceOptions) -> Value {
        draft.via_places(&options).unwrap().json(100)
    }

    fn row<'a>(answer: &'a Value, part: &str, pad: &str) -> &'a Value {
        let mut rows = answer["pads"].as_array().unwrap().iter();
        rows.find(|row| row["ref"] == part && row["pad"] == pad)
            .unwrap_or_else(|| panic!("{part}.{pad} is not in {answer}"))
    }

    /// GND tracks on all four sides of the SDA pad of R2.
    fn fenced() -> Draft {
        let mut draft = draft();
        let around = [(0.2, 4.2), (1.8, 4.2), (1.8, 5.8), (0.2, 5.8), (0.2, 4.2)];
        let fence = draft.add("GND", &track("F.Cu", &around), true).unwrap();
        assert_eq!(fence["added"], true, "{fence}");
        draft
    }

    #[test]
    fn a_pad_can_have_a_via_at_all_of_its_places_at_once() {
        let draft = draft();
        let found = draft.via_places(&ViaPlaceOptions::default()).unwrap();
        assert_eq!(found.pads.len(), 4, "{found:?}");
        for pad in &found.pads {
            assert!(pad.places.len() > 3, "{pad:?}");
            let mut trial = draft.clone();
            for (index, at) in pad.places.iter().enumerate() {
                assert!(distance(*at, pad.middle) < 1.0 + 0.4 * 2.0_f64.sqrt());
                let mut before = pad.places[..index].iter();
                // The copper of two vias and the clearance between two nets.
                assert!(before.all(|have| distance(*have, *at) >= 0.6 + 0.2));
                let via = Candidate::Via {
                    at: *at,
                    diameter: None,
                    drill: None,
                };
                let answer = trial.add(&pad.net, &via, false).unwrap();
                assert_eq!(answer["ok"], true, "{pad:?}: {answer}");
            }
        }
    }

    #[test]
    fn a_pad_behind_tracks_has_no_place_until_they_are_left_out() {
        let answer = asked(&fenced(), ViaPlaceOptions::default());
        assert_eq!(answer["total"]["none"], 1, "{answer}");
        let first = &answer["pads"][0];
        assert_eq!((&first["ref"], &first["pad"]), (&json!("R2"), &json!("2")));
        assert_eq!((&first["places"], &first["vias"]), (&json!(0), &json!([])));
        let bare = asked(
            &fenced(),
            ViaPlaceOptions {
                tracks: false,
                ..ViaPlaceOptions::default()
            },
        );
        assert_eq!(bare["total"]["none"], 0, "{bare}");
        assert_eq!(bare["pads"][0]["vias"].as_array().unwrap().len(), NAMED);
    }

    #[test]
    fn pads_that_have_a_via_or_all_of_their_net_are_not_asked() {
        let mut draft = draft();
        let joins = track("F.Cu", &[(1.0, 5.0), (1.0, 7.0), (-4.0, 7.0)]);
        let via = Candidate::Via {
            at: at(-6.0, 7.0),
            diameter: None,
            drill: None,
        };
        for (net, copper) in [
            ("SDA", joins),
            ("GND", via),
            ("GND", track("F.Cu", &[(-6.0, 5.0), (-6.0, 7.0)])),
        ] {
            let answer = draft.add(net, &copper, false).unwrap();
            assert_eq!(answer["added"], true, "{answer}");
        }
        let answer = asked(&draft, ViaPlaceOptions::default());
        let left_out = json!({"alone": 0, "through": 0, "connected": 2, "withVia": 1});
        assert_eq!(answer["notAsked"], left_out, "{answer}");
        assert_eq!(answer["total"]["pads"], 1);
        row(&answer, "R2", "1");
    }

    #[test]
    fn the_places_follow_a_part_and_the_smallest_way_out() {
        let mut draft = draft();
        let only = ViaPlaceOptions {
            parts: vec!["R2".into()],
            nets: vec!["SDA".into()],
            ..ViaPlaceOptions::default()
        };
        let before = asked(&draft, only.clone());
        assert_eq!(before["total"]["pads"], 1, "{before}");
        // The corner of the board leaves half of the places.
        let corner = MoveTo::at(at(8.2, -9.2));
        assert_eq!(draft.move_part("R2", corner, true).unwrap()["added"], true);
        let after = asked(&draft, only.clone());
        let places = |answer: &Value| row(answer, "R2", "2")["places"].as_u64().unwrap();
        assert!(places(&after) < places(&before), "{after}");
        assert_eq!(row(&after, "R2", "2")["at"], json!([9.2, -9.2]));
        let near = ViaPlaceOptions {
            distance: 0.1,
            ..only.clone()
        };
        assert_eq!(asked(&draft, near)["total"]["none"], 1);
        let unknown = ViaPlaceOptions {
            parts: vec!["R3".into()],
            ..only
        };
        let err = draft.via_places(&unknown).unwrap_err().to_string();
        assert!(err.contains("R3"), "{err}");
    }

    #[test]
    fn a_picture_colours_the_pads_and_counts_those_it_shows() {
        let draft = fenced();
        let places = draft.via_places(&ViaPlaceOptions::default()).unwrap();
        let frame = PixelFrame::centred(at(0.0, 0.0), 50.0, 1000, 1000, false);
        let marks = |layer: &str| {
            let picture = DraftPicture {
                draft: &draft,
                attempts: false,
                via_places: Some(&places),
                by_net: false,
            };
            picture.marks(&frame, Some(&[layer.to_string()]))
        };
        let has = |marks: &[Mark], line: &str| {
            let mut marks = marks.iter();
            marks.any(|mark| matches!(&mark.shape, MarkShape::Label { text, .. } if text == line))
        };
        assert!(has(&marks("F.Cu"), "1 no place for a via"));
        assert!(has(&marks("B.Cu"), "0 no place for a via"));
    }
}
