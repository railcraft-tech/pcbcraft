//! Whether the new tracks of a net are narrower than those they replace.

use pcbcraft_domain::geometry::Change;
use serde_json::{json, Value};

use super::draft::{length, Draft};
use super::dump::round_mm;

/// Widths that differ by less are the same.
const SAME_MM: f64 = 1e-6;

/// How wide some tracks are.
struct Widths {
    /// Along most of their length.
    usual: f64,
    least: f64,
}

impl Widths {
    /// `None` when there are no tracks. Each is its width and its length.
    fn of(mut tracks: Vec<(f64, f64)>) -> Option<Self> {
        tracks.sort_by(|one, other| one.0.total_cmp(&other.0));
        let least = tracks.first()?.0;
        let same = tracks.chunk_by(|one, other| other.0 - one.0 < SAME_MM);
        let sums = same.map(|own| (own[0].0, own.iter().map(|track| track.1).sum::<f64>()));
        let usual = sums.max_by(|one, other| one.1.total_cmp(&other.1))?.0;
        Some(Self { usual, least })
    }

    fn is_below(&self, other: &Self) -> bool {
        self.usual < other.usual - SAME_MM || self.least < other.least - SAME_MM
    }

    fn json(&self) -> Value {
        json!({ "usualMm": round_mm(self.usual), "leastMm": round_mm(self.least) })
    }
}

impl Draft {
    /// How wide the tracks of a net were that the draft takes away, and how
    /// wide its new ones are, when these are narrower.
    pub(super) fn narrower(&self, net: &str) -> Option<Value> {
        let base = self.base();
        let gone = self.gone().into_iter();
        let gone = gone.filter(|&item| base.copper_net(item) == Some(net) && !base.is_via(item));
        let old = gone.filter_map(|item| {
            let item = &base.copper[item];
            Some((base.shapes[item.shapes.start].width?, item.length_mm))
        });
        let new = self
            .items()
            .into_iter()
            .filter_map(|item| match &item.change {
                Change::Track {
                    net: own,
                    width,
                    points,
                    ..
                } if own == net => Some((*width, length(points))),
                _ => None,
            });
        let (was, now) = (Widths::of(old.collect())?, Widths::of(new.collect())?);
        let narrower = || json!({ "net": net, "was": was.json(), "now": now.json() });
        now.is_below(&was).then(narrower)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::check::tests::rules;
    use super::super::draft::tests::at;
    use super::super::route::tests::Table;
    use super::super::Candidate;
    use pcbcraft_domain::geometry::{Locks, Pick};

    #[test]
    fn a_net_that_gets_narrower_tracks_than_it_had_is_named() {
        // 0.25 mm wide.
        let board = Table::new(&["F.Cu"]).pad("R1", "SDA", -4.0, 0.0).track(
            "SDA",
            "F.Cu",
            (-4.0, 0.0),
            (4.0, 0.0),
        );
        let drawn = |pieces: &[(f64, f64, f64)]| {
            let mut draft = board.clone().with(rules());
            draft.unroute(Pick::Net("SDA"), Locks::Keep).unwrap();
            for &(from, to, width) in pieces {
                let track = Candidate::Track {
                    points: vec![at(from, 0.0), at(to, 0.0)],
                    layer: "F.Cu".into(),
                    width: Some(width),
                };
                draft.add("SDA", &track, true).unwrap();
            }
            let summary = draft.summary(None).unwrap();
            assert_eq!(summary["nets"][0]["narrower"], summary["narrower"][0]);
            summary["narrower"].clone()
        };
        let was = json!({ "usualMm": 0.25, "leastMm": 0.25 });
        let now = |usual: f64, least: f64| json!({ "usualMm": usual, "leastMm": least });
        assert_eq!(
            drawn(&[(-4.0, 4.0, 0.2)]),
            json!([{ "net": "SDA", "was": was, "now": now(0.2, 0.2) }])
        );
        // One narrow place is enough.
        assert_eq!(
            drawn(&[(-4.0, 3.0, 0.3), (3.0, 4.0, 0.2)]),
            json!([{ "net": "SDA", "was": was, "now": now(0.3, 0.2) }])
        );
        assert_eq!(drawn(&[(-4.0, 4.0, 0.25)]), json!([]));
        assert_eq!(drawn(&[(-4.0, 4.0, 0.4)]), json!([]));
        assert_eq!(drawn(&[]), json!([]));
    }
}
