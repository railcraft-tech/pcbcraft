//! What keeps tabs away from an edge, in words that lead to the thing itself.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{outline_window, whole_nm, Shape, Source};
use pcbcraft_domain::panel::Side;

use super::hundredths;

const LISTED: usize = 4;

/// What closes one place, and by how many millimetres each of them does. The shape
/// of an edge is not too near by some distance.
#[derive(Debug, Default)]
pub(super) struct InTheWay(BTreeMap<String, Option<f64>>);

impl InTheWay {
    pub fn edge(why: impl Into<String>) -> Self {
        Self([(why.into(), None)].into())
    }

    pub fn add(&mut self, name: String, missing_mm: f64) {
        let own = self.0.entry(name).or_default();
        *own = Some(own.map_or(missing_mm, |known| known.max(missing_mm)));
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A thing that closes places at a side.
#[derive(Debug)]
struct Blocker {
    places: usize,
    /// At the place where it is the least.
    missing_mm: Option<f64>,
}

#[derive(Debug, Default)]
pub(super) struct Blockers(BTreeMap<Side, BTreeMap<String, Blocker>>);

impl Blockers {
    /// What is in the way at one more place.
    pub fn add(&mut self, side: Side, found: InTheWay) {
        let side = self.0.entry(side).or_default();
        for (name, missing_mm) in found.0 {
            let own = side.entry(name).or_insert(Blocker {
                places: 0,
                missing_mm,
            });
            own.places += 1;
            let both = own.missing_mm.zip(missing_mm);
            own.missing_mm = both.map(|(known, new)| known.min(new));
        }
    }

    /// `in the way: pad 3 of J1 (101.2, 104.5) 0.05 mm too near, U3 2 mm too near`,
    /// and first what closes most places. With more than one side it says at which.
    pub fn told(&self) -> String {
        let sides = self.0.iter().map(|(side, names)| {
            let mut names: Vec<(&String, &Blocker)> = names.iter().collect();
            names.sort_by_key(|(_, own)| std::cmp::Reverse(own.places));
            let first = names.iter().take(LISTED).map(|(name, own)| {
                let missing = own
                    .missing_mm
                    .map(|mm| format!(" {} mm too near", upward(mm)));
                format!("{name}{}", missing.unwrap_or_default())
            });
            let mut told = first.collect::<Vec<_>>().join(", ");
            if let Some(more @ 1..) = names.len().checked_sub(LISTED) {
                told += &format!(", and {more} more");
            }
            (side.as_str(), told)
        });
        let sides: Vec<(&str, String)> = sides.collect();
        match &sides[..] {
            [] => "nothing is in the way".into(),
            [(_, only)] => format!("in the way: {only}"),
            _ => {
                let sides = sides
                    .iter()
                    .map(|(side, own)| format!("at the {side}: {own}"));
                format!("in the way {}", sides.collect::<Vec<_>>().join("; "))
            }
        }
    }
}

/// To the next hundredth, so that moving something by it is enough.
fn upward(mm: f64) -> f64 {
    (whole_nm(mm) * 100.0 - 1e-6).ceil() / 100.0
}

/// Copper or a hole as a person finds it on the board. What is long has no place.
pub(super) fn name_of(shape: &Shape) -> String {
    let at = outline_window(&shape.occupied).center();
    let at = format!("({}, {})", hundredths(at.x), hundredths(at.y));
    let net = shape.net.as_deref().filter(|net| !net.is_empty());
    let of_net = |what: &str| net.map_or(what.into(), |net| format!("{what} of {net}"));
    let pad = shape.pad.as_deref().filter(|pad| !pad.is_empty());
    match (shape.source, shape.reference.as_deref(), pad) {
        (Source::Pad | Source::Hole, Some(part), Some(pad)) => {
            format!("pad {pad} of {part} {at}")
        }
        (Source::Pad | Source::Hole, Some(part), None) => format!("a hole of {part} {at}"),
        (Source::Via | Source::Hole, ..) => format!("{} {at}", of_net("a via")),
        (Source::Track, ..) => format!("{} on {}", of_net("a track"), shape.layer),
        // On every layer it ends at the same distance from the edge.
        (Source::Zone, ..) => of_net("the pour"),
        (_, Some(part), _) => format!("copper that {part} has on {}", shape.layer),
        _ => format!("{} on {}", of_net("drawn copper"), shape.layer),
    }
}
