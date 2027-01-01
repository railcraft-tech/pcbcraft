//! Tracks and vias of the board file that a draft takes away.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use pcbcraft_domain::geometry::{
    contains, Beside, BoardGeometry, Change, GeometryError, Hold, Locks, Outline, Pick, Point,
    Shape, Source,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::draft::{pads_of, point_json, Draft, PadId};
use super::dump::round_mm;
use super::point_from_json;

/// What to take away, as a script or a list of changes writes it: one of the
/// keys, or `at` with `net` and `layer`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub net: Option<String>,
    pub at: Option<Value>,
    pub layer: Option<String>,
    /// `R1.2`.
    pub pad: Option<String>,
    pub part: Option<String>,
    pub ids: Option<Vec<String>>,
    /// Those that are locked too, because the user agreed.
    #[serde(default)]
    pub locked: bool,
}

impl Selection {
    pub fn pick(&self) -> Result<Pick<'_>, GeometryError> {
        let unclear = |what: &str| Err(GeometryError::Unknown(what.into()));
        let layer = self.layer.as_deref();
        let net = self.net.as_deref();
        match (&self.at, &self.pad, &self.part, &self.ids) {
            (Some(at), None, None, None) => {
                let at = point_from_json(at)?;
                Ok(Pick::At { at, net, layer })
            }
            _ if layer.is_some() => unclear("layer goes with at"),
            (None, None, None, None) => match net {
                Some(net) => Ok(Pick::Net(net)),
                None => unclear("say what to remove: net, at, pad, part, or ids"),
            },
            _ if net.is_some() => unclear("net goes with at, or alone"),
            (None, Some(pad), None, None) => match pad.rsplit_once('.') {
                Some((reference, number)) => Ok(Pick::Pad { reference, number }),
                None => unclear("a pad is written as REFERENCE.NUMBER, for example R1.2"),
            },
            (None, None, Some(part), None) => Ok(Pick::Part(part)),
            (None, None, None, Some(ids)) => Ok(Pick::Ids(ids)),
            _ => unclear("give only one of at, pad, part, and ids"),
        }
    }
}

impl Draft {
    /// Take tracks and vias of the board file away, but for those that are
    /// locked there, unless `locks` says so, or belong to something larger.
    /// Copper of the draft itself goes with [`Self::remove`].
    pub fn unroute(&mut self, pick: Pick, locks: Locks) -> Result<Value, GeometryError> {
        if let Pick::At { at, net, layer } = pick {
            if let Some(id) = self.proposed_at(at, net, layer) {
                return Err(GeometryError::Unknown(format!(
                    "the track there is change {id} of this draft, which remove({id}) takes back"
                )));
            }
        }
        let picked = self.base.pick(pick, &self.gone(), locks)?;
        let copper = &self.base.copper;
        let mut answer = copper_json(&self.base, &picked.items);
        answer["stays"] = self.stays_json(&picked.stays, None);
        answer["otherNets"] = json!(copper_nets(&self.base, &picked.foreign));
        let pads: Vec<usize> = picked.led_to.iter().copied().collect();
        let pads = pads_of(&self.base, &pads);
        let pads: BTreeSet<String> = pads.iter().map(PadId::to_string).collect();
        answer["alsoAt"] = json!(pads);
        let beside = picked.beside.iter().map(|end| self.beside_json(end));
        answer["looseNear"] = beside.collect();
        let ids = picked.items.iter().map(|&item| copper[item].id.clone());
        let ids: Vec<String> = ids.collect();
        let id = (!ids.is_empty()).then(|| self.put(Change::Unroute { ids }));
        answer["unit"] = json!("mm");
        answer["ok"] = json!(true);
        answer["added"] = json!(id.is_some());
        answer["id"] = json!(id);
        Ok(answer)
    }

    fn beside_json(&self, end: &Beside) -> Value {
        let track = &self.base.shapes[self.base.copper[end.item].shapes.start];
        json!({
            "pad": PadId::of(&self.base.shapes[end.pad]).to_string(),
            "at": point_json(end.at),
            "layer": track.layer,
            "gapMm": round_mm(end.gap_mm),
        })
    }

    /// What cannot go, by net and reason. `other` is the reason for what nothing
    /// holds.
    pub(super) fn stays_json(&self, stays: &BTreeSet<usize>, other: Option<&'static str>) -> Value {
        let mut groups: BTreeMap<_, BTreeSet<usize>> = BTreeMap::new();
        for &item in stays {
            let why = self.base.copper[item].hold.map(Hold::as_str).or(other);
            let key = (self.base.copper_net(item), why);
            groups.entry(key).or_default().insert(item);
        }
        let groups = groups.into_iter().map(|((net, why), items)| {
            let own: Vec<_> = items.iter().map(|&item| &self.base.copper[item]).collect();
            let mut entry = copper_json(&self.base, &items);
            entry.as_object_mut().map(|entry| entry.remove("nets"));
            entry["net"] = json!(net);
            entry["why"] = json!(why);
            entry["at"] = point_json(middle(own[0].ends));
            entry["ids"] = own.iter().map(|item| item.id.as_str()).collect();
            entry
        });
        groups.collect()
    }

    /// Whether some of these tracks and vias are locked in the board file, so
    /// that taking them away was agreed to.
    pub(crate) fn removes_locked(&self, ids: &[String]) -> bool {
        let ids = ids.iter().map(String::as_str).collect();
        let mut items = self.copper_of(&ids).into_iter();
        items.any(|item| self.base.copper[item].hold == Some(Hold::Locked))
    }

    /// The change whose copper is at a point where the board file has none.
    fn proposed_at(&self, at: Point, net: Option<&str>, layer: Option<&str>) -> Option<u32> {
        let mut there = (0..self.board.shapes.len()).filter(|&index| {
            let shape = &self.board.shapes[index];
            matches!(shape.source, Source::Track | Source::Via)
                && net.is_none_or(|net| shape.net.as_deref() == Some(net))
                && layer.is_none_or(|layer| shape.layer == layer)
                && contains(&shape.occupied, at)
        });
        // The copper of the file comes first.
        self.owners(None).of(there.next()?)
    }

    /// The tracks and vias of the board file that the draft takes away, as
    /// indexes into its list of them.
    pub(super) fn gone(&self) -> BTreeSet<usize> {
        let ids: HashSet<&str> = self
            .items
            .iter()
            .filter_map(|item| match &item.change {
                Change::Unroute { ids } => Some(ids),
                _ => None,
            })
            .flatten()
            .map(String::as_str)
            .collect();
        if ids.is_empty() {
            return BTreeSet::new();
        }
        self.copper_of(&ids)
    }

    /// The nets of tracks and vias of the board file.
    pub(crate) fn nets_of(&self, ids: &[String]) -> BTreeSet<&str> {
        let ids = ids.iter().map(String::as_str).collect();
        copper_nets(&self.base, &self.copper_of(&ids))
    }

    pub(super) fn copper_of(&self, ids: &HashSet<&str>) -> BTreeSet<usize> {
        let copper = &self.base.copper;
        let own = (0..copper.len()).filter(|&item| ids.contains(copper[item].id.as_str()));
        own.collect()
    }

    /// Put tracks and vias of the board file back on the board, or leave
    /// blanks in their place.
    pub(super) fn show_copper(&mut self, ids: &[String], shown: bool) {
        let ids = ids.iter().map(String::as_str).collect();
        let items = self.copper_of(&ids);
        let base = Arc::clone(&self.base);
        let board = self.board_mut();
        for index in items
            .into_iter()
            .flat_map(|item| base.copper[item].shapes.clone())
        {
            if shown {
                board.replace_shape(index, base.shapes[index].clone());
            } else {
                board.blank_shape(index);
            }
        }
    }

    /// The copper of the board file that a change takes away.
    pub(super) fn removed_shapes(&self, change: &Change) -> impl Iterator<Item = &Shape> {
        let items = match change {
            Change::Unroute { ids } => self.copper_of(&ids.iter().map(String::as_str).collect()),
            _ => BTreeSet::new(),
        };
        let shapes = items
            .into_iter()
            .flat_map(|item| self.base.copper[item].shapes.clone());
        shapes.map(|index| &self.base.shapes[index])
    }

    /// The outlines of that copper on the layers that are shown, a via once.
    pub(super) fn removed_outlines(
        &self,
        change: &Change,
        shown: &dyn Fn(&str) -> bool,
    ) -> Vec<&Outline> {
        let copper = self.removed_shapes(change);
        let copper = copper.filter(|shape| shape.source != Source::Hole && shown(&shape.layer));
        let mut outlines: Vec<&Outline> = copper.map(|shape| &shape.occupied).collect();
        outlines.dedup();
        outlines
    }
}

/// The copper of other nets on each pad of a part, up to the next pad or branch.
/// Its ids are what [`Selection::ids`] takes.
pub(crate) fn foreign_on_pads(board: &BoardGeometry, reference: &str) -> Vec<Value> {
    let mut pads: BTreeMap<&str, Option<&str>> = BTreeMap::new();
    for (index, pad) in board.shapes.iter().enumerate() {
        let is_own = pad.source == Source::Pad && pad.reference.as_deref() == Some(reference);
        if is_own && board.foreign_copper(index).next().is_some() {
            pads.insert(pad.pad.as_deref().unwrap_or_default(), pad.net.as_deref());
        }
    }
    let on_pad = |(number, net): (&str, Option<&str>)| {
        let pick = Pick::Pad { reference, number };
        let picked = board.pick(pick, &BTreeSet::new(), Locks::Keep).ok()?;
        let all = picked.items.union(&picked.stays);
        let items = all.filter(|&&item| board.copper_net(item) != net).copied();
        let items: BTreeSet<usize> = items.collect();
        let mut entry = copper_json(board, &items);
        entry["pad"] = json!(format!("{reference}.{number}"));
        entry["net"] = json!(net);
        let ids = items.iter().map(|&item| board.copper[item].id.as_str());
        entry["ids"] = ids.collect();
        Some(entry)
    };
    pads.into_iter().filter_map(on_pad).collect()
}

/// How much copper of the board file these items are.
pub(super) fn copper_json(board: &BoardGeometry, items: &BTreeSet<usize>) -> Value {
    let vias = items.iter().filter(|&&item| board.is_via(item)).count();
    let lengths = items.iter().map(|&item| board.copper[item].length_mm);
    json!({
        "nets": copper_nets(board, items),
        "tracks": items.len() - vias,
        "vias": vias,
        "lengthMm": round_mm(lengths.sum()),
    })
}

pub(super) fn copper_nets<'a>(
    board: &'a BoardGeometry,
    items: &BTreeSet<usize>,
) -> BTreeSet<&'a str> {
    let nets = items.iter().filter_map(|&item| board.copper_net(item));
    nets.collect()
}

fn middle([a, b]: [Point; 2]) -> Point {
    Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::{rectangle, CopperItem};

    use super::super::draft::tests::{at, draft, track};
    use super::*;

    #[test]
    fn the_place_of_a_removed_track_is_free() {
        let mut draft = draft();
        let start = Arc::clone(draft.board());
        let across = track("F.Cu", &[(0.0, -2.0), (0.0, 2.0)]);
        assert_eq!(draft.add("GND", &across, false).unwrap()["ok"], false);
        let bus = Pick::At {
            at: at(1.0, 0.1),
            net: None,
            layer: None,
        };
        let answer = draft.unroute(bus, Locks::Keep).unwrap();
        for (key, value) in [
            ("added", json!(true)),
            ("id", json!(1)),
            ("nets", json!(["SDA"])),
            ("tracks", json!(1)),
            ("lengthMm", json!(10.0)),
            ("stays", json!([])),
        ] {
            assert_eq!(answer[key], value, "{key}: {answer}");
        }
        assert_eq!(draft.add("GND", &across, false).unwrap()["ok"], true);
        let item = &draft.items_json()[0];
        assert_eq!(
            (&item["kind"], &item["ids"]),
            (&json!("unroute"), &json!(["bus"]))
        );
        // As a board it has one track less, and one more.
        let own = |board: &BoardGeometry, net: &str| {
            let shapes = board.shapes.iter();
            let shapes = shapes.filter(|one| one.source == Source::Track);
            shapes.filter(|one| one.net.as_deref() == Some(net)).count()
        };
        let board = draft.as_board();
        assert_eq!((own(&board, "SDA"), own(&board, "GND")), (1, 1));
        assert_eq!(board.shapes.len(), start.shapes.len());
        // The track across it stays, so both are at one place now.
        draft.remove(1).unwrap();
        assert_eq!(draft.summary(None).unwrap()["ok"], false);
        draft.undo();
        assert_eq!(**draft.board(), *start);
    }

    #[test]
    fn what_is_taken_says_where_else_it_led_and_what_stopped_beside_a_pad() {
        let told = |draft: &mut Draft, pick: Pick| {
            let mut answer = draft.unroute(pick, Locks::Keep).unwrap();
            assert_eq!(answer["added"], true, "{answer}");
            ["alsoAt", "looseNear"].map(|key| answer[key].take())
        };
        let stub = Pick::At {
            at: at(-4.0, 6.0),
            net: None,
            layer: None,
        };
        assert_eq!(told(&mut draft(), stub), [json!(["R1.2"]), json!([])]);
        let part = Pick::Part("R1");
        assert_eq!(told(&mut draft(), part), [json!([]), json!([])]);
        // The pad is smaller now, and the track ends where it did.
        let mut smaller = draft();
        let base = Arc::make_mut(&mut smaller.base);
        let pad = base.shapes.iter_mut().find(|shape| {
            shape.reference.as_deref() == Some("R1") && shape.pad.as_deref() == Some("2")
        });
        pad.unwrap().occupied = rectangle(at(-4.0, 4.5), 0.8, 0.2);
        base.shapes.last_mut().unwrap().width = Some(0.25);
        let beside = json!([{"pad": "R1.2", "at": [-4.0, 5.0], "layer": "F.Cu", "gapMm": 0.275}]);
        assert_eq!(told(&mut smaller, part), [json!([]), beside]);
    }

    #[test]
    fn copper_on_a_pad_says_that_it_is_of_another_net() {
        let mut draft = draft();
        let base = Arc::make_mut(&mut draft.base);
        let mut shapes = base.shapes.iter_mut();
        let pad =
            shapes.find(|shape| shape.source == Source::Pad && shape.net.as_deref() == Some("SDA"));
        let pad = pad.unwrap();
        pad.net = Some("GND".into());
        let [part, number] = [&pad.reference, &pad.pad].map(|name| name.clone().unwrap());
        let name = format!("{part}.{number}");
        let selection: Selection = serde_json::from_value(json!({ "pad": name })).unwrap();
        let pick = selection.pick().unwrap();
        let answer = draft.unroute(pick, Locks::Keep).unwrap();
        assert_eq!(answer["tracks"], 1, "{answer}");
        assert_eq!(answer["otherNets"], json!(["SDA"]));
        let expected = json!({
            "pad": name, "net": "GND", "nets": ["SDA"], "tracks": 1, "vias": 0,
            "lengthMm": answer["lengthMm"], "ids": draft.items_json()[0]["ids"],
        });
        assert_eq!(foreign_on_pads(&draft.base, &part), [expected]);
        assert!(foreign_on_pads(&draft.base, "R2").is_empty());
        let other = draft.unroute(Pick::Net("SDA"), Locks::Keep).unwrap();
        assert_eq!(other["otherNets"], json!([]));
    }

    #[test]
    fn a_summary_says_what_a_net_lost() {
        let mut draft = draft();
        draft
            .add("SDA", &track("F.Cu", &[(-4.0, 5.0), (-4.0, 0.0)]), false)
            .unwrap();
        draft.unroute(Pick::Part("R1"), Locks::Keep).unwrap();
        let net = &draft.summary(None).unwrap()["nets"][0];
        assert_eq!(net["lengthMm"], 5.0);
        assert_eq!(
            net["removed"],
            json!({"tracks": 1, "vias": 0, "lengthMm": 2.0})
        );
        // Only a removal: nothing is broken, and the net is open.
        let mut draft = super::super::draft::tests::draft();
        draft.unroute(Pick::Net("SDA"), Locks::Keep).unwrap();
        let summary = draft.summary(None).unwrap();
        assert_eq!(
            (&summary["ok"], &summary["changes"]),
            (&json!(true), &json!(1))
        );
        assert_eq!(summary["nets"][0]["net"], "SDA");
        assert_eq!(summary["nets"][0]["joined"]["groups"], 2);
        assert!(draft.window(None, false).unwrap().unwrap().width() > 10.0);
    }

    #[test]
    fn what_was_open_before_is_named_apart_from_what_the_draft_opens() {
        let listed = |draft: &Draft| {
            let mut summary = draft.summary(None).unwrap();
            ["opens", "stillOpen"].map(|key| summary[key].take())
        };
        let mut joined = draft();
        assert_eq!(listed(&joined), [json!([]), json!(["GND", "SDA"])]);
        let way = [(-4.0, 5.0), (-4.0, 0.0), (1.0, 0.0), (1.0, 5.0)];
        joined.add("SDA", &track("F.Cu", &way), true).unwrap();
        assert_eq!(listed(&joined), [json!([]), json!(["GND"])]);
        // Saved, the new track is one of the file, which can be taken away.
        let mut board = (*joined.as_board()).clone();
        board.copper.push(CopperItem {
            id: "way".into(),
            shapes: joined.base.shapes.len()..board.shapes.len(),
            ends: [at(-4.0, 5.0), at(1.0, 5.0)],
            length_mm: 15.0,
            hold: None,
        });
        let mut later = Draft::new(Arc::new(board), Arc::clone(joined.rules()));
        later.unroute(Pick::Net("SDA"), Locks::Keep).unwrap();
        assert_eq!(listed(&later), [json!(["SDA"]), json!(["GND"])]);
    }

    #[test]
    fn what_is_gone_held_or_proposed_is_not_removed() {
        let mut draft = draft();
        Arc::make_mut(&mut draft.base).copper[0].hold = Some(Hold::Locked);
        let answer = draft.unroute(Pick::Net("SDA"), Locks::Keep).unwrap();
        assert_eq!(answer["tracks"], 1);
        let stays = json!([{
            "net": "SDA", "why": "locked", "tracks": 1, "vias": 0, "lengthMm": 10.0,
            "at": [0.0, 0.0], "ids": ["bus"],
        }]);
        assert_eq!(answer["stays"], stays);
        assert_eq!(draft.items_json()[0]["locked"], Value::Null);
        let again = draft.unroute(Pick::Part("R1"), Locks::Keep).unwrap();
        assert_eq!(
            (&again["added"], &again["id"]),
            (&json!(false), &Value::Null)
        );
        draft
            .add("GND", &track("F.Cu", &[(-8.0, -4.0), (8.0, -4.0)]), false)
            .unwrap();
        let own = Pick::At {
            at: at(0.0, -4.0),
            net: Some("GND"),
            layer: None,
        };
        let own = draft.unroute(own, Locks::Keep).unwrap_err().to_string();
        assert!(own.contains("remove(2)"), "{own}");

        // Consent is about the lock, not about a group.
        let bus = ["bus".to_string()];
        let agreed = draft.unroute(Pick::Ids(&bus), Locks::Override).unwrap();
        assert_eq!(
            (&agreed["tracks"], &agreed["stays"]),
            (&json!(1), &json!([]))
        );
        assert_eq!(draft.items_json()[2]["locked"], true);
        draft.undo().unwrap();
        Arc::make_mut(&mut draft.base).copper[0].hold = Some(Hold::Grouped);
        let grouped = draft.unroute(Pick::Ids(&bus), Locks::Override).unwrap();
        assert_eq!(grouped["added"], false, "{grouped}");
        assert_eq!(grouped["stays"][0]["why"], "in a group");
    }

    #[test]
    fn a_selection_is_one_of_its_keys() {
        let pick = |value: Value| {
            let selection: Selection = serde_json::from_value(value).unwrap();
            let picked = selection.pick();
            picked
                .map(|pick| format!("{pick:?}"))
                .map_err(|err| err.to_string())
        };
        let ok = |value: Value, expected: &str| {
            let picked = pick(value).unwrap();
            assert!(picked.starts_with(expected), "{picked}");
        };
        ok(json!({"net": "GND"}), "Net(\"GND\")");
        ok(json!({"at": [1, 2], "net": "GND", "layer": "F.Cu"}), "At {");
        ok(
            json!({"pad": "R1.2"}),
            "Pad { reference: \"R1\", number: \"2\" }",
        );
        ok(json!({"part": "R1"}), "Part(\"R1\")");
        ok(json!({"ids": ["a"]}), "Ids([\"a\"])");
        for (value, said) in [
            (json!({}), "say what"),
            (json!({"pad": "R1"}), "for example R1.2"),
            (json!({"pad": "R1.2", "part": "R1"}), "only one"),
            (json!({"part": "R1", "net": "GND"}), "net goes with at"),
            (json!({"net": "GND", "layer": "F.Cu"}), "layer goes with at"),
        ] {
            let err = pick(value).unwrap_err();
            assert!(err.contains(said), "{err}");
        }
    }
}
