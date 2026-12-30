//! Repairs of tracks that are there: sharp corners cut off, and ends led to
//! the middle of a pad.

use std::collections::{BTreeMap, BTreeSet};

use pcbcraft_domain::geometry::maze::through;
use pcbcraft_domain::geometry::{
    bend_degrees, contains, cut_ways, distance, outline_window, stadium_axis, Change,
    GeometryError, Outline, Point, Source,
};
use serde_json::{json, Value};

use super::check::Candidate;
use super::draft::{point_json, Draft};
use super::dump::round_mm;

/// A bend this much over the limit is rounding.
const SLACK_DEGREES: f64 = 0.5;
/// Ends this close to each other meet.
const MEETS_MM: f64 = 1e-4;
/// The end of a track and the middle of a via that are so near are one point.
/// KiCad gives the middle of some pads a nanometre beside where it is.
const ONE_POINT_MM: f64 = 1e-3;

/// A track that may be changed.
struct Run {
    id: Id,
    net: String,
    layer: String,
    width: f64,
    points: Vec<Point>,
}

#[derive(Clone, PartialEq)]
enum Id {
    Base(String),
    Item(u32),
}

/// A bend between two tracks, or in one.
struct Corner {
    /// The tracks by their places among all.
    runs: Vec<usize>,
    /// The line through it, and its place on that line.
    line: Vec<Point>,
    nth: usize,
    degrees: f64,
}

impl Draft {
    /// A new via or track at the very place of what it meets. KiCad reports a
    /// track that ends a nanometre beside the middle of a via.
    pub(super) fn as_one_point(&self, mut change: Change) -> Change {
        let (net, is_via, mut ends) = match &mut change {
            Change::Via { net, at, .. } => (net, true, vec![at]),
            Change::Track { net, points, .. } => match &mut points[..] {
                [from, .., to] => (net, false, vec![from, to]),
                _ => return change,
            },
            _ => return change,
        };
        let known = match is_via {
            true => self.track_ends(net),
            false => self.vias_of(net),
        };
        for there in known {
            for end in ends
                .iter_mut()
                .filter(|end| distance(***end, there) < ONE_POINT_MM)
            {
                **end = there;
            }
        }
        change
    }

    /// Where the tracks of a net end, those of the board and of the draft.
    pub(super) fn track_ends(&self, net: &str) -> Vec<Point> {
        let new = self.items.iter().flat_map(|item| match &item.change {
            Change::Track {
                net: own, points, ..
            } if own == net => vec![points[0], points[points.len() - 1]],
            _ => Vec::new(),
        });
        self.kept_places(net, false).chain(new).collect()
    }

    /// Where the vias of a net are, those of the board and of the draft.
    fn vias_of(&self, net: &str) -> Vec<Point> {
        let new = self.items.iter().filter_map(|item| match &item.change {
            Change::Via { net: own, at, .. } if own == net => Some(*at),
            _ => None,
        });
        self.kept_places(net, true).chain(new).collect()
    }

    /// The places of the vias of the board that the draft leaves there, or the
    /// ends of the tracks.
    fn kept_places<'a>(&'a self, net: &'a str, vias: bool) -> impl Iterator<Item = Point> + 'a {
        let base = self.base();
        let kept = base.copper.iter().enumerate().filter(move |(index, item)| {
            let is_there = !self.board().shapes[item.shapes.start].is_blank();
            is_there && base.is_via(*index) == vias && base.copper_net(*index) == Some(net)
        });
        kept.flat_map(|(_, item)| item.ends)
    }

    /// The middle of the pad or via of a net that a point is in, or the point.
    pub(super) fn middle_there(&self, net: &str, layer: &str, at: Point) -> Point {
        let shapes = self.copper_at(at, layer, net);
        let shapes = shapes.map(|index| &self.board().shapes[index]);
        let mut round = shapes.filter(|own| matches!(own.source, Source::Pad | Source::Via));
        let middle = round.find_map(|own| {
            let middle = outline_window(&own.occupied).center();
            contains(&own.occupied, middle).then_some(middle)
        });
        middle.unwrap_or(at)
    }

    /// Points of a track with ends that are in a pad or via of the net led to
    /// the middle of it. The pieces at the ends move aside with them, so the
    /// angles stay.
    pub fn led_to_middles(&self, net: &str, layer: &str, points: &[Point]) -> Vec<Point> {
        let [from, .., to] = points else {
            return points.to_vec();
        };
        let middle = |at: Point| self.middle_there(net, layer, at);
        let (from, to) = (middle(*from), middle(*to));
        through(points, from, to).unwrap_or_else(|| {
            let between = &points[1..points.len() - 1];
            let line = [&[from], between, &[to]];
            line.concat()
        })
    }

    /// Cut off the corners of tracks that bend by more than `most` degrees, of
    /// these nets or of all. Only bends in the open count: not those on a pad,
    /// a via, or a pour of the net, nor where more than two tracks meet.
    /// Tracks that are locked or in a group stay.
    pub fn fix_corners(&mut self, nets: &[String], most: f64) -> Result<Value, GeometryError> {
        if !(0.0..180.0).contains(&most) {
            let text = format!("a bend of {most} degrees is no limit, 45 is the usual one");
            return Err(GeometryError::Unknown(text));
        }
        for net in nets {
            self.base().known_net(net)?;
        }
        let first = self.next;
        let (mut fixed, mut left) = (Vec::new(), Vec::new());
        let mut tried: Vec<(String, Point)> = Vec::new();
        loop {
            let runs = self.runs(nets);
            let corner = self.corners(&runs, most).into_iter().find(|corner| {
                let (at, layer) = (corner.line[corner.nth], &runs[corner.runs[0]].layer);
                let mut tried = tried.iter();
                !tried.any(|own| own.0 == *layer && distance(own.1, at) < MEETS_MM)
            });
            let Some(corner) = corner else {
                break;
            };
            let (at, own) = (corner.line[corner.nth], &runs[corner.runs[0]]);
            tried.push((own.layer.clone(), at));
            let mut entry = json!({
                "net": own.net,
                "layer": own.layer,
                "at": point_json(at),
                "degrees": corner.degrees.round(),
            });
            match self.smooth(&runs, &corner)? {
                Ok(id) => {
                    entry["id"] = json!(id);
                    fixed.push(entry);
                }
                Err(violations) => {
                    entry["violations"] = violations;
                    left.push(entry);
                }
            }
        }
        // One step for `undo`.
        let new = self.items.iter_mut().filter(|item| item.id >= first);
        new.for_each(|item| item.batch = first);
        Ok(json!({ "ok": left.is_empty(), "fixed": fixed, "left": left }))
    }

    /// The tracks that may be changed. Those of the draft are lines with
    /// corners, those of the board are straight.
    fn runs(&self, nets: &[String]) -> Vec<Run> {
        let is_wanted = |net: &str| nets.is_empty() || nets.iter().any(|own| own == net);
        let (base, gone) = (self.base(), self.gone());
        let mut runs = Vec::new();
        for (index, item) in base.copper.iter().enumerate() {
            let Some(net) = base.copper_net(index).filter(|net| is_wanted(net)) else {
                continue;
            };
            let shape = &base.shapes[item.shapes.start];
            let Outline::Path(path) = &shape.occupied else {
                continue;
            };
            let is_free = shape.source == Source::Track && item.hold.is_none();
            let axis = stadium_axis(path).filter(|_| is_free && !gone.contains(&index));
            if let Some((.., half)) = axis {
                runs.push(Run {
                    id: Id::Base(item.id.clone()),
                    net: net.into(),
                    layer: shape.layer.clone(),
                    width: shape.width.unwrap_or_else(|| round_mm(2.0 * half)),
                    points: item.ends.to_vec(),
                });
            }
        }
        for item in &self.items {
            if let Change::Track {
                net,
                layer,
                width,
                points,
            } = &item.change
            {
                if is_wanted(net) {
                    runs.push(Run {
                        id: Id::Item(item.id),
                        net: net.clone(),
                        layer: layer.clone(),
                        width: *width,
                        points: points.clone(),
                    });
                }
            }
        }
        runs
    }

    fn corners(&self, runs: &[Run], most: f64) -> Vec<Corner> {
        let mut corners = Vec::new();
        let mut add = |corner: Corner| {
            let own = &runs[corner.runs[0]];
            let at = corner.line[corner.nth];
            if corner.degrees > most + SLACK_DEGREES && self.is_open(own, at, &corner.runs) {
                corners.push(corner);
            }
        };
        let bend =
            |line: &[Point], nth: usize| bend_degrees(line[nth - 1], line[nth], line[nth + 1]);
        let mut tips: BTreeMap<(&str, &str, i64, i64), Vec<usize>> = BTreeMap::new();
        for (index, run) in runs.iter().enumerate() {
            for nth in 1..run.points.len().saturating_sub(1) {
                if let Some(degrees) = bend(&run.points, nth) {
                    add(Corner {
                        runs: vec![index],
                        line: run.points.clone(),
                        nth,
                        degrees,
                    });
                }
            }
            for at in [run.points[0], run.points[run.points.len() - 1]] {
                let cell = |mm: f64| (mm / MEETS_MM).round() as i64;
                let place = (run.net.as_str(), run.layer.as_str(), cell(at.x), cell(at.y));
                tips.entry(place).or_default().push(index);
            }
        }
        for meeting in tips.values() {
            let &[one, other] = &meeting[..] else {
                continue;
            };
            if one == other || (runs[one].width - runs[other].width).abs() > MEETS_MM {
                continue;
            }
            let (mut line, mut rest) = (runs[one].points.clone(), runs[other].points.clone());
            // The end of the first line is the start of the second one.
            let ends = |line: &[Point]| [line[0], line[line.len() - 1]];
            if ends(&rest)
                .iter()
                .any(|end| distance(*end, line[0]) < MEETS_MM)
            {
                line.reverse();
            }
            let nth = line.len() - 1;
            if distance(rest[0], line[nth]) >= MEETS_MM {
                rest.reverse();
            }
            line.extend(&rest[1..]);
            if let Some(degrees) = bend(&line, nth) {
                add(Corner {
                    runs: vec![one, other],
                    line,
                    nth,
                    degrees,
                });
            }
        }
        corners
    }

    /// Whether nothing of the net but these tracks is at a point.
    fn is_open(&self, own: &Run, at: Point, among: &[usize]) -> bool {
        let here: Vec<usize> = self.copper_at(at, &own.layer, &own.net).collect();
        let tracks = here.iter().filter(|&&index| {
            let shape = &self.board().shapes[index];
            shape.source == Source::Track
        });
        // In a line with corners two pieces meet there as well.
        here.len() == tracks.count() && here.len() == 2.max(among.len())
    }

    /// Put a line with a smaller bend in the place of a corner: the id of the
    /// new track, or what is in the way of the smallest cut.
    fn smooth(
        &mut self,
        runs: &[Run],
        corner: &Corner,
    ) -> Result<Result<u32, Value>, GeometryError> {
        let before = self.clone();
        let mut ids = BTreeSet::new();
        for run in corner.runs.iter().map(|&run| &runs[run]) {
            match &run.id {
                Id::Base(id) => {
                    ids.insert(id.clone());
                }
                Id::Item(id) => {
                    self.remove(*id).expect("it is there");
                }
            }
        }
        if !ids.is_empty() {
            let ids = ids.into_iter().collect();
            self.put(Change::Unroute { ids });
        }
        let own = &runs[corner.runs[0]];
        let (line, nth) = (&corner.line, corner.nth);
        let mut violations = json!([]);
        for way in cut_ways(line[nth - 1], line[nth], line[nth + 1]) {
            let mut points = [&line[..nth - 1], &way, &line[nth + 2..]].concat();
            points.dedup_by(|one, other| distance(*one, *other) < MEETS_MM);
            let track = Candidate::Track {
                points: points.clone(),
                layer: own.layer.clone(),
                width: Some(own.width),
            };
            let answer = self.check(&own.net, &track)?;
            if answer["ok"] == true {
                return Ok(Ok(self.put(Change::Track {
                    net: own.net.clone(),
                    layer: own.layer.clone(),
                    width: own.width,
                    points,
                })));
            }
            violations = answer["violations"].clone();
        }
        *self = before;
        Ok(Err(violations))
    }
}

#[cfg(test)]
mod tests {
    use super::super::check::tests::rules;
    use super::super::draft::tests::{at, draft};
    use super::super::route::tests::Table;
    use super::*;

    fn corner_at(table: Table) -> Draft {
        table
            .track("SDA", "F.Cu", (-5.0, 0.0), (0.0, 0.0))
            .track("SDA", "F.Cu", (0.0, 0.0), (0.0, 4.0))
            .with(rules())
    }

    fn table() -> Table {
        let table = Table::new(&["F.Cu", "B.Cu"]).pad("R1", "SDA", -5.0, 0.0);
        table.pad("R2", "SDA", 0.0, 4.0)
    }

    #[test]
    fn a_right_angle_of_the_board_is_cut_off() {
        let mut draft = corner_at(table());
        let answer = draft.fix_corners(&[], 45.0).unwrap();
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(answer["fixed"].as_array().unwrap().len(), 1);
        assert_eq!(answer["fixed"][0]["degrees"], 90.0);
        let summary = draft.summary(None).unwrap();
        assert_eq!(summary["ok"], true, "{summary}");
        assert_eq!(draft.summary(None).unwrap()["opens"], json!([]));
        // Nothing is left to do, and a right angle can be allowed.
        let again = draft.fix_corners(&["SDA".into()], 45.0).unwrap();
        assert_eq!(again["fixed"], json!([]));
        let mut draft = corner_at(table());
        assert_eq!(draft.fix_corners(&[], 90.0).unwrap()["fixed"], json!([]));
    }

    #[test]
    fn a_corner_that_is_covered_or_has_no_room_stays() {
        // On a pad of its own net it is no bend.
        let mut draft = corner_at(table().pad("R3", "SDA", 0.0, 0.0));
        let answer = draft.fix_corners(&[], 45.0).unwrap();
        assert_eq!(answer, json!({ "ok": true, "fixed": [], "left": [] }));
        // Another net in the corner, closer than it should be already.
        let gnd = table().track("GND", "F.Cu", (-0.35, 0.35), (-3.0, 3.0));
        let mut draft = corner_at(gnd);
        let answer = draft.fix_corners(&[], 45.0).unwrap();
        assert_eq!(answer["ok"], false, "{answer}");
        assert!(!answer["left"][0]["violations"]
            .as_array()
            .unwrap()
            .is_empty());
        assert!(draft.items().is_empty());
        assert!(draft.fix_corners(&["X".into()], 45.0).is_err());
        assert!(draft.fix_corners(&[], 200.0).is_err());
    }

    #[test]
    fn corners_beside_each_other_are_cut_one_after_the_other() {
        let table = Table::new(&["F.Cu"])
            .pad("R1", "SDA", -5.0, 0.0)
            .pad("R2", "SDA", 5.0, 3.0)
            .track("SDA", "F.Cu", (-5.0, 0.0), (0.0, 0.0))
            .track("SDA", "F.Cu", (0.0, 3.0), (0.0, 0.0))
            .track("SDA", "F.Cu", (0.0, 3.0), (5.0, 3.0));
        let mut draft = table.with(rules());
        let answer = draft.fix_corners(&[], 45.0).unwrap();
        assert_eq!(answer["fixed"].as_array().unwrap().len(), 2, "{answer}");
        assert_eq!(draft.summary(None).unwrap()["opens"], json!([]));
        let summary = draft.summary(None).unwrap();
        assert_eq!(summary["ok"], true, "{summary}");
        assert_eq!(summary["looseEnds"], json!([]), "{summary}");
        draft.undo();
        assert!(draft.items().is_empty());
    }

    #[test]
    fn a_via_a_nanometre_beside_the_end_of_a_track_goes_to_the_end() {
        let track = |points: &[(f64, f64)]| Candidate::Track {
            points: points.iter().map(|&(x, y)| at(x, y)).collect(),
            layer: "F.Cu".into(),
            width: None,
        };
        let via = |x: f64| Candidate::Via {
            at: at(x, -7.0),
            diameter: None,
            drill: None,
        };
        let mut draft = draft();
        draft
            .add("SDA", &track(&[(-3.0, -7.0), (3.000001, -7.0)]), true)
            .unwrap();
        draft.add("SDA", &via(3.0), true).unwrap();
        // Farther away is another place, and so is a via of another net.
        draft.add("SDA", &via(-3.01), true).unwrap();
        draft
            .add("GND", &track(&[(3.0, -7.0), (3.0, -5.0)]), true)
            .unwrap();
        draft
            .add("SDA", &track(&[(3.0, -8.0), (3.0, -7.0)]), true)
            .unwrap();
        let items = draft.items_json();
        assert_eq!(items[1]["at"], json!([3.000001, -7.0]));
        assert_eq!(items[2]["at"], json!([-3.01, -7.0]));
        assert_eq!(items[3]["points"][0], json!([3.0, -7.0]));
        assert_eq!(items[4]["points"][1], json!([3.000001, -7.0]));
    }

    #[test]
    fn the_ends_of_a_line_from_a_grid_are_led_to_the_middle_of_the_pads() {
        let draft = table().with(rules());
        let line = [at(-4.9, 0.05), at(-3.95, 0.05), at(0.0, 4.0)];
        let led = draft.led_to_middles("SDA", "F.Cu", &line);
        assert_eq!(led[0], at(-5.0, 0.0));
        assert_eq!(led[2], at(0.0, 4.0));
        assert!(
            (led[1].y).abs() < 1e-9 && (led[1].x + 4.0).abs() < 1e-9,
            "{led:?}"
        );
        // Outside of pads the points stay.
        let free = [at(-3.0, 1.0), at(3.0, 1.0)];
        assert_eq!(draft.led_to_middles("SDA", "F.Cu", &free), free);
    }
}
