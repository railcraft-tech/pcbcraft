//! Whether tracks get from a part, where it is now, to the nets of its pads.

use std::collections::BTreeSet;

use pcbcraft_domain::geometry::{Change, GeometryError, Source};
use serde_json::{json, Value};

use super::super::check::Measure;
use super::super::draft::{length, Draft};
use super::super::dump::round_mm;
use super::super::escape::is_alone;
use super::super::pours::Group;
use super::engine::Wanted;
use super::field::grids;
use super::lay::Laid;
use super::pieces::{Movable, Piece, Stay};
use super::reasons::NO_WAY;
use super::router::Router;
use super::site::Site;
use super::RouteOptions;

/// The ways from a part to its nets.
#[derive(Debug, Default)]
pub(in super::super) struct Ways {
    /// One entry for each group of its pads that is to be connected, and for
    /// each net that is connected already.
    pub told: Vec<Value>,
    /// Something that stays where it is closes one of them.
    pub blocked: bool,
}

impl Draft {
    /// Take the tracks and vias away that are in the way of a part.
    pub(in super::super) fn lift_crossed(&mut self, reference: &str) {
        let all = Movable::AllBut(Stay::default());
        let mut measures = self.check_part(reference).measures;
        measures.retain(Measure::broken);
        let others = measures.iter().filter_map(|own| own.other);
        let pieces: BTreeSet<Piece> = others.filter_map(|index| all.piece(self, index)).collect();
        for piece in pieces {
            self.take(piece);
        }
    }

    /// The cheapest way from each pad of a part to the rest of its net. Nets
    /// without another pad are left out.
    pub(in super::super) fn ways_of(
        &self,
        reference: &str,
        options: &RouteOptions,
    ) -> Result<Ways, GeometryError> {
        let pads = self.part_shapes(reference);
        let pads = pads.filter(|shape| shape.source == Source::Pad);
        let nets: BTreeSet<&String> = pads.filter_map(|pad| pad.net.as_ref()).collect();
        let nets = nets.into_iter().filter(|net| !is_alone(self.board(), net));
        let mut ways = Ways::default();
        let mut wanted = Vec::new();
        for net in nets {
            let groups = self.groups(net);
            let starts = starts_of(&groups, reference);
            if starts.is_empty() {
                ways.told
                    .push(json!({"net": net, "ok": true, "lengthMm": 0.0, "vias": 0}));
            } else {
                wanted.push((net, groups, starts));
            }
        }
        if wanted.is_empty() {
            return Ok(ways);
        }
        let all = wanted.iter();
        let all = all.map(|(net, groups, _)| Wanted::all_of(net, groups));
        let options = RouteOptions {
            push: false,
            ..options.clone()
        };
        let mut job = self.job(all.collect(), &options)?;
        let stay = Stay::of(options.keep.iter().cloned().collect(), None);
        job.movable = Movable::all_but(stay, self);
        let Some(grid) = grids(self.board(), &job.kit.pens).into_iter().next() else {
            return Ok(ways);
        };
        let mut router = Router::new(Site::new(self.copper(&job, grid)));
        for (net, groups, starts) in wanted {
            for start in starts {
                let mut groups = groups.clone();
                groups.swap(0, start);
                let pads = groups[0].pads.iter().map(ToString::to_string);
                let mut told = json!({"net": net, "pads": pads.collect::<Vec<_>>()});
                match self.cheapest(&mut router, net, &groups) {
                    Some(found) => {
                        let is_open = found.violations.is_empty();
                        ways.blocked |= !is_open && !found.movable;
                        let (length, vias) = size_of(&found.reason.laid);
                        told["ok"] = json!(is_open);
                        told["lengthMm"] = json!(round_mm(length));
                        told["vias"] = json!(vias);
                        if !is_open {
                            told["movable"] = json!(found.movable);
                            told["violations"] = json!(found.violations);
                        }
                    }
                    None => {
                        ways.blocked = true;
                        told["ok"] = json!(false);
                        told["why"] = json!(NO_WAY);
                    }
                }
                ways.told.push(told);
            }
        }
        Ok(ways)
    }
}

/// The groups from which a way has to lead: those with a pad of the part, but
/// for the largest of the net when the part is in it.
fn starts_of(groups: &[Group], reference: &str) -> Vec<usize> {
    let has_part = |group: &Group| group.pads.iter().any(|pad| pad.part == reference);
    // Of groups as large as each other, the one without the part is the rest.
    let rest = (0..groups.len())
        .max_by_key(|&index| (groups[index].pads.len(), !has_part(&groups[index])));
    let starts = (0..groups.len()).filter(|&index| Some(index) != rest);
    starts.filter(|&index| has_part(&groups[index])).collect()
}

/// How long a way is, and how many vias it has.
fn size_of(laid: &Laid) -> (f64, usize) {
    laid.iter()
        .fold((0.0, 0), |(long, vias), (piece, _)| match piece {
            Change::Track { points, .. } => (long + length(points), vias),
            Change::Via { .. } => (long, vias + 1),
            _ => (long, vias),
        })
}

#[cfg(test)]
mod tests {
    use super::super::super::draft::tests::at;
    use super::super::super::free::FreeOptions;
    use super::super::super::place::PlaceOptions;
    use super::super::tests::Table;
    use super::*;

    /// A part with SDA and SCL on the left, the rest of both nets on the right,
    /// and a track from edge to edge between them.
    fn walled() -> Table {
        Table::new(&["F.Cu"])
            .two_pads("R9", ["SDA", "SCL"], -7.0)
            .pad("R1", "SDA", 7.0, 3.0)
            .pad("R2", "SCL", 7.0, -3.0)
            .pad("R3", "GND", 0.0, 4.0)
            .pad("R4", "GND", 0.0, -4.0)
            .track("GND", "F.Cu", (0.0, -4.0), (0.0, 4.0))
    }

    fn places(table: Table, x: f64, radius: f64) -> Value {
        let options = PlaceOptions {
            near: Some(at(x, 0.0)),
            search: FreeOptions {
                radius,
                step: 0.1,
                count: 3,
                almost: None,
            },
            rotations: Vec::new(),
            back: None,
            over_tracks: false,
            ways: Some(RouteOptions::default()),
        };
        let found = table.draft().find_place("R9", &options).unwrap();
        found["places"].clone()
    }

    #[test]
    fn a_place_says_what_is_in_the_way_to_each_net() {
        let found = places(walled(), -4.0, 0.5);
        let place = &found[0];
        let ways = place["ways"].as_array().unwrap();
        let nets: Vec<&Value> = ways.iter().map(|way| &way["net"]).collect();
        assert_eq!(nets, ["SCL", "SDA"], "{place}");
        for way in ways {
            assert_eq!((&way["ok"], &way["movable"]), (&json!(false), &json!(true)));
            assert_eq!(way["violations"][0]["net"], "GND", "{way}");
        }
        // One track is in both ways, and has to move once.
        let missing = ways.iter().map(|way| &way["violations"][0]["missingMm"]);
        let most = missing.filter_map(Value::as_f64).fold(0.0, f64::max);
        assert_eq!(place["mustMoveMm"], json!(most), "{place}");
    }

    #[test]
    fn a_place_with_ways_comes_before_a_nearer_one_without() {
        let found = places(walled().locked(), -0.2, 4.0);
        let place = &found[0];
        assert!(place["at"][0].as_f64().unwrap() > 0.0, "{found}");
        assert_eq!(place["mustMoveMm"], 0.0);
        let ways = place["ways"].as_array().unwrap();
        assert!(ways.iter().all(|way| way["ok"] == true), "{place}");
        assert!(ways[0]["lengthMm"].as_f64().unwrap() > 4.0);
    }
}
