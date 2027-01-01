//! Tracks and vias that a draft adds although the board has the same ones. They
//! change nothing, so they never go to the board with the rest.

use pcbcraft_domain::geometry::{distance, Change, CopperItem, Source};
use serde_json::{json, Value};

use super::draft::{Draft, DraftItem};
use crate::ports::{point_in_nanometres, Form};

/// An arc with the ends of a straight track is longer by more than this.
const STRAIGHT: f64 = 1e-6;

impl Draft {
    /// The changes as they go to the board: without what is there already. A
    /// track that is there in part has an item for each new stretch.
    pub(crate) fn new_items(&self) -> Vec<DraftItem> {
        let items = self.items().into_iter();
        items.flat_map(|item| self.new_of(item)).collect()
    }

    pub(super) fn new_of(&self, item: &DraftItem) -> Vec<DraftItem> {
        let stretches = self.stretches(item).into_iter();
        let stretches = stretches.filter(|(is_there, _)| !is_there);
        let stretches = stretches.map(|(_, change)| DraftItem {
            change,
            ..item.clone()
        });
        stretches.collect()
    }

    /// What is there already, each with the number of its change.
    pub(super) fn already_there(&self) -> Vec<Value> {
        let mut there = Vec::new();
        for item in self.items() {
            let stretches = self.stretches(item).into_iter();
            for (_, change) in stretches.filter(|(is_there, _)| *is_there) {
                let mut value = self.change_json(&change);
                value["change"] = json!(item.id);
                there.push(value);
            }
        }
        there
    }

    /// A change in stretches that are all there, or all new.
    fn stretches(&self, item: &DraftItem) -> Vec<(bool, Change)> {
        let whole = |is_there| vec![(is_there, item.change.clone())];
        match &item.change {
            Change::Track {
                net,
                layer,
                width,
                points,
            } => {
                let mut runs: Vec<(bool, Vec<_>)> = Vec::new();
                for pair in points.windows(2) {
                    let ends = [pair[0], pair[1]];
                    let form = Form::track(layer, *width, ends);
                    if form.is_empty() {
                        continue;
                    }
                    let is_there = self.is_on_board(net, &form);
                    match runs.last_mut() {
                        Some((same, run)) if *same == is_there => run.push(ends[1]),
                        _ => runs.push((is_there, ends.to_vec())),
                    }
                }
                if !runs.iter().any(|(is_there, _)| *is_there) {
                    return whole(false);
                }
                let runs = runs.into_iter().map(|(is_there, points)| {
                    let (net, layer, width) = (net.clone(), layer.clone(), *width);
                    let change = Change::Track {
                        net,
                        layer,
                        width,
                        points,
                    };
                    (is_there, change)
                });
                runs.collect()
            }
            Change::Via {
                net,
                at,
                diameter,
                drill,
            } => whole(self.is_on_board(net, &Form::via(*at, *diameter, *drill))),
            _ => whole(false),
        }
    }

    /// Whether the board has the same track or via, and the draft leaves it.
    fn is_on_board(&self, net: &str, form: &Form) -> bool {
        let [from, to] = form.ends();
        let form = form.clone().either_way();
        let items = self.base.copper.iter().enumerate();
        // Quick to say no, because most are somewhere else.
        let mut items = items.filter(|(_, item)| {
            let ends = item.ends.map(point_in_nanometres);
            ends == [from, to] || ends == [to, from]
        });
        items.any(|(index, item)| {
            self.form_of(item).is_some_and(|own| own == form)
                && self.base.copper_net(index) == Some(net)
                && !self.gone().contains(&index)
        })
    }

    /// `None` for an arc, and for a via that does not go through the board.
    fn form_of(&self, item: &CopperItem) -> Option<Form> {
        let shapes = &self.base.shapes[item.shapes.clone()];
        let first = shapes.first()?;
        let [from, to] = item.ends;
        let form = if first.source == Source::Via {
            let layers = shapes.iter().filter(|shape| shape.source == Source::Via);
            let hole = shapes.iter().find(|shape| shape.source == Source::Hole)?;
            let is_through = layers.count() == self.base.copper_layers.len();
            is_through.then_some(Form::via(from, first.width?, hole.width?))?
        } else {
            let is_straight = item.length_mm - distance(from, to) < STRAIGHT;
            is_straight.then_some(Form::track(&first.layer, first.width?, item.ends))?
        };
        Some(form.either_way())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pcbcraft_domain::geometry::{apply_clearance, Locks, Outline, Pick, Shape};

    use super::super::draft::tests::{at, draft, track};
    use super::super::samples;
    use super::*;

    fn points(draft: &Draft) -> Vec<Value> {
        let items = draft.new_items().into_iter();
        let items = items.map(|item| draft.change_json(&item.change));
        items.map(|mut item| item["points"].take()).collect()
    }

    #[test]
    fn only_the_new_stretches_of_a_track_go_to_the_board() {
        let mut draft = draft();
        let way = track("F.Cu", &[(5.0, 2.0), (5.0, 0.0), (-5.0, 0.0), (-5.0, 1.5)]);
        draft.add("SDA", &way, true).unwrap();
        let new = json!([[[5.0, 2.0], [5.0, 0.0]], [[-5.0, 0.0], [-5.0, 1.5]]]);
        assert_eq!(json!(points(&draft)), new);
        let summary = draft.summary(None).unwrap();
        let there = &summary["alreadyThere"];
        assert_eq!(there.as_array().unwrap().len(), 1, "{there}");
        let [change, points] = [&there[0]["change"], &there[0]["points"]];
        assert_eq!(
            (change, points),
            (&json!(1), &json!([[5.0, 0.0], [-5.0, 0.0]]))
        );
        assert_eq!(summary["lengthMm"], 3.5, "only what is new");
        assert_eq!(summary["looseEnds"].as_array().unwrap().len(), 2);
        // What the draft takes away has to be drawn again.
        draft.unroute(Pick::Net("SDA"), Locks::Keep).unwrap();
        assert_eq!(draft.summary(None).unwrap()["alreadyThere"], json!([]));
        assert_eq!(draft.new_items()[0], *draft.items()[0]);
    }

    #[test]
    fn what_differs_a_little_is_new() {
        let all = |net: &str, layer: &str, width: f64| {
            let mut draft = draft();
            let same = track(layer, &[(-5.0, 0.0), (5.0, 0.0)]);
            let super::super::Candidate::Track { points, layer, .. } = same else {
                unreachable!();
            };
            let width = Some(width);
            let same = super::super::Candidate::Track {
                points,
                layer,
                width,
            };
            draft.add(net, &same, true).unwrap();
            draft.already_there().len()
        };
        assert_eq!(all("SDA", "F.Cu", 0.25), 1);
        assert_eq!(all("GND", "F.Cu", 0.25), 0);
        assert_eq!(all("SDA", "B.Cu", 0.25), 0);
        assert_eq!(all("SDA", "F.Cu", 0.3), 0);
        // An arc from one end to the other.
        let mut bent = draft();
        Arc::make_mut(&mut bent.base).copper[0].length_mm += 0.1;
        let same = track("F.Cu", &[(-5.0, 0.0), (5.0, 0.0)]);
        bent.add("SDA", &same, true).unwrap();
        assert!(bent.already_there().is_empty());
    }

    /// A via of GND at (8, -4) on these layers.
    fn with_via(layers: &[&str]) -> Draft {
        let mut board = (**samples::draft().board()).clone();
        let like = board.shapes[0].clone();
        let start = board.shapes.len();
        let shape = |source, layer: &str, width: f64| Shape {
            source,
            layer: layer.into(),
            net: Some("GND".into()),
            width: Some(width),
            occupied: Outline::Circle {
                center: at(8.0, -4.0),
                radius: width / 2.0,
            },
            ..like.clone()
        };
        let vias = layers.iter().map(|layer| shape(Source::Via, layer, 0.6));
        board.shapes.extend(vias);
        board.shapes.push(shape(Source::Hole, "drill", 0.3));
        board.copper.push(CopperItem {
            id: "down".into(),
            shapes: start..board.shapes.len(),
            ends: [at(8.0, -4.0); 2],
            length_mm: 0.0,
            hold: None,
        });
        let rules = samples::rules();
        apply_clearance(&mut board, &rules);
        Draft::new(Arc::new(board), Arc::new(rules))
    }

    /// KiCad's own check would find two holes at one place.
    #[test]
    fn a_via_that_is_there_breaks_no_rule() {
        let via = super::super::Candidate::Via {
            at: at(8.0, -4.0),
            diameter: Some(0.6),
            drill: Some(0.3),
        };
        let mut same = with_via(&["F.Cu", "B.Cu"]);
        same.add("GND", &via, true).unwrap();
        let summary = same.summary(None).unwrap();
        assert_eq!(summary["alreadyThere"][0]["kind"], "via", "{summary}");
        assert_eq!(
            (&summary["ok"], &summary["vias"]),
            (&json!(true), &json!(0))
        );
        assert!(same.new_items().is_empty());
        // One that ends inside of the board is another via.
        let mut blind = with_via(&["F.Cu"]);
        blind.add("GND", &via, true).unwrap();
        let summary = blind.summary(None).unwrap();
        assert_eq!(summary["alreadyThere"], json!([]));
        assert_eq!(summary["ok"], false);
    }
}
