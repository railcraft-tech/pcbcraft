//! The netlist for ngspice.
//!
//! A netlist can hold commands that ngspice runs, any program among them. So
//! nothing that somebody wrote gets into it: nets and parts are numbered, and
//! values are numbers.

use std::fmt::Write;

use super::{Beyond, Breakdown, Channel, Circuit, Drive, Element, Fallible, Mosfet};

/// The voltage of heat at 27 °C, the temperature that ngspice assumes.
const THERMAL_VOLTAGE: f64 = 0.025_865;

/// A resistor of 0 Ω would divide by zero.
const LEAST_OHMS: f64 = 1e-6;

/// Of an open contact. A net with no way at all has no voltage.
const OPEN_SIEMENS: f64 = 1e-9;

/// More accuracy than usual for what is large, and less for what is small: a
/// current counts from 1 nA on, and a charge from 10 pC on. By itself ngspice wants
/// a thousandth of both. A number cannot hold that beside the 100 A of a surge,
/// and ngspice gives up.
const OPTIONS: &str = ".options reltol=1e-4 abstol=1e-9 chgtol=1e-11";

/// The resistance of a clamp of which nobody said how its voltage rises.
const CLAMP_OHMS: f64 = 0.05;

/// What is asked. Times are in seconds, frequencies in hertz.
#[derive(Debug, Clone, PartialEq)]
pub enum Analysis {
    Transient {
        time: f64,
        /// The longest step.
        step: f64,
    },
    /// A current of 1 A goes into `into` and comes out of `from`.
    Impedance {
        into: String,
        from: String,
        sweep: Sweep,
    },
    /// The part with this index is a source of 1 V or 1 A.
    Gain { source: usize, sweep: Sweep },
    /// The voltages from which a sweep begins.
    Rest,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sweep {
    pub from: f64,
    pub to: f64,
    pub points: Points,
}

/// How far apart the points of a sweep are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Points {
    /// So many in each decade.
    PerDecade(u32),
    /// So many in all, each as far from the next in hertz.
    Even(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Netlist {
    pub text: String,
    /// The words of the netlist and what they stand for.
    words: Vec<(String, String)>,
}

impl Netlist {
    pub fn new(circuit: &Circuit, analysis: &Analysis) -> Fallible<Self> {
        let is_transient = matches!(analysis, Analysis::Transient { .. });
        let starts = is_transient && circuit.has_start();
        circuit.check(!starts)?;
        if matches!(analysis, Analysis::Impedance { .. } | Analysis::Gain { .. }) {
            circuit.check_bias()?;
        }
        let mut words = Vec::new();
        for (index, net) in circuit.nets().into_iter().enumerate() {
            if net != circuit.ground {
                words.push((format!("n{}", index + 1), net.to_string()));
            }
        }
        let node = |net: &str| {
            let word = words.iter().find(|(_, name)| name == net);
            word.map_or("0".to_string(), |(word, _)| word.clone())
        };
        let mut text = String::from("* pcbcraft\n");
        for (index, part) in circuit.parts().iter().enumerate() {
            let ends = [node(&part.nets[0]), node(&part.nets[1])];
            let source = match analysis {
                Analysis::Transient { .. } => Source::Time,
                Analysis::Gain { source, .. } if *source == index => Source::Asked,
                _ => Source::Settled,
            };
            let gate = part.gate.as_deref().map(node);
            write_part(&mut text, index, ends, gate, &part.element, source, starts);
        }
        match analysis {
            Analysis::Transient { time, step } => {
                let start = if starts { " uic" } else { "" };
                line(
                    &mut text,
                    format_args!(".tran {step:e} {time:e} 0 {step:e}{start}"),
                );
            }
            Analysis::Impedance { into, from, sweep } => {
                let (into, from) = (node(into), node(from));
                line(&mut text, format_args!("iz {from} {into} DC 0 AC 1"));
                write_sweep(&mut text, sweep);
            }
            Analysis::Gain { sweep, .. } => write_sweep(&mut text, sweep),
            Analysis::Rest => line(&mut text, format_args!(".op")),
        }
        line(&mut text, format_args!("{OPTIONS}\n.end"));
        for (index, part) in circuit.parts().iter().enumerate() {
            words.push((format!("part{}", index + 1), part.name.clone()));
        }
        Ok(Self { text, words })
    }

    /// A message of the simulator with the names of nets and parts.
    pub fn readable(&self, message: &str) -> String {
        let mut readable = String::new();
        let mut rest = message;
        while !rest.is_empty() {
            let is_word = |c: char| c.is_ascii_alphanumeric();
            let end = match rest.starts_with(is_word) {
                true => rest.find(|c| !is_word(c)),
                false => rest.find(is_word),
            };
            let (word, after) = rest.split_at(end.unwrap_or(rest.len()));
            readable.push_str(self.meaning(word).unwrap_or(word));
            rest = after;
        }
        readable
    }

    fn meaning(&self, word: &str) -> Option<&str> {
        let find = |wanted: &str| {
            let found = self.words.iter().find(|(own, _)| own == wanted);
            found.map(|(_, name)| &**name)
        };
        find(word).or_else(|| {
            // A part has several devices and nets of its own: r3, vi3, m3a.
            let kind = word.trim_end_matches(|c: char| c.is_ascii_digit());
            let number = &word[kind.len()..];
            let is_ours = [
                "r", "c", "l", "d", "b", "i", "vs", "vi", "rs", "ls", "cj", "m", "x", "y", "mq",
                "mm", "dm", "cs", "cd", "f", "w",
            ];
            is_ours
                .contains(&kind)
                .then(|| find(&format!("part{number}")))
                .flatten()
        })
    }
}

/// The name that the result has for the voltage of a net, by the place of the
/// net in [`Circuit::nets`].
pub(super) fn voltage_of(index: usize) -> String {
    format!("v(n{})", index + 1)
}

/// The name that the result has for the current through a part.
pub(super) fn current_of(index: usize, element: &Element) -> String {
    match element {
        Element::Voltage(_) => format!("i(vs{})", index + 1),
        _ => format!("i(vi{})", index + 1),
    }
}

/// What a source is during the analysis.
#[derive(Clone, Copy, PartialEq)]
enum Source {
    Time,
    Settled,
    /// The one whose effect is asked for.
    Asked,
}

fn line(text: &mut String, args: std::fmt::Arguments) {
    let _ = writeln!(text, "{args}");
}

fn write_sweep(text: &mut String, sweep: &Sweep) {
    let Sweep { from, to, points } = sweep;
    let (kind, count) = match points {
        Points::PerDecade(count) => ("dec", count),
        Points::Even(count) => ("lin", count),
    };
    line(text, format_args!(".ac {kind} {count} {from:e} {to:e}"));
}

fn write_part(
    text: &mut String,
    index: usize,
    [a, b]: [String; 2],
    gate: Option<String>,
    element: &Element,
    source: Source,
    starts: bool,
) {
    let k = index + 1;
    if let Element::Voltage(drive) = element {
        let drive = driven(drive, source);
        return line(text, format_args!("vs{k} {a} {b} {drive}"));
    }
    // A source of 0 V in front of each part measures its current.
    let m = format!("m{k}");
    line(text, format_args!("vi{k} {a} {m} DC 0"));
    let begin = |start: &Option<f64>| match start {
        Some(start) if starts => format!(" ic={start:e}"),
        _ => String::new(),
    };
    match element {
        Element::Voltage(_) => unreachable!("written above"),
        Element::Resistor { ohms } => {
            line(
                text,
                format_args!("r{k} {m} {b} {:e}", ohms.max(LEAST_OHMS)),
            );
        }
        Element::Contact {
            ohms,
            open: (from, to),
            edge,
        } => {
            let course = [
                (*from, 1.0),
                (from + edge, 0.0),
                (*to, 0.0),
                (to + edge, 1.0),
            ];
            let is_closed = driven(&Drive::Points(course.into()), source);
            let siemens = 1.0 / ohms.max(LEAST_OHMS);
            line(text, format_args!("vs{k} x{k} 0 {is_closed}"));
            line(
                text,
                format_args!(
                    "b{k} {m} {b} I = (v(x{k}) * {siemens:e} + {OPEN_SIEMENS:e}) * v({m},{b})"
                ),
            );
        }
        Element::Capacitor {
            farads,
            curve,
            esr,
            esl,
            start,
        } => {
            let mut at = m;
            // Several voltages that depend on a charge, each behind next to nothing, are
            // more than ngspice solves. Without the resistor it does.
            let esr = esr.filter(|ohms| *ohms > 0.0 || curve.is_none());
            if let Some(ohms) = esr {
                line(
                    text,
                    format_args!("rs{k} {at} x{k} {:e}", ohms.max(LEAST_OHMS)),
                );
                at = format!("x{k}");
            }
            if let Some(henries) = esl.filter(|own| *own > 0.0) {
                line(text, format_args!("ls{k} {at} y{k} {henries:e}"));
                at = format!("y{k}");
            }
            let Some(curve) = curve else {
                let begin = begin(start);
                return line(text, format_args!("c{k} {at} {b} {farads:e}{begin}"));
            };
            // A capacitance that depends on the voltage would not keep the charge:
            // what goes in would not come out. So a usual capacitor counts what flows,
            // and here is the voltage at that charge. The other way around, with the
            // charge at each voltage, ngspice gives up on a pulse.
            let volts = curve.volts_at(&format!("v(w{k})"));
            let begin = begin(&start.map(|volts| curve.charge(volts)));
            line(text, format_args!("b{k} {at} {b} V = {volts}"));
            line(text, format_args!("c{k} w{k} 0 {farads:e}{begin}"));
            line(text, format_args!("f{k} 0 w{k} vi{k} 1"));
        }
        Element::Inductor {
            henries,
            resistance,
            start,
        } => {
            write_coil(text, k, [&m, &b], (*henries, *resistance), &begin(start));
        }
        Element::Bead { ohms, resistance } => {
            let henries = WINDING_TO_CORE * ohms / (std::f64::consts::TAU * 100e6);
            line(text, format_args!("rp{k} {m} {b} {ohms:e}"));
            line(text, format_args!("cp{k} {m} {b} {BEAD_FARADS:e}"));
            write_coil(text, k, [&m, &b], (henries, *resistance), "");
        }
        Element::Diode(diode) => {
            if let Some((volts, amperes)) = diode.forward {
                write_junction(text, k, [&m, &b], volts, amperes);
            }
            if let Some(own) = diode.breakdown {
                let across = format!("v({b},{m})");
                let otherwise = match diode.forward {
                    Some(_) => "0".to_string(),
                    None => {
                        let (below, current) = broken_down(&own, &across, ["<", "-", "+"]);
                        format!("({below} ? {current} : 0)")
                    }
                };
                let (above, current) = broken_down(&own, &across, [">", "", "-"]);
                line(
                    text,
                    format_args!("b{k} {b} {m} I = {above} ? {current} : {otherwise}"),
                );
            }
            if let Some(farads) = diode.capacitance {
                line(text, format_args!("cj{k} {m} {b} {farads:e}"));
            }
        }
        Element::Mosfet(own) => {
            let gate = gate.expect("Circuit::add wants a gate");
            write_mosfet(text, k, [&m, &gate, &b], own);
        }
        Element::Current(drive) => {
            line(text, format_args!("i{k} {m} {b} {}", driven(drive, source)));
        }
        Element::Load { watts, above } => {
            let siemens = watts / (above * above);
            line(
                text,
                format_args!(
                    "b{k} {m} {b} I = v({m},{b}) > {above:e} ? {watts:e} / v({m},{b}) : {siemens:e} * v({m},{b})"
                ),
            );
        }
    }
}

/// When a clamp conducts, and the current in it then. `way` has the sign of the
/// comparison, that of the voltage, and the opposite one.
fn broken_down(own: &Breakdown, across: &str, way: [&str; 3]) -> (String, String) {
    let [beyond, sign, against] = way;
    let volts = own.volts;
    let ohms = own.ohms.unwrap_or(CLAMP_OHMS).max(LEAST_OHMS);
    let conducts = format!("{across} {beyond} {sign}{volts:e}");
    let current = format!("({across} {against} {volts:e}) / {ohms:e}");
    let further = match own.beyond {
        Beyond::Straight => None,
        Beyond::Flat => Some(ohms.min(CLAMP_OHMS / 10.0)),
        Beyond::Steep => Some(2.0 * ohms),
    };
    let Some((further, amperes)) = further.zip(own.known_to) else {
        return (conducts, current);
    };
    let corner = volts + amperes * ohms;
    let plus = if sign.is_empty() { "+" } else { "-" };
    let current = format!(
        "({across} {beyond} {sign}{corner:e} ? ({across} {against} {corner:e}) / {further:e} {plus} {amperes:e} : {current})"
    );
    (conducts, current)
}

/// A winding of so many henries and ohms.
fn write_coil(
    text: &mut String,
    k: usize,
    [from, to]: [&str; 2],
    (henries, ohms): (f64, Option<f64>),
    begin: &str,
) {
    let mut at = from.to_string();
    if let Some(ohms) = ohms {
        let ohms = ohms.max(LEAST_OHMS);
        line(text, format_args!("rs{k} {at} x{k} {ohms:e}"));
        at = format!("x{k}");
    }
    line(text, format_args!("l{k} {at} {to} {henries:e}{begin}"));
}

/// By how much the winding of a bead has more ohms at 100 MHz than its core. The
/// core, the winding, and the capacitance lie side by side, as in the application
/// note AN-1368 of Analog Devices. Most beads have one to two times this
/// inductance, and one in that note a third of it.
const WINDING_TO_CORE: f64 = 2.0;

/// Past a bead, from one end to the other. From some hundred MHz on it lets more
/// through than the core. Measured ones have 0.2 to 1.7 pF.
const BEAD_FARADS: f64 = 0.6e-12;

/// The most that a diode has in series. Without anything ngspice does not get
/// over the moment in which one takes over a large current.
const JUNCTION_OHMS: f64 = 0.005;

/// What a diode does forwards. At the current `at` it has exactly its voltage.
fn write_junction(text: &mut String, k: usize, [from, to]: [&str; 2], forward: f64, at: f64) {
    let ohms = JUNCTION_OHMS.min(0.1 * forward / at);
    let forward = forward - ohms * at;
    // From about 0.7 V on the factor grows instead of the exponent, so that an
    // LED of 3 V does not need a current of 1e-50 A.
    let factor = (forward / (28.0 * THERMAL_VOLTAGE)).max(1.0);
    let saturation = at / ((forward / (factor * THERMAL_VOLTAGE)).exp() - 1.0);
    line(text, format_args!("d{k} {from} {to} dm{k}"));
    line(
        text,
        format_args!(".model dm{k} D(IS={saturation:e} N={factor:e} RS={ohms:e})"),
    );
}

/// The simple square law, with the resistance at the gate voltage that the
/// datasheet names. The diode of the model itself is made to do nothing, because
/// its forward voltage cannot be chosen.
fn write_mosfet(text: &mut String, k: usize, [drain, gate, source]: [&str; 3], own: &Mosfet) {
    let slope = 1.0 / (own.ohms.max(LEAST_OHMS) * (own.at - own.threshold));
    let (kind, sign) = match own.channel {
        Channel::N => ("nmos", 1.0),
        Channel::P => ("pmos", -1.0),
    };
    line(
        text,
        format_args!("mq{k} {drain} {gate} {source} {source} mm{k}"),
    );
    line(
        text,
        format_args!(
            ".model mm{k} {kind}(LEVEL=1 VTO={:e} KP={slope:e} IS=1e-30)",
            sign * own.threshold
        ),
    );
    let body = match own.channel {
        Channel::N => [source, drain],
        Channel::P => [drain, source],
    };
    write_junction(text, k, body, own.body, 1.0);
    if let Some(charge) = own.gate {
        for (name, farads, end) in [
            ("cs", charge.to_source, source),
            ("cd", charge.to_drain, drain),
        ] {
            if farads > 0.0 {
                line(text, format_args!("{name}{k} {gate} {end} {farads:e}"));
            }
        }
    }
}

fn driven(drive: &Drive, source: Source) -> String {
    match source {
        Source::Settled => return format!("DC {:e}", drive.settled()),
        Source::Asked => return format!("DC {:e} AC 1", drive.settled()),
        Source::Time => {}
    }
    match drive {
        Drive::Constant(value) => format!("DC {value:e}"),
        Drive::Points(points) => {
            let mut text = String::from("PWL(");
            for (index, (time, value)) in points.iter().enumerate() {
                let gap = match index {
                    0 => "",
                    // Lines that are too long are hard to read, also for ngspice.
                    index if index % 8 == 0 => "\n+ ",
                    _ => " ",
                };
                let _ = write!(text, "{gap}{time:e} {value:e}");
            }
            text + ")"
        }
        Drive::Pulses {
            low,
            high,
            at,
            width,
            period,
            rise,
        } => {
            let flat = width - rise;
            format!("PULSE({low:e} {high:e} {at:e} {rise:e} {rise:e} {flat:e} {period:e})")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{capacitor, circuit, mosfet, part, resistor};
    use super::super::{Diode, GateCharge, Part};
    use super::*;

    const TRANSIENT: Analysis = Analysis::Transient {
        time: 1e-4,
        step: 1e-7,
    };

    fn plug() -> Drive {
        Drive::Points(vec![(0.0, 0.0), (1e-6, 0.0), (1.5e-6, 20.0)])
    }

    #[test]
    fn names_that_somebody_gave_stay_outside() {
        let evil = "x\n.control\nshell touch /tmp/no\n.endc\n";
        let own = circuit(vec![
            part("V1", [evil, "GND"], Element::Voltage(plug())),
            part(evil, [evil, "GND"], resistor(50.0)),
        ]);
        let netlist = Netlist::new(&own, &TRANSIENT).unwrap();
        assert_eq!(
            netlist.text,
            "* pcbcraft\n\
             vs1 n1 0 PWL(0e0 0e0 1e-6 0e0 1.5e-6 2e1)\n\
             vi2 n1 m2 DC 0\n\
             r2 m2 0 5e1\n\
             .tran 1e-7 1e-4 0 1e-7\n\
             .options reltol=1e-4 abstol=1e-9 chgtol=1e-11\n\
             .end\n"
        );
    }

    #[test]
    fn losses_are_in_series() {
        let cap = Element::Capacitor {
            farads: 8e-6,
            curve: None,
            esr: Some(5e-3),
            esl: Some(1e-9),
            start: Some(12.0),
        };
        let coil = Element::Inductor {
            henries: 1e-6,
            resistance: Some(0.05),
            start: None,
        };
        let own = circuit(vec![
            part("C1", ["A", "GND"], cap),
            part("L1", ["A", "GND"], coil),
        ]);
        let text = Netlist::new(&own, &TRANSIENT).unwrap().text;
        for wanted in [
            "rs1 m1 x1 5e-3\nls1 x1 y1 1e-9\nc1 y1 0 8e-6 ic=1.2e1\n",
            "rs2 m2 x2 5e-2\nl2 x2 0 1e-6\n",
            " uic\n",
        ] {
            assert!(text.contains(wanted), "{wanted}\n{text}");
        }
        // Over frequency there is no beginning.
        let sweep = Sweep {
            from: 1e3,
            to: 1e6,
            points: Points::PerDecade(10),
        };
        let analysis = Analysis::Impedance {
            into: "A".into(),
            from: "GND".into(),
            sweep,
        };
        let text = Netlist::new(&own, &analysis).unwrap().text;
        assert!(!text.contains("ic="), "{text}");
        assert!(
            text.contains("iz 0 n1 DC 0 AC 1\n.ac dec 10 1e3 1e6\n"),
            "{text}"
        );
    }

    #[test]
    fn a_bead_is_a_core_a_winding_and_a_capacitance() {
        let bead = Element::Bead {
            ohms: 600.0,
            resistance: Some(0.4),
        };
        let own = circuit(vec![part("FB1", ["A", "GND"], bead)]);
        let text = Netlist::new(&own, &TRANSIENT).unwrap().text;
        let wanted = "rp1 m1 0 6e2\ncp1 m1 0 6e-13\nrs1 m1 x1 4e-1\nl1 x1 0 1.9098";
        assert!(text.contains(wanted), "{wanted}\n{text}");
    }

    #[test]
    fn a_source_has_its_last_value_over_frequency() {
        let own = circuit(vec![
            part("V1", ["A", "GND"], Element::Voltage(plug())),
            part("V2", ["B", "GND"], Element::Voltage(plug())),
            part("R1", ["A", "B"], resistor(1.0)),
        ]);
        let sweep = Sweep {
            from: 1.0,
            to: 10.0,
            points: Points::PerDecade(1),
        };
        let analysis = Analysis::Gain { source: 1, sweep };
        let text = Netlist::new(&own, &analysis).unwrap().text;
        assert!(
            text.contains("vs1 n1 0 DC 2e1\nvs2 n3 0 DC 2e1 AC 1\n"),
            "{text}"
        );
    }

    #[test]
    fn a_clamp_conducts_backwards_above_its_voltage() {
        let mut diode = Diode {
            forward: Some((3.0, 0.02)),
            breakdown: Some(Breakdown {
                volts: 26.0,
                ohms: Some(0.5),
                known_to: None,
                beyond: Beyond::Straight,
            }),
            capacitance: Some(1e-9),
        };
        let clamp = |diode: &Diode| part("D1", ["GND", "A"], Element::Diode(diode.clone()));
        let written = |diode: &Diode| {
            let leak = part("R1", ["A", "GND"], resistor(1e6));
            let own = circuit(vec![clamp(diode), leak]);
            Netlist::new(&own, &TRANSIENT).unwrap().text
        };
        let text = written(&diode);
        let wanted = "b1 n2 m1 I = v(n2,m1) > 2.6e1 ? (v(n2,m1) - 2.6e1) / 5e-1 : 0\n";
        assert!(text.contains(wanted), "{text}");
        assert!(text.contains("cj1 m1 n2 1e-9"), "{text}");
        // exp(28) is about 1.4e12.
        assert!(text.contains("IS=1.38"), "{text}");
        assert!(text.contains(" RS=5e-3)"), "{text}");
        diode.forward = None;
        let text = written(&diode);
        let wanted = "/ 5e-1 : (v(n2,m1) < -2.6e1 ? (v(n2,m1) + 2.6e1) / 5e-1 : 0)\n";
        assert!(text.contains(wanted) && !text.contains("dm1"), "{text}");
        // Beyond 4 A, which are 28 V, it goes on in another way.
        diode.breakdown.as_mut().unwrap().known_to = Some(4.0);
        assert_eq!(written(&diode), text);
        let leak = part("R1", ["A", "GND"], resistor(1e6));
        let own = circuit(vec![clamp(&diode), leak])
            .with_clamps(&[("D1".into(), Beyond::Steep), ("R1".into(), Beyond::Flat)]);
        let text = Netlist::new(&own, &TRANSIENT).unwrap().text;
        for wanted in [
            "b1 n2 m1 I = v(n2,m1) > 2.6e1 ? (v(n2,m1) > 2.8e1 ? (v(n2,m1) - 2.8e1) / 1e0 + 4e0 : (v(n2,m1) - 2.6e1) / 5e-1)",
            " : (v(n2,m1) < -2.6e1 ? (v(n2,m1) < -2.8e1 ? (v(n2,m1) + 2.8e1) / 1e0 - 4e0 : (v(n2,m1) + 2.6e1) / 5e-1) : 0)\n",
        ] {
            assert!(text.contains(wanted), "{text}");
        }
        // At rest nothing goes through it.
        let error = circuit(vec![clamp(&diode)]).check(true).unwrap_err();
        assert!(error.to_string().contains("no direct current"), "{error}");
    }

    #[test]
    fn a_transistor_has_its_diode_the_right_way_round() {
        let text = |channel, charge| {
            let mut element = mosfet(channel);
            if let Element::Mosfet(own) = &mut element {
                own.gate = charge;
            }
            let own = circuit(vec![
                Part {
                    gate: Some("G".into()),
                    ..part("Q1", ["D", "GND"], element)
                },
                part("R1", ["G", "D"], resistor(1.0)),
            ]);
            Netlist::new(&own, &TRANSIENT).unwrap().text
        };
        let charge = GateCharge {
            to_source: 9e-10,
            to_drain: 1e-10,
        };
        let n = text(Channel::N, Some(charge));
        for wanted in [
            "vi1 n1 m1 DC 0\nmq1 m1 n3 0 0 mm1\n",
            ".model mm1 nmos(LEVEL=1 VTO=2e0 KP=2.5e0 IS=1e-30)\n",
            "d1 0 m1 dm1\n",
            "cs1 n3 0 9e-10\ncd1 n3 m1 1e-10\n",
        ] {
            assert!(n.contains(wanted), "{wanted}\n{n}");
        }
        let p = text(Channel::P, None);
        assert!(p.contains("pmos(LEVEL=1 VTO=-2e0"), "{p}");
        assert!(p.contains("d1 m1 0 dm1\n") && !p.contains("cs1"), "{p}");
    }

    #[test]
    fn messages_get_the_names_back() {
        let own = circuit(vec![
            part("R7", ["GND", "/Power/VIN"], resistor(1.0)),
            part("C1", ["/Power/VIN", "GND"], capacitor(1e-6)),
        ]);
        let netlist = Netlist::new(&own, &TRANSIENT).unwrap();
        assert_eq!(
            netlist.readable("singular matrix: check node n2, r1 or vi2#branch, n9"),
            "singular matrix: check node /Power/VIN, R7 or C1#branch, n9"
        );
    }
}
