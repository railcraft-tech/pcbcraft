//! What is told about a joint. The lines have the name of the other board in front.

use std::collections::BTreeSet;

use anyhow::Result;
use pcbcraft_domain::footprint::Placed;
use pcbcraft_domain::geometry::{distance, BarePlate, Point};
use pcbcraft_domain::names::is_made_up;
use pcbcraft_domain::net::roles::leaf;
use pcbcraft_domain::stack::{has_net, Contact, Numbering, Reason, Verdict, IN_PLACE_MM};

use super::super::attributes::is_mounting_hole;
use super::super::validator::{some, Line};
use super::joint::{Board, Joint, Pin, Stacked};
use super::{clearance, ground, Side};
use crate::ports::{Finding, SolidSource, TestStatus};

/// Findings printed for each line, and pins or parts named in one of them.
pub(super) const CAP: usize = 20;
pub(super) const NAMED: usize = 8;
/// Two connectors that are farther beside each other than this go together, but
/// they bend. Rounding when a board is moved is a tenth of it.
const BENDS_MM: f64 = 0.1;

pub(super) fn of(
    own: &Board,
    ignore: &[String],
    joint: &Joint,
    solids: &dyn SolidSource,
) -> Result<Vec<Line>> {
    let mut lines = vec![pins(joint)];
    if let Some(stacked) = &joint.stacked {
        lines.push(position(own, joint, stacked));
    }
    lines.push(ground::line(own, joint));
    lines.extend(clearance::line(own, ignore, joint, solids)?);
    for line in &mut lines {
        line.name = format!("{} {}", joint.name, line.name);
    }
    Ok(lines)
}

/// Whether the nets of the pins that meet belong together.
fn pins(joint: &Joint) -> Line {
    let nets = joint.nets();
    let verdicts = nets.judged();
    let meet = match joint.pins.len() {
        1 => "1 pin meets".into(),
        count => format!("{count} pins meet"),
    };
    let mut notes = vec![format!("{meet} one of {}", joint.name)];
    let mut findings = Vec::new();
    for (index, stacked) in joint.stacked.iter().flat_map(|stacked| {
        let mates = 0..stacked.mates.len();
        mates.map(move |index| (index, stacked))
    }) {
        findings.extend(wrong_side(joint, stacked, index));
        match numbering(joint, stacked, index, &verdicts) {
            Some((Some(status), text)) => {
                let part = &stacked.mates[index].own.reference;
                findings.push(Finding::new(status, text).part(part));
            }
            Some((None, text)) => notes.push(text),
            None => {}
        }
    }
    // A supply is on many pins, and it is one mistake.
    let mut told: BTreeSet<(&str, &str)> = BTreeSet::new();
    for (index, verdict) in verdicts.iter().enumerate() {
        let (status, reason) = match verdict {
            Verdict::Wrong(reason) => (TestStatus::Failed, reason),
            Verdict::Doubtful(reason) => (TestStatus::Warning, reason),
            _ => continue,
        };
        if told.insert(nets.pairs[index]) {
            findings.push(net_finding(joint, index, status, reason));
        }
    }
    notes.extend(open_pins(joint, &verdicts));
    notes.extend(not_judged(joint, &verdicts));
    Line {
        notes,
        ..Line::from_findings("pins", findings, CAP)
    }
}

/// Pins that a person should look at when something does not work. That a signal is
/// on a pin of a module that can do many things is so of most, and nobody is told.
fn not_judged(joint: &Joint, verdicts: &[Verdict]) -> Vec<String> {
    let mut straps = Vec::new();
    let mut nameless = Vec::new();
    for (pin, verdict) in joint.pins.iter().zip(verdicts) {
        let text = || format!("{} on {}", own_pin(pin), pin.other.net);
        match verdict {
            Verdict::Strap | Verdict::Unknown if is_nameless(pin) => nameless.push(text()),
            Verdict::Strap => straps.push(text()),
            _ => {}
        }
    }
    let told = [
        (straps, "a supply or a ground on a pin for a signal"),
        (nameless, "not judged, because a net has no name"),
    ];
    let told = told.into_iter().filter(|(pins, _)| !pins.is_empty());
    told.map(|(pins, what)| format!("{what}: {}", some(&pins, NAMED)))
        .collect()
}

/// Whether KiCad made up one of the names, because nobody gave the net one.
pub(super) fn is_nameless(pin: &Pin) -> bool {
    is_made_up(&pin.own.net) || is_made_up(&pin.other.net)
}

/// An SMD connector on the side that is said to be outside.
fn wrong_side(joint: &Joint, stacked: &Stacked, index: usize) -> Option<Finding> {
    let [own, other] = joint.spec.faces?;
    let mate = &stacked.mates[index];
    let sides = [
        (&mate.own, own, "this board"),
        (&mate.other, other, &joint.name),
    ];
    let mut wrong = sides
        .into_iter()
        .filter(|(connector, face, _)| connector.is_smd && Side::of(connector.on_back) != *face);
    let (connector, face, board) = wrong.next()?;
    let text = format!(
        "{} is soldered to the {} of {board}, and faces says that the {} is inside",
        connector.reference,
        Side::of(connector.on_back).word(),
        face.word()
    );
    Some(Finding::new(TestStatus::Failed, text).part(&mate.own.reference))
}

/// What the numbers of the pins say about two connectors, and how bad it is. A
/// connector that is numbered another way is right when its nets are.
fn numbering(
    joint: &Joint,
    stacked: &Stacked,
    index: usize,
    verdicts: &[Verdict],
) -> Option<(Option<TestStatus>, String)> {
    let (mate, met) = (&stacked.mates[index], &stacked.fit.mates[index]);
    let way = match met.numbering(mate, &stacked.fit.place) {
        Numbering::Same => return None,
        Numbering::Turned(angle) => format!("turned by {angle}°"),
        Numbering::Mirrored => "mirrored".into(),
        Numbering::Other => "numbered another way".into(),
    };
    let mut pairs = met.pairs.iter().map(|(own, other)| {
        let number = |contact: &Contact| contact.number.clone();
        (
            number(&mate.own.contacts[*own]),
            number(&mate.other.contacts[*other]),
        )
    });
    let (one, two) = pairs.find(|(one, two)| one != two)?;
    let name = named_mate(&mate.own.reference, &mate.other.reference);
    let what = format!("{name} is {way}: pin {one} meets pin {two}");
    let own = joint.pins.iter().zip(verdicts);
    let own = own.filter(|(pin, _)| pin.mate == index);
    let own: Vec<&Verdict> = own.map(|own| own.1).collect();
    if own.iter().any(|own| matches!(own, Verdict::Wrong(_))) {
        return Some((Some(TestStatus::Failed), what));
    }
    if own.iter().any(|own| matches!(own, Verdict::Doubtful(_))) {
        return Some((Some(TestStatus::Warning), what));
    }
    if matches!(
        met.numbering(mate, &stacked.fit.place),
        Numbering::Turned(_)
    ) && !stacked.fit.is_backed()
    {
        let text = format!("{what}. The nets only fit this way, so look whether it can be plugged");
        return Some((Some(TestStatus::Warning), text));
    }
    Some((None, format!("{what}, and the nets are right")))
}

/// `J3`, or `J3 with J1` when the other board calls it differently.
fn named_mate(own: &str, other: &str) -> String {
    match own == other {
        true => own.into(),
        false => format!("{own} with {other}"),
    }
}

pub(super) fn own_pin(pin: &Pin) -> String {
    format!("{} ({}.{})", pin.own.net, pin.reference, pin.own.number)
}

fn net_finding(joint: &Joint, index: usize, status: TestStatus, reason: &Reason) -> Finding {
    let first = &joint.pins[index];
    let nets = (&first.own.net, &first.other.net);
    let same = joint.pins.iter();
    let same = same.filter(|pin| (&pin.own.net, &pin.other.net) == nets);
    let own: Vec<String> = same
        .clone()
        .map(|pin| format!("{}.{}", pin.reference, pin.own.number))
        .collect();
    let other: Vec<String> = same
        .map(|pin| format!("{}.{}", pin.other_reference, pin.other.number))
        .collect();
    let mut text = format!("{} ({}) meets {}", nets.0, some(&own, NAMED), nets.1);
    let board = &joint.name;
    // The pads of a module are those of this board.
    text += &match &joint.stacked {
        Some(_) => format!(" ({} of {board})", some(&other, NAMED)),
        None => format!(" of {board}"),
    };
    text += &match reason {
        Reason::Short => ": a supply on a ground".into(),
        Reason::Volts(own, other) => format!(": {own} V on {other} V"),
        Reason::Known => {
            let names = joint.known.get(nets.0.as_str());
            let names = names.or_else(|| joint.known.get(leaf(nets.0)));
            let names = names.map_or(String::new(), |names| names.join(" or "));
            format!(", and nets says {names}")
        }
        Reason::OtherHasIt(at) => {
            let pin = &joint.pins[*at];
            let (reference, number) = (&pin.other_reference, &pin.other.number);
            format!(", which has {} at {reference}.{number}", pin.other.net)
        }
        Reason::OwnHasIt(at) => {
            format!(", and this board has that at {}", own_pin(&joint.pins[*at]))
        }
        Reason::Grounds => {
            ", and in the other direction a ground meets a signal too, as in a connector that is \
             mirrored or turned"
                .into()
        }
        Reason::Rail => {
            ": a supply or a ground on a signal. Put it in nets when that is right".into()
        }
        Reason::Names => ". Put it in nets when they belong together".into(),
    };
    Finding::new(status, text)
        .part(&first.reference)
        .pad(Some(&first.own.number))
        .net(nets.0)
        .other_net(nets.1)
        .at(first.own.at)
}

/// Pins with a net that meet nothing, or a pin with nothing on it.
fn open_pins(joint: &Joint, verdicts: &[Verdict]) -> Vec<String> {
    let mut own = Vec::new();
    let mut other = Vec::new();
    for (pin, verdict) in joint.pins.iter().zip(verdicts) {
        if *verdict != Verdict::Open {
            continue;
        }
        if has_net(&pin.own.net) {
            own.push(own_pin(pin));
        } else if has_net(&pin.other.net) && joint.stacked.is_some() {
            other.push(other_pin(&pin.other_reference, &pin.other));
        }
    }
    if let Some(stacked) = &joint.stacked {
        // The place of a connector says enough when its pins meet nothing.
        let mates = stacked.mates.iter().zip(&stacked.fit.mates);
        for (mate, met) in mates.filter(|(_, met)| met.is_in_place()) {
            let alone = |contacts: &[Contact], met: BTreeSet<usize>| -> Vec<Contact> {
                let alone = contacts.iter().enumerate();
                let alone = alone.filter(|(at, pad)| !met.contains(at) && has_net(&pad.net));
                alone.map(|(_, pad)| pad.clone()).collect()
            };
            let (one, two): (BTreeSet<usize>, BTreeSet<usize>) = met.pairs.iter().copied().unzip();
            let own_alone = alone(&mate.own.contacts, one);
            own.extend(
                own_alone
                    .iter()
                    .map(|pad| other_pin(&mate.own.reference, pad)),
            );
            let other_alone = alone(&mate.other.contacts, two);
            other.extend(
                other_alone
                    .iter()
                    .map(|pad| other_pin(&mate.other.reference, pad)),
            );
        }
    }
    let told = [(own, "this board"), (other, joint.name.as_str())];
    let told = told.into_iter().filter(|(pins, _)| !pins.is_empty());
    told.map(|(pins, board)| format!("connected only on {board}: {}", some(&pins, NAMED)))
        .collect()
}

fn other_pin(reference: &str, pad: &Contact) -> String {
    format!("{} ({reference}.{})", pad.net, pad.number)
}

/// Whether the connectors and the holes for screws are over each other.
fn position(own: &Board, joint: &Joint, stacked: &Stacked) -> Line {
    let fit = &stacked.fit;
    let name = &joint.name;
    let mut findings = Vec::new();
    if let (true, Some([own, other])) = (stacked.is_wrong_way, joint.spec.faces) {
        let text = format!(
            "more connectors lie on each other when the {} of this board and the {} of {name} are \
             not both inside, as faces says",
            own.word(),
            other.word()
        );
        findings.push(Finding::new(TestStatus::Failed, text));
    }
    for (mate, met) in stacked.mates.iter().zip(&fit.mates) {
        let far = met.beside_mm();
        let status = match far {
            _ if far > IN_PLACE_MM => TestStatus::Failed,
            _ if far > BENDS_MM => TestStatus::Warning,
            _ => continue,
        };
        let mut text = format!(
            "{} of {name} is {far:.2} mm beside {}: {}",
            mate.other.reference,
            mate.own.reference,
            told(met.beside)
        );
        if far > IN_PLACE_MM && joint.spec.connectors.is_none() {
            text += ". When it is not plugged in there, name those that are in connectors";
        }
        let finding = Finding::new(status, text).part(&mate.own.reference);
        let first = mate.own.contacts.first();
        let finding = first.map_or(finding.clone(), |pad| finding.at(pad.at));
        findings.push(finding.measured(far, IN_PLACE_MM, "mm"));
    }
    let Placed { at, turn, on_back } = fit.place;
    let mut way = format!("{name} is moved by {}", told(at));
    if turn != 0.0 {
        way += &format!(", turned by {turn}°");
    }
    if on_back {
        way += ", turned over";
    }
    let mut notes = vec![way];
    if stacked.lying.is_empty() {
        let (beside, alone) = holes(own, joint, stacked);
        findings.extend(beside);
        notes.extend(alone);
    } else {
        notes.push(format!(
            "the boards are not parallel or lie beside each other, because {} takes its pins \
             along the board. Only the pins are compared",
            some(&stacked.lying, NAMED)
        ));
    }
    Line {
        notes,
        ..Line::from_findings("position", findings, CAP)
    }
}

/// `x 1.00, y 0.00 mm`, and never `-0.00`.
fn told(by: Point) -> String {
    let [x, y] = [by.x, by.y].map(|own| (own * 100.0).round() / 100.0 + 0.0);
    format!("x {x:.2}, y {y:.2} mm")
}

/// Holes for screws that are beside each other, and those over the other board
/// where it has none.
fn holes(own: &Board, joint: &Joint, stacked: &Stacked) -> (Vec<Finding>, Vec<String>) {
    let place = &stacked.fit.place;
    let name = &joint.name;
    let owns = own.holes();
    let mut others = stacked.board.holes();
    for hole in &mut others {
        hole.at = place.on_board(hole.at);
    }
    let mut findings = Vec::new();
    let mut own_alone = Vec::new();
    let plate = BarePlate::of(&stacked.board.geometry, 0.0);
    let mut met = BTreeSet::new();
    for hole in &owns {
        let near = others.iter().enumerate();
        let near = near.map(|(index, other)| (index, distance(hole.at, other.at)));
        let near = near.min_by(|a, b| a.1.total_cmp(&b.1));
        // Holes that do not even overlap are for different screws.
        let near = near.filter(|(index, far)| *far < (hole.width + others[*index].width) / 2.0);
        let Some((index, far)) = near else {
            if is_mounting_hole(&hole.part.id) && plate.has(place.in_footprint(hole.at)) {
                own_alone.push(hole.part.reference.clone());
            }
            continue;
        };
        met.insert(index);
        if far > IN_PLACE_MM {
            let other = &others[index].part.reference;
            let text = format!(
                "the hole {other} of {name} is {far:.2} mm beside {}, when the connectors are \
                 plugged",
                hole.part.reference
            );
            let finding = Finding::new(TestStatus::Failed, text).part(&hole.part.reference);
            findings.push(finding.at(hole.at).measured(far, IN_PLACE_MM, "mm"));
        }
    }
    let plate = BarePlate::of(&own.geometry, 0.0);
    let other_alone = others.iter().enumerate().filter(|(index, hole)| {
        !met.contains(index) && is_mounting_hole(&hole.part.id) && plate.has(hole.at)
    });
    let other_alone: Vec<String> = other_alone
        .map(|(_, hole)| hole.part.reference.clone())
        .collect();
    let this = String::from("this board");
    let notes = [(own_alone, &this, name), (other_alone, name, &this)];
    let notes = notes.into_iter().filter(|(holes, ..)| !holes.is_empty());
    let notes = notes.map(|(holes, one, two)| {
        let holes = some(&holes, NAMED);
        format!("a screw through {holes} of {one} meets {two}, which has no hole there")
    });
    (findings, notes.collect())
}
