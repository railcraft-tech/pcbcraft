//! What leads a pulse on a net away: a clamp, or diodes to the ground and to a
//! net that takes the pulse up.

use std::collections::BTreeSet;

use pcbcraft_domain::electrical::Pole;
use pcbcraft_domain::names::is_unconnected;

use super::classify::{is_tvs, is_zener, prefix_is};
use super::model::{Model, Pad, Part};
use super::nets::is_ground;

/// A pulse of 8 kV by IEC 61000-4-2 brings 1.2 µC (150 pF at 8 kV). This much to
/// ground takes it up with 1.2 V, before a clamp or behind it.
pub(super) const HOLDS_A_PULSE_FARADS: f64 = 1e-6;

/// Parts that hold a pulse together.
#[derive(Clone)]
pub(super) struct Clamp<'a> {
    pub parts: Vec<&'a Part>,
    /// The net that two diodes lead a pulse into. `None` for a part that clamps by
    /// itself.
    pub into: Option<&'a str>,
    /// Those of them whose pins do not say which way they point.
    pub unsure: Vec<&'a Part>,
}

impl Clamp<'_> {
    pub fn name(&self) -> String {
        let names = self.parts.iter().map(|part| part.reference.as_str());
        names.collect::<Vec<_>>().join(" and ")
    }

    /// Two diodes are as good as the net that they lead into.
    pub fn holds(&self, model: &Model<'_>) -> bool {
        self.into.is_none_or(|net| {
            model.on_net(net).any(clamps_alone)
                || model.farads_to_ground(net) + 1e-12 >= HOLDS_A_PULSE_FARADS
        })
    }
}

/// A TVS, or a Zener diode to ground.
fn clamps_alone(part: &Part) -> bool {
    is_tvs(part) || is_zener(part) && part.pins().any(|pad| is_ground(&pad.net))
}

/// Every clamp among the parts on `net`, whether it holds or not.
pub(super) fn clamps_on<'a>(model: &Model<'_>, parts: &[&'a Part], net: &str) -> Vec<Clamp<'a>> {
    let alone = parts.iter().copied().filter(|part| clamps_alone(part));
    let mut clamps: Vec<Clamp> = alone
        .map(|part| Clamp {
            parts: vec![part],
            into: None,
            unsure: Vec::new(),
        })
        .collect();
    let diodes = parts.iter().copied();
    let ends: Vec<End> = diodes.flat_map(|part| ends(model, part, net)).collect();
    let (below, above): (Vec<&End>, Vec<&End>) = ends.iter().partition(|end| is_ground(end.net));
    // A negative pulse comes out of the ground, and a positive one goes into the
    // other net.
    for low in below.iter().filter(|end| end.pole != Some(Pole::Minus)) {
        for high in above.iter().filter(|end| end.pole != Some(Pole::Plus)) {
            clamps.push(pair(low, high));
        }
    }
    clamps
}

/// An end of a diode that is not on the net where the pulse comes in.
struct End<'a> {
    part: &'a Part,
    net: &'a str,
    pole: Option<Pole>,
}

fn pair<'a>(low: &End<'a>, high: &End<'a>) -> Clamp<'a> {
    let parts_of = |wanted: &dyn Fn(&End) -> bool| {
        let ends = [low, high].into_iter().filter(|end| wanted(end));
        let mut parts: Vec<&Part> = ends.map(|end| end.part).collect();
        parts.dedup_by_key(|part| &part.reference);
        parts
    };
    Clamp {
        parts: parts_of(&|_| true),
        into: Some(high.net),
        unsure: parts_of(&|end| end.pole.is_none()),
    }
}

/// The other ends of a diode on `net`, or of two in one body such as a BAV99.
fn ends<'a>(model: &Model<'_>, part: &'a Part, net: &str) -> Vec<End<'a>> {
    let nets = part.pins().map(|pad| pad.net.as_str());
    let nets: BTreeSet<&str> = nets.filter(|own| !is_unconnected(own)).collect();
    if !prefix_is(&part.reference, &["D"]) || ![2, 3].contains(&nets.len()) {
        return Vec::new();
    }
    let on = |net: &str| {
        let pads = part.pins().filter(|pad| pad.net == net);
        pads.filter_map(|pad| pole(model, part, pad)).next()
    };
    // What the middle pin of two diodes is called says nothing about the outer ones.
    let from_here = on(net).filter(|_| nets.len() == 2).map(Pole::other);
    let others = nets.iter().filter(|own| **own != net);
    let end = |other: &&'a str| End {
        part,
        net: other,
        pole: on(other).or(from_here),
    };
    others.map(end).collect()
}

fn pole(model: &Model<'_>, part: &Part, pad: &Pad) -> Option<Pole> {
    let named = model.pin_name(part, pad).and_then(Pole::of_name);
    named.or_else(|| Pole::of_pad(&part.footprint, pad.number.as_deref()?))
}
