//! Every pin that leaves the product, one by one: what stands between it and
//! the first chip behind it. `io-filtering` asks whether a connector has any
//! filter at all, and `esd-path` how good the way of a clamp is.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pcbcraft_domain::chart::labelled;
use pcbcraft_domain::geometry::BoardGeometry;
use pcbcraft_domain::names::{is_unconnected, natural, unknown};
use pcbcraft_domain::parts::schematic_ohms;
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::{is_connector, is_filter, is_tvs, is_zener, prefix_is};
use super::esd_path::HOLDS_A_PULSE_FARADS;
use super::model::{Model, Pad, Part};
use super::nets::{is_ground, is_power};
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
const IN_THE_WAY: &[&str] = &["R", "RN", "L", "F", "D", "JP", "SW", "S"];

/// A resistor below that is a jumper or measures a current. With a capacitor
/// behind it, it is no filter.
const FILTER_OHMS: f64 = 10.0;

/// What is enough to ground beside such a resistor. The 1.2 µC of a pulse of 8 kV
/// charge it to 12 V, and a chip takes the small rest by itself.
const HOLDS_WITH_A_RESISTOR_FARADS: f64 = 1e-7;
/// What a person charged to 8 kV brings, by IEC 61000-4-2.
const PULSE_COULOMBS: f64 = 1.2e-6;
/// Of that person. An empty pin goes up to the 8 kV and no further.
const PERSON_FARADS: f64 = 150e-12;

/// From here on the generic standards for immunity, IEC 61000-6-1 and 6-2, also
/// ask for bursts, and from the second length on for surges.
const BURST_CABLE_M: f64 = 3.0;
const SURGE_CABLE_M: f64 = 30.0;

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
        notes.extend(long_cable(name, port));
        if port.is_shielded {
            findings.extend(shield(model, part));
        }
        for pad in part.pins() {
            let is_bare = || settings.bare.contains(&part.pin(pad));
            if is_ground(&pad.net) || is_unconnected(&pad.net) || is_shield(model, part, pad) {
                continue;
            }
            if let (Some(open), false) = (first_chip(model, part, &pad.net), is_bare()) {
                findings.push(open.finding(part, pad));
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
        ..Line::passed(NAME, Vec::new())
    }
}

fn long_cable(name: &str, port: &Port) -> Option<String> {
    let metres = port.cable.filter(|metres| *metres > BURST_CABLE_M)?;
    let also = match metres > SURGE_CABLE_M {
        true => "bursts (IEC 61000-4-4) and surges (IEC 61000-4-5)",
        false => "bursts (IEC 61000-4-4)",
    };
    Some(format!(
        "{name} has a cable of {metres} m, so the generic standards for immunity ask for {also} too, which this check does not look at"
    ))
}

/// What a pin of a port reaches.
struct Open<'a> {
    last: &'a Part,
    /// It is no chip, but a part with several nets, and nobody knows to which of
    /// them the pulse goes on.
    is_unknown: bool,
    /// What stands between them without holding a pulse off.
    through: Vec<&'a Part>,
    /// To ground on the way, too little for a filter.
    farads: f64,
}

impl Open<'_> {
    fn finding(&self, port: &Part, pad: &Pad) -> Finding {
        let (pin, last) = (port.pin(pad), &self.last.reference);
        let own = |part: &&Part| match part.value.trim() {
            "" => part.reference.clone(),
            value => format!("{} ({value})", part.reference),
        };
        let through: Vec<String> = self.through.iter().map(own).collect();
        if self.is_unknown {
            let text = format!(
                "{pin}, {}, goes on in {}, and this check does not know to which net: look whether a clamp or a filter is there",
                pad.net,
                own(&self.last)
            );
            return self.about(TestStatus::Warning, text, port, pad);
        }
        let (status, before) = match through.is_empty() {
            true => (TestStatus::Failed, "nothing".to_string()),
            false => (
                TestStatus::Warning,
                format!("only {}", through.join(" and ")),
            ),
        };
        let why = match self.farads > 0.0 && !self.through.is_empty() {
            false => "no clamp and no filter".to_string(),
            true => format!(
                "a pulse of 8 kV brings the {} to ground there up to {}; a filter has {} or more, and a signal that cannot bear that needs a clamp",
                labelled(self.farads, "F"),
                labelled(PULSE_COULOMBS / (self.farads + PERSON_FARADS), "V"),
                labelled(HOLDS_WITH_A_RESISTOR_FARADS, "F"),
            ),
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
struct Way<'a> {
    net: String,
    through: Vec<&'a Part>,
    /// Of all capacitors to ground from the pin up to here.
    farads: f64,
    /// One of them has a value that nobody can read.
    is_unread: bool,
}

impl<'a> Way<'a> {
    fn begin(net: &str) -> Self {
        Self {
            net: net.to_string(),
            through: Vec::new(),
            farads: 0.0,
            is_unread: false,
        }
    }

    fn on(&self, part: &'a Part, net: &str) -> Self {
        Self {
            net: net.to_string(),
            through: self.through.iter().copied().chain([part]).collect(),
            ..*self
        }
    }

    /// Adds the capacitors among the parts on its net.
    fn meet(&mut self, model: &Model<'_>, parts: impl Iterator<Item = &'a Part>) {
        let to_ground = |part: &&Part| {
            prefix_is(&part.reference, &["C"]) && part.pads.iter().any(|pad| is_ground(&pad.net))
        };
        for farads in parts.filter(to_ground).map(|part| model.farads(part)) {
            self.farads += farads.unwrap_or_default();
            self.is_unread |= farads.is_none();
        }
    }

    /// The capacitors take the pulse up. With a resistor in the way a small one is
    /// enough, because the two are a filter, and so is a supply with a name.
    fn is_held(&self) -> bool {
        let has_resistor = self.through.iter().any(|part| {
            let ohms = schematic_ohms(&part.value);
            prefix_is(&part.reference, &["R", "RN"]) && ohms.is_none_or(|own| own >= FILTER_OHMS)
        });
        let least = match has_resistor {
            true if is_power(&self.net) || self.is_unread => return true,
            true => HOLDS_WITH_A_RESISTOR_FARADS,
            false => HOLDS_A_PULSE_FARADS,
        };
        self.farads + 1e-12 >= least
    }
}

/// The first chip that a pulse on `net` comes to without meeting a clamp, a
/// filter, or a large capacitor. Without one, the first part that cannot be
/// followed.
fn first_chip<'a>(model: &'a Model<'_>, port: &Part, net: &str) -> Option<Open<'a>> {
    let mut seen = BTreeSet::from([net.to_string()]);
    let mut next = VecDeque::from([Way::begin(net)]);
    let mut lost = None;
    while let Some(mut way) = next.pop_front() {
        let on_net: Vec<&Part> = {
            let fitted = model.parts.iter().filter(|part| model.is_fitted(part));
            let others = fitted.filter(|part| part.reference != port.reference);
            let is_there = |part: &&Part| part.pads.iter().any(|pad| pad.net == way.net);
            others.filter(is_there).collect()
        };
        way.meet(model, on_net.iter().copied());
        if on_net.iter().any(|part| is_clamp(part, &way.net)) || way.is_held() {
            continue;
        }
        let open = |last, is_unknown| Open {
            last,
            is_unknown,
            through: way.through.clone(),
            farads: way.farads,
        };
        if let Some(chip) = on_net.iter().find(|part| is_chip(part)) {
            return Some(open(chip, false));
        }
        // A ferrite protects what is behind it, and not what is beside it.
        for part in on_net.iter().copied().filter(|part| !is_filter(part)) {
            let Some(others) = other_sides(part, &way.net) else {
                lost.get_or_insert_with(|| open(part, true));
                continue;
            };
            for other in others {
                if seen.insert(other.to_string()) {
                    next.push_back(way.on(part, other));
                }
            }
        }
    }
    lost
}

/// A TVS, a Zener diode to ground, or the two diodes in one body that lead a pulse
/// into the ground and into a supply, such as a BAV99.
fn is_clamp(part: &Part, net: &str) -> bool {
    let nets: BTreeSet<&str> = part.pins().map(|pad| pad.net.as_str()).collect();
    let is_supply = |own: &&str| *own != net && is_power(own) && !is_ground(own);
    let has_ground = nets.iter().any(|own| is_ground(own));
    let is_pair =
        || prefix_is(&part.reference, &["D"]) && nets.len() == 3 && nets.iter().any(is_supply);
    is_tvs(part) || has_ground && (is_zener(part) || is_pair())
}

/// The nets behind a part that lets a pulse through, but the ground. `None` when
/// it has several, and nobody knows which one belongs to `net`.
fn other_sides<'a>(part: &'a Part, net: &str) -> Option<Vec<&'a str>> {
    if !prefix_is(&part.reference, IN_THE_WAY) {
        return Some(Vec::new());
    }
    let nets: BTreeSet<&str> = part.pins().map(|pad| pad.net.as_str()).collect();
    let others = nets.iter().copied().filter(|own| *own != net);
    let others: Vec<&str> = others.filter(|own| !is_ground(own)).collect();
    // The coils of a choke lie side by side, and two diodes to the ground hold
    // what is between them.
    let ends_here = prefix_is(&part.reference, &["L"])
        || prefix_is(&part.reference, &["D"]) && nets.iter().any(|own| is_ground(own));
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
    let leads_to_ground = |pad: &Pad| {
        let own = pad.net.as_str();
        let others = model
            .parts
            .iter()
            .filter(|other| other.reference != *reference);
        let mut behind = others.filter(|other| other.pads.iter().any(|pad| pad.net == own));
        is_ground(own) || behind.any(|other| other.pads.iter().any(|pad| is_ground(&pad.net)))
    };
    let is_open =
        |pad: &Pad| pad.net.is_empty() || is_unconnected(&pad.net) || !leads_to_ground(pad);
    let all_open = is_open(first) && pads.all(is_open);
    all_open.then(|| {
        let text = format!("the shield of {reference} leads nowhere, so its cable has none");
        about(TestStatus::Failed, text).pad(first.number.as_deref())
    })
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
            ["SW1.1, BTN, has only R1 before U1: no clamp and no filter"]
        );
        let found = check(&button(&[("C1", &["BTN_IN", "GND"])]), &design, json!({}));
        assert_eq!(found.status, TestStatus::Passed, "{found:?}");
        let with = |net, value| {
            let own = button(&[("C1", &[net, "GND"])]);
            let design =
                super::tests::design(&[("SW1", Port::default())], &[("R1", "1k"), ("C1", value)]);
            check(&own, &design, json!({}))
        };
        // It does its work on both sides of the resistor.
        for net in ["BTN", "BTN_IN"] {
            assert_eq!(with(net, "100nF").status, TestStatus::Passed);
            assert_eq!(
                with(net, "1nF").texts(),
                ["SW1.1, BTN, has only R1 before U1: a pulse of 8 kV brings the 1 nF to ground there up to 1.04 kV; a filter has 100 nF or more, and a signal that cannot bear that needs a clamp"]
            );
        }
        // A pull-up leads to a supply, and that is not a way to a chip.
        let pulled = board(&[
            ("SW1", &["BTN", "GND"]),
            ("R1", &["BTN", "+3V3"]),
            ("U1", &["+3V3", "GND"]),
        ]);
        let found = check(&pulled, &design, json!({}));
        assert_eq!(found.status, TestStatus::Passed, "{found:?}");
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
    fn a_ferrite_protects_only_what_is_behind_it() {
        let design = design(&[J1], &[]);
        let ferrite: (&str, &[&str]) = ("FB1", &["OUT", "BEHIND"]);
        let port: (&str, &[&str]) = ("J1", &["OUT", "GND"]);
        let on = |net| {
            let nets: &[&str] = &[net, "GND"];
            let found = check(&board(&[port, ferrite, ("U1", nets)]), &design, json!({}));
            found.status
        };
        assert_eq!(on("BEHIND"), TestStatus::Passed);
        assert_eq!(on("OUT"), TestStatus::Failed);
    }

    #[test]
    fn a_pulse_goes_through_one_resistor_of_a_row_and_through_a_switch() {
        let design = design(
            &[("SW1", Port::default())],
            &[("RN1", "4x1k"), ("R1", "0R")],
        );
        let row: (&str, &[&str]) = ("RN1", &["A", "BTN", "", "", "", "", "BTN_IN", "A_IN"]);
        let button: (&str, &[&str]) = ("SW1", &["BTN", "GND"]);
        let chip: (&str, &[&str]) = ("U1", &["A_IN", "BTN_IN", "GND"]);
        let found = check(&board(&[button, row, chip]), &design, json!({}));
        assert_eq!(
            found.texts(),
            ["SW1.1, BTN, has only RN1 before U1: no clamp and no filter"]
        );
        let held: (&str, &[&str]) = ("C1", &["BTN_IN", "GND"]);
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
        let design = design(&[("J1", shielded)], &[]);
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
        let bonded = with("SHIELD", &[("C1", &["SHIELD", "GND"])]);
        assert_eq!(bonded.status, TestStatus::Passed, "{bonded:?}");
    }

    #[test]
    fn without_ports_nothing_is_judged_and_a_note_says_so() {
        let own = board(&[("J1", &["SDA", "GND"]), ("U1", &["SDA", "GND"])]);
        let found = check(&own, &Design::default(), json!({}));
        assert_eq!(found.status, TestStatus::Passed);
        assert!(found.notes[0].contains("product.ports"), "{found:?}");
        assert!(found.notes[0].ends_with("these could be J1"), "{found:?}");
    }
}
