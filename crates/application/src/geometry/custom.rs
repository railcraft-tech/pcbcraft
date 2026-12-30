//! What the custom rules of a board say about copper at the place where it
//! is. The rules themselves are in `domain`. What is added here is which
//! courtyards and areas a thing reaches into.

use std::sync::{Arc, OnceLock};

use pcbcraft_domain::geometry::{
    is_drilled, outline_window, overlap, AreaAsk, Asked, AskedLengths, BoardGeometry, Change,
    ClearanceRules, Demands, Item, NamedArea, Nowhere, Outline, Places, Point, Pour, Quantity,
    Shape, Side, Source, Yard,
};
use serde_json::{json, Value};

use super::draft::{Draft, DraftItem};
use crate::board::custom_rules::unread_json;

/// The custom rules for one thing that is placed, piece by piece.
pub(super) struct Custom<'a> {
    pub board: &'a BoardGeometry,
    pub rules: &'a ClearanceRules,
    demands: Arc<Demands>,
    /// The only layer the thing is on.
    layer: Option<&'a str>,
    /// The thing itself when it is a pour: for an area its outline counts, not
    /// a piece of it.
    pour: Option<&'a Pour>,
    /// Looked up when a rule asks for the first time.
    yards: OnceLock<Vec<usize>>,
}

/// One piece, and what it is measured against.
struct Spot<'s, 'a> {
    custom: &'s Custom<'a>,
    piece: &'s Outline,
    other: Option<&'s Shape>,
}

impl<'a> Custom<'a> {
    pub(super) fn of(board: &'a BoardGeometry, rules: &'a ClearanceRules, item: &Item) -> Self {
        let mut layers = board.copper_layers.iter().map(String::as_str);
        Self {
            board,
            rules,
            demands: rules.demands(item),
            layer: (item.only_layer()).and_then(|own| layers.find(|layer| *layer == own)),
            pour: None,
            yards: OnceLock::new(),
        }
    }

    pub(super) fn of_pour(
        board: &'a BoardGeometry,
        rules: &'a ClearanceRules,
        (pour, layer): (&'a Pour, &'a str),
    ) -> Self {
        Self {
            pour: Some(pour),
            ..Self::of(board, rules, &Item::zone(pour.net.as_deref(), layer))
        }
    }

    fn at<'s>(&'s self, piece: &'s Outline, other: Option<&'s Shape>) -> Spot<'s, 'a> {
        Spot {
            custom: self,
            piece,
            other,
        }
    }

    /// The gap that a rule asks for between a piece and a shape. `here` is the
    /// layer both are on, `None` for a hole through all of them.
    pub(super) fn gap(
        &self,
        what: Quantity,
        piece: &Outline,
        (shape, here): (&Shape, Option<&str>),
    ) -> Option<Asked> {
        if self.demands.is_empty() {
            return None;
        }
        let other = (&Item::of(shape), here);
        let places = self.at(piece, Some(shape));
        self.demands.gap(what, self.rules, other, &places)
    }

    /// [`Self::gap_beside`] for the clearance to other copper. One of the pad's
    /// own is stronger than any rule.
    pub(super) fn clearance_beside(&self, shape: &Shape, usual: f64) -> f64 {
        match shape.own_clearance_mm {
            Some(_) => usual,
            None => {
                let on = (shape, Some(shape.layer.as_str()));
                self.gap_beside(Quantity::Clearance, on, usual)
            }
        }
    }

    /// The same for copper that has no place yet, or else the `usual` gap. It
    /// counts as being in the courtyards that the shape is in, because it only
    /// matters near the shape.
    pub(super) fn gap_beside(
        &self,
        what: Quantity,
        (shape, here): (&Shape, Option<&str>),
        usual: f64,
    ) -> f64 {
        let asked = self.gap(what, &shape.occupied, (shape, here));
        asked.map_or(usual, |asked| asked.mm.max(0.0))
    }

    /// [`Self::gap`] between one piece of a pour and another.
    pub(super) fn gap_inside(&self, what: Quantity) -> Option<Asked> {
        let (pour, layer) = (self.pour?, self.layer?);
        let other = (&Item::zone(pour.net.as_deref(), layer), Some(layer));
        let places = self.at(&pour.outline, None);
        self.demands.gap(what, self.rules, other, &places)
    }

    pub(super) fn lengths(&self, what: Quantity, piece: &Outline) -> AskedLengths {
        self.demands.range(what, &self.at(piece, None))
    }

    /// The rule that forbids the thing wherever it is.
    pub(super) fn ban_everywhere(&self) -> Option<Arc<str>> {
        self.demands.ban(&Nowhere)
    }

    /// The rule that forbids one of the pieces, and where that is.
    pub(super) fn ban<'p>(
        &self,
        mut pieces: impl Iterator<Item = &'p Outline>,
    ) -> Option<(Arc<str>, Point)> {
        if self.demands.is_empty() {
            return None;
        }
        pieces.find_map(|piece| {
            let rule = self.demands.ban(&self.at(piece, None))?;
            Some((rule, outline_window(piece).center()))
        })
    }

    /// Where a rule forbids the thing, though not everywhere, as far as that is
    /// one courtyard or one area. More than that only [`Self::ban`] tells.
    pub(super) fn closed(&self) -> Vec<ClosedPlace<'a>> {
        if !self.demands.has_local_bans() {
            return Vec::new();
        }
        let areas = self.board.areas.iter();
        let areas = areas.filter(|area| area.is_on(self.layer)).map(Place::Area);
        let places = self.yards().map(Place::Yard).chain(areas);
        let is_banned = |place: Option<&Place>, is_whole| {
            let only = OnlyIn { place, is_whole };
            self.demands.ban(&only).is_some()
        };
        let is_outside = is_banned(None, true);
        let differs = |place: &Place| is_banned(Some(place), true) != is_outside;
        let closed = |place: Place<'a>| ClosedPlace {
            is_outside,
            at_edge: is_banned(Some(&place), false),
            outline: match place {
                Place::Yard(yard) => &yard.occupied,
                Place::Area(area) => &area.outline,
            },
        };
        let found: Vec<ClosedPlace> = places.filter(differs).map(closed).collect();
        // With several places that are open there is no one outline around what
        // is closed.
        match is_outside && found.len() > 1 {
            true => Vec::new(),
            false => found,
        }
    }

    fn yards(&self) -> impl Iterator<Item = &'a Shape> + '_ {
        let shapes = &self.board.shapes;
        let is_yard = |&index: &usize| shapes[index].source == Source::Courtyard;
        let all = || (0..shapes.len()).filter(is_yard).collect();
        self.yards.get_or_init(all).iter().map(|&own| &shapes[own])
    }
}

impl Places for Spot<'_, '_> {
    fn in_courtyard(&self, side: Side, yard: &Yard) -> Option<bool> {
        let outline = match side {
            Side::A => self.piece,
            Side::B => &self.other?.occupied,
        };
        let mut yards = self.custom.yards().filter(|own| yard.is(own));
        Some(yards.any(|own| overlap(outline, &own.occupied)))
    }

    fn in_area(&self, side: Side, asked: &AreaAsk, here: Option<&str>) -> Option<bool> {
        let (outline, layer) = match side {
            Side::A => match self.custom.pour {
                Some(pour) => (&pour.outline, self.custom.layer),
                None => (self.piece, self.custom.layer),
            },
            Side::B => {
                let other = self.other?;
                (&other.occupied, Item::of(other).only_layer())
            }
        };
        let is_itself = |area: &NamedArea| {
            let own = self.custom.pour.filter(|_| side == Side::A);
            own.is_some_and(|pour| pour.name == area.name && pour.outline == area.outline)
        };
        let areas = self.custom.board.areas.iter();
        let mut areas = areas.filter(|area| {
            asked.is(area) && area.is_on(layer) && area.is_on(here) && !is_itself(area)
        });
        Some(areas.any(|area| match asked.whole {
            true => area.holds(outline),
            false => area.is_reached_by(outline),
        }))
    }
}

/// An outline that a thing may not go into, or may not leave.
pub(super) struct ClosedPlace<'a> {
    pub outline: &'a Outline,
    pub is_outside: bool,
    /// Whether it is also closed to what lies across the outline.
    at_edge: bool,
}

impl ClosedPlace<'_> {
    /// How far the middle of a pen has to stay away from the outline.
    pub fn reach(&self, radius: f64) -> f64 {
        if self.at_edge {
            radius
        } else {
            0.0
        }
    }
}

enum Place<'a> {
    Yard(&'a Shape),
    Area(&'a NamedArea),
}

/// A thing that is in one place and in no other.
struct OnlyIn<'p, 'a> {
    place: Option<&'p Place<'a>>,
    /// Not only with a part of it.
    is_whole: bool,
}

impl Places for OnlyIn<'_, '_> {
    fn in_courtyard(&self, _: Side, asked: &Yard) -> Option<bool> {
        Some(matches!(self.place, Some(Place::Yard(yard)) if asked.is(yard)))
    }

    fn in_area(&self, _: Side, asked: &AreaAsk, _: Option<&str>) -> Option<bool> {
        let is_there = matches!(self.place, Some(Place::Area(area)) if asked.is(area));
        Some(is_there && (self.is_whole || !asked.whole))
    }
}

/// The rule for copper beside a hole. KiCad takes the rim of a slot without
/// plating for an edge of the board.
pub(super) fn beside_hole(hole: &Shape) -> Quantity {
    match is_drilled(hole) {
        true => Quantity::HoleClearance,
        false => Quantity::EdgeClearance,
    }
}

/// What custom rules allow a net nowhere: tracks on some layers, or vias.
pub(super) fn forbidden(rules: &ClearanceRules, layers: &[String], net: &str) -> Vec<Value> {
    let banned = |item: Item| rules.demands(&item).ban(&Nowhere);
    let tracks = layers.iter().filter_map(|layer| {
        let rule = banned(Item::track(net, layer, None))?;
        Some((layer.as_str(), rule))
    });
    forbidden_json(tracks, banned(Item::via(net)))
}

/// The rules that allow no tracks on some layers, once each with its layers,
/// and the one that allows no vias.
pub(super) fn forbidden_json<'a>(
    tracks: impl Iterator<Item = (&'a str, Arc<str>)>,
    vias: Option<Arc<str>>,
) -> Vec<Value> {
    let mut rules: Vec<(Arc<str>, Vec<&str>)> = Vec::new();
    for (layer, rule) in tracks {
        match rules.iter_mut().find(|own| own.0 == rule) {
            Some((_, layers)) => layers.push(layer),
            None => rules.push((rule, vec![layer])),
        }
    }
    let tracks = rules
        .iter()
        .map(|(rule, layers)| json!({"what": "track", "layers": layers, "rule": rule.as_ref()}));
    let vias = vias.map(|rule| json!({"what": "via", "rule": rule.as_ref()}));
    tracks.chain(vias).collect()
}

/// Add the custom rules that pcbcraft cannot read to an answer about some
/// things. Nothing is added when it reads them all.
pub(super) fn name_unread<'a>(
    answer: &mut Value,
    rules: &ClearanceRules,
    items: impl IntoIterator<Item = Item<'a>>,
) {
    let unread = rules.unread(items);
    if !unread.is_empty() {
        answer["unreadRules"] = unread.iter().map(unread_json).collect();
    }
}

impl Draft {
    /// The same for all that some changes put on the board.
    pub(super) fn name_unread_rules<'a>(
        &'a self,
        answer: &mut Value,
        items: impl Iterator<Item = &'a DraftItem>,
    ) {
        let items = items.flat_map(|item| -> Vec<Item> {
            match &item.change {
                Change::Track {
                    net, layer, width, ..
                } => vec![Item::track(net, layer, Some(*width))],
                Change::Via { net, .. } => vec![Item::via(net)],
                Change::Move { reference, .. } => {
                    let shapes = self.part_shapes(reference);
                    let pads = shapes.filter(|shape| shape.source == Source::Pad);
                    pads.map(Item::of).collect()
                }
                _ => Vec::new(),
            }
        });
        name_unread(answer, self.rules(), items);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use pcbcraft_domain::geometry::{
        parse_condition, rectangle, Bans, CustomRule, Layers, Lengths, Limit, NamedArea,
    };

    use super::super::check::tests::{board, rules, shape};
    use super::super::check::{check_json, Candidate};
    use super::super::draft::tests::{at, draft};
    use super::super::escape::{escape_pad, EscapeOptions};
    use super::super::free::{free_json, Fit, FreeOptions};
    use super::*;

    fn rule(name: &str, limit: Limit, condition: &str) -> CustomRule {
        CustomRule {
            name: name.into(),
            limit,
            layers: Layers::All,
            is_ignored: false,
            condition: parse_condition(condition).unwrap(),
            problem: None,
        }
    }

    pub(crate) fn no_tracks(name: &str, condition: &str) -> CustomRule {
        let bans = Bans {
            tracks: true,
            ..Bans::default()
        };
        rule(name, Limit::Disallow(bans), condition)
    }

    pub(crate) fn no_vias(name: &str, condition: &str) -> CustomRule {
        let bans = Bans {
            vias: true,
            ..Bans::default()
        };
        rule(name, Limit::Disallow(bans), condition)
    }

    /// The least of a quantity.
    pub(crate) fn least(what: Quantity, mm: f64, condition: &str) -> CustomRule {
        let lengths = Lengths {
            least: Some(mm),
            ..Lengths::default()
        };
        let name = format!("{} {mm}", what.name());
        rule(&name, Limit::Length(what, lengths), condition)
    }

    pub(crate) fn with(mut rules: ClearanceRules, custom: Vec<CustomRule>) -> ClearanceRules {
        rules.custom.rules = custom;
        rules
    }

    fn track(y: f64, width: Option<f64>) -> Candidate {
        Candidate::Track {
            points: vec![at(-4.0, y), at(4.0, y)],
            layer: "F.Cu".into(),
            width,
        }
    }

    /// The answer for a GND track beside the one of SDA, which is at y = 0.
    fn check(custom: Vec<CustomRule>, candidate: &Candidate) -> Value {
        check_json(&board(), &with(rules(), custom), "GND", candidate).unwrap()
    }

    fn broken(answer: &Value) -> Vec<(&str, Option<&str>)> {
        let violations = answer["violations"].as_array().unwrap().iter();
        violations
            .map(|own| (own["rule"].as_str().unwrap(), own["customRule"].as_str()))
            .collect()
    }

    #[test]
    fn a_custom_rule_takes_the_place_of_the_net_class_whether_it_asks_for_more_or_less() {
        // The gap is 0.15 mm, and the class wants 0.2.
        let close = track(0.4, None);
        let plain = check(vec![], &close);
        assert_eq!(broken(&plain), [("clearance", None)]);
        assert_eq!(plain["unreadRules"], Value::Null);
        let to_sda = "A.NetName == 'SDA'";
        let less = least(Quantity::Clearance, 0.12, to_sda);
        let allowed = check(vec![less.clone()], &close);
        assert_eq!(allowed["ok"], true, "{allowed}");
        // The last one that fits wins.
        let more = least(Quantity::Clearance, 0.6, to_sda);
        let refused = check(vec![less, more.clone()], &track(0.8, None));
        assert_eq!(
            broken(&refused),
            [("clearance", Some("clearance 0.6"))],
            "{refused}"
        );
        assert_eq!(refused["violations"][0]["requiredMm"], 0.6);
        assert_eq!(check(vec![more], &track(0.9, None))["ok"], true);
    }

    #[test]
    fn a_track_that_is_forbidden_or_too_wide_breaks_the_rule_by_its_name() {
        let far = track(3.0, Some(0.5));
        let closed = no_tracks("front closed", "A.NetName == 'GND' && A.Layer == 'F.Cu'");
        let answer = check(vec![closed], &far);
        assert_eq!(broken(&answer), [("disallow", Some("front closed"))]);
        let mut narrow = least(Quantity::TrackWidth, 0.2, "A.NetName == 'GND'");
        let Limit::Length(_, lengths) = &mut narrow.limit else {
            unreachable!()
        };
        lengths.most = Some(0.3);
        let answer = check(vec![narrow.clone()], &far);
        assert_eq!(
            broken(&answer),
            [("track-width-max", Some("track_width 0.2"))]
        );
        assert_eq!(answer["violations"][0]["atMostMm"], 0.3);
        // Without a width it takes one that is allowed: the class has 0.25.
        let Limit::Length(_, lengths) = &mut narrow.limit else {
            unreachable!()
        };
        lengths.most = Some(0.22);
        let answer = check(vec![narrow], &track(3.0, None));
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(answer["candidate"]["width"], 0.22);
    }

    #[test]
    fn a_rule_about_a_courtyard_holds_for_the_pieces_in_it() {
        let mut board = board();
        let mut yard = shape(
            Source::Courtyard,
            "F.CrtYd",
            None,
            rectangle(at(-3.0, 0.0), 2.0, 4.0),
        );
        yard.reference = Some("U4".into());
        board.shapes.push(yard);
        let inside = "A.intersectsCourtyard('U4') && B.intersectsCourtyard('U4')";
        let rules = with(rules(), vec![least(Quantity::Clearance, 0.1, inside)]);
        let line = |points: &[(f64, f64)]| Candidate::Track {
            points: points.iter().map(|own| at(own.0, own.1)).collect(),
            layer: "F.Cu".into(),
            width: None,
        };
        let check = |points: &[(f64, f64)]| {
            let answer = check_json(&board, &rules, "GND", &line(points)).unwrap();
            answer["ok"] == true
        };
        assert!(check(&[(-3.5, 0.4), (-2.5, 0.4)]));
        assert!(!check(&[(1.0, 0.4), (2.0, 0.4)]));
        // One piece in the courtyard does not help the other.
        assert!(!check(&[
            (-3.5, 0.4),
            (-2.5, 0.4),
            (-2.5, 3.0),
            (2.0, 3.0),
            (2.0, 0.4)
        ]));
    }

    #[test]
    fn a_rule_about_an_area_holds_in_it_and_on_its_layers() {
        let mut board = board();
        let outline = rectangle(at(-3.0, 0.0), 2.0, 4.0);
        let front = vec!["F.Cu".to_string()];
        board.areas = vec![NamedArea::new("RF 1".into(), front, outline)];
        let check = |rule: &CustomRule, candidate: &Candidate| {
            let rules = with(rules(), vec![rule.clone()]);
            check_json(&board, &rules, "GND", candidate).unwrap()
        };
        let line = |layer: &str, from: (f64, f64), to: (f64, f64)| Candidate::Track {
            points: vec![at(from.0, from.1), at(to.0, to.1)],
            layer: layer.into(),
            width: None,
        };
        let closed = no_tracks("quiet", "A.intersectsArea('RF*')");
        let inside = check(&closed, &line("F.Cu", (-6.0, 1.0), (-3.0, 1.0)));
        assert_eq!(broken(&inside), [("disallow", Some("quiet"))]);
        assert_eq!(inside["unreadRules"], Value::Null);
        let beside = check(&closed, &line("F.Cu", (-6.0, 1.0), (-4.2, 1.0)));
        assert_eq!(beside["ok"], true, "{beside}");
        let below = check(&closed, &line("B.Cu", (-6.0, 1.0), (-3.0, 1.0)));
        assert_eq!(below["ok"], true, "{below}");
        // It has to stay in it with all of its width.
        let caged = no_tracks("cage", "!A.enclosedByArea('RF 1')");
        let within = check(&caged, &line("F.Cu", (-3.5, 1.0), (-2.5, 1.0)));
        assert_eq!(within["ok"], true, "{within}");
        let out = check(&caged, &line("F.Cu", (-3.95, 1.0), (-2.5, 1.0)));
        assert_eq!(broken(&out), [("disallow", Some("cage"))]);
        // SDA beside it goes through the area, so its gap is another one.
        let both = "A.NetName == 'SDA' && B.intersectsArea('RF 1')";
        let gap = least(Quantity::Clearance, 1.5, both);
        let near = check(&gap, &line("F.Cu", (-3.5, 1.0), (-2.5, 1.0)));
        assert_eq!(broken(&near), [("clearance", Some("clearance 1.5"))]);
        let far = check(&gap, &line("F.Cu", (0.0, 1.0), (1.0, 1.0)));
        assert_eq!(far["ok"], true, "{far}");
    }

    #[test]
    fn a_rule_that_cannot_be_read_is_named_with_the_answer() {
        let area = least(
            Quantity::Clearance,
            2.0,
            "A.NetName == 'GND' && A.memberOfGroup('RF')",
        );
        let answer = check(vec![area], &track(3.0, None));
        assert_eq!(answer["ok"], true);
        let unread = &answer["unreadRules"][0];
        assert_eq!(unread["rule"], "clearance 2");
        assert_eq!(unread["constraint"], "clearance");
        let why = unread["why"].as_str().unwrap();
        assert!(why.contains("memberOfGroup('RF')"), "{why}");
    }

    #[test]
    fn there_is_no_free_place_for_a_via_that_is_forbidden() {
        let fit = |net: &str| Fit::Via {
            net: net.into(),
            diameter: None,
            drill: None,
        };
        let options = FreeOptions {
            radius: 3.0,
            step: 0.1,
            count: 1,
            almost: Some(0),
        };
        let rules = with(rules(), vec![no_vias("one layer", "A.NetName == 'SDA'")]);
        let free = |net| free_json(&board(), &rules, at(0.0, 3.0), &fit(net), &options).unwrap();
        let sda = free("SDA");
        assert_eq!(sda["free"], json!([]));
        let forbidden = json!([{"what": "via", "rule": "one layer"}]);
        assert_eq!(sda["forbidden"], forbidden);
        assert_eq!(free("GND")["free"][0]["distanceMm"], 0.0);
    }

    #[test]
    fn a_pad_is_not_left_by_what_is_forbidden() {
        let draft = draft();
        let escape = |custom: Vec<CustomRule>| {
            let rules = with(rules(), custom);
            let options = EscapeOptions::default();
            escape_pad(draft.board(), &rules, ("R2", "1"), &options).unwrap()
        };
        let free = escape(vec![]);
        assert_eq!(free["layers"], json!(["F.Cu"]), "{free}");
        assert_eq!(free["forbidden"], Value::Null);
        let front = no_tracks("front", "A.Layer == 'F.Cu'");
        let below = escape(vec![front.clone()]);
        assert_eq!(below["layers"], json!([]), "{below}");
        // Without a track on the front only a via in the pad would do.
        assert_eq!(
            (&below["ok"], &below["viaInPadHelps"]),
            (&json!(false), &json!(true))
        );
        // The same when it is only closed around the pad.
        let mut around = BoardGeometry::clone(draft.board());
        let outline = rectangle(at(0.0, 0.0), 40.0, 40.0);
        around.areas = vec![NamedArea::new("here".into(), vec!["F.Cu".into()], outline)];
        let rules = with(rules(), vec![no_tracks("area", "A.intersectsArea('here')")]);
        let options = EscapeOptions::default();
        let here = escape_pad(&around, &rules, ("R2", "1"), &options).unwrap();
        assert_eq!((&here["ok"], &here["layers"]), (&json!(false), &json!([])));
        let closed = escape(vec![front, no_vias("no vias", "")]);
        assert_eq!(closed["viaInPadHelps"], false, "{closed}");
        assert_eq!(
            closed["forbidden"],
            json!([
                {"what": "track", "layers": ["F.Cu"], "rule": "front"},
                {"what": "via", "rule": "no vias"},
            ])
        );
        // As wide as the rule for the layer wants it.
        let wide = least(Quantity::TrackWidth, 0.5, "A.Layer == 'F.Cu'");
        assert_eq!(escape(vec![wide])["track"]["width"], 0.5);
    }
}
