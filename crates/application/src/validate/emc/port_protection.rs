//! Every pin that leaves the product, one by one: what stands between it and
//! the first chip behind it. `io-filtering` asks whether a connector has any
//! filter at all, and `esd-path` how good the way of a clamp is.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pcbcraft_domain::chart::labelled;
use pcbcraft_domain::circuit::{read_written, Unit};
use pcbcraft_domain::geometry::BoardGeometry;
use pcbcraft_domain::names::{is_unconnected, natural, unknown};
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::{
    is_bead, is_choke, is_connector, is_filter, is_tvs, is_zener, link_of_connector, prefix_is,
};
use super::esd_path::HOLDS_A_PULSE_FARADS;
use super::model::{Model, Pad, Part};
use super::nets::is_ground;
use super::{finish, object_schema, string_list_schema};
use crate::ports::{Finding, TestStatus};
use crate::product::Port;
use crate::validate::validator::{some, Line};

pub(super) const NAME: &str = "port-protection";

/// What a pulse cannot break, or goes through: passive parts, contacts, coils,
/// and what only holds something. Every other part counts as a chip.
const NO_CHIP: &[&str] = &[
    "R", "RN", "RV", "C", "L", "FB", "F", "D", "LED", "T", "TR", "K", "Y", "X", "LS", "BT", "BZ",
    "M", "ANT", "AE", "J", "P", "CN", "SW", "S", "JP", "TP", "H", "MH", "FID",
];
/// What a pulse goes through to the next net.
const IN_THE_WAY: &[&str] = &["R", "RN", "L", "FB", "F", "D", "JP", "SW", "S"];

/// A resistor below that is a jumper or measures a current. With a capacitor
/// before it, it is no filter.
const FILTER_OHMS: f64 = 10.0;

/// What is enough to ground before such a resistor. The 1.2 µC of a pulse of 8 kV
/// charge it to 12 V, and the resistor limits what of that goes on into the chip.
/// Behind the resistor it stands beside the chip, and at 12 V the chip takes most
/// of the charge.
const HOLDS_WITH_A_RESISTOR_FARADS: f64 = 1e-7;
/// What a person charged to 8 kV brings, by IEC 61000-4-2.
const PULSE_COULOMBS: f64 = 1.2e-6;
/// Of that person. An empty pin goes up to the 8 kV and no further.
const PERSON_FARADS: f64 = 150e-12;

/// From here on the generic standards for immunity, IEC 61000-6-1 and 6-2, also
/// ask for bursts and for radio frequency on the cable. From the second length on
/// they ask for surges at a line of signals inside a building.
const BURST_CABLE_M: f64 = 3.0;
const SURGE_CABLE_M: f64 = 30.0;

/// What ties a shield to ground for radio frequency: 1 nF has 5 Ω at 30 MHz,
/// where the cable begins to be an antenna.
const BONDS_FARADS: f64 = 1e-9;
const BONDS_OHMS: f64 = 10.0;

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    /// Pins that need nothing, such as `J1.4`: the chip behind is made for it.
    pub(super) bare: Vec<String>,
}

pub(super) fn schema() -> Value {
    object_schema(json!({ "bare": string_list_schema() }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    let Some(ports) = &model.design.product.ports else {
        return nobody_said(model);
    };
    let mut notes = Vec::new();
    let mut findings = Vec::new();
    let mut names: Vec<&String> = ports.keys().collect();
    names.sort_by_key(|name| natural(name));
    for name in names {
        let mut parts = model.parts.iter();
        let Some(part) = parts.find(|part| part.reference == *name) else {
            continue;
        };
        let port = &ports[name];
        notes.extend(cable_note(model, part, port));
        if port.is_shielded {
            findings.extend(shield(model, part));
        }
        for pad in part.pins() {
            let is_bare = || settings.bare.contains(&part.pin(pad));
            if is_ground(&pad.net) || is_unconnected(&pad.net) || is_shield(model, part, pad) {
                continue;
            }
            if let (Some(open), false) = (first_chip(model, part, &pad.net), is_bare()) {
                findings.push(open.finding(model, part, pad));
            }
        }
    }
    if !findings.is_empty() {
        notes.push(
            "a pin whose chip is made for it goes into `bare` of this check, such as \"J1.4\""
                .into(),
        );
    }
    Line {
        notes,
        ..finish(NAME, findings)
    }
}

/// Pins that the settings name and the board does not have.
pub(super) fn unknown_pins(settings: &Settings, board: &BoardGeometry) -> Vec<String> {
    let pads = board.shapes.iter().filter_map(|shape| {
        let (part, pad) = (shape.reference.as_ref()?, shape.pad.as_ref()?);
        Some(format!("{part}.{pad}"))
    });
    let known: BTreeSet<String> = pads.collect();
    let known: Vec<&str> = known.iter().map(String::as_str).collect();
    let named = settings.bare.iter();
    named
        .filter(|name| !known.contains(&name.as_str()))
        .map(|name| format!("{NAME}: bare: {}", unknown("pin", name, &known)))
        .collect()
}

/// Without the ports nothing is judged: a header inside the product looks like
/// one that a cable goes into.
fn nobody_said(model: &Model<'_>) -> Line {
    let connectors = model.parts.iter().filter(|part| is_connector(part));
    let mut names: Vec<String> = connectors.map(|part| part.reference.clone()).collect();
    names.sort_by_key(|name| natural(name));
    let which = match names.is_empty() {
        true => String::new(),
        false => format!(". By their names these could be {}", some(&names, 8)),
    };
    Line {
        notes: vec![format!(
            "no pin was looked at, because product.ports in pcbcraft.yaml does not say what a cable or a hand reaches{which}"
        )],
        status: TestStatus::Skipped,
        assertions: 0,
        ..Line::passed(NAME, Vec::new())
    }
}

/// What the generic standards for immunity ask for at this cable, and this check
/// does not look at.
fn cable_note(model: &Model<'_>, part: &Part, port: &Port) -> Option<String> {
    let metres = port.cable?;
    let name = &part.reference;
    let is_supply = |pad: &Pad| model.is_power(&pad.net);
    // The supply of a USB port comes from no network of cables.
    let is_fed = part.pads.iter().any(is_supply) && link_of_connector(part).is_none();
    let surge = "surges (IEC 61000-4-5)";
    let mut also = match () {
        () if metres > SURGE_CABLE_M => format!(", and {surge}"),
        () if is_fed => {
            format!(", and at a supply from a DC network or a cable that goes outdoors {surge}")
        }
        () => format!(", and when the cable goes outdoors {surge}"),
    };
    if metres <= BURST_CABLE_M {
        if !is_fed {
            return None;
        }
        also = format!(" {surge} when it comes from a DC network or the cable goes outdoors");
        return Some(format!(
            "{name} carries a supply, and at such a port the generic standards for immunity ask for{also}, which this check does not look at"
        ));
    }
    Some(format!(
        "{name} has a cable of {metres} m, so the generic standards for immunity also ask for bursts (IEC 61000-4-4), radio frequency on the cable (IEC 61000-4-6){also}, which this check does not look at"
    ))
}

/// What a pin of a port reaches.
struct Open<'a> {
    last: &'a Part,
    /// It is no chip, but a part with several nets, and nobody knows to which of
    /// them the pulse goes on.
    is_unknown: bool,
    way: Way<'a>,
}

impl Open<'_> {
    fn finding(&self, model: &Model<'_>, port: &Part, pad: &Pad) -> Finding {
        let (pin, last) = (port.pin(pad), &self.last.reference);
        let own = |part: &&Part| match model.value(part).trim() {
            "" => part.reference.clone(),
            value => format!("{} ({value})", part.reference),
        };
        if self.is_unknown {
            let text = format!(
                "{pin}, {}, goes on in {}, and this check does not know to which net: look whether a clamp or a filter is there",
                pad.net,
                own(&self.last)
            );
            return self.about(TestStatus::Warning, text, port, pad);
        }
        let Way {
            through,
            unread,
            farads,
            ..
        } = &self.way;
        let names = |parts: &[&Part]| parts.iter().map(own).collect::<Vec<_>>().join(" and ");
        let before = match (through.is_empty(), unread.is_empty()) {
            (true, true) => "nothing".to_string(),
            (false, true) => format!("only {}", names(through)),
            _ => format!("only {}", names(&[&through[..], &unread[..]].concat())),
        };
        let status = match before == "nothing" {
            true => TestStatus::Failed,
            false => TestStatus::Warning,
        };
        let volts = || labelled(PULSE_COULOMBS / (farads + PERSON_FARADS), "V");
        let least = labelled(HOLDS_WITH_A_RESISTOR_FARADS, "F");
        let is_enough = farads + 1e-12 >= HOLDS_WITH_A_RESISTOR_FARADS;
        let why = if !unread.is_empty() {
            format!(
                "the value of {} cannot be read, and a filter has {least} or more",
                names(unread)
            )
        } else if *farads > 0.0 && is_enough && self.way.has_resistor {
            format!(
                "a pulse of 8 kV brings the {} there up to {}, and {last} with it; on the side of {pin} the resistor would hold that off",
                labelled(*farads, "F"),
                volts(),
            )
        } else if *farads > 0.0 && !through.is_empty() {
            format!(
                "a pulse of 8 kV brings the {} to ground there up to {}; a filter has {least} or more, and a signal that cannot bear that needs a clamp",
                labelled(*farads, "F"),
                volts(),
            )
        } else if through.iter().any(|part| is_bead(part) || is_choke(part)) {
            "no clamp, and a ferrite takes nothing off the charge of a pulse".to_string()
        } else {
            "no clamp and no filter".to_string()
        };
        let text = format!("{pin}, {}, has {before} before {last}: {why}", pad.net);
        self.about(status, text, port, pad)
    }

    fn about(&self, status: TestStatus, text: String, port: &Part, pad: &Pad) -> Finding {
        Finding::new(status, text)
            .part(&port.reference)
            .pad(pad.number.as_deref())
            .other_part(&self.last.reference)
            .net(&pad.net)
            .at(pad.at)
    }
}

/// A net that a pulse comes to, and what it met on its way.
#[derive(Clone, Default)]
struct Way<'a> {
    /// The nets from the pin to here.
    nets: Vec<&'a str>,
    /// What stands between them without holding a pulse off.
    through: Vec<&'a Part>,
    /// Of all capacitors to ground from the pin up to here.
    farads: f64,
    /// Those of them whose value nobody can read.
    unread: Vec<&'a Part>,
    has_resistor: bool,
    /// A capacitor stood before a resistor.
    is_filtered: bool,
}

/// What decides about a way that goes on from a net.
type State<'a> = (&'a str, u64, usize, bool, bool);

impl<'a> Way<'a> {
    fn begin(net: &'a str) -> Self {
        Self {
            nets: vec![net],
            ..Self::default()
        }
    }

    fn net(&self) -> &'a str {
        self.nets.last().copied().unwrap_or_default()
    }

    fn state(&self) -> State<'a> {
        let farads = self.farads.to_bits();
        let unread = self.unread.len();
        let (has_resistor, is_filtered) = (self.has_resistor, self.is_filtered);
        (self.net(), farads, unread, has_resistor, is_filtered)
    }

    /// `None` when it was there before.
    fn on(&self, model: &Model<'_>, part: &'a Part, net: &'a str) -> Option<Self> {
        if self.nets.contains(&net) {
            return None;
        }
        let mut own = self.clone();
        let ohms = read_written(model.value(part), Unit::Ohm).ok();
        let limits =
            prefix_is(&part.reference, &["R", "RN"]) && ohms.is_none_or(|own| own >= FILTER_OHMS);
        own.has_resistor |= limits;
        own.is_filtered |= limits && self.farads + 1e-12 >= HOLDS_WITH_A_RESISTOR_FARADS;
        own.nets.push(net);
        own.through.push(part);
        Some(own)
    }

    /// Adds the capacitors among the parts on its net.
    fn meet(&mut self, model: &Model<'_>, parts: impl Iterator<Item = &'a Part>) {
        let to_ground = |part: &&Part| {
            prefix_is(&part.reference, &["C"]) && part.pads.iter().any(|pad| is_ground(&pad.net))
        };
        for part in parts.filter(to_ground) {
            match model.farads(part) {
                Some(farads) => self.farads += farads,
                None => self.unread.push(part),
            }
        }
    }

    /// The capacitors take the pulse up. With a resistor behind it a small one is
    /// enough, because the two are a filter, and so are a resistor and a supply,
    /// which feeds more than this chip.
    fn is_held(&self, model: &Model<'_>) -> bool {
        let is_at_supply = self.has_resistor && model.is_power(self.net());
        let least = match is_at_supply {
            true => HOLDS_WITH_A_RESISTOR_FARADS,
            false => HOLDS_A_PULSE_FARADS,
        };
        self.is_filtered || self.farads + 1e-12 >= least
    }
}

/// The first chip that a pulse on `net` comes to without meeting a clamp, a
/// filter, or a large capacitor. Without one, the first part that cannot be
/// followed.
fn first_chip<'a>(model: &'a Model<'_>, port: &Part, net: &'a str) -> Option<Open<'a>> {
    // Of two ways to a net each counts, when they are not the same: one through a
    // jumper beside one through a filter.
    let mut seen: BTreeSet<State> = BTreeSet::new();
    let mut next = VecDeque::from([Way::begin(net)]);
    let mut lost = None;
    while let Some(mut way) = next.pop_front() {
        let net = way.net();
        let on_net: Vec<&Part> = {
            let others = model.parts.iter();
            let others = others.filter(|part| part.reference != port.reference);
            let is_there = |part: &&Part| part.pads.iter().any(|pad| pad.net == net);
            others.filter(is_there).collect()
        };
        way.meet(model, on_net.iter().copied());
        if on_net.iter().any(|part| is_clamp(model, part, net)) || way.is_held(model) {
            continue;
        }
        let open = |last, is_unknown| Open {
            last,
            is_unknown,
            way: way.clone(),
        };
        if let Some(chip) = on_net.iter().find(|part| is_chip(part)) {
            return Some(open(chip, false));
        }
        for part in on_net.iter().copied() {
            let Some(others) = other_sides(part, net) else {
                lost.get_or_insert_with(|| open(part, true));
                continue;
            };
            for other in others {
                let own = way.on(model, part, other);
                next.extend(own.filter(|own| seen.insert(own.state())));
            }
        }
    }
    lost
}

/// A TVS, a Zener diode to ground, or the two diodes in one body that lead a pulse
/// into the ground and into a supply, such as a BAV99.
fn is_clamp(model: &Model<'_>, part: &Part, net: &str) -> bool {
    let nets: BTreeSet<&str> = part.pins().map(|pad| pad.net.as_str()).collect();
    let is_supply = |own: &&str| *own != net && model.is_power(own) && !is_ground(own);
    let has_ground = nets.iter().any(|own| is_ground(own));
    let is_pair =
        || prefix_is(&part.reference, &["D"]) && nets.len() == 3 && nets.iter().any(is_supply);
    is_tvs(part) || has_ground && (is_zener(part) || is_pair())
}

/// The nets behind a part that lets a pulse through, but the ground. `None` when
/// it has several, and nobody knows which one belongs to `net`.
fn other_sides<'a>(part: &'a Part, net: &str) -> Option<Vec<&'a str>> {
    let nets: BTreeSet<&str> = part.pins().map(|pad| pad.net.as_str()).collect();
    let others = nets.iter().copied().filter(|own| *own != net);
    let others: Vec<&str> = others.filter(|own| !is_ground(own)).collect();
    if is_choke(part) || prefix_is(&part.reference, &["L"]) {
        // Its coils lie side by side. The other line of the pair comes along, and
        // does no harm: what is on it holds the same pulse.
        return Some(others);
    }
    // A filter with a pin to ground, in one body.
    let has_ground = nets.iter().any(|own| is_ground(own));
    if is_filter(part) && has_ground || !is_filter(part) && !prefix_is(&part.reference, IN_THE_WAY)
    {
        return Some(Vec::new());
    }
    // Two diodes to the ground hold what is between them.
    let ends_here = prefix_is(&part.reference, &["D"]) && has_ground;
    match (nets.len(), ends_here) {
        (0..=2, _) => Some(others),
        (_, true) => Some(Vec::new()),
        _ if others.is_empty() => Some(others),
        _ => opposite(part, net),
    }
}

/// The nets on the other side of a row of resistors in one body, whose last pin
/// is beside the first.
fn opposite<'a>(part: &'a Part, net: &str) -> Option<Vec<&'a str>> {
    let number = |pad: &Pad| pad.number.as_deref()?.parse::<usize>().ok();
    let pins = part.pads.iter();
    let pins = pins.filter_map(|pad| Some((number(pad)?, pad.net.as_str())));
    let pins: BTreeMap<usize, &str> = pins.collect();
    let count = pins.len();
    let is_row = prefix_is(&part.reference, &["R", "RN"])
        && [4, 8, 16].contains(&count)
        && pins.keys().copied().eq(1..=count)
        && !part.footprint.to_uppercase().contains("SIP");
    let own = pins.iter().filter(|(_, own)| **own == net);
    let others = own.map(|(pin, _)| pins[&(count + 1 - pin)]);
    let others = others.filter(|own| !own.is_empty() && !is_ground(own));
    is_row.then(|| others.collect())
}

fn is_chip(part: &Part) -> bool {
    !is_connector(part) && !prefix_is(&part.reference, NO_CHIP)
}

fn shield(model: &Model<'_>, part: &Part) -> Option<Finding> {
    let mut pads = part.pads.iter().filter(|pad| is_shield(model, part, pad));
    let reference = &part.reference;
    let about = |status, text| Finding::new(status, text).part(reference).at(part.center);
    let Some(first) = pads.next() else {
        let text = format!("{reference} gets a shielded cable, and none of its pads is a shield");
        return Some(about(TestStatus::Warning, text));
    };
    let mut weak: BTreeSet<&str> = BTreeSet::new();
    for pad in [first].into_iter().chain(pads) {
        if is_ground(&pad.net) {
            return None;
        }
        if pad.net.is_empty() || is_unconnected(&pad.net) {
            continue;
        }
        let is_between = |other: &&Part| {
            let on = |wanted: &dyn Fn(&str) -> bool| other.pads.iter().any(|own| wanted(&own.net));
            other.reference != *reference && on(&|own| own == pad.net) && on(&is_ground)
        };
        for other in model.parts.iter().filter(is_between) {
            if is_bond(model, other) {
                return None;
            }
            weak.insert(&other.reference);
        }
    }
    let number = first.number.as_deref();
    if weak.is_empty() {
        let text = format!("the shield of {reference} leads nowhere, so its cable has none");
        return Some(about(TestStatus::Failed, text).pad(number));
    }
    let named = |part: &&Part| weak.contains(part.reference.as_str());
    let weak: Vec<String> = model
        .parts
        .iter()
        .filter(named)
        .map(|part| match model.value(part).trim() {
            "" => format!("{} (no value)", part.reference),
            value => format!("{} ({value})", part.reference),
        })
        .collect();
    let text = format!(
        "the shield of {reference} reaches ground only through {}: for radio frequency it needs ground itself, or {} or more",
        weak.join(" and "),
        labelled(BONDS_FARADS, "F"),
    );
    Some(about(TestStatus::Warning, text).pad(number))
}

/// Whether a part between a shield and ground ties the two together for radio
/// frequency. A clamp and a ferrite do not, nor does 1 MΩ against a static charge.
fn is_bond(model: &Model<'_>, part: &Part) -> bool {
    if prefix_is(&part.reference, &["C"]) {
        let farads = model.farads(part);
        return farads.is_some_and(|own| own + 1e-15 >= BONDS_FARADS);
    }
    if prefix_is(&part.reference, &["R", "RN", "L", "FB"]) {
        let ohms = read_written(model.value(part), Unit::Ohm);
        return ohms.is_ok_and(|own| own <= BONDS_OHMS);
    }
    !prefix_is(&part.reference, &["D", "RV"]) && !is_filter(part)
}

fn is_shield(model: &Model<'_>, part: &Part, pad: &Pad) -> bool {
    let number = pad.number.as_deref().unwrap_or_default().to_uppercase();
    let name = model.pin_name(part, pad).unwrap_or_default().to_uppercase();
    ["SH", "S", "SHIELD"].contains(&number.trim_end_matches(|own: char| own.is_ascii_digit()))
        || name.contains("SHIELD")
        || name.contains("SHLD")
        || name.contains("SHELL")
}

#[cfg(test)]
mod tests {
    use super::super::model::Design;
    use super::super::test_support::*;
    use super::*;
    use crate::product::Product;
    use pcbcraft_domain::geometry::Point;

    /// Parts with their nets, each pad a millimetre beside the last one.
    fn board(parts: &[(&str, &[&str])]) -> BoardGeometry {
        let mut board = quiet();
        for (row, (reference, nets)) in parts.iter().enumerate() {
            for (index, net) in nets.iter().enumerate() {
                let at = Point::new(10.0 + index as f64, 10.0 + 3.0 * row as f64);
                let number = (index + 1).to_string();
                let own = numbered_pad(reference, &number, net, at, &["F.Cu"]);
                board.shapes.extend(own);
            }
        }
        board
    }

    fn design(ports: &[(&str, Port)], values: &[(&str, &str)]) -> Design {
        let own = |(name, port): &(&str, Port)| (name.to_string(), port.clone());
        let text = |(name, value): &(&str, &str)| (name.to_string(), value.to_string());
        Design {
            values: values.iter().map(text).collect(),
            product: Product {
                ports: Some(ports.iter().map(own).collect()),
                ..Product::default()
            },
            ..Design::default()
        }
    }

    fn check(board: &BoardGeometry, design: &Design, settings: Value) -> Line {
        let lines = run_with_design(board, design, &spec_with(NAME, settings));
        line(&lines, NAME).clone()
    }

    const J1: (&str, Port) = (
        "J1",
        Port {
            cable: None,
            is_shielded: false,
        },
    );

    #[test]
    fn a_bare_pin_beside_a_protected_one_is_found() {
        let mut own = board(&[
            ("J1", &["SDA", "SCL", "GND"]),
            ("U1", &["SDA", "SCL", "GND"]),
            ("D1", &["SDA", "GND"]),
        ]);
        let clamp = pcbcraft_domain::geometry::FootprintName::named("D1", "Diode:D_TVS");
        own.footprints.push(clamp);
        let design = design(&[J1], &[]);
        let found = check(&own, &design, json!({}));
        assert_eq!(found.status, TestStatus::Failed);
        assert_eq!(
            found.texts(),
            ["J1.2, SCL, has nothing before U1: no clamp and no filter"]
        );
        let found = check(&own, &design, json!({ "bare": ["J1.2"] }));
        assert_eq!(found.status, TestStatus::Passed, "{found:?}");
        let wrong = Settings {
            bare: vec!["J1.9".into()],
        };
        let wrong = unknown_pins(&wrong, &own);
        assert!(wrong[0].starts_with("port-protection: bare: no pin 'J1.9'"));
    }

    #[test]
    fn a_resistor_alone_warns_and_with_a_capacitor_it_is_a_filter() {
        let button = |more: &[(&str, &[&str])]| {
            let all = [
                ("SW1", &["BTN", "GND"] as &[&str]),
                ("R1", &["BTN", "BTN_IN"]),
                ("U1", &["BTN_IN", "GND"]),
            ];
            board(&[&all[..], more].concat())
        };
        let design = design(&[("SW1", Port::default())], &[("R1", "1k")]);
        let found = check(&button(&[]), &design, json!({}));
        assert_eq!(found.status, TestStatus::Warning, "{found:?}");
        assert_eq!(
            found.texts(),
            ["SW1.1, BTN, has only R1 (1k) before U1: no clamp and no filter"]
        );
        // Nobody knows what C1 is.
        let found = check(&button(&[("C1", &["BTN", "GND"])]), &design, json!({}));
        assert_eq!(
            found.texts(),
            ["SW1.1, BTN, has only R1 (1k) and C1 before U1: the value of C1 cannot be read, and a filter has 100 nF or more"]
        );
        let with = |net, value| {
            let own = button(&[("C1", &[net, "GND"])]);
            let design =
                super::tests::design(&[("SW1", Port::default())], &[("R1", "1k"), ("C1", value)]);
            check(&own, &design, json!({}))
        };
        assert_eq!(with("BTN", "100nF").status, TestStatus::Passed);
        // Beside the chip it takes the chip along to 12 V, when it is not large.
        assert_eq!(
            with("BTN_IN", "100nF").texts(),
            ["SW1.1, BTN, has only R1 (1k) before U1: a pulse of 8 kV brings the 100 nF there up to 12 V, and U1 with it; on the side of SW1.1 the resistor would hold that off"]
        );
        assert_eq!(with("BTN_IN", "1uF").status, TestStatus::Passed);
        for net in ["BTN", "BTN_IN"] {
            assert_eq!(
                with(net, "1nF").texts(),
                ["SW1.1, BTN, has only R1 (1k) before U1: a pulse of 8 kV brings the 1 nF to ground there up to 1.04 kV; a filter has 100 nF or more, and a signal that cannot bear that needs a clamp"]
            );
        }
        // A pull-up leads to a supply, whose capacitors take the pulse up.
        let pulled = |farads: &str| {
            let own = board(&[
                ("SW1", &["BTN", "GND"]),
                ("R1", &["BTN", "+3V3"]),
                ("C1", &["+3V3", "GND"]),
                ("U1", &["+3V3", "GND"]),
            ]);
            let values = [("R1", "1k"), ("C1", farads)];
            let design = super::tests::design(&[("SW1", Port::default())], &values);
            check(&own, &design, json!({})).status
        };
        assert_eq!(pulled("100nF"), TestStatus::Passed);
        assert_eq!(pulled("10nF"), TestStatus::Warning);
    }

    #[test]
    fn a_jumper_beside_a_resistor_counts_whatever_the_two_are_called() {
        for (one, other) in [("1k", "0R"), ("0R", "1k")] {
            let own = board(&[
                ("J1", &["IN", "GND"]),
                ("C1", &["IN", "GND"]),
                ("R1", &["IN", "BEHIND"]),
                ("R2", &["IN", "BEHIND"]),
                ("U1", &["BEHIND", "GND"]),
            ]);
            let values = [("C1", "100nF"), ("R1", one), ("R2", other)];
            let found = check(&own, &design(&[J1], &values), json!({}));
            assert_eq!(found.status, TestStatus::Warning, "{one} {other}");
        }
    }

    #[test]
    fn a_clamp_that_is_not_fitted_holds_nothing() {
        let own = board(&[
            ("J1", &["IN", "GND"]),
            ("D1", &["IN", "GND"]),
            ("U1", &["IN", "GND"]),
        ]);
        let mut design = design(&[J1], &[("D1", "SMAJ24A")]);
        let status = |design: &Design| check(&own, design, json!({})).status;
        assert_eq!(status(&design), TestStatus::Passed);
        design.unfitted.insert("D1".into());
        assert_eq!(status(&design), TestStatus::Failed);
        // Who solders the connector by hand has a port all the same.
        design.unfitted.insert("J1".into());
        assert_eq!(status(&design), TestStatus::Failed);
    }

    #[test]
    fn a_zener_diode_or_a_pair_of_diodes_is_a_clamp() {
        let design = design(&[J1], &[]);
        let with = |nets: &[&str], value: &str| {
            let port: (&str, &[&str]) = ("J1", &["IN", "GND"]);
            let mut own = board(&[port, ("D1", nets), ("U1", &["IN", "GND"])]);
            let mut named =
                pcbcraft_domain::geometry::FootprintName::named("D1", "Diode:D_SOD-123");
            named.value = value.into();
            own.footprints.push(named);
            check(&own, &design, json!({})).status
        };
        assert_eq!(with(&["IN", "GND"], "BZT52C5V6"), TestStatus::Passed);
        assert_eq!(with(&["IN", "GND"], "1N4148"), TestStatus::Failed);
        assert_eq!(with(&["GND", "+3V3", "IN"], "BAV99"), TestStatus::Passed);
        // An addressed LED is a chip of its own and holds nothing.
        let led = ["+5V", "OUT", "GND", "IN"];
        assert_eq!(with(&led, "WS2812B"), TestStatus::Failed);
        assert_eq!(with(&["IN", "OUT"], "BZT52C5V6"), TestStatus::Failed);
    }

    #[test]
    fn a_chip_far_behind_the_pin_is_found_too() {
        let own = board(&[
            ("J1", &["A", "GND"]),
            ("R1", &["A", "B"]),
            ("R2", &["B", "C"]),
            ("R3", &["C", "D"]),
            ("R4", &["D", "E"]),
            ("R5", &["E", "F"]),
            ("U1", &["F", "GND"]),
        ]);
        let found = check(&own, &design(&[J1], &[]), json!({}));
        assert_eq!(
            found.texts(),
            ["J1.1, A, has only R1 and R2 and R3 and R4 and R5 before U1: no clamp and no filter"]
        );
    }

    #[test]
    fn a_ferrite_alone_is_no_protection() {
        let design = design(&[J1], &[("FB1", "600R"), ("C1", "10uF")]);
        let ferrite: (&str, &[&str]) = ("FB1", &["OUT", "BEHIND"]);
        let port: (&str, &[&str]) = ("J1", &["OUT", "GND"]);
        let on = |net| {
            let nets: &[&str] = &[net, "GND"];
            check(&board(&[port, ferrite, ("U1", nets)]), &design, json!({}))
        };
        assert_eq!(
            on("BEHIND").texts(),
            ["J1.1, OUT, has only FB1 (600R) before U1: no clamp, and a ferrite takes nothing off the charge of a pulse"]
        );
        assert_eq!(on("OUT").status, TestStatus::Failed);
        // A supply with its capacitor behind it.
        let own = board(&[
            port,
            ferrite,
            ("C1", &["BEHIND", "GND"]),
            ("U1", &["BEHIND", "GND"]),
        ]);
        assert_eq!(check(&own, &design, json!({})).status, TestStatus::Passed);
    }

    #[test]
    fn a_choke_lets_a_pulse_through_to_what_is_behind_it() {
        let own = |more: &[(&str, &[&str])]| {
            let all: [(&str, &[&str]); 3] = [
                ("J1", &["D+", "D-", "GND"]),
                ("L1", &["D+", "D-", "C-", "C+"]),
                ("U1", &["C+", "C-", "GND"]),
            ];
            let mut own = board(&[&all[..], more].concat());
            for (reference, name) in [("L1", "L_CommonModeChoke"), ("D1", "D_TVS")] {
                let name = pcbcraft_domain::geometry::FootprintName::named(reference, name);
                own.footprints.push(name);
            }
            check(&own, &design(&[J1], &[]), json!({}))
        };
        let open = own(&[]);
        assert_eq!(open.details.len(), 2, "{open:?}");
        assert!(open.texts()[0].contains("a ferrite takes nothing off"));
        let held = own(&[("D1", &["C+", "C-", "GND"])]);
        assert_eq!(held.status, TestStatus::Passed, "{held:?}");
    }

    #[test]
    fn a_pulse_goes_through_one_resistor_of_a_row_and_through_a_switch() {
        let design = design(
            &[("SW1", Port::default())],
            &[("RN1", "4x1k"), ("R1", "0R"), ("C1", "100nF")],
        );
        let row: (&str, &[&str]) = ("RN1", &["A", "BTN", "", "", "", "", "BTN_IN", "A_IN"]);
        let button: (&str, &[&str]) = ("SW1", &["BTN", "GND"]);
        let chip: (&str, &[&str]) = ("U1", &["A_IN", "BTN_IN", "GND"]);
        let found = check(&board(&[button, row, chip]), &design, json!({}));
        assert_eq!(
            found.texts(),
            ["SW1.1, BTN, has only RN1 (4x1k) before U1: no clamp and no filter"]
        );
        let held: (&str, &[&str]) = ("C1", &["BTN", "GND"]);
        let found = check(&board(&[button, row, chip, held]), &design, json!({}));
        assert_eq!(found.status, TestStatus::Passed, "{found:?}");

        let slide: (&str, &[&str]) = ("SW2", &["BTN", "A_IN", "BTN_IN"]);
        let found = check(&board(&[button, slide, chip]), &design, json!({}));
        assert_eq!(found.status, TestStatus::Warning, "{found:?}");
        assert!(
            found.texts()[0]
                .starts_with("SW1.1, BTN, goes on in SW2, and this check does not know"),
            "{found:?}"
        );

        // A jumper is no part of a filter.
        let jumper: (&str, &[&str]) = ("R1", &["BTN", "BTN_IN"]);
        let mut own = board(&[button, jumper, chip, held]);
        let mut named = pcbcraft_domain::geometry::FootprintName::named("R1", "Resistor:R_0402");
        named.value = "0R".into();
        own.footprints.push(named);
        let found = check(&own, &design, json!({}));
        assert_eq!(found.status, TestStatus::Warning, "{found:?}");
    }

    #[test]
    fn a_supply_needs_a_capacitor_that_takes_the_pulse_up() {
        let own = board(&[
            ("J1", &["+24V", "GND"]),
            ("C1", &["+24V", "GND"]),
            ("U1", &["+24V", "GND"]),
        ]);
        for (value, status) in [("100nF", TestStatus::Failed), ("10uF", TestStatus::Passed)] {
            let found = check(&own, &design(&[J1], &[("C1", value)]), json!({}));
            assert_eq!(found.status, status, "{value}: {found:?}");
        }
    }

    #[test]
    fn a_shield_has_to_lead_to_ground() {
        let shielded = Port {
            cable: Some(5.0),
            is_shielded: true,
        };
        let values = [("C1", "4.7nF"), ("C2", "100pF"), ("R1", "1M"), ("R2", "0R")];
        let design = design(&[("J1", shielded)], &values);
        let with = |shield: &str, more: &[(&str, &[&str])]| {
            let mut own = board(&[&[("J1", &["SIG", "GND"] as &[&str])], more].concat());
            let at = Point::new(30.0, 30.0);
            let pads = numbered_pad("J1", "SH", shield, at, &["F.Cu"]);
            own.shapes.extend(pads);
            check(&own, &design, json!({}))
        };
        let found = with("SHIELD", &[]);
        assert_eq!(
            found.texts(),
            ["the shield of J1 leads nowhere, so its cable has none"]
        );
        assert!(
            found.notes[0].contains("J1 has a cable of 5 m"),
            "{found:?}"
        );
        assert_eq!(with("GND", &[]).status, TestStatus::Passed);
        let through = |parts: &[&str]| {
            let nets: &[&str] = &["SHIELD", "GND"];
            let parts: Vec<(&str, &[&str])> = parts.iter().map(|own| (*own, nets)).collect();
            with("SHIELD", &parts)
        };
        for parts in [&["C1"] as &[&str], &["R1", "C1"], &["R2"]] {
            assert_eq!(through(parts).status, TestStatus::Passed, "{parts:?}");
        }
        assert_eq!(
            through(&["R1", "C2"]).texts(),
            ["the shield of J1 reaches ground only through C2 (100pF) and R1 (1M): for radio frequency it needs ground itself, or 1 nF or more"]
        );
    }

    #[test]
    fn a_note_says_what_the_standards_ask_for_at_a_cable() {
        let note = |net: &str, metres: f64| {
            let own = board(&[("J1", &[net, "GND"])]);
            let port = Port {
                cable: Some(metres),
                ..Port::default()
            };
            let found = check(&own, &design(&[("J1", port)], &[]), json!({}));
            found.notes.join("; ")
        };
        assert_eq!(note("SIG", 2.0), "");
        assert!(
            note("SIG", 5.0).contains("(IEC 61000-4-6), and when the cable goes outdoors surges")
        );
        assert!(note("SIG", 40.0).contains("(IEC 61000-4-6), and surges (IEC 61000-4-5), which"));
        assert!(note("+24V", 2.0).starts_with("J1 carries a supply"));
        assert!(note("+24V", 5.0).contains("at a supply from a DC network"));
    }

    #[test]
    fn without_ports_nothing_is_judged_and_a_note_says_so() {
        let own = board(&[("J1", &["SDA", "GND"]), ("U1", &["SDA", "GND"])]);
        let found = check(&own, &Design::default(), json!({}));
        assert_eq!(found.status, TestStatus::Skipped);
        assert!(found.notes[0].contains("product.ports"), "{found:?}");
        assert!(found.notes[0].ends_with("these could be J1"), "{found:?}");
    }
}
