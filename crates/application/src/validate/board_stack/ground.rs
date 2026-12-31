//! A signal comes back through the ground, so it needs a pin of ground beside it when
//! it goes from one board to the other.

use std::collections::BTreeSet;

use pcbcraft_domain::footprint::Placed;
use pcbcraft_domain::geometry::{distance, Point};
use pcbcraft_domain::net::roles::{is_clock_name, is_ground, is_power, Link};
use pcbcraft_domain::stack::has_net;

use super::super::emc::{clock_tokens, is_called_connector, is_external_footprint};
use super::super::validator::Line;
use super::joint::{Board, Joint, Pin, Stacked};
use super::lines::{is_nameless, own_pin, CAP};
use crate::ports::{Finding, TestStatus};

/// From a pin to one that is ground on both boards. A pair with a ground on one side
/// has one half that is two pins away, 5.08 mm on a usual header.
const FAST_MM: f64 = 5.5;
/// Half an inch, five pins of a usual header.
const CLOCK_MM: f64 = 13.0;
/// From a socket for a cable to a ground pin. A discharge into the socket and the
/// return current of its lines go that way.
const SOCKET_MM: f64 = 15.0;

/// What goes over, and where a ground does too.
struct Crossing<'a> {
    signals: Vec<&'a Pin>,
    grounds: Vec<&'a Pin>,
}

impl<'a> Crossing<'a> {
    fn of(joint: &'a Joint) -> Self {
        let nets = joint.nets();
        let is_signal = |net: &str| has_net(net) && !is_ground(net) && !is_power(net);
        let goes_over = |pin: &&Pin| {
            is_signal(&pin.own.net) && has_net(&pin.other.net) && !is_ground(&pin.other.net)
        };
        let is_shared = |pin: &&Pin| {
            let (own, other) = (&pin.own.net, &pin.other.net);
            let sides = [own, other].map(|net| is_ground(net));
            // A board with nothing but a switch often has no name for its ground.
            let is_open = is_nameless(pin) || nets.agree(own, other);
            sides == [true, true]
                || sides.contains(&true) && has_net(own) && has_net(other) && is_open
        };
        Self {
            signals: joint.pins.iter().filter(goes_over).collect(),
            grounds: joint.pins.iter().filter(is_shared).collect(),
        }
    }

    /// The closest ground that goes over, and how far it is.
    fn nearest(&self, at: Point) -> Option<(&'a Pin, f64)> {
        let far = self
            .grounds
            .iter()
            .map(|pin| (*pin, distance(pin.own.at, at)));
        far.min_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/// Whether what needs a ground has one beside it on its way over.
pub(super) fn line(own: &Board, joint: &Joint) -> Line {
    let crossing = Crossing::of(joint);
    let (findings, note) = if crossing.signals.is_empty() {
        let note = "no signal goes over, so none needs a ground beside it";
        (Vec::new(), Some(note.to_string()))
    } else if crossing.grounds.is_empty() {
        without_ground(own, joint, crossing.signals.len())
    } else if let Some(stacked) = &joint.stacked {
        let mut findings = signals(&crossing);
        if stacked.lying.is_empty() {
            findings.extend(sockets(own, joint, stacked, &crossing));
        }
        (findings, farthest(&crossing))
    } else {
        // Whoever made the module chose its pins.
        (Vec::new(), None)
    };
    Line {
        notes: note.into_iter().collect(),
        ..Line::from_findings("ground", findings, CAP)
    }
}

/// A board with a few switches or lamps may have no ground at all.
fn without_ground(own: &Board, joint: &Joint, signals: usize) -> (Vec<Finding>, Option<String>) {
    let other_has_one = match &joint.stacked {
        Some(stacked) => stacked.board.has_ground(),
        None => joint.pins.iter().any(|pin| is_ground(&pin.other.net)),
    };
    let what = match signals {
        1 => "1 signal goes over".to_string(),
        count => format!("{count} signals go over"),
    };
    if !own.has_ground() || !other_has_one {
        let note = format!("{what}, and only one of the boards has a ground");
        return (Vec::new(), Some(note));
    }
    let text = format!("{what}, and no pin is ground on both boards");
    (vec![Finding::new(TestStatus::Failed, text)], None)
}

fn farthest(crossing: &Crossing) -> Option<String> {
    let far = crossing.signals.iter().filter_map(|pin| {
        let (_, far) = crossing.nearest(pin.own.at)?;
        Some((*pin, far))
    });
    let (pin, far) = far.max_by(|a, b| a.1.total_cmp(&b.1))?;
    let count = match crossing.grounds.len() {
        1 => "1 pin is".into(),
        count => format!("{count} pins are"),
    };
    let pin = own_pin(pin);
    Some(format!(
        "{count} ground on both boards; {pin} is the farthest signal, {far:.2} mm away"
    ))
}

/// Fast signals that are far from every ground pin.
fn signals(crossing: &Crossing) -> Vec<Finding> {
    let clocks = clock_tokens();
    let findings = crossing.signals.iter().filter_map(|pin| {
        let (what, limit) = match &pin.own.net {
            net if Link::of_net(net).is_some() => ("a fast pair", FAST_MM),
            net if is_clock_name(net, &clocks) => ("a clock", CLOCK_MM),
            _ => return None,
        };
        let (ground, far) = crossing.nearest(pin.own.at)?;
        let text = format!(
            "{} is {far:.2} mm from the nearest pin that is ground on both boards, {}.{}; for \
             {what} it should be {limit:.1} mm at most",
            own_pin(pin),
            ground.reference,
            ground.own.number
        );
        let finding = Finding::new(TestStatus::Warning, text)
            .part(&pin.reference)
            .pad(Some(&pin.own.number))
            .net(&pin.own.net)
            .at(pin.own.at)
            .measured(far, limit, "mm");
        (far > limit).then_some(finding)
    });
    findings.collect()
}

/// Sockets for a cable whose signals go to the other board, far from any ground that
/// goes there too.
fn sockets(own: &Board, joint: &Joint, stacked: &Stacked, crossing: &Crossing) -> Vec<Finding> {
    let here = Placed::default();
    let other = &stacked.board;
    let mut findings = Vec::new();
    for (board, place, name, is_other) in [
        (own, &here, "this board", false),
        (other, &stacked.fit.place, &joint.name, true),
    ] {
        let over = crossing.signals.iter();
        let over: BTreeSet<&str> = over
            .map(|pin| {
                if is_other {
                    &pin.other.net
                } else {
                    &pin.own.net
                }
            })
            .map(String::as_str)
            .collect();
        for part in board.parts.iter() {
            let pads = part.pads.iter();
            let nets: Vec<&str> = pads.clone().filter_map(|pad| pad.net.as_deref()).collect();
            let is_mate = stacked.mates.iter().any(|mate| match is_other {
                true => mate.other.reference == part.reference,
                false => mate.own.reference == part.reference,
            });
            let is_socket = !is_mate
                && is_called_connector(&part.reference, &part.id)
                && is_external_footprint(&part.id);
            if !is_socket || !nets.iter().any(|net| over.contains(net)) {
                continue;
            }
            let places = pads.map(|pad| place.on_board(part.place.on_board(pad.middle())));
            let near = places.filter_map(|at| crossing.nearest(at));
            let Some((ground, far)) = near.min_by(|a, b| a.1.total_cmp(&b.1)) else {
                continue;
            };
            if far <= SOCKET_MM {
                continue;
            }
            let text = format!(
                "the signals of {} on {name} go over, and {}.{}, the nearest pin that is ground on \
                 both boards, is {far:.2} mm away. The current of a discharge and the return \
                 current of the cable go through it, so {SOCKET_MM:.0} mm at most is better",
                part.reference, ground.reference, ground.own.number
            );
            let finding = Finding::new(TestStatus::Warning, text).at(ground.own.at);
            findings.push(finding.part(&part.reference).measured(far, SOCKET_MM, "mm"));
        }
    }
    findings
}
