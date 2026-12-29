//! A list of changes as data, turned back into a draft.

use std::sync::Arc;

use anyhow::{ensure, Context, Result};
use pcbcraft_domain::geometry::{
    BoardGeometry, ClearanceRules, GeometryError, Hold, Locks, OwnRules, Point, TrackAngle,
};
use serde::de::IgnoredAny;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::geometry::{
    pad_link, point_from_json, read_own_rules, Candidate, Draft, Face, MoveTo, Selection, TextLook,
    TextOptions, ZoneOptions, OWN_RULES, UNLOCK,
};

/// One entry as `Draft.items` gives it. Sizes that are left out come from the
/// net class. The keys that only inform are read and not used.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Entry {
    Track {
        id: Option<u32>,
        net: String,
        layer: String,
        width: Option<f64>,
        points: Vec<Value>,
        #[serde(rename = "lengthMm")]
        _length: Option<IgnoredAny>,
    },
    Via {
        id: Option<u32>,
        net: String,
        at: Value,
        diameter: Option<f64>,
        drill: Option<f64>,
        #[serde(rename = "layers")]
        _layers: Option<IgnoredAny>,
    },
    Move {
        id: Option<u32>,
        r#ref: String,
        at: Option<Value>,
        rotation: Option<f64>,
        side: Option<Face>,
        #[serde(default)]
        locked: bool,
        #[serde(rename = "from")]
        _from: Option<IgnoredAny>,
    },
    Zone {
        id: Option<u32>,
        net: String,
        layers: Vec<String>,
        points: Vec<Value>,
        priority: Option<u32>,
        name: Option<String>,
        clearance: Option<f64>,
        #[serde(rename = "minWidth")]
        min_width: Option<f64>,
        pads: Option<String>,
    },
    Keepout {
        id: Option<u32>,
        #[serde(default)]
        layers: Vec<String>,
        points: Vec<Value>,
        #[serde(default)]
        temporary: bool,
    },
    Text {
        id: Option<u32>,
        text: String,
        at: Value,
        layer: Option<String>,
        rotation: Option<f64>,
        height: Option<f64>,
        stroke: Option<f64>,
        align: Option<String>,
        #[serde(rename = "window")]
        _window: Option<IgnoredAny>,
    },
    Line {
        id: Option<u32>,
        points: Vec<Value>,
        layer: Option<String>,
        width: Option<f64>,
    },
    #[serde(rename = "set_text")]
    SetText {
        id: Option<u32>,
        /// Its id, or `R1.Reference`.
        #[serde(rename = "textId")]
        text_id: String,
        at: Option<Value>,
        rotation: Option<f64>,
        height: Option<f64>,
        stroke: Option<f64>,
        hidden: Option<bool>,
        #[serde(rename = "ref")]
        _ref: Option<IgnoredAny>,
        #[serde(rename = "field")]
        _field: Option<IgnoredAny>,
        #[serde(rename = "text")]
        _text: Option<IgnoredAny>,
    },
    Erase {
        id: Option<u32>,
        ids: Vec<String>,
    },
    /// The keys of a [`Selection`], and what `Draft.items` adds to `ids`.
    Unroute {
        id: Option<u32>,
        net: Option<String>,
        at: Option<Value>,
        layer: Option<String>,
        pad: Option<String>,
        part: Option<String>,
        ids: Option<Vec<String>>,
        #[serde(default)]
        locked: bool,
        #[serde(rename = "nets")]
        _nets: Option<IgnoredAny>,
        #[serde(rename = "tracks")]
        _tracks: Option<IgnoredAny>,
        #[serde(rename = "vias")]
        _vias: Option<IgnoredAny>,
        #[serde(rename = "lengthMm")]
        _length: Option<IgnoredAny>,
    },
}

/// The draft with all of `changes` on it, also those that break a rule: its
/// summary says which. A change without an `id` gets its place in the list, where
/// entries with the rules of the draft do not count.
pub fn draft_of(
    base: Arc<BoardGeometry>,
    rules: Arc<ClearanceRules>,
    changes: &[Value],
) -> Result<Draft> {
    let of_rules = |change: &&Value| change["kind"] == OWN_RULES;
    let (own, changes): (Vec<_>, Vec<_>) = changes.iter().partition(of_rules);
    let mut own_rules = OwnRules::default();
    for own in own {
        read_own_rules(&mut own_rules, own)?;
    }
    let mut draft = Draft::with_rules(base, rules, own_rules)?;
    let mut used = Vec::new();
    for (index, change) in changes.into_iter().enumerate() {
        let place = index as u32 + 1;
        let entry = Entry::deserialize(change).with_context(|| format!("change {place}"))?;
        let id = entry.id().unwrap_or(place);
        ensure!(!used.contains(&id), "two changes have the id {id}");
        ensure!(id < u32::MAX / 2, "the id {id} is too large");
        used.push(id);
        draft.number_next(id);
        entry
            .add_to(&mut draft)
            .with_context(|| format!("change {id}"))?;
    }
    // The list can have its largest number anywhere.
    draft.number_next(used.iter().max().map_or(1, |last| last + 1));
    Ok(draft)
}

impl Entry {
    fn id(&self) -> Option<u32> {
        match self {
            Self::Track { id, .. }
            | Self::Via { id, .. }
            | Self::Move { id, .. }
            | Self::Zone { id, .. }
            | Self::Keepout { id, .. }
            | Self::Text { id, .. }
            | Self::Line { id, .. }
            | Self::SetText { id, .. }
            | Self::Erase { id, .. }
            | Self::Unroute { id, .. } => *id,
        }
    }

    fn add_to(&self, draft: &mut Draft) -> Result<()> {
        match self {
            Self::Track {
                net,
                layer,
                width,
                points,
                ..
            } => {
                let points = points_of(points)?;
                draft.add_track(net, (&points, layer, *width), TrackAngle::Free, true)?;
            }
            Self::Via {
                net,
                at,
                diameter,
                drill,
                ..
            } => {
                let via = Candidate::Via {
                    at: point_from_json(at)?,
                    diameter: *diameter,
                    drill: *drill,
                };
                draft.add(net, &via, true)?;
            }
            Self::Move {
                r#ref,
                at,
                rotation,
                side,
                locked,
                ..
            } => {
                let to = MoveTo {
                    at: at.as_ref().map(point_from_json).transpose()?,
                    rotation: *rotation,
                    back: side.map(Face::is_back),
                    locks: Locks::new(*locked),
                };
                ensure!(!to.is_empty(), "a move needs at, rotation, or side");
                draft.move_part(r#ref, to, true)?;
            }
            Self::Zone {
                net,
                layers,
                points,
                priority,
                name,
                clearance,
                min_width,
                pads,
                ..
            } => {
                let zone = ZoneOptions {
                    net: net.clone(),
                    layers: layers.clone(),
                    points: points_of(points)?,
                    priority: *priority,
                    name: name.clone(),
                    clearance: *clearance,
                    min_width: *min_width,
                    pads: pads.as_deref().map(pad_link).transpose()?,
                };
                draft.zone(&zone)?;
            }
            Self::Keepout {
                layers,
                points,
                temporary,
                ..
            } => {
                ensure!(*temporary, STAYS);
                draft.keepout(layers, &points_of(points)?)?;
            }
            Self::Text {
                text,
                at,
                layer,
                rotation,
                height,
                stroke,
                align,
                ..
            } => {
                let options = TextOptions {
                    layer: layer.clone(),
                    rotation: *rotation,
                    height: *height,
                    stroke: *stroke,
                    align: align.clone(),
                };
                draft.print_text(text, point_from_json(at)?, &options)?;
            }
            Self::Line {
                points,
                layer,
                width,
                ..
            } => {
                draft.print_line(&points_of(points)?, layer.as_deref(), *width)?;
            }
            Self::SetText {
                text_id,
                at,
                rotation,
                height,
                stroke,
                hidden,
                ..
            } => {
                let look = TextLook {
                    at: at.clone(),
                    rotation: *rotation,
                    height: *height,
                    stroke: *stroke,
                    hidden: *hidden,
                };
                draft.restyle(text_id, look.restyle()?)?;
            }
            Self::Erase { ids, .. } => {
                draft.erase(ids)?;
            }
            Self::Unroute {
                net,
                at,
                layer,
                pad,
                part,
                ids,
                locked,
                ..
            } => {
                let what = Selection {
                    net: net.clone(),
                    at: at.clone(),
                    layer: layer.clone(),
                    pad: pad.clone(),
                    part: part.clone(),
                    ids: ids.clone(),
                    locked: *locked,
                };
                let answer = draft.unroute(what.pick()?, Locks::new(*locked))?;
                let (removes, stays) = (answer["added"] == true, &answer["stays"]);
                // Someone counts on every one that was named.
                ensure!(
                    *stays == json!([]) || (removes && ids.is_none()),
                    "these cannot be removed: {stays}. {}",
                    advice(stays)
                );
                ensure!(removes, "there is no track or via to remove");
            }
        }
        Ok(())
    }
}

/// Why a keepout that is not temporary is refused.
pub const STAYS: &str = "a keepout of a draft is never written to the board, so say temporary: \
                         true. One that stays is a rule area, drawn in KiCad";

fn points_of(points: &[Value]) -> Result<Vec<Point>, GeometryError> {
    points.iter().map(point_from_json).collect()
}

/// What to do about tracks and vias that stay, by the reasons they have.
fn advice(stays: &Value) -> String {
    let held = |hold: Hold| {
        let mut stays = stays.as_array().into_iter().flatten();
        stays.any(|own| own["why"] == hold.as_str())
    };
    let advice = [
        (Hold::Locked, UNLOCK),
        (
            Hold::Grouped,
            "KiCad's API cannot put a track back into its group. Remove it by hand in KiCad, or \
             ungroup it there, and save the board",
        ),
        (
            Hold::Tuned,
            "KiCad deletes a tuning pattern as a whole. Change the pattern by hand in KiCad, and \
             save the board",
        ),
    ];
    let advice = advice.into_iter().filter(|(hold, _)| held(*hold));
    advice.map(|(_, text)| text).collect::<Vec<_>>().join(". ")
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::{PadLink, Pick};

    use super::*;
    use crate::geometry::samples;

    fn again(changes: &[Value]) -> Result<Draft> {
        let base = Arc::clone(samples::draft().board());
        draft_of(base, Arc::new(samples::rules()), changes)
    }

    #[test]
    fn the_items_of_a_draft_make_the_same_draft() {
        let mut draft = samples::draft();
        let track = [Point::new(-8.0, -4.0), Point::new(8.0, -4.0)];
        for _ in 0..2 {
            draft
                .add_track("GND", (&track, "F.Cu", None), TrackAngle::Free, true)
                .unwrap();
        }
        draft.remove(1).unwrap();
        let via = Candidate::Via {
            at: Point::new(8.0, -4.0),
            diameter: Some(0.8),
            drill: Some(0.4),
        };
        draft.add("GND", &via, true).unwrap();
        let mut to = MoveTo::at(Point::new(-5.0, 6.0)).rotated(90.0);
        draft.move_part("R1", to, true).unwrap();
        to.back = Some(true);
        draft.move_part("R2", to, true).unwrap();
        draft.unroute(Pick::Net("SDA"), Locks::Keep).unwrap();
        let area = [(-9.0, 1.0), (9.0, 1.0), (3.0, 9.0)].map(|(x, y)| Point::new(x, y));
        draft.keepout(&["B.Cu".into()], &area).unwrap();
        for net in ["SDA", "GND"] {
            let zone = ZoneOptions {
                net: net.into(),
                layers: vec!["B.Cu".into(), "F.Cu".into()],
                points: area.to_vec(),
                pads: Some(PadLink::ThermalThrough),
                ..ZoneOptions::default()
            };
            draft.zone(&zone).unwrap();
        }
        let again = again(&draft.items_json()).unwrap();
        assert_eq!(again.items(), draft.items());
        assert_eq!(again.board(), draft.board());
    }

    #[test]
    fn the_rules_of_a_draft_are_an_entry_that_has_no_number() {
        let track =
            json!({"kind": "track", "net": "GND", "layer": "F.Cu", "points": [[-8, -4], [8, -4]]});
        let rules = json!({"kind": "rules", "min_hole_clearance": 0.4,
            "classes": {"Default": {"clearance": 0.33}}});
        let draft = again(&[rules.clone(), track]).unwrap();
        assert_eq!(draft.items()[0].id, 1);
        assert_eq!(draft.items_json()[0], rules);
        let twin = again(&draft.items_json()).unwrap();
        assert_eq!(twin.items_json(), draft.items_json());
        assert_eq!(twin.board(), draft.board());
        assert_eq!(draft.rules().min_hole_clearance, 0.4);
        let wrong = |rules: Value| format!("{:#}", again(&[rules]).unwrap_err());
        let typo = wrong(json!({"kind": "rules", "hole_clearance": 0.4}));
        assert!(
            typo.contains("did you mean 'min_hole_clearance'?"),
            "{typo}"
        );
        let text = wrong(json!({"kind": "rules", "min_clearance": "0.4"}));
        assert!(text.contains("min_clearance"), "{text}");
    }

    #[test]
    fn a_list_written_by_hand_is_numbered_and_typos_are_refused() {
        let track =
            json!({"kind": "track", "net": "GND", "layer": "F.Cu", "points": [[-8, -4], [8, -4]]});
        let draft = again(&[track.clone(), track.clone()]).unwrap();
        let ids: Vec<u32> = draft.items().iter().map(|item| item.id).collect();
        assert_eq!(ids, [1, 2]);
        // What to remove can be said as in a script.
        let draft = again(&[json!({"kind": "unroute", "part": "R1"})]).unwrap();
        assert_eq!(draft.items_json()[0]["ids"], json!(["stub"]));
        let refused = |change: Value| {
            let err = again(&[track.clone(), change]).unwrap_err();
            format!("{err:#}")
        };
        assert!(refused(json!({"kind": "unroute", "ids": ["x"]})).contains("no track or via x"));
        let nothing = json!({"kind": "unroute", "net": "VCC"});
        assert!(refused(nothing).contains("no track or via to remove"));
        assert!(refused(json!({"kind": "move", "ref": "R1"})).contains("needs at"));
        let mut typo = track.clone();
        typo["widht"] = json!(0.5);
        assert!(refused(typo).contains("change 2: unknown field `widht`"));
        let mut twice = track.clone();
        twice["id"] = json!(1);
        assert!(refused(twice).contains("two changes have the id 1"));
        let mut net = track.clone();
        net["net"] = json!("GDN");
        assert!(refused(net).contains("GND"), "the closest name is named");
        let keepout = json!({"kind": "keepout", "points": [[0, 0], [1, 0], [1, 1]]});
        assert!(refused(keepout).contains("temporary: true"));
        let mut last = track.clone();
        last["id"] = json!(u32::MAX);
        assert!(refused(last).contains("too large"));
    }

    #[test]
    fn what_stays_comes_with_the_advice_that_helps() {
        let refused = |hold: Hold| {
            let mut board = (**samples::draft().board()).clone();
            board.copper[0].hold = Some(hold);
            let id = board.copper[0].id.clone();
            let change = json!({"kind": "unroute", "ids": [id]});
            let rules = Arc::new(samples::rules());
            let err = draft_of(Arc::new(board), rules, &[change]).unwrap_err();
            format!("{err:#}")
        };
        let locked = refused(Hold::Locked);
        assert!(locked.contains("Locking > Unlock"), "{locked}");
        for (hold, advice) in [(Hold::Grouped, "group"), (Hold::Tuned, "pattern")] {
            let told = refused(hold);
            let (_, told) = told.split_once("]. ").expect("the advice comes last");
            assert!(told.contains(advice) && !told.contains("Unlock"), "{told}");
        }
    }

    #[test]
    fn a_draft_from_a_list_in_any_order_goes_on_with_a_new_number() {
        let track = |id: u32| {
            json!({"kind": "track", "net": "GND", "layer": "F.Cu", "id": id,
                "points": [[-8, -4], [8, -4]]})
        };
        let mut draft = again(&[track(3), track(2)]).unwrap();
        let points = [Point::new(-8.0, -4.0), Point::new(0.0, -4.0)];
        let add = |draft: &mut Draft| {
            let track = (&points[..], "F.Cu", None);
            draft.add_track("GND", track, TrackAngle::Free, true)
        };
        assert_eq!(add(&mut draft).unwrap()["id"], 4);
        draft.remove(3).unwrap();
        assert_eq!(draft.items().len(), 2);
    }
}
