//! What the custom rules of a board say about copper at the place where it
//! is. The rules themselves are in `domain`. What is added here is which
//! courtyards a thing reaches into.

use std::sync::{Arc, OnceLock};

use pcbcraft_domain::geometry::{
    filled_separation, is_drilled, outline_window, Asked, AskedLengths, BoardGeometry, Change,
    ClearanceRules, Demands, Item, Nowhere, Outline, Places, Point, Quantity, Shape, Side, Source,
    Yard,
};
use serde_json::{json, Value};

use super::draft::{Draft, DraftItem};
use crate::board::custom_rules::unread_json;

/// The custom rules for one thing that is placed, piece by piece.
pub(super) struct Custom<'a> {
    pub board: &'a BoardGeometry,
    pub rules: &'a ClearanceRules,
    demands: Arc<Demands>,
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
        Self {
            board,
            rules,
            demands: rules.demands(item),
            yards: OnceLock::new(),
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
        Some(yards.any(|own| filled_separation(outline, &own.occupied).distance <= 0.0))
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
        parse_condition, rectangle, Bans, CustomRule, Layers, Lengths, Limit,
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
    fn a_rule_that_cannot_be_read_is_named_with_the_answer() {
        let area = least(
            Quantity::Clearance,
            2.0,
            "A.NetName == 'GND' && A.intersectsArea('RF')",
        );
        let answer = check(vec![area], &track(3.0, None));
        assert_eq!(answer["ok"], true);
        let unread = &answer["unreadRules"][0];
        assert_eq!(unread["rule"], "clearance 2");
        assert_eq!(unread["constraint"], "clearance");
        let why = unread["why"].as_str().unwrap();
        assert!(why.contains("intersectsArea('RF')"), "{why}");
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
