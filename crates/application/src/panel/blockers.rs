//! What keeps tabs away from an edge, in words that lead to the thing itself.

use std::collections::{BTreeMap, BTreeSet};

use pcbcraft_domain::geometry::{outline_window, Shape, Source};
use pcbcraft_domain::panel::Side;

use super::hundredths;

const LISTED: usize = 4;

/// How many places each thing closes at a side.
#[derive(Debug, Default)]
pub(super) struct Blockers(BTreeMap<Side, BTreeMap<String, usize>>);

impl Blockers {
    /// What is in the way at one more place.
    pub fn add(&mut self, side: Side, names: BTreeSet<String>) {
        let own = self.0.entry(side).or_default();
        for name in names {
            *own.entry(name).or_default() += 1;
        }
    }

    /// `in the way: pad 3 of J1 (101.2, 104.5), U3`, and first what closes most
    /// places. With more than one side it says at which.
    pub fn told(&self) -> String {
        let sides = self.0.iter().map(|(side, names)| {
            let mut names: Vec<(&String, &usize)> = names.iter().collect();
            names.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
            let first = names.iter().take(LISTED).map(|(name, _)| name.as_str());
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
