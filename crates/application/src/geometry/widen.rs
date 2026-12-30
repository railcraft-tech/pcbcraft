//! Tracks of a net made wider, piece by piece, as far as there is room.

use std::collections::{BTreeMap, BTreeSet};

use pcbcraft_domain::geometry::{
    contains, distance, filled_separation, outline_window, stadium, thickness, Change,
    GeometryError, Outline, PadForm, Point, Source, Window,
};
use serde_json::{json, Value};

use super::check::{
    close, in_the_way, least_gap, near, place, reach, violations_json, Candidate, Measure, Owners,
};
use super::draft::{length, point_json, Draft};
use super::dump::round_mm;
use super::runs::Run;

/// Room is looked for in pieces so long.
const PIECE_MM: f64 = 0.25;
/// Widths between the old one and the wanted one are so far apart.
const STEP_MM: f64 = 0.05;
/// Lengths that differ by less are the same.
const SAME_MM: f64 = 1e-6;
/// Places with too little room that an answer lists.
const LISTED: usize = 20;

/// What to make of a net.
#[derive(Debug, Clone, Copy)]
pub struct Widening<'a> {
    pub net: &'a str,
    /// The width that its tracks should have.
    pub to: f64,
    /// Without any, all copper layers.
    pub layers: &'a [String],
}

/// A piece of a line, with the width that it can have.
struct Piece {
    from: Point,
    to: Point,
    /// By the room there is.
    room: f64,
    width: f64,
    /// Where it would be joined badly to copper of its net if it was wider.
    joints: Vec<Value>,
}

impl Piece {
    /// Short ones in its place.
    fn parts(&self) -> Vec<Self> {
        let (from, end) = (self.from, self.to);
        let count = (distance(from, end) / PIECE_MM).ceil().max(1.0) as usize;
        let at = |nth: usize| {
            let part = nth as f64 / count as f64;
            let along = |from: f64, to: f64| from + (to - from) * part;
            match nth == count {
                true => end,
                false => Point::new(along(from.x, end.x), along(from.y, end.y)),
            }
        };
        let parts = (0..count).map(|nth| Self {
            from: at(nth),
            to: at(nth + 1),
            joints: self.joints.clone(),
            ..*self
        });
        parts.collect()
    }
}

/// A track that gets wider, with the pieces of each of its lines.
struct Wider<'a> {
    run: &'a Run,
    lines: Vec<Vec<Piece>>,
}

/// What is near one line of a track.
struct Site<'a> {
    draft: &'a Draft,
    run: &'a Run,
    among: Vec<usize>,
    reach: f64,
}

/// A stretch on which a track stays narrower than it should be.
struct Narrow {
    layer: String,
    from: Point,
    to: Point,
    width: f64,
    in_the_way: Vec<Value>,
}

impl Narrow {
    fn json(&self) -> Value {
        json!({
            "layer": self.layer,
            "from": point_json(self.from),
            "to": point_json(self.to),
            "lengthMm": round_mm(distance(self.from, self.to)),
            "widthMm": round_mm(self.width),
            "inTheWay": self.in_the_way,
        })
    }
}

impl Draft {
    /// Give the tracks of a net another, larger width: those of the board and
    /// those of the draft. Where there is no room for it a track gets as wide as
    /// it can, never narrower than it was, and the answer says what is in the
    /// way. Beside a pad that is soldered a track is not wider than the pad.
    pub fn widen(&mut self, wanted: Widening) -> Result<Value, GeometryError> {
        let Widening { net, to, layers } = wanted;
        self.base().known_net(net)?;
        let layers = self.known_layers(layers)?;
        if !to.is_finite() || to <= 0.0 {
            return Err(GeometryError::BadLength(format!("to {to}")));
        }
        let is_asked = |layer: &String| layers.is_empty() || layers.contains(layer);
        let mut runs = self.runs(&[net.to_string()]);
        runs.retain(|run| is_asked(&run.layer));
        let stays = self.unmovable(net, to, &runs, is_asked);

        let mut lengths = [0.0; 2];
        let mut all: Vec<Wider> = Vec::new();
        for run in &runs {
            if run.width > to - SAME_MM {
                lengths[0] += length(&run.points);
                continue;
            }
            let lines = run.points.windows(2);
            let lines = lines.map(|line| Site::of(self, run, line, to)?.pieces(line, to));
            let lines = lines.collect::<Result<_, _>>()?;
            all.push(Wider { run, lines });
        }
        // How the pieces are joined shows only when all of them are there.
        let before = self.clone();
        let ids = loop {
            let ids = self.put_wider(net, &all);
            let is_changed = self.narrow_at_joints(&ids, &mut all);
            if !is_changed {
                break ids;
            }
            *self = before.clone();
            for own in &mut all {
                own.settle(self, to)?;
            }
        };
        let ids: Vec<u32> = ids.into_iter().map(|own| own.0).collect();

        let mut narrow: Vec<Narrow> = Vec::new();
        for own in &all {
            for (line, pieces) in own.run.points.windows(2).zip(&own.lines) {
                for piece in pieces {
                    let is_full = piece.width > to - SAME_MM;
                    lengths[usize::from(!is_full)] += distance(piece.from, piece.to);
                }
                narrow.extend(Site::of(&before, own.run, line, to)?.narrow(pieces, to)?);
            }
        }

        let least = self.runs(&[net.to_string()]).into_iter();
        let least = least
            .filter(|run| is_asked(&run.layer))
            .map(|run| run.width);
        narrow.sort_by(|one, other| one.width.total_cmp(&other.width));
        let shown = narrow.iter().take(LISTED).map(Narrow::json);
        Ok(json!({
            "ok": narrow.is_empty() && stays == json!([]),
            "added": !ids.is_empty(),
            "ids": ids,
            "net": net,
            "toMm": round_mm(to),
            "leastMm": least.reduce(f64::min).map(round_mm),
            "lengthMm": { "asWide": round_mm(lengths[0]), "narrower": round_mm(lengths[1]) },
            "narrowPlaces": narrow.len(),
            "narrow": shown.collect::<Vec<Value>>(),
            "stays": stays,
            "unit": "mm",
        }))
    }

    /// Put the wider tracks in the place of the old ones, as one step. Each change
    /// comes with the number of its track in `all`.
    fn put_wider(&mut self, net: &str, all: &[Wider]) -> Vec<(u32, usize)> {
        let changed = || all.iter().enumerate().filter(|(_, own)| own.is_wider());
        let first = self.next;
        self.lift(changed().map(|(_, own)| own.run));
        let mut ids = Vec::new();
        for (nth, own) in changed() {
            for (width, points) in joined(own.lines.iter().flatten()) {
                let change = Change::Track {
                    net: net.into(),
                    layer: own.run.layer.clone(),
                    width,
                    points,
                };
                ids.push((self.put(change), nth));
            }
        }
        self.as_one_step(first);
        ids
    }

    /// Take back some of the new width where these changes are joined badly to
    /// other copper of the net. Says whether there was anything to take back.
    fn narrow_at_joints(&self, ids: &[(u32, usize)], all: &mut [Wider]) -> bool {
        let numbers = ids.iter().map(|own| own.0).zip(ids.iter().map(|own| own.1));
        let numbers: BTreeMap<u32, usize> = numbers.collect();
        let mut is_changed = false;
        for item in &self.items {
            let Some(own) = numbers.get(&item.id).map(|nth| &mut all[*nth]) else {
                continue;
            };
            for joint in self.bad_joints_of(item) {
                let Some(at) = joint.at else { continue };
                let owners = self.owners(Some(item.id));
                let told = violations_json(self.board(), vec![joint], owners);
                is_changed |= own.narrow_at(at, least_gap(self.rules()), &told);
            }
        }
        is_changed
    }

    /// The tracks of the board that are too narrow and may not be changed.
    fn unmovable(
        &self,
        net: &str,
        to: f64,
        runs: &[Run],
        is_asked: impl Fn(&String) -> bool,
    ) -> Value {
        let (base, gone) = (self.base(), self.gone());
        let stays = base.copper.iter().enumerate().filter(|(index, item)| {
            let shape = &base.shapes[item.shapes.start];
            let is_track = shape.source == Source::Track && base.copper_net(*index) == Some(net);
            let is_narrow = shape.width.is_none_or(|width| width < to - SAME_MM);
            let is_there = !gone.contains(index) && !runs.iter().any(|run| run.is(&item.id));
            is_track && is_narrow && is_there && is_asked(&shape.layer)
        });
        let stays: BTreeSet<usize> = stays.map(|(index, _)| index).collect();
        self.stays_json(&stays, Some("arc"))
    }
}

impl Wider<'_> {
    fn is_wider(&self) -> bool {
        let mut pieces = self.lines.iter().flatten();
        pieces.any(|own| own.width > self.run.width + SAME_MM)
    }

    /// Take back half of the new width of the pieces that come to a place. Says
    /// whether there are any.
    fn narrow_at(&mut self, at: Point, gap: f64, joints: &[Value]) -> bool {
        let least = self.run.width;
        let dot = Outline::Circle {
            center: at,
            radius: gap,
        };
        let is_there = |own: &Piece| {
            let copper = stadium(own.from, own.to, own.width);
            own.width > least + SAME_MM && filled_separation(&copper, &dot).distance <= SAME_MM
        };
        let mut is_changed = false;
        for pieces in &mut self.lines {
            if !pieces.iter().any(is_there) {
                continue;
            }
            is_changed = true;
            let parts = pieces.iter().flat_map(Piece::parts);
            *pieces = parts.collect();
            for own in pieces.iter_mut().filter(|own| is_there(own)) {
                let steps = ((own.width - least) / 2.0 / STEP_MM).floor();
                own.width = least + steps * STEP_MM;
                own.room = own.width;
                own.joints = joints.to_vec();
            }
        }
        is_changed
    }

    /// Put the places where the width changes right again.
    fn settle(&mut self, draft: &Draft, to: f64) -> Result<(), GeometryError> {
        let run = self.run;
        for (line, pieces) in run.points.windows(2).zip(&mut self.lines) {
            if pieces.iter().any(|own| !own.joints.is_empty()) {
                Site::of(draft, run, line, to)?.settle(pieces);
            }
        }
        Ok(())
    }
}

impl<'a> Site<'a> {
    fn of(draft: &'a Draft, run: &'a Run, line: &[Point], to: f64) -> Result<Self, GeometryError> {
        let (board, rules) = (draft.board(), draft.rules());
        let window: Window = outline_window(&stadium(line[0], line[1], to));
        let reach = reach(board, rules);
        Ok(Self {
            draft,
            run,
            among: near(board, window, reach),
            reach,
        })
    }

    /// What a part of the line breaks when it is so wide, with the most missing
    /// first.
    fn broken(&self, line: [Point; 2], width: f64) -> Result<Vec<Value>, GeometryError> {
        let (board, rules) = (self.draft.board(), self.draft.rules());
        let track = Candidate::Track {
            points: line.to_vec(),
            layer: self.run.layer.clone(),
            width: Some(width),
        };
        let (placed, mut measures, _) = place(board, rules, &self.run.net, &track)?;
        let window = placed.window();
        let among = self.among.iter().copied();
        let among: Vec<usize> = among
            .filter(|&index| close(board, index, window, self.reach))
            .collect();
        measures.extend(placed.measures(board, &among, rules, Owners::default()));
        measures.extend(
            among
                .iter()
                .filter_map(|&pad| self.beside_pad(pad, line, width)),
        );
        Ok(in_the_way(board, &placed, measures, Owners::default()))
    }

    /// A track that is wider than the pad it comes to draws the heat out of it
    /// when it is soldered, so it gets wider only farther away.
    fn beside_pad(&self, index: usize, line: [Point; 2], width: f64) -> Option<Measure> {
        let pad = &self.draft.board().shapes[index];
        let is_soldered = matches!(pad.pad_form, None | Some(PadForm::Smd));
        let is_own = pad.net.as_ref() == Some(&self.run.net) && pad.layer == self.run.layer;
        if pad.source != Source::Pad || !is_own || !is_soldered {
            return None;
        }
        let side = thickness(&pad.occupied);
        let gap = filled_separation(&stadium(line[0], line[1], 0.0), &pad.occupied);
        let is_wider = width > side + SAME_MM && gap.distance < width / 2.0 - SAME_MM;
        is_wider.then(|| Measure {
            rule: "pad-width",
            gap: side.max(2.0 * gap.distance),
            required: width,
            at: Some(outline_window(&pad.occupied).center()),
            other: Some(index),
            custom: None,
        })
    }

    /// The largest width up to `to` for which there is room.
    fn room(&self, line: [Point; 2], to: f64) -> Result<f64, GeometryError> {
        let least = self.run.width;
        // How many steps less than `to`. The last one is the old width.
        let (mut fits, mut wrong) = (((to - least) / STEP_MM).ceil() as usize, None);
        while wrong.map_or(fits > 0, |wrong: usize| fits - wrong > 1) {
            let tried = wrong.map_or(0, |wrong| (wrong + fits) / 2);
            match self.broken(line, to - tried as f64 * STEP_MM)?.is_empty() {
                true => fits = tried,
                false => wrong = Some(tried),
            }
        }
        Ok((to - fits as f64 * STEP_MM).max(least))
    }

    /// The line in pieces, each as wide as it can be.
    fn pieces(&self, line: &[Point], to: f64) -> Result<Vec<Piece>, GeometryError> {
        let (from, end) = (line[0], line[1]);
        let whole = self.room([from, end], to)?;
        let whole = Piece {
            from,
            to: end,
            room: whole,
            width: whole,
            joints: Vec::new(),
        };
        if whole.width > to - SAME_MM {
            return Ok(vec![whole]);
        }
        let mut pieces = whole.parts();
        if pieces.len() > 1 {
            for own in &mut pieces {
                own.room = self.room([own.from, own.to], to)?;
                own.width = own.room;
            }
        }
        self.settle(&mut pieces);
        Ok(pieces)
    }

    fn settle(&self, pieces: &mut [Piece]) {
        self.without_ends_in_vias(pieces);
        without_bumps(pieces);
    }

    /// Move the places where the width changes out of the vias of the net. KiCad
    /// warns of a track that ends in a via, but not at the middle of it.
    fn without_ends_in_vias(&self, pieces: &mut [Piece]) {
        let shapes = self
            .among
            .iter()
            .map(|&index| &self.draft.board().shapes[index]);
        let vias = shapes.filter(|shape| {
            let is_own = shape.net.as_ref() == Some(&self.run.net);
            shape.source == Source::Via && is_own && shape.layer == self.run.layer
        });
        for via in vias {
            let inside = pieces.iter().enumerate().skip(1);
            let inside = inside.filter(|(_, own)| contains(&via.occupied, own.from));
            let ends: Vec<usize> = inside.map(|(nth, _)| nth).collect();
            let (Some(&first), Some(&last)) = (ends.first(), ends.last()) else {
                continue;
            };
            let across = &mut pieces[first - 1..=last];
            let least = across.iter().map(|own| own.width).fold(f64::MAX, f64::min);
            across.iter_mut().for_each(|own| own.width = least);
        }
    }

    /// The stretches that did not get as wide as they should be.
    fn narrow(&self, pieces: &[Piece], to: f64) -> Result<Vec<Narrow>, GeometryError> {
        let is_full = |piece: &Piece| piece.width > to - SAME_MM;
        let mut found = Vec::new();
        for own in pieces.chunk_by(|one, other| is_full(one) == is_full(other)) {
            if is_full(&own[0]) {
                continue;
            }
            let narrowest = own
                .iter()
                .min_by(|one, other| one.room.total_cmp(&other.room));
            let narrowest = narrowest.expect("a chunk is not empty");
            let mut in_the_way = self.broken([narrowest.from, narrowest.to], to)?;
            in_the_way.extend(narrowest.joints.iter().cloned());
            found.push(Narrow {
                layer: self.run.layer.clone(),
                from: own[0].from,
                to: own[own.len() - 1].to,
                width: narrowest.width,
                in_the_way,
            });
        }
        Ok(found)
    }
}

/// Take back the width of stretches that are shorter than they are wide, with
/// narrower ones on both sides. They would only be blobs.
fn without_bumps(pieces: &mut [Piece]) {
    let is_same = |one: f64, other: f64| (one - other).abs() < SAME_MM;
    let mut start = 0;
    while start < pieces.len() {
        let width = pieces[start].width;
        let after = pieces[start..]
            .iter()
            .position(|own| !is_same(own.width, width));
        let Some(end) = after.map(|after| start + after) else {
            return;
        };
        let long = distance(pieces[start].from, pieces[end].from);
        let before = start.checked_sub(1).map(|before| pieces[before].width);
        let beside = before.map(|before| before.max(pieces[end].width));
        match beside.filter(|&beside| beside < width - SAME_MM && long < width) {
            Some(beside) => {
                pieces[start..end]
                    .iter_mut()
                    .for_each(|own| own.width = beside);
                // It may be one with what is before it now, and that a bump.
                let one = pieces[..start]
                    .iter()
                    .rposition(|own| !is_same(own.width, beside));
                start = one.map_or(0, |one| one + 1);
            }
            None => start = end,
        }
    }
}

/// The lines along pieces of one width.
fn joined<'a>(pieces: impl Iterator<Item = &'a Piece>) -> Vec<(f64, Vec<Point>)> {
    let pieces: Vec<&Piece> = pieces.collect();
    let same = pieces.chunk_by(|one, other| (one.width - other.width).abs() < SAME_MM);
    let lines = same.map(|own| {
        let mut points = vec![own[0].from];
        for (nth, piece) in own.iter().enumerate() {
            let next = own.get(nth + 1);
            let is_straight = next.is_some_and(|next| {
                let around = distance(piece.from, piece.to) + distance(next.from, next.to);
                around - distance(piece.from, next.to) < SAME_MM
            });
            if !is_straight {
                points.push(piece.to);
            }
        }
        (own[0].width, points)
    });
    lines.collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pcbcraft_domain::geometry::{rectangle, BoardGeometry, ClearanceRules};

    use super::super::check::tests::{rules, shape};
    use super::super::draft::tests::at;
    use super::super::route::tests::Table;
    use super::*;

    /// VCC from one side of a small board to the other, 0.25 mm wide.
    fn table() -> Table {
        Table::new(&["F.Cu", "B.Cu"]).track("VCC", "F.Cu", (-8.0, 0.0), (8.0, 0.0))
    }

    fn widened(draft: &mut Draft, to: f64) -> Value {
        let wanted = Widening {
            net: "VCC",
            to,
            layers: &[],
        };
        let answer = draft.widen(wanted).unwrap();
        let summary = draft.summary(None).unwrap();
        assert_eq!(summary["ok"], true, "{summary}");
        assert_eq!(summary["opens"], json!([]));
        answer
    }

    /// The new tracks: width, where they start, and where they end.
    fn drawn(draft: &Draft) -> Vec<(f64, f64, f64)> {
        let items = draft.items().into_iter();
        let tracks = items.filter_map(|item| match &item.change {
            Change::Track { width, points, .. } => {
                Some((round_mm(*width), points[0].x, points[points.len() - 1].x))
            }
            _ => None,
        });
        tracks.collect()
    }

    #[test]
    fn a_track_with_room_gets_the_width_in_one_piece() {
        let mut draft = table().with(rules());
        let answer = widened(&mut draft, 1.5);
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(answer["leastMm"], 1.5);
        assert_eq!(
            answer["lengthMm"],
            json!({ "asWide": 16.0, "narrower": 0.0 })
        );
        assert_eq!(drawn(&draft), [(1.5, -8.0, 8.0)]);
        // Nothing is left to do, and it never gets narrower.
        assert_eq!(widened(&mut draft, 1.0)["added"], false);
        // All of it is one step.
        draft.undo();
        assert!(draft.is_empty());
    }

    #[test]
    fn beside_an_obstacle_it_stays_as_wide_as_it_can_be() {
        // Its edge is 0.5 mm from the middle of the track: 0.3 mm on each side.
        let mut draft = table().pad("R1", "GND", 0.0, 0.8).with(rules());
        let answer = widened(&mut draft, 1.5);
        assert_eq!(answer["ok"], false);
        assert_eq!(answer["leastMm"], 0.6, "{answer}");
        assert_eq!(answer["narrowPlaces"], 1);
        let narrow = &answer["narrow"][0];
        assert_eq!(narrow["widthMm"], 0.6);
        assert_eq!(narrow["inTheWay"][0]["ref"], "R1");
        // 1.5 mm would need 0.45 mm more on this side.
        assert_eq!(narrow["inTheWay"][0]["missingMm"], 0.45);
        let tracks = drawn(&draft);
        let widths: Vec<f64> = tracks.iter().map(|track| track.0).collect();
        assert_eq!((widths[0], widths[widths.len() - 1]), (1.5, 1.5));
        assert!(widths.contains(&0.6), "{widths:?}");
        assert!(tracks.windows(2).all(|pair| pair[0].2 == pair[1].1));
    }

    #[test]
    fn it_gets_no_wider_than_a_pad_beside_that_pad() {
        // 0.6 mm square, at the end of the track.
        let mut draft = table().pad("C1", "VCC", -8.0, 0.0).with(rules());
        let answer = widened(&mut draft, 1.2);
        let narrow = &answer["narrow"][0];
        assert_eq!(narrow["inTheWay"][0]["rule"], "pad-width", "{answer}");
        assert_eq!(narrow["widthMm"], 0.6);
        assert_eq!(drawn(&draft)[0].0, 0.6);
        let last = drawn(&draft).last().copied().unwrap();
        assert_eq!((last.0, last.2), (1.2, 8.0));
        assert!(last.1 < -6.5, "{:?}", drawn(&draft));
    }

    #[test]
    fn two_ends_that_would_only_just_touch_stay_apart() {
        // With 1.2 mm the round ends overlap by 0.01 mm, which KiCad calls a
        // connection that is too narrow.
        let table = Table::new(&["F.Cu", "B.Cu"]).track("VCC", "F.Cu", (-8.0, 0.0), (0.0, 0.0));
        let table = table.track("VCC", "F.Cu", (1.19, 0.0), (8.0, 0.0));
        let rules = ClearanceRules {
            min_connection: 0.24,
            ..rules()
        };
        let mut draft = table.with(rules);
        let answer = widened(&mut draft, 1.2);
        let joints = draft.items.iter().map(|own| draft.bad_joints_of(own).len());
        assert_eq!(joints.sum::<usize>(), 0, "{answer}");
        assert_eq!(
            (answer["ok"].clone(), &answer["narrowPlaces"]),
            (json!(false), &json!(2))
        );
        let why = &answer["narrow"][0]["inTheWay"][0];
        assert_eq!(why["rule"], "connection-width", "{answer}");
        // Only the ends are narrower.
        let tracks = drawn(&draft);
        assert_eq!((tracks[0].0, tracks[tracks.len() - 1].0), (1.2, 1.2));
        assert!(
            answer["lengthMm"]["narrower"].as_f64().unwrap() < 3.0,
            "{answer}"
        );
        draft.undo();
        assert!(draft.is_empty());
    }

    #[test]
    fn a_wide_piece_between_two_narrow_ones_has_to_be_longer_than_wide() {
        let table = table().pad("R1", "GND", -0.9, 0.8);
        let mut draft = table.pad("R2", "GND", 0.9, 0.8).with(rules());
        widened(&mut draft, 1.5);
        let widths: Vec<f64> = drawn(&draft).iter().map(|track| track.0).collect();
        let first = widths.iter().position(|width| *width == 0.6).unwrap();
        let last = widths.iter().rposition(|width| *width == 0.6).unwrap();
        // Between the pads are 1.2 mm, not enough for 1.5 mm of width.
        assert!(widths[first..=last].iter().all(|width| *width < 1.5));
    }

    #[test]
    fn the_width_does_not_change_in_a_via() {
        // The pad ends the wide part somewhere in the via.
        let mut draft = table().pad("R1", "GND", 0.0, 0.8).with(rules());
        let mut board = BoardGeometry::clone(draft.base());
        widened(&mut draft, 1.5);
        let before = drawn(&draft)[0].2;
        let via = Outline::Circle {
            center: at(before, 0.0),
            radius: 0.3,
        };
        board
            .shapes
            .push(shape(Source::Via, "F.Cu", Some("VCC"), via));
        let mut draft = Draft::new(Arc::new(board), Arc::new(rules()));
        widened(&mut draft, 1.5);
        let after = drawn(&draft);
        let is_inside = |x: f64| (x - before).abs() < 0.3;
        assert!(after
            .iter()
            .all(|own| !is_inside(own.1) && !is_inside(own.2)));
    }

    #[test]
    fn a_rule_area_keeps_it_narrow_before_the_track_is_in_it() {
        let mut board = BoardGeometry::clone(table().with(rules()).base());
        let area = rectangle(at(0.0, 1.5), 2.0, 2.0);
        board
            .shapes
            .push(shape(Source::Keepout, "F.Cu", None, area));
        let mut draft = Draft::new(Arc::new(board), Arc::new(rules()));
        let answer = widened(&mut draft, 2.0);
        assert_eq!(answer["narrow"][0]["inTheWay"][0]["rule"], "keepout");
        // The area begins 0.5 mm from the middle of the track.
        assert_eq!(answer["narrow"][0]["widthMm"], 0.95, "{answer}");
    }

    #[test]
    fn what_may_not_be_changed_is_named_and_stays() {
        let mut draft = table().locked().with(rules());
        let answer = widened(&mut draft, 1.0);
        assert_eq!(answer["ok"], false);
        assert_eq!(answer["added"], false);
        assert_eq!(answer["stays"][0]["why"], "locked", "{answer}");
        assert_eq!(answer["leastMm"], Value::Null);
    }

    #[test]
    fn a_layer_without_tracks_of_the_net_changes_nothing() {
        let mut draft = table().with(rules());
        let mut widen = |net, to, layer: &str| {
            draft.widen(Widening {
                net,
                to,
                layers: &[layer.into()],
            })
        };
        assert_eq!(widen("VCC", 1.0, "B.Cu").unwrap()["added"], false);
        assert!(widen("VCC", 1.0, "In1.Cu").is_err());
        assert!(widen("VCCC", 1.0, "B.Cu").is_err());
        assert!(widen("VCC", 0.0, "B.Cu").is_err());
    }
}
