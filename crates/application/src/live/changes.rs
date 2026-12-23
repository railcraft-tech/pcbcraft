//! A list of changes as data, turned back into a draft.

use std::sync::Arc;

use anyhow::{ensure, Context, Result};
use pcbcraft_domain::geometry::{BoardGeometry, ClearanceRules, Point, TrackAngle};
use serde::de::IgnoredAny;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::geometry::{point_from_json, Candidate, Draft, Face, MoveTo, Selection};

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
        #[serde(rename = "from")]
        _from: Option<IgnoredAny>,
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
/// summary says which. A change without an `id` gets its place in the list.
pub fn draft_of(
    base: Arc<BoardGeometry>,
    rules: Arc<ClearanceRules>,
    changes: &[Value],
) -> Result<Draft> {
    let mut draft = Draft::new(base, rules);
    let mut used = Vec::new();
    for (index, change) in changes.iter().enumerate() {
        let place = index as u32 + 1;
        let entry = Entry::deserialize(change).with_context(|| format!("change {place}"))?;
        let id = entry.id().unwrap_or(place);
        ensure!(!used.contains(&id), "two changes have the id {id}");
        used.push(id);
        draft.number_next(id);
        entry
            .add_to(&mut draft)
            .with_context(|| format!("change {id}"))?;
    }
    Ok(draft)
}

impl Entry {
    fn id(&self) -> Option<u32> {
        match self {
            Self::Track { id, .. }
            | Self::Via { id, .. }
            | Self::Move { id, .. }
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
                let points: Vec<Point> = points
                    .iter()
                    .map(point_from_json)
                    .collect::<Result<_, _>>()?;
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
                ..
            } => {
                let to = MoveTo {
                    at: at.as_ref().map(point_from_json).transpose()?,
                    rotation: *rotation,
                    back: side.map(Face::is_back),
                };
                ensure!(
                    to != MoveTo::default(),
                    "a move needs at, rotation, or side"
                );
                draft.move_part(r#ref, to, true)?;
            }
            Self::Unroute {
                net,
                at,
                layer,
                pad,
                part,
                ids,
                ..
            } => {
                let what = Selection {
                    net: net.clone(),
                    at: at.clone(),
                    layer: layer.clone(),
                    pad: pad.clone(),
                    part: part.clone(),
                    ids: ids.clone(),
                };
                let answer = draft.unroute(what.pick()?)?;
                let (removes, stays) = (answer["added"] == true, &answer["stays"]);
                // Someone counts on every one that was named.
                ensure!(
                    *stays == json!([]) || (removes && ids.is_none()),
                    "these cannot be removed: {stays}"
                );
                ensure!(removes, "there is no track or via to remove");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::Pick;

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
        draft.unroute(Pick::Net("SDA")).unwrap();
        let again = again(&draft.items_json()).unwrap();
        assert_eq!(again.items(), draft.items());
        assert_eq!(again.board(), draft.board());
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
    }
}
