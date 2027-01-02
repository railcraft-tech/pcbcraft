//! A piece of a circuit to simulate: parts with two ends, transistors with a gate
//! as well, and the nets between them. It is written as a netlist for a simulator, and its result file is read
//! and measured here.

mod capacitance;
mod disturbance;
mod gaps;
mod netlist;
mod rawfile;
mod response;
mod transient;
mod value;

pub use capacitance::BiasCurve;
pub use disturbance::{Disturbance, Port, Supply, SurgePath, THIN_CABLE_FARADS};
pub use netlist::{Analysis, Netlist, Points, Sweep};
pub use rawfile::{RawError, RawPlot};
pub use response::{Response, Sample};
pub use transient::{with_peaks, Crossing, Signal, Stretch, Summary, Transient};
pub use value::{read, read_written, Unit};

use std::collections::BTreeMap;
use std::sync::Arc;

use thiserror::Error;

use crate::names::unknown;

/// Why a circuit cannot be what somebody asks for.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("{0}")]
pub struct CircuitError(pub String);

pub type Fallible<T> = Result<T, CircuitError>;

macro_rules! refuse {
    ($($text:tt)*) => { return Err($crate::circuit::CircuitError(format!($($text)*))) };
}
use refuse;

/// What a part does between its two ends. All values are in SI units.
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    Resistor {
        ohms: f64,
    },
    /// A resistor that is no way for a while.
    Contact {
        ohms: f64,
        /// From when to when, in seconds.
        open: (f64, f64),
        /// How long it takes to open and to close.
        edge: f64,
    },
    Capacitor {
        farads: f64,
        /// What is left of it under voltage. Without one it is always the same.
        curve: Option<BiasCurve>,
        esr: Option<f64>,
        esl: Option<f64>,
        /// The voltage across it when the time begins.
        start: Option<f64>,
    },
    Inductor {
        henries: f64,
        /// Of the winding.
        resistance: Option<f64>,
        /// The current in it when the time begins.
        start: Option<f64>,
    },
    /// A ferrite bead, as its impedance at 100 MHz tells it.
    Bead {
        ohms: f64,
        /// Of the winding.
        resistance: Option<f64>,
    },
    /// It conducts from the first end to the second.
    Diode(Diode),
    /// From the drain to the source. Its gate is [`Part::gate`].
    Mosfet(Mosfet),
    /// The first end is the positive one.
    Voltage(Drive),
    /// The current goes in at the first end.
    Current(Drive),
    /// Takes the same power at each voltage, as a converter does. Below `above`
    /// it is a resistor, so that the current does not grow without end.
    Load {
        watts: f64,
        above: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Diode {
    /// The forward voltage, and at which current. A clamp for both directions has
    /// none: it breaks down forwards too.
    pub forward: Option<(f64, f64)>,
    pub breakdown: Option<Breakdown>,
    pub capacitance: Option<f64>,
}

/// All values are above 0, for both channels.
#[derive(Debug, Clone, PartialEq)]
pub struct Mosfet {
    pub channel: Channel,
    /// Between gate and source, from which on it conducts.
    pub threshold: f64,
    /// Between drain and source with the voltage `at` on the gate.
    pub ohms: f64,
    pub at: f64,
    /// The forward voltage of its body diode at 1 A.
    pub body: f64,
    pub gate: Option<GateCharge>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    N,
    P,
}

/// The capacitances of a gate, which decide how fast it switches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateCharge {
    pub to_source: f64,
    pub to_drain: f64,
}

/// A clamp or Zener diode in reverse: nothing up to `volts`, then a resistance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Breakdown {
    pub volts: f64,
    pub ohms: Option<f64>,
    /// The largest current that somebody knows its voltage for.
    pub known_to: Option<f64>,
    pub beyond: Beyond,
}

/// How the voltage of a clamp goes on above the largest current that it is known
/// for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Beyond {
    /// As it came there.
    #[default]
    Straight,
    Flat,
    /// Twice as steeply as before.
    Steep,
}

/// What a source gives over time.
#[derive(Debug, Clone, PartialEq)]
pub enum Drive {
    Constant(f64),
    /// Times and values, joined by straight lines. The times grow.
    Points(Vec<(f64, f64)>),
    /// From `low` to `high` for `width` in each `period`, from `at` on.
    Pulses {
        low: f64,
        high: f64,
        at: f64,
        width: f64,
        period: f64,
        rise: f64,
    },
}

impl Drive {
    /// The value it has in the end, on which an answer over frequency is based.
    fn settled(&self) -> f64 {
        match self {
            Self::Constant(value) => *value,
            Self::Points(points) => points.last().map_or(0.0, |(_, value)| *value),
            Self::Pulses { high, .. } => *high,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub name: String,
    pub nets: [String; 2],
    /// The net of the gate, which only a transistor has. No direct current flows
    /// into it.
    pub gate: Option<String>,
    pub element: Element,
    /// The value is still the one that the schematic has.
    pub as_written: bool,
}

impl Part {
    /// Every net that it is on.
    fn all_nets(&self) -> impl Iterator<Item = &str> {
        self.nets.iter().chain(&self.gate).map(|net| &**net)
    }

    fn is_on(&self, net: &str) -> bool {
        self.all_nets().any(|own| own == net)
    }
}

/// The nets of a schematic with the references of the parts on them.
pub type NetParts = BTreeMap<String, Vec<String>>;

/// A copy goes its own way.
#[derive(Debug, Clone, PartialEq)]
pub struct Circuit {
    /// The net that voltages are counted from.
    pub ground: String,
    parts: Vec<Part>,
    /// The nets of the schematic it is taken from.
    schematic: Arc<NetParts>,
    /// Parts that were asked for and are not fitted.
    not_fitted: Vec<String>,
    /// Parts that somebody took out to see what they do. That is no gap.
    left_out: Vec<String>,
}

impl Circuit {
    pub fn new(ground: &str, schematic: NetParts) -> Fallible<Self> {
        let mut own = Self {
            ground: ground.to_string(),
            parts: Vec::new(),
            schematic: Arc::new(schematic),
            not_fitted: Vec::new(),
            left_out: Vec::new(),
        };
        own.ground = own.net(ground)?;
        Ok(own)
    }

    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    pub fn add(&mut self, mut part: Part) -> Fallible<()> {
        if self.parts.iter().any(|own| own.name == part.name) {
            refuse!("there is a {} already; change it with set", part.name);
        }
        part.nets = [self.net(&part.nets[0])?, self.net(&part.nets[1])?];
        if part.nets[0] == part.nets[1] {
            refuse!("both ends of {} are on {}", part.name, part.nets[0]);
        }
        part.gate = part.gate.map(|gate| self.net(&gate)).transpose()?;
        if part.gate.is_some() != matches!(part.element, Element::Mosfet(_)) {
            refuse!(
                "{}: a MOSFET has a gate, and no other part has one",
                part.name
            );
        }
        self.parts.push(part);
        Ok(())
    }

    /// Leaves out a part that nobody puts on the board.
    pub fn skip(&mut self, name: &str) {
        self.not_fitted.push(name.to_string());
    }

    pub fn is_not_fitted(&self, name: &str) -> bool {
        self.not_fitted.iter().any(|own| own == name)
    }

    pub fn index(&self, name: &str) -> Fallible<usize> {
        let found = self.parts.iter().position(|part| part.name == name);
        let names = self.parts.iter().map(|part| &*part.name);
        found.ok_or_else(|| CircuitError(unknown("part", name, &names.collect::<Vec<_>>())))
    }

    pub fn change(&mut self, index: usize, element: Element, as_written: bool) {
        self.parts[index].element = element;
        self.parts[index].as_written = as_written;
    }

    pub fn remove(&mut self, index: usize) {
        self.parts.remove(index);
    }

    /// The same, on purpose: [`Self::gaps`] does not miss it.
    pub fn leave_out(&mut self, index: usize) {
        self.left_out.push(self.parts.remove(index).name);
    }

    /// The same with another course of these clamps beyond what is known of them.
    pub fn with_clamps(&self, ways: &[(String, Beyond)]) -> Self {
        let mut own = self.clone();
        for part in &mut own.parts {
            let way = ways.iter().find(|(name, _)| *name == part.name);
            if let (
                Some((_, beyond)),
                Element::Diode(Diode {
                    breakdown: Some(breakdown),
                    ..
                }),
            ) = (way, &mut part.element)
            {
                breakdown.beyond = *beyond;
            }
        }
        own
    }

    /// The nets that its parts are on, in the order of the parts.
    pub fn nets(&self) -> Vec<&str> {
        let mut nets: Vec<&str> = Vec::new();
        for net in self.parts.iter().flat_map(Part::all_nets) {
            if !nets.contains(&net) {
                nets.push(net);
            }
        }
        nets
    }

    /// The full name of a net. As in a schematic the last part of `/Power/VIN`
    /// will do when only one net is called that. Any other name is a new net.
    pub fn net(&self, name: &str) -> Fallible<String> {
        let own = self.nets().into_iter().chain([&*self.ground]);
        let known: Vec<&str> = own.chain(self.schematic.keys().map(|net| &**net)).collect();
        if name.trim().is_empty() {
            refuse!("a net needs a name");
        }
        if known.contains(&name) {
            return Ok(name.to_string());
        }
        let mut close: Vec<&str> = known
            .into_iter()
            .filter(|net| net.rsplit('/').next() == Some(name))
            .collect();
        close.sort_unstable();
        close.dedup();
        match close[..] {
            [] => Ok(name.to_string()),
            [only] => Ok(only.to_string()),
            _ => refuse!("several nets are called {name}: {}", close.join(", ")),
        }
    }

    /// A net that has to be there.
    pub fn known_net(&self, name: &str) -> Fallible<String> {
        let full = self.net(name)?;
        let nets = self.nets();
        if !nets.contains(&&*full) {
            return Err(CircuitError(unknown("net", name, &nets)));
        }
        Ok(full)
    }

    /// Whether it can be calculated. `settles` is a calculation that begins with
    /// the voltages at which everything has come to rest.
    pub fn check(&self, settles: bool) -> Fallible<()> {
        if self.parts.is_empty() {
            refuse!("the circuit has no parts");
        }
        let nets = self.nets();
        if !nets.contains(&&*self.ground) {
            refuse!(
                "nothing is connected to {}, from which all voltages are counted; \
                 give another net as ground when the circuit is made",
                self.ground
            );
        }
        if let Some((part, others)) = self.loop_without_resistance(settles) {
            refuse!(
                "{part} closes a loop without any resistance over {}, so its current has no \
                 limit; give an inductor its resistance, or add a resistor",
                others.join(", ")
            );
        }
        if !settles {
            return Ok(());
        }
        let floating = self.floating(&nets);
        if let Some(net) = floating.first() {
            let on: Vec<&str> = self
                .parts
                .iter()
                .filter(|part| part.is_on(net))
                .map(|part| &*part.name)
                .collect();
            refuse!(
                "no direct current can flow between {net} and {}, so the voltage of {net} is \
                 not defined: only {} {} there. Add what feeds it, or a large resistor",
                self.ground,
                on.join(", "),
                if on.len() == 1 { "is" } else { "are" }
            );
        }
        Ok(())
    }

    /// The first part that joins two nets which others join already, all of them
    /// voltage sources or, when everything has come to rest, inductors.
    fn loop_without_resistance(&self, settles: bool) -> Option<(&str, Vec<&str>)> {
        let is_short = |part: &&Part| match part.element {
            Element::Voltage(_) => true,
            Element::Inductor { resistance, .. } | Element::Bead { resistance, .. } => {
                settles && resistance.is_none_or(|own| own == 0.0)
            }
            _ => false,
        };
        let mut joined: Vec<(Vec<&str>, Vec<&str>)> = Vec::new();
        for part in self.parts.iter().filter(is_short) {
            let [a, b] = [&*part.nets[0], &*part.nets[1]];
            let (mut nets, mut names) = (vec![a, b], vec![&*part.name]);
            if let Some((_, others)) = joined
                .iter()
                .find(|(nets, _)| nets.contains(&a) && nets.contains(&b))
            {
                return Some((&part.name, others.clone()));
            }
            joined.retain(|(other, own)| {
                let touches = other.contains(&a) || other.contains(&b);
                if touches {
                    nets.extend(other);
                    names.extend(own);
                }
                !touches
            });
            joined.push((nets, names));
        }
        None
    }

    /// The nets that no direct current can reach.
    fn floating<'a>(&self, nets: &[&'a str]) -> Vec<&'a str> {
        let mut reached = vec![&*self.ground];
        // A clamp for both directions conducts in none of them at rest.
        let conducts = |part: &&Part| match &part.element {
            Element::Capacitor { .. } | Element::Current(_) => false,
            Element::Diode(own) => own.forward.is_some(),
            _ => true,
        };
        loop {
            let before = reached.len();
            for part in self.parts.iter().filter(conducts) {
                let [a, b] = [&*part.nets[0], &*part.nets[1]];
                match (reached.contains(&a), reached.contains(&b)) {
                    (true, false) => reached.push(b),
                    (false, true) => reached.push(a),
                    _ => {}
                }
            }
            if reached.len() == before {
                break;
            }
        }
        let open = nets.iter().filter(|net| !reached.contains(net));
        open.copied().collect()
    }

    /// Whether a part has a voltage or a current to begin with.
    pub fn has_start(&self) -> bool {
        self.parts.iter().any(|part| {
            matches!(
                part.element,
                Element::Capacitor { start: Some(_), .. }
                    | Element::Inductor { start: Some(_), .. }
            )
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn part(name: &str, nets: [&str; 2], element: Element) -> Part {
        Part {
            name: name.into(),
            nets: nets.map(String::from),
            gate: None,
            element,
            as_written: false,
        }
    }

    pub fn resistor(ohms: f64) -> Element {
        Element::Resistor { ohms }
    }

    pub fn capacitor(farads: f64) -> Element {
        Element::Capacitor {
            farads,
            curve: None,
            esr: None,
            esl: None,
            start: None,
        }
    }

    pub fn circuit(parts: Vec<Part>) -> Circuit {
        let mut circuit = Circuit::new("GND", NetParts::new()).unwrap();
        for part in parts {
            circuit.add(part).unwrap();
        }
        circuit
    }

    #[test]
    fn the_last_part_of_a_net_name_will_do_when_it_is_the_only_one() {
        let nets = ["/A/EN", "/B/EN", "/A/VIN", "GND"];
        let nets = nets.map(|net| (net.to_string(), Vec::new()));
        let circuit = Circuit::new("GND", NetParts::from(nets)).unwrap();
        assert_eq!(circuit.net("VIN").unwrap(), "/A/VIN");
        assert_eq!(circuit.net("plug").unwrap(), "plug");
        let err = circuit.net("EN").unwrap_err().to_string();
        assert!(err.contains("/A/EN, /B/EN"), "{err}");
    }

    #[test]
    fn a_net_that_only_capacitors_reach_is_refused() {
        let mut own = circuit(vec![
            part("V1", ["IN", "GND"], Element::Voltage(Drive::Constant(5.0))),
            part("C1", ["IN", "MID"], capacitor(1e-9)),
            part("C2", ["MID", "GND"], capacitor(1e-9)),
        ]);
        let err = own.check(true).unwrap_err().to_string();
        assert!(err.contains("MID"), "{err}");
        assert!(err.contains("C1, C2 are there"), "{err}");
        own.check(false).unwrap();
        own.add(part("R1", ["MID", "GND"], resistor(1e6))).unwrap();
        own.check(true).unwrap();
    }

    pub fn mosfet(channel: Channel) -> Element {
        Element::Mosfet(Mosfet {
            channel,
            threshold: 2.0,
            ohms: 0.05,
            at: 10.0,
            body: 0.8,
            gate: None,
        })
    }

    #[test]
    fn a_gate_needs_something_that_drives_it() {
        let mut own = circuit(vec![
            part("V1", ["IN", "GND"], Element::Voltage(Drive::Constant(5.0))),
            part("R1", ["OUT", "GND"], resistor(10.0)),
        ]);
        let mut q1 = part("Q1", ["OUT", "IN"], mosfet(Channel::P));
        let err = own.add(q1.clone()).unwrap_err().to_string();
        assert!(err.contains("a MOSFET has a gate"), "{err}");
        q1.gate = Some("G".into());
        own.add(q1).unwrap();
        assert_eq!(own.nets(), ["IN", "GND", "OUT", "G"]);
        let err = own.check(true).unwrap_err().to_string();
        assert!(err.contains("the voltage of G"), "{err}");
        assert!(err.contains("only Q1 is there"), "{err}");
        own.add(part("R2", ["G", "GND"], resistor(1e4))).unwrap();
        own.check(true).unwrap();
        let mut r3 = part("R3", ["G", "GND"], resistor(1e4));
        r3.gate = Some("G".into());
        assert!(own.add(r3).is_err());
    }

    #[test]
    fn a_loop_without_resistance_is_refused() {
        let volts = || Element::Voltage(Drive::Constant(5.0));
        let coil = |resistance| Element::Inductor {
            henries: 1e-6,
            resistance,
            start: None,
        };
        let with = |resistance| {
            circuit(vec![
                part("V1", ["A", "GND"], volts()),
                part("L1", ["A", "B"], coil(None)),
                part("L2", ["B", "GND"], coil(resistance)),
            ])
        };
        let err = with(None).check(true).unwrap_err().to_string();
        assert!(err.contains("L2 closes a loop"), "{err}");
        // While time goes on an inductor limits the current by itself.
        with(None).check(false).unwrap();
        with(Some(0.1)).check(true).unwrap();
        let two = circuit(vec![
            part("V1", ["A", "GND"], volts()),
            part("V2", ["A", "GND"], volts()),
        ]);
        assert!(two
            .check(false)
            .unwrap_err()
            .to_string()
            .contains("over V1"));
    }

    #[test]
    fn a_circuit_needs_its_ground() {
        let own = circuit(vec![part("R1", ["A", "B"], resistor(1.0))]);
        let err = own.check(true).unwrap_err().to_string();
        assert!(err.contains("nothing is connected to GND"), "{err}");
    }

    #[test]
    fn a_name_is_given_once_and_the_ends_differ() {
        let mut own = circuit(vec![part("R1", ["A", "GND"], resistor(1.0))]);
        let twice = own.add(part("R1", ["A", "GND"], resistor(1.0)));
        assert!(twice.unwrap_err().to_string().contains("already"));
        let short = own.add(part("R2", ["A", "A"], resistor(1.0)));
        assert!(short.unwrap_err().to_string().contains("both ends"));
        let err = own.index("R3").unwrap_err().to_string();
        assert!(err.contains("no part 'R3'"), "{err}");
    }
}
