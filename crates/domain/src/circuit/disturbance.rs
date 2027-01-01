//! What a supply, a hand, or a line beside it does to a port, as parts of a
//! circuit. The waveforms are those that the standards describe. The generators
//! are models of them and not calibrated ones, and no result proves that a
//! product passes a test.

use super::{Drive, Element, Part};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Disturbance {
    /// The supply goes to another voltage for a while and comes back. Without one
    /// a contact opens, and nothing flows back into the supply.
    Dip { to: Option<f64>, time: f64 },
    /// The contact discharge of a charged person. A minus sign turns it around.
    Discharge { volts: f64 },
    /// What a lightning stroke nearby leaves on a long cable.
    Surge { volts: f64, path: SurgePath },
    /// The pulses of a burst, as a relay or a motor makes them on a line beside the
    /// cable.
    Burst {
        volts: f64,
        pulses: u32,
        period: f64,
        /// Between the line beside it and the wires of the cable. Without it 33 nF
        /// of a network in the supply, or [`THIN_CABLE_FARADS`].
        farads: Option<f64>,
    },
}

/// What a clamp around a thin cable has to its wires. Around a thick one it is up
/// to ten times as much.
pub const THIN_CABLE_FARADS: f64 = 100e-12;

/// Between what a surge comes, which decides how much current it brings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurgePath {
    /// The two lines of a supply.
    Lines,
    /// A line of a supply and the earth.
    Earth,
    /// A line for signals.
    Signal,
}

/// Where a disturbance comes in.
#[derive(Debug, Clone, PartialEq)]
pub struct Port {
    pub net: String,
    /// The net on which the current goes back.
    pub back: String,
    pub supply: Option<Supply>,
}

/// What feeds a port when nothing disturbs it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Supply {
    pub volts: f64,
    /// Of the source and its cable.
    pub ohms: f64,
}

/// Before the names of its parts and nets.
const PREFIX: &str = "event ";

/// The way from the supply to the port.
const FEED: &str = "feed";

/// How long the supply takes to go down and up.
const DIP_EDGE: f64 = 1e-6;

/// Rise time, decay, and share of the first and the second current of a
/// discharge of 4 kV, in seconds and amperes.
const DISCHARGE: [(f64, f64, f64); 2] = [(1.1e-9, 2e-9, 16.6), (12e-9, 37e-9, 9.3)];
const DISCHARGE_VOLTS: f64 = 4e3;

/// Rise time and decay of a pulse of a burst, and the factor that brings its peak
/// to the level.
const BURST: (f64, f64, f64) = (3.5e-9, 51e-9, 0.92);

/// Of the leads in the generator of a surge. Without any the simulator gives up.
const LEAD_OHMS: f64 = 1e-3;

/// By how much more than its peak the source of a surge is charged.
const SURGE_CHARGE: f64 = 1.082;

impl SurgePath {
    /// The resistance that the standard gives for the whole way.
    pub fn ohms(self) -> f64 {
        match self {
            Self::Lines => 2.0,
            Self::Earth => 12.0,
            Self::Signal => 42.0,
        }
    }

    /// The capacitor and the resistor between generator and port.
    fn coupling(self) -> (f64, f64) {
        match self {
            Self::Lines => (18e-6, LEAD_OHMS),
            Self::Earth => (9e-6, 10.0),
            Self::Signal => (0.5e-6, 40.0),
        }
    }

    /// What the generator has in series. The capacitor between the lines takes
    /// some of the current, and the standard wants its value behind it.
    fn series(self) -> f64 {
        match self {
            Self::Lines => 0.75,
            Self::Earth | Self::Signal => 0.941,
        }
    }
}

impl Disturbance {
    /// The standard that describes the waveform.
    pub fn standard(&self) -> &'static str {
        match self {
            Self::Dip { .. } => "IEC 61000-4-29",
            Self::Discharge { .. } => "IEC 61000-4-2",
            Self::Surge { .. } => "IEC 61000-4-5",
            Self::Burst { .. } => "IEC 61000-4-4",
        }
    }

    /// Whether a part has the name of one that a generator is made of.
    pub fn is_part(name: &str) -> bool {
        name.starts_with(PREFIX)
    }

    /// Whether a pulse comes out of this part, and not what feeds the port.
    pub(super) fn is_generator(name: &str) -> bool {
        name.strip_prefix(PREFIX).is_some_and(|own| own != FEED)
    }

    /// How long it takes to see what it does.
    pub fn duration(&self) -> f64 {
        match self {
            Self::Dip { time, .. } => 3.0 * time,
            Self::Discharge { .. } => 200e-9,
            Self::Surge { .. } => 120e-6,
            Self::Burst { pulses, period, .. } => f64::from(*pulses) * period,
        }
    }

    /// The longest step of the calculation.
    pub fn step(&self) -> f64 {
        match self {
            Self::Dip { time, .. } => time / 1000.0,
            Self::Discharge { .. } => 0.1e-9,
            Self::Surge { .. } => 50e-9,
            Self::Burst { period, .. } => period / 1000.0,
        }
    }

    /// The same with the other sign, when there is one.
    pub fn turned(&self) -> Option<Self> {
        let mut own = *self;
        match &mut own {
            Self::Dip { .. } => return None,
            Self::Discharge { volts } | Self::Surge { volts, .. } | Self::Burst { volts, .. } => {
                *volts = -*volts;
            }
        }
        Some(own)
    }

    /// The generator, with the supply of the port. It begins at the time 0, and
    /// at rest it changes nothing.
    pub fn parts(&self, port: &Port) -> Vec<Part> {
        let mut own = Vec::new();
        let mut add = |name: &str, nets: [&str; 2], element: Element| {
            own.push(Part {
                name: format!("{PREFIX}{name}"),
                nets: nets.map(|net| match net.strip_prefix('*') {
                    Some(inner) => format!("{PREFIX}{inner}"),
                    None => net.to_string(),
                }),
                gate: None,
                element,
                as_written: false,
            });
        };
        let (net, back) = (port.net.as_str(), port.back.as_str());
        let resistor = |ohms| Element::Resistor { ohms };
        let capacitor = |farads, ohms| Element::Capacitor {
            farads,
            curve: None,
            esr: Some(ohms),
            esl: Some(0.0),
            start: None,
        };
        let coil = |henries, ohms| Element::Inductor {
            henries,
            resistance: Some(ohms),
            start: None,
        };
        if let Some(Supply { volts, ohms }) = port.supply {
            let away = |to: f64, time: f64| {
                Drive::Points(vec![
                    (0.0, volts),
                    (DIP_EDGE, to),
                    (time, to),
                    (time + DIP_EDGE, volts),
                ])
            };
            let drive = match self {
                Self::Dip { to: Some(to), time } => away(*to, *time),
                _ => Drive::Constant(volts),
            };
            add("supply", ["*supply", back], Element::Voltage(drive));
            // The generator of a pulse is kept out of the supply by a coil, so
            // that all of it goes into the product.
            let line = match self {
                Self::Dip { to: Some(_), .. } => resistor(ohms),
                Self::Dip { to: None, time } => Element::Contact {
                    ohms,
                    open: (0.0, *time),
                    edge: DIP_EDGE,
                },
                _ => coil(1.5e-3, ohms),
            };
            add(FEED, ["*supply", net], line);
        }
        match self {
            Self::Dip { .. } => {}
            Self::Discharge { volts } => {
                let points = discharge(volts / DISCHARGE_VOLTS);
                // Out of the pin of the return, and into that of the port.
                let current = Element::Current(Drive::Points(points));
                add("discharge", [back, net], current);
                // The network of the generator: a port that takes nothing is
                // charged up to about its voltage.
                add("generator", [net, back], capacitor(150e-12, 330.0));
            }
            Self::Surge { volts, path } => {
                // An empty capacitor behind a step gives the same wave as a
                // charged one, and leaves the rest of the circuit at rest.
                let step = vec![(0.0, 0.0), (1e-9, volts * SURGE_CHARGE)];
                add(
                    "charge",
                    ["*high", back],
                    Element::Voltage(Drive::Points(step)),
                );
                add("store", ["*high", "*wave"], capacitor(6.038e-6, LEAD_OHMS));
                add("tail", ["*wave", back], resistor(25.105));
                add("front", ["*wave", "*bent"], coil(10.37e-6, LEAD_OHMS));
                add("series", ["*bent", "*out"], resistor(path.series()));
                add("across", ["*out", back], resistor(19.8));
                let (farads, ohms) = path.coupling();
                add("coupling", ["*out", net], capacitor(farads, ohms));
            }
            Self::Burst {
                volts,
                pulses,
                period,
                farads,
            } => {
                let points = burst(*volts, *pulses, *period);
                add(
                    "pulses",
                    ["*high", back],
                    Element::Voltage(Drive::Points(points)),
                );
                let usual = match port.supply {
                    Some(_) => 33e-9,
                    None => THIN_CABLE_FARADS,
                };
                let farads = farads.unwrap_or(usual);
                add("coupling", ["*high", net], capacitor(farads, 50.0));
            }
        }
        own
    }
}

/// A pulse that rises and falls smoothly, with a peak of 1.
fn pulse(time: f64, rise: f64, decay: f64) -> f64 {
    const STEEPNESS: f64 = 1.8;
    let peak = (-(rise / decay) * (STEEPNESS * decay / rise).powf(1.0 / STEEPNESS)).exp();
    let share = (time / rise).powf(STEEPNESS);
    share / (1.0 + share) * (-time / decay).exp() / peak
}

/// Times that are close where a pulse is fast: up to each limit in such steps.
fn times(stretches: &[(f64, f64)]) -> Vec<f64> {
    let mut times = vec![0.0];
    let mut from = 0.0;
    for (to, step) in stretches {
        let count = ((to - from) / step).round() as u32;
        times.extend((1..=count).map(|index| from + step * f64::from(index)));
        from = *to;
    }
    times
}

fn discharge(factor: f64) -> Vec<(f64, f64)> {
    let current = |time: f64| -> f64 {
        let parts = DISCHARGE.iter();
        parts
            .map(|(rise, decay, amperes)| amperes * pulse(time, *rise, *decay))
            .sum()
    };
    let times = times(&[(5e-9, 0.1e-9), (20e-9, 0.5e-9), (200e-9, 3e-9)]);
    let points = times.into_iter();
    let mut points: Vec<_> = points.map(|time| (time, factor * current(time))).collect();
    // The generator is empty now. A rest of the current would charge what has no
    // way to the ground for as long as somebody looks.
    points.push((203e-9, 0.0));
    points
}

fn burst(volts: f64, pulses: u32, period: f64) -> Vec<(f64, f64)> {
    let (rise, decay, factor) = BURST;
    let mut own = times(&[(20e-9, 0.5e-9), (100e-9, 4e-9), (400e-9, 20e-9)]);
    own.retain(|time| *time < period * 0.9);
    let train = (0..pulses).flat_map(|number| {
        let start = f64::from(number) * period;
        let last = own.len() - 1;
        own.iter().enumerate().map(move |(index, time)| {
            let value = if index == last {
                0.0
            } else {
                volts * factor * pulse(*time, rise, decay)
            };
            (start + time, value)
        })
    });
    train.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value at a time, on a straight line between two points.
    fn at(points: &[(f64, f64)], time: f64) -> f64 {
        let after = points.partition_point(|own| own.0 < time);
        let ((t0, v0), (t1, v1)) = (points[after - 1], points[after]);
        v0 + (v1 - v0) * (time - t0) / (t1 - t0)
    }

    fn peak(points: &[(f64, f64)]) -> f64 {
        points.iter().map(|own| own.1).fold(0.0, f64::max)
    }

    /// When the value first reaches a share of the peak, and when it last has it.
    fn between(points: &[(f64, f64)], share: f64) -> (f64, f64) {
        let level = peak(points) * share;
        let above = || points.iter().filter(|own| own.1 >= level);
        (above().next().unwrap().0, above().next_back().unwrap().0)
    }

    #[test]
    fn a_discharge_has_the_currents_of_the_standard() {
        let points = discharge(1.0);
        // 15 A at 4 kV within 15 %, 8 A after 30 ns and 4 A after 60 ns within 30 %.
        assert!((12.75..17.25).contains(&peak(&points)), "{}", peak(&points));
        assert!((5.6..10.4).contains(&at(&points, 30.8e-9)));
        assert!((2.8..5.2).contains(&at(&points, 60.8e-9)));
        // From 10 to 90 % in 0.6 to 1 ns.
        let rise = between(&points, 0.9).0 - between(&points, 0.1).0;
        assert!((0.55e-9..1.05e-9).contains(&rise), "{rise:e}");
        let turned = Disturbance::Discharge { volts: 2e3 }.turned().unwrap();
        assert_eq!(turned, Disturbance::Discharge { volts: -2e3 });
        assert_eq!(turned.turned().unwrap().turned(), Some(turned));
        // What 150 pF have at 4 kV, and nothing after that.
        let steps = points.windows(2);
        let areas = steps.map(|own| (own[1].0 - own[0].0) * (own[0].1 + own[1].1) / 2.0);
        let charge: f64 = areas.sum();
        assert!((0.4e-6..0.8e-6).contains(&charge), "{charge:e}");
        assert_eq!(points[points.len() - 1].1, 0.0);
    }

    #[test]
    fn a_pulse_of_a_burst_takes_5_and_50_nanoseconds() {
        let points = burst(1000.0, 2, 10e-6);
        let first: Vec<_> = points.iter().copied().filter(|own| own.0 < 5e-6).collect();
        assert!((peak(&first) - 1000.0).abs() < 10.0);
        let rise = between(&first, 0.9).0 - between(&first, 0.1).0;
        assert!((3.5e-9..6.5e-9).contains(&rise), "{rise:e}");
        let (from, to) = between(&first, 0.5);
        assert!((35e-9..65e-9).contains(&(to - from)), "{:e}", to - from);
        assert!(points.windows(2).all(|pair| pair[1].0 > pair[0].0));
        assert_eq!(at(&points, 9.9e-6), 0.0);
        assert!((at(&points, 10.01e-6) - at(&points, 0.01e-6)).abs() < 1e-6);
    }

    #[test]
    fn a_supply_is_there_when_nothing_happens() {
        let port = Port {
            net: "VIN".into(),
            back: "GND".into(),
            supply: Some(Supply {
                volts: 24.0,
                ohms: 0.1,
            }),
        };
        let open = Disturbance::Dip {
            to: None,
            time: 2e-3,
        };
        let parts = open.parts(&port);
        assert_eq!(parts[0].element, Element::Voltage(Drive::Constant(24.0)));
        let contact = Element::Contact {
            ohms: 0.1,
            open: (0.0, 2e-3),
            edge: DIP_EDGE,
        };
        assert_eq!(parts[1].element, contact);
        let dip = Disturbance::Dip {
            to: Some(0.0),
            time: 2e-3,
        };
        let parts = dip.parts(&port);
        assert_eq!(parts.len(), 2);
        let Element::Voltage(Drive::Points(points)) = &parts[0].element else {
            panic!("{parts:?}");
        };
        assert_eq!((points[0].1, points[1].1, points[3].1), (24.0, 0.0, 24.0));
        assert_eq!(dip.turned(), None);
        let without = Port {
            supply: None,
            ..port
        };
        let burst = Disturbance::Burst {
            farads: None,
            volts: 1e3,
            pulses: 3,
            period: 1e-5,
        };
        let names: Vec<_> = burst
            .parts(&without)
            .into_iter()
            .map(|own| own.name)
            .collect();
        assert_eq!(names, ["event pulses", "event coupling"]);
    }
}
