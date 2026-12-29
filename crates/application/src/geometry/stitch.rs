//! A via of a net beside a point, for example a GND via beside a via of a
//! signal that changes its layer.

use pcbcraft_domain::geometry::{distance, GeometryError, Point, TrackAngle};
use serde_json::{json, Value};

use super::check::{near, place, reach, Candidate};
use super::draft::Draft;
use super::dump::round_mm;
use super::escape::is_hole_in_pad;
use super::free::places_around;
use super::nearest::{nearest, NearestOptions};

/// Between the places that are tried.
const STEP: f64 = 0.05;
/// Places from which a track to copper of the net is tried.
const PLACES: usize = 24;
/// Pieces of copper a track is tried to from each place.
const TARGETS: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct StitchOptions {
    pub near: Point,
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

impl StitchOptions {
    pub fn near(near: Point) -> Self {
        Self {
            near,
            radius: 2.0,
            diameter: None,
            drill: None,
            width: None,
            via_in_pad: false,
        }
    }
}

impl Draft {
    /// Add a via at the nearest legal place where it is connected: on copper of
    /// its net, pours as last filled, or by a short track to it. The answer is
    /// that of [`Self::add`] with the `track`. Nothing is added when there is
    /// no such place, and the answer then says `why`.
    pub fn stitch(&mut self, net: &str, options: &StitchOptions) -> Result<Value, GeometryError> {
        let via = |at: Point| Candidate::Via {
            at,
            diameter: options.diameter,
            drill: options.drill,
        };
        let points = places_around(options.near, options.radius, STEP)?;
        let here = via(options.near);
        let (mut placed, small, sizes) = place(self.board(), self.rules(), net, &here)?;
        // A size below the minimum of the board fits nowhere.
        let points = if small.is_empty() { points } else { Vec::new() };
        let reach = reach(self.board(), self.rules());
        let among = near(self.board(), placed.window().grown(options.radius), reach);
        let drill = sizes["drill"].as_f64().unwrap_or_default();
        let mut legal: Vec<Point> = Vec::new();
        let (mut found, mut is_only_in_pad) = (None, false);
        for at in points {
            placed.move_via(at);
            let board = self.board();
            if !placed.fits_well(board, &among, self.rules(), reach) {
                continue;
            }
            if !options.via_in_pad && is_hole_in_pad(board, &among, net, at, drill) {
                is_only_in_pad = true;
                continue;
            }
            if self.is_on_net(at, net) {
                found = Some((at, None));
                break;
            }
            // From places side by side a track finds the same.
            let apart = placed.window().width() / 2.0;
            let is_new = legal.iter().all(|have| distance(*have, at) >= apart);
            if is_new && legal.len() < PLACES {
                legal.push(at);
                if let Some(track) = self.link(net, at, options)? {
                    found = Some((at, Some(track)));
                    break;
                }
            }
        }
        let Some((at, track)) = found else {
            let (at, why) = match legal.first() {
                Some(at) => (*at, "nothing of the net to connect it to"),
                None if is_only_in_pad => (options.near, "no legal place outside of its pads"),
                None => (options.near, "no legal place"),
            };
            let mut answer = self.check(net, &via(at))?;
            answer["ok"] = json!(false);
            let mut answer = self.keep(net, &via(at), answer, false);
            answer["why"] = json!(format!("{why} within {} mm", round_mm(options.radius)));
            answer["track"] = Value::Null;
            return Ok(answer);
        };
        let batch = self.next;
        let mut answer = self.check(net, &via(at))?;
        answer = self.keep(net, &via(at), answer, false);
        answer["distanceMm"] = json!(round_mm(distance(at, options.near)));
        answer["track"] = Value::Null;
        if let Some(track) = track {
            // Once more, now that the via is there.
            let link = self.check(net, &track)?;
            answer["track"] = self.keep(net, &track, link, false);
            // Undo takes back both.
            self.items.last_mut().expect("it was added").batch = batch;
        }
        Ok(answer)
    }

    /// Whether a via here is on copper of its net.
    fn is_on_net(&self, at: Point, net: &str) -> bool {
        let mut layers = self.board().copper_layers.iter();
        layers.any(|layer| self.copper_at(at, layer, net).next().is_some())
    }

    /// A legal track from a place to copper of the net near it.
    fn link(
        &self,
        net: &str,
        from: Point,
        options: &StitchOptions,
    ) -> Result<Option<Candidate>, GeometryError> {
        let copper = nearest(self.board(), net, from, &NearestOptions::default())?;
        let near = copper.iter().filter(|near| near.away <= options.radius);
        for target in near.take(TARGETS) {
            let layer = &self.board().shapes[target.index].layer;
            let track = (&[from, target.at][..], layer.as_str(), options.width);
            let (track, answer) = self.run_track(net, track, TrackAngle::default())?;
            if answer["ok"] == true {
                return Ok(Some(track));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::{rectangle, Source};

    use super::super::check::tests::shape;
    use super::super::draft::tests::{at, draft};
    use super::*;

    fn stitch(draft: &mut Draft, options: &StitchOptions) -> Value {
        draft.stitch("GND", options).unwrap()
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
        let answer = stitch(&mut draft, &StitchOptions::near(at(-5.0, -5.0)));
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
        let options = StitchOptions::near(at(-1.0, 6.5));
        let answer = stitch(&mut draft, &options);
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
    fn a_pad_gets_a_hole_only_when_asked() {
        let mut inside = StitchOptions::near(at(-1.0, 5.0));
        let beside = stitch(&mut draft(), &inside);
        assert_eq!(beside["ok"], true, "{beside:#}");
        // Half the pad and half the hole.
        assert!(beside["distanceMm"].as_f64().unwrap() >= 0.55, "{beside:#}");
        assert_eq!(beside["track"]["ok"], true);
        inside.radius = 0.3;
        let answer = stitch(&mut draft(), &inside);
        let why = "no legal place outside of its pads within 0.3 mm";
        assert_eq!(answer["why"], why);
        assert_eq!(answer["added"], false);
        inside.via_in_pad = true;
        let answer = stitch(&mut draft(), &inside);
        assert_eq!(answer["distanceMm"], 0.0);
        assert_eq!(answer["track"], Value::Null);
    }

    #[test]
    fn without_a_place_or_a_connection_nothing_is_added() {
        let mut draft = draft();
        // On the bus of SDA, with no room to move away.
        let tight = StitchOptions {
            radius: 0.1,
            ..StitchOptions::near(at(0.0, 0.0))
        };
        let answer = stitch(&mut draft, &tight);
        assert_eq!(answer["ok"], false);
        assert_eq!(answer["added"], false);
        assert_eq!(answer["why"], "no legal place within 0.1 mm");
        assert_eq!(answer["violations"][0]["net"], "SDA");
        // Far from all GND.
        let answer = stitch(&mut draft, &StitchOptions::near(at(-5.0, -5.0)));
        assert_eq!(answer["ok"], false);
        let why = answer["why"].as_str().unwrap();
        assert!(why.starts_with("nothing of the net to connect"), "{why}");
        assert_eq!(answer["violations"], json!([]));
        // Too small for the board anywhere.
        let small = StitchOptions {
            diameter: Some(0.4),
            ..StitchOptions::near(at(-1.0, 6.5))
        };
        let answer = stitch(&mut draft, &small);
        assert_eq!(answer["violations"][0]["rule"], "via-diameter");
        assert!(draft.is_empty());
        let endless = StitchOptions {
            radius: 1000.0,
            ..StitchOptions::near(at(0.0, 0.0))
        };
        assert!(draft.stitch("GND", &endless).is_err());
    }
}
