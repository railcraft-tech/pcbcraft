//! A via of a net beside a point, for example a GND via beside a via of a
//! signal that changes its layer, or a via that is joined to one pad.

use std::collections::BTreeSet;

use pcbcraft_domain::geometry::{
    distance, is_joined, outline_window, GeometryError, Outline, Point, Source, TrackAngle,
};
use serde_json::{json, Value};

use super::check::{near, place, reach, Candidate};
use super::draft::{Draft, PadId};
use super::dump::round_mm;
use super::escape::is_hole_in_pad;
use super::free::places_around;
use super::nearest::{nearest, NearestOptions};
use super::pours::Group;
use super::shapes::find_pad;

/// Between the places that are tried.
const STEP: f64 = 0.05;
/// Places from which a track to copper of the net is tried.
const PLACES: usize = 24;
/// Pieces of copper a track is tried to from each place.
const TARGETS: usize = 8;

/// What the via is for.
#[derive(Debug, Clone, PartialEq)]
pub enum StitchTo {
    /// Any copper of a net near a point.
    Net { net: String, near: Point },
    /// One pad, or copper that it is connected with. The via is near the pad
    /// unless another point is named.
    Pad {
        part: String,
        pad: String,
        near: Option<Point>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct StitchOptions {
    /// How far from the point the via may be, and how long a track to it.
    pub radius: f64,
    /// Omitted sizes come from the net class.
    pub diameter: Option<f64>,
    pub drill: Option<f64>,
    /// Of the track, when the via needs one.
    pub width: Option<f64>,
    /// Whether the hole may be in a pad of the net.
    pub via_in_pad: bool,
}

impl Default for StitchOptions {
    fn default() -> Self {
        Self {
            radius: 2.0,
            diameter: None,
            drill: None,
            width: None,
            via_in_pad: false,
        }
    }
}

/// A [`StitchTo`] with what the board says about it.
struct Seam {
    net: String,
    near: Point,
    /// Of the via.
    diameter: f64,
    drill: f64,
    pad: Option<Joints>,
}

/// The copper of a net around one of its pads.
struct Joints {
    pad: PadId,
    /// The copper that the pad is connected with.
    own: Group,
    /// The rest in connected groups, the one with most pads first.
    others: Vec<Group>,
}

impl Seam {
    /// What the via should reach, the best first: for a pad that is cut off the
    /// largest group of the net, or else another one. Last anything will do.
    fn wishes(&self) -> Vec<Option<&[Group]>> {
        let pad = self.pad.as_ref();
        let pad = pad.filter(|pad| {
            let most = pad.others.first();
            most.is_some_and(|most| most.pads.len() >= pad.own.pads.len())
        });
        let others = pad.map(|pad| pad.others.as_slice());
        let wishes = others.map(|others| [Some(&others[..1]), Some(others)]);
        wishes.into_iter().flatten().chain([None]).collect()
    }
}

/// What a search came to.
#[derive(Default)]
struct Search {
    /// The place, and the track that the via needs there.
    found: Option<(Point, Option<Candidate>)>,
    /// A legal place without anything to connect it to.
    legal: Option<Point>,
    is_only_in_pad: bool,
}

impl Draft {
    /// Add a via at the nearest legal place where it is connected, by itself or
    /// by a short track. For a net that is on any copper of it, pours as last
    /// filled. For a pad it is on what the pad is connected with when the pours
    /// are filled now, and rather where it reaches the most of the net. The
    /// answer is that of [`Self::add`] with the `track`. Nothing is added when
    /// there is no such place, and the answer then says `why`.
    pub fn stitch(
        &mut self,
        to: &StitchTo,
        options: &StitchOptions,
    ) -> Result<Value, GeometryError> {
        let seam = self.seam(to, options)?;
        let net = seam.net.as_str();
        let via = |at: Point| via_at(at, options);
        let search = self.best(&seam, options)?;
        let Some((at, track)) = search.found else {
            let (at, why) = match (search.legal, &seam.pad) {
                (Some(at), None) => (at, "nothing of the net to connect it to".into()),
                (Some(at), Some(joints)) => (at, format!("no way for a track to {}", joints.pad)),
                (None, _) if search.is_only_in_pad => {
                    (seam.near, "no legal place outside of its pads".into())
                }
                (None, _) => (seam.near, "no legal place".into()),
            };
            let mut answer = self.check(net, &via(at))?;
            answer["ok"] = json!(false);
            let mut answer = self.keep(net, &via(at), answer, false);
            answer["why"] = json!(format!("{why} within {} mm", round_mm(options.radius)));
            answer["track"] = Value::Null;
            return Ok(answer);
        };
        let joins = self.joins(at, &seam);
        let batch = self.next;
        let mut answer = self.check(net, &via(at))?;
        answer = self.keep(net, &via(at), answer, false);
        answer["distanceMm"] = json!(round_mm(distance(at, seam.near)));
        answer["track"] = Value::Null;
        if let Some(joins) = joins {
            answer["joins"] = json!(joins);
        }
        if let Some(track) = track {
            // Once more, now that the via is there.
            let link = self.check(net, &track)?;
            answer["track"] = self.keep(net, &track, link, false);
            // Undo takes back both.
            self.items.last_mut().expect("it was added").batch = batch;
        }
        Ok(answer)
    }

    /// Where [`Self::stitch`] puts the via, and the track that it needs there.
    pub(super) fn stitch_place(
        &self,
        to: &StitchTo,
        options: &StitchOptions,
    ) -> Result<Option<(Candidate, Option<Candidate>)>, GeometryError> {
        let found = self.best(&self.seam(to, options)?, options)?.found;
        Ok(found.map(|(at, track)| (via_at(at, options), track)))
    }

    fn best(&self, seam: &Seam, options: &StitchOptions) -> Result<Search, GeometryError> {
        let mut search = Search::default();
        for wish in seam.wishes() {
            search = self.search(seam, options, wish)?;
            if search.found.is_some() {
                break;
            }
        }
        Ok(search)
    }

    fn seam(&self, to: &StitchTo, options: &StitchOptions) -> Result<Seam, GeometryError> {
        let (net, near, pad) = match to {
            StitchTo::Net { net, near } => (net.clone(), *near, None),
            StitchTo::Pad { part, pad, near } => {
                let (joints, net, center) = self.joints((part, pad), *near)?;
                (net, near.unwrap_or(center), Some(joints))
            }
        };
        let (_, _, sizes) = place(self.board(), self.rules(), &net, &via_at(near, options))?;
        let size = |name: &str| sizes[name].as_f64().unwrap_or_default();
        Ok(Seam {
            net,
            near,
            diameter: size("diameter"),
            drill: size("drill"),
            pad,
        })
    }

    /// The copper around a pad, its net, and its middle.
    fn joints(
        &self,
        (part, number): (&str, &str),
        near: Option<Point>,
    ) -> Result<(Joints, String, Point), GeometryError> {
        find_pad(self.board(), part, number)?;
        // A part can have several pads with one number.
        let pads = self.board().shapes.iter().filter(|shape| {
            shape.source == Source::Pad
                && shape.reference.as_deref() == Some(part)
                && shape.pad.as_deref() == Some(number)
        });
        let pads = pads.map(|shape| (shape, outline_window(&shape.occupied).center()));
        let away = |at: Point| near.map_or(0.0, |near| distance(near, at));
        let pad = pads.min_by(|one, other| away(one.1).total_cmp(&away(other.1)));
        let (pad, center) = pad.expect("it was found before");
        let Some(net) = pad.net.clone() else {
            let message = format!("{part}.{number} has no net to connect");
            return Err(GeometryError::Unknown(message));
        };
        let pad = PadId::of(pad);
        let mut others = self.connected_groups(&net);
        others.sort_by_key(|group| std::cmp::Reverse(group.pads.len()));
        let own = others.iter().position(|group| group.pads.contains(&pad));
        let Some(own) = own else {
            let message = format!("{part}.{number} has no copper to connect");
            return Err(GeometryError::Unknown(message));
        };
        let own = others.remove(own);
        Ok((Joints { pad, own, others }, net, center))
    }

    /// The nearest legal place that is connected, from the point outwards. With
    /// `reached` only places on one of these groups count.
    fn search(
        &self,
        seam: &Seam,
        options: &StitchOptions,
        reached: Option<&[Group]>,
    ) -> Result<Search, GeometryError> {
        let net = seam.net.as_str();
        let points = places_around(seam.near, options.radius, STEP)?;
        let here = via_at(seam.near, options);
        let (mut placed, small, _) = place(self.board(), self.rules(), net, &here)?;
        // A size below the minimum of the board fits nowhere.
        let points = if small.is_empty() { points } else { Vec::new() };
        let reach = reach(self.board(), self.rules());
        let board = self.board();
        let among = near(board, placed.window().grown(options.radius), reach);
        let mut fits = |at: Point| {
            placed.move_via(at);
            placed.fits_well(board, &among, self.rules(), reach)
        };
        let is_in_pad =
            |at: Point| !options.via_in_pad && is_hole_in_pad(board, &among, net, at, seam.drill);
        let mut legal: Vec<Point> = Vec::new();
        let mut search = Search::default();
        for at in points {
            let is_on = |group: &Group| self.is_on_group(at, seam, group);
            if reached.is_some_and(|reached| !reached.iter().any(is_on)) {
                continue;
            }
            if !fits(at) {
                continue;
            }
            if is_in_pad(at) {
                search.is_only_in_pad = true;
                continue;
            }
            if self.is_joined(at, seam) {
                // KiCad reports a track that ends in a via beside its middle.
                let ends = self.track_ends(net).into_iter();
                let mut ends = ends.filter(|end| distance(*end, at) < seam.diameter / 2.0);
                let end = ends.find(|end| fits(*end) && !is_in_pad(*end));
                search.found = Some((end.unwrap_or(at), None));
                break;
            }
            // From places side by side a track finds the same.
            let apart = seam.diameter / 2.0;
            let is_new = legal.iter().all(|have| distance(*have, at) >= apart);
            if is_new && legal.len() < PLACES {
                legal.push(at);
                if let Some(track) = self.link(seam, at, options)? {
                    search.found = Some((at, Some(track)));
                    break;
                }
            }
        }
        search.legal = legal.first().copied();
        Ok(search)
    }

    /// Whether a via here is on copper of its net, or on that of its pad.
    fn is_joined(&self, at: Point, seam: &Seam) -> bool {
        match &seam.pad {
            Some(pad) => self.is_on_group(at, seam, &pad.own),
            None => {
                let mut layers = self.board().copper_layers.iter();
                layers.any(|layer| self.copper_at(at, layer, &seam.net).next().is_some())
            }
        }
    }

    /// Whether a via here is joined to copper of a group on any layer, pours
    /// filled as they would be now.
    fn is_on_group(&self, at: Point, seam: &Seam, group: &Group) -> bool {
        let poured = !group.islands.is_empty() && {
            let fills = &self.fills().fills;
            let mut islands = group.islands.iter();
            islands.any(|&(fill, island)| {
                let islands = &fills[fill].islands;
                let cell = islands.grid.cell(at);
                cell.is_some_and(|cell| islands.at(cell) == Some(island))
            })
        };
        let shapes = &self.board().shapes;
        let mut copper = group.shapes.iter().map(|&index| &shapes[index]);
        let ring = Outline::Circle {
            center: at,
            radius: seam.diameter / 2.0,
        };
        poured || copper.any(|shape| is_joined(&ring, &shape.occupied))
    }

    /// How many pads a via here connects with the one it is for.
    fn joins(&self, at: Point, seam: &Seam) -> Option<usize> {
        let others = seam.pad.as_ref()?.others.iter();
        let others = others.filter(|group| self.is_on_group(at, seam, group));
        Some(others.map(|group| group.pads.len()).sum())
    }

    /// A legal track from a place to copper of the net near it, or to that of
    /// the pad.
    fn link(
        &self,
        seam: &Seam,
        from: Point,
        options: &StitchOptions,
    ) -> Result<Option<Candidate>, GeometryError> {
        let copper = nearest(self.board(), &seam.net, from, &NearestOptions::default())?;
        let own = seam.pad.as_ref().map(|pad| &pad.own.shapes);
        let own: Option<BTreeSet<&usize>> = own.map(|shapes| shapes.iter().collect());
        let near = copper.iter().filter(|near| near.away <= options.radius);
        let near = near.filter(|near| own.as_ref().is_none_or(|own| own.contains(&near.index)));
        for target in near.take(TARGETS) {
            let layer = &self.board().shapes[target.index].layer;
            // A pour can end in a via.
            let to = self.middle_there(&seam.net, layer, target.at);
            let track = (&[from, to][..], layer.as_str(), options.width);
            let (track, answer) = self.run_track(&seam.net, track, TrackAngle::default())?;
            if answer["ok"] == true {
                return Ok(Some(track));
            }
        }
        Ok(None)
    }
}

fn via_at(at: Point, options: &StitchOptions) -> Candidate {
    Candidate::Via {
        at,
        diameter: options.diameter,
        drill: options.drill,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pcbcraft_domain::geometry::{apply_clearance, rectangle, PadLink};

    use super::super::check::tests::{rules, shape};
    use super::super::draft::tests::{at, draft};
    use super::super::pours::tests as pours;
    use super::*;

    fn stitch(draft: &mut Draft, near: Point, options: &StitchOptions) -> Value {
        let to = StitchTo::Net {
            net: "GND".into(),
            near,
        };
        draft.stitch(&to, options).unwrap()
    }

    #[test]
    fn on_a_pour_a_via_needs_no_track() {
        let mut draft = draft();
        let copper = rectangle(at(-5.0, -5.0), 6.0, 6.0);
        let pour = shape(Source::Zone, "B.Cu", Some("GND"), copper);
        draft.board_mut().push_shape(pour);
        let signal = Candidate::Via {
            at: at(-5.0, -5.0),
            diameter: None,
            drill: None,
        };
        draft.add("SDA", &signal, false).unwrap();
        let answer = stitch(&mut draft, at(-5.0, -5.0), &StitchOptions::default());
        assert_eq!(answer["ok"], true, "{answer:#}");
        assert_eq!(answer["added"], true);
        assert_eq!(answer["id"], 2);
        assert_eq!(answer["track"], Value::Null);
        // Twice the radius of 0.3 and the clearance of 0.2.
        assert_eq!(answer["distanceMm"], 0.8);
        assert_eq!(draft.items().len(), 2);
    }

    #[test]
    fn a_via_that_would_hang_on_nothing_gets_a_track() {
        let mut draft = draft();
        // The GND pad of R2 is at (-1, 5) on F.Cu, 0.8 wide.
        let answer = stitch(&mut draft, at(-1.0, 6.5), &StitchOptions::default());
        assert_eq!(answer["ok"], true, "{answer:#}");
        assert_eq!(answer["candidate"]["at"], json!([-1.0, 6.5]));
        assert_eq!(answer["track"]["ok"], true);
        assert_eq!(answer["track"]["candidate"]["layer"], "F.Cu");
        let points = &answer["track"]["candidate"]["points"];
        assert_eq!(points[0], json!([-1.0, 6.5]));
        assert_eq!(points[1], json!([-1.0, 5.0]));
        assert_eq!(draft.items().len(), 2);
        assert!(!draft.stands_alone(draft.items()[0]));
        // Both go together.
        assert_eq!(draft.undo(), Some(1));
        assert!(draft.is_empty());
    }

    #[test]
    fn a_track_to_a_pour_that_ends_in_a_via_goes_to_the_middle_of_it() {
        let mut draft = draft();
        let middle = at(-7.0, -7.0);
        let copper = |source, outline| shape(source, "F.Cu", Some("GND"), outline);
        let ring = Outline::Circle {
            center: middle,
            radius: 0.3,
        };
        let pour = rectangle(at(-8.0, -7.0), 2.3, 1.0);
        for shape in [copper(Source::Zone, pour), copper(Source::Via, ring)] {
            draft.board_mut().push_shape(shape);
        }
        let answer = stitch(&mut draft, at(-5.5, -7.0), &StitchOptions::default());
        assert_eq!(answer["ok"], true, "{answer:#}");
        let points = &answer["track"]["candidate"]["points"];
        assert_eq!(points[1], json!([-7.0, -7.0]), "{answer:#}");
    }

    #[test]
    fn a_via_that_covers_the_end_of_a_track_is_put_on_that_end() {
        let mut draft = draft();
        let track = Candidate::Track {
            points: vec![at(-7.0, -7.0), at(-7.0, -5.5)],
            layer: "F.Cu".into(),
            width: None,
        };
        draft.add("GND", &track, false).unwrap();
        let answer = stitch(&mut draft, at(-6.95, -7.05), &StitchOptions::default());
        assert_eq!(answer["candidate"]["at"], json!([-7.0, -7.0]), "{answer:#}");
        assert_eq!(answer["track"], Value::Null);
    }

    #[test]
    fn a_pad_gets_a_hole_only_when_asked() {
        let center = at(-1.0, 5.0);
        let mut inside = StitchOptions::default();
        let beside = stitch(&mut draft(), center, &inside);
        assert_eq!(beside["ok"], true, "{beside:#}");
        // Half the pad and half the hole.
        assert!(beside["distanceMm"].as_f64().unwrap() >= 0.55, "{beside:#}");
        assert_eq!(beside["track"]["ok"], true);
        inside.radius = 0.3;
        let answer = stitch(&mut draft(), center, &inside);
        let why = "no legal place outside of its pads within 0.3 mm";
        assert_eq!(answer["why"], why);
        assert_eq!(answer["added"], false);
        inside.via_in_pad = true;
        let answer = stitch(&mut draft(), center, &inside);
        assert_eq!(answer["distanceMm"], 0.0);
        assert_eq!(answer["track"], Value::Null);
    }

    #[test]
    fn without_a_place_or_a_connection_nothing_is_added() {
        let mut draft = draft();
        // On the bus of SDA, with no room to move away.
        let tight = StitchOptions {
            radius: 0.1,
            ..StitchOptions::default()
        };
        let answer = stitch(&mut draft, at(0.0, 0.0), &tight);
        assert_eq!(answer["ok"], false);
        assert_eq!(answer["added"], false);
        assert_eq!(answer["why"], "no legal place within 0.1 mm");
        assert_eq!(answer["violations"][0]["net"], "SDA");
        // Far from all GND.
        let answer = stitch(&mut draft, at(-5.0, -5.0), &StitchOptions::default());
        assert_eq!(answer["ok"], false);
        let why = answer["why"].as_str().unwrap();
        assert!(why.starts_with("nothing of the net to connect"), "{why}");
        assert_eq!(answer["violations"], json!([]));
        // Too small for the board anywhere.
        let small = StitchOptions {
            diameter: Some(0.4),
            ..StitchOptions::default()
        };
        let answer = stitch(&mut draft, at(-1.0, 6.5), &small);
        assert_eq!(answer["violations"][0]["rule"], "via-diameter");
        assert!(draft.is_empty());
        let endless = StitchOptions {
            radius: 1000.0,
            ..StitchOptions::default()
        };
        let to = StitchTo::Net {
            net: "GND".into(),
            near: at(0.0, 0.0),
        };
        assert!(draft.stitch(&to, &endless).is_err());
    }

    /// C1 on the front in a pour of GND, which ties its pads by `link`, and the
    /// pads R1 and R2 on the back in another one, which begins at `left`.
    fn between_planes(link: PadLink, left: f64) -> Draft {
        let mut board = pours::board();
        board.pours[0].outline = rectangle(at((left + 8.0) / 2.0, 0.0), 8.0 - left, 16.0);
        let mut front = pours::pour("GND", rectangle(at(0.0, 0.0), 16.0, 16.0));
        front.layers = vec!["F.Cu".into()];
        front.pads = link;
        board.pours.push(front);
        let mut pad = pours::pad("C1", "GND", 0.0, 0.0);
        pad.layer = "F.Cu".into();
        board.shapes.push(pad);
        apply_clearance(&mut board, &rules());
        Draft::new(Arc::new(board), Arc::new(rules()))
    }

    fn from_pad(draft: &mut Draft, near: Option<Point>) -> Value {
        let to = StitchTo::Pad {
            part: "C1".into(),
            pad: "1".into(),
            near,
        };
        draft.stitch(&to, &StitchOptions::default()).unwrap()
    }

    #[test]
    fn a_via_from_a_pad_is_joined_to_it_and_not_only_to_the_pour_beside_it() {
        // The pour on the front goes around the pad with a gap.
        let mut draft = between_planes(PadLink::None, -8.0);
        assert_eq!(draft.connected_groups("GND").len(), 2);
        let mut beside = draft.clone();
        let filled = rectangle(at(0.0, 0.0), 16.0, 16.0);
        let filled = shape(Source::Zone, "B.Cu", Some("GND"), filled);
        beside.board_mut().push_shape(filled);
        let answer = stitch(&mut beside, at(0.0, 2.0), &StitchOptions::default());
        assert_eq!(
            (&answer["ok"], &answer["track"]),
            (&json!(true), &Value::Null)
        );
        assert_eq!(beside.connected_groups("GND").len(), 2);
        let answer = from_pad(&mut draft, Some(at(0.0, 2.0)));
        assert_eq!(answer["distanceMm"], 0.0, "{answer:#}");
        assert_eq!(answer["track"]["candidate"]["points"][1], json!([0.0, 0.0]));
        // R1 and R2.
        assert_eq!(answer["joins"], 2);
        assert_eq!(draft.connected_groups("GND").len(), 1);
        assert_eq!(draft.undo(), Some(1));
    }

    #[test]
    fn a_via_from_a_pad_needs_no_track_in_a_pour_that_it_is_tied_to() {
        let mut draft = between_planes(PadLink::Solid, -8.0);
        let answer = from_pad(&mut draft, Some(at(0.0, 2.0)));
        assert_eq!(answer["candidate"]["at"], json!([0.0, 2.0]));
        assert_eq!(
            (&answer["track"], &answer["joins"]),
            (&Value::Null, &json!(2))
        );
        assert_eq!(draft.connected_groups("GND").len(), 1);
    }

    #[test]
    fn a_via_from_a_pad_goes_where_it_reaches_the_rest_of_the_net() {
        // The pour on the back begins 1.5 mm to the right of the pad.
        let mut draft = between_planes(PadLink::Solid, 1.5);
        let answer = from_pad(&mut draft, None);
        assert_eq!(answer["ok"], true, "{answer:#}");
        assert!(answer["distanceMm"].as_f64().unwrap() > 1.5, "{answer:#}");
        assert_eq!(answer["joins"], 1);
        // Too far away, so the via is only where it is joined to the pad.
        let mut draft = between_planes(PadLink::Solid, 4.0);
        let answer = from_pad(&mut draft, None);
        assert_eq!((&answer["ok"], &answer["joins"]), (&json!(true), &json!(0)));
        assert!(answer["distanceMm"].as_f64().unwrap() < 1.0, "{answer:#}");
    }

    #[test]
    fn a_pad_without_a_net_has_nothing_to_stitch() {
        let mut board = pours::board();
        let mut pad = pours::pad("C1", "GND", 0.0, 0.0);
        pad.net = None;
        board.shapes.push(pad);
        let mut draft = Draft::new(Arc::new(board), Arc::new(rules()));
        let mut stitch = |pad: &str| {
            let to = StitchTo::Pad {
                part: "C1".into(),
                pad: pad.into(),
                near: None,
            };
            let answer = draft.stitch(&to, &StitchOptions::default());
            answer.unwrap_err().to_string()
        };
        assert_eq!(stitch("1"), "C1.1 has no net to connect");
        assert!(stitch("2").contains("pad on C1"));
    }
}
