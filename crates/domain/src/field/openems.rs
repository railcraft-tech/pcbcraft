//! Waves on a board as the file of openEMS, and the signals that it writes.

use std::f64::consts::PI;
use std::fmt::Write;

use thiserror::Error;

use super::Slab;

/// In a vacuum, in millimetres per second.
const LIGHT: f64 = 299_792_458_000.0;
/// Of a vacuum, in farads per metre.
const VACUUM: f64 = 8.854_187_812_8e-12;
/// What FR4 turns into heat.
pub const LOSS_TANGENT: f64 = 0.02;

/// Cells at each side that take up the waves that leave. Above and below, a
/// simpler edge will do. At the sides it would keep the charge of the planes.
pub const ABSORBING: usize = 8;

/// The name of the input file.
pub const CASE: &str = "case.xml";

/// From and to along each axis. Both can be the same.
pub type Block = [(f64, f64); 3];

/// Where a signal goes in and out: a resistor between a pad and the copper that
/// it is measured against.
#[derive(Debug, Clone, PartialEq)]
pub struct WavePort {
    pub block: Block,
    /// The pad is the upper end.
    pub is_pad_up: bool,
}

/// Copper sheets in a box of insulation and air. The first port sends.
#[derive(Debug, Clone, Default)]
pub struct Waves {
    /// Where the lines of the grid are along each axis, in millimetres. Along
    /// the first two it has [`ABSORBING`] more at each end.
    pub lines: [Vec<f64>; 3],
    pub slabs: Vec<Slab>,
    pub metal: Vec<Block>,
    pub ports: Vec<WavePort>,
    pub ohms: f64,
    /// The highest frequency of the pulse.
    pub hertz: f64,
    /// How long a wave takes from the first port to the last, about.
    pub travel_seconds: f64,
}

/// What a probe measured: seconds, and volts or amperes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Signal {
    pub times: Vec<f64>,
    pub values: Vec<f64>,
}

/// A complex number.
pub type Phasor = (f64, f64);

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("openEMS wrote a signal that cannot be read: {0}")]
pub struct SignalError(String);

impl Waves {
    pub fn cells(&self) -> usize {
        self.lines.iter().map(Vec::len).product()
    }

    /// The longest step in time with which the calculation is stable.
    pub fn step_seconds(&self) -> f64 {
        let smallest = |own: &Vec<f64>| {
            let sizes = own.windows(2).map(|pair| pair[1] - pair[0]);
            sizes.fold(f64::INFINITY, f64::min)
        };
        let sum: f64 = self.lines.iter().map(|own| smallest(own).powi(-2)).sum();
        1.0 / (LIGHT * sum.sqrt())
    }

    /// How many steps it takes about: the pulse, and a few times to and fro. A
    /// scene that rings, as with a slot in a plane, takes some times as many.
    pub fn steps(&self) -> f64 {
        let pulse = 18.0 / (PI * self.hertz);
        (pulse + 6.0 * self.travel_seconds) / self.step_seconds()
    }

    /// The names of the files with the voltage and the current of a port.
    pub fn probes(port: usize) -> [String; 2] {
        ["ut", "it"].map(|own| format!("{own}{}", port + 1))
    }

    pub fn xml(&self) -> String {
        let mut own = String::new();
        let half = self.hertz / 2.0;
        // Resonances take longer than a pulse, but not forever. openEMS looks at
        // the energy every few seconds, so at 1e-4 a busy computer stopped while
        // the signals still changed the result. At 1e-5 all runs agree.
        let most = (self.steps() * 6.0).ceil();
        let mut add = |text: String| own.push_str(&text);
        add(format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<openEMS>\n<FDTD NumberOfTimesteps=\"{most}\" endCriteria=\"1e-5\" f_max=\"{}\">\n<Excitation Type=\"0\" f0=\"{half}\" fc=\"{half}\"/>\n<BoundaryCond xmin=\"PML_{ABSORBING}\" xmax=\"PML_{ABSORBING}\" ymin=\"PML_{ABSORBING}\" ymax=\"PML_{ABSORBING}\" zmin=\"2\" zmax=\"2\"/>\n</FDTD>\n<ContinuousStructure CoordSystem=\"0\">\n<RectilinearGrid DeltaUnit=\"0.001\" CoordSystem=\"0\">\n",
            self.hertz
        ));
        for (axis, lines) in ["X", "Y", "Z"].iter().zip(&self.lines) {
            let places: Vec<String> = lines.iter().map(|at| format!("{at:.6}")).collect();
            add(format!(
                "<{axis}Lines Qty=\"{}\">{}</{axis}Lines>\n",
                lines.len(),
                places.join(",")
            ));
        }
        add("</RectilinearGrid>\n<BackgroundMaterial Epsilon=\"1\" Mue=\"1\" Kappa=\"0\" Sigma=\"0\"/>\n<ParameterSet/>\n<Properties>\n".into());
        let across = [0, 1].map(|axis| ends(&self.lines[axis]));
        for (index, slab) in self.slabs.iter().enumerate() {
            // openEMS knows a conductivity and not a tangent. It is right in the
            // middle of the band.
            let kappa = 2.0 * PI * half * VACUUM * slab.epsilon * LOSS_TANGENT;
            let block = [across[0], across[1], (slab.bottom, slab.top)];
            add(format!(
                "<Material Name=\"slab{index}\" Isotropy=\"1\"><Property Epsilon=\"{}\" Mue=\"1\" Kappa=\"{kappa:e}\" Sigma=\"0\"/><Weight Epsilon=\"1\" Mue=\"1\" Kappa=\"1\" Sigma=\"1\" Density=\"1\"/><Primitives>{}</Primitives></Material>\n",
                slab.epsilon,
                boxes(1, [&block])
            ));
        }
        add(format!(
            "<Metal Name=\"copper\"><Primitives>{}</Primitives></Metal>\n",
            boxes(10, &self.metal)
        ));
        for (index, port) in self.ports.iter().enumerate() {
            self.port(index, port, &mut add);
        }
        add("</Properties>\n</ContinuousStructure>\n</openEMS>\n".into());
        own
    }

    fn port(&self, index: usize, port: &WavePort, add: &mut impl FnMut(String)) {
        let number = index + 1;
        let block = port.block;
        let sign = if port.is_pad_up { 1 } else { -1 };
        add(format!(
            "<LumpedElement Name=\"r{number}\" Direction=\"2\" Caps=\"1\" R=\"{}\"><Primitives>{}</Primitives></LumpedElement>\n",
            self.ohms,
            boxes(5, [&block])
        ));
        if index == 0 {
            add(format!(
                "<Excitation Name=\"e{number}\" Number=\"0\" Type=\"0\" Excite=\"0,0,{}\"><Primitives>{}</Primitives></Excitation>\n",
                -sign,
                boxes(5, [&block])
            ));
        }
        let [voltage, current] = Self::probes(index);
        let middle = [0, 1].map(|axis| {
            let at = (block[axis].0 + block[axis].1) / 2.0;
            let at = nearest(&self.lines[axis], at);
            (at, at)
        });
        let line = [middle[0], middle[1], block[2]];
        add(format!(
            "<ProbeBox Name=\"{voltage}\" Number=\"0\" Type=\"0\" Weight=\"{}\" NormDir=\"-1\"><Primitives>{}</Primitives></ProbeBox>\n",
            -sign,
            boxes(0, [&line])
        ));
        // Around the resistor, through the middles of the cells beside it.
        let around = |axis: usize| {
            let lines = &self.lines[axis];
            let (first, last) = (
                position(lines, block[axis].0),
                position(lines, block[axis].1),
            );
            let before = first.saturating_sub(1);
            let after = (last + 1).min(lines.len() - 1);
            (
                (lines[before] + lines[first]) / 2.0,
                (lines[last] + lines[after]) / 2.0,
            )
        };
        let (low, high) = (
            position(&self.lines[2], block[2].0),
            position(&self.lines[2], block[2].1),
        );
        let half = (low + high) / 2;
        let height = (self.lines[2][half] + self.lines[2][(half + 1).min(high)]) / 2.0;
        let around = [around(0), around(1), (height, height)];
        add(format!(
            "<ProbeBox Name=\"{current}\" Number=\"0\" Type=\"1\" Weight=\"{sign}\" NormDir=\"2\"><Primitives>{}</Primitives></ProbeBox>\n",
            boxes(0, [&around])
        ));
    }

    /// How much of the wave from the first port comes back out of each, at a
    /// frequency. `signals` are the voltage and the current of each port.
    pub fn scattering(&self, signals: &[[Signal; 2]], hertz: f64) -> Vec<Phasor> {
        let waves: Vec<(Phasor, Phasor)> = signals
            .iter()
            .map(|own| {
                let [volts, amps] = own.each_ref().map(|signal| signal.at(hertz));
                let drop = (amps.0 * self.ohms, amps.1 * self.ohms);
                (
                    ((volts.0 + drop.0) / 2.0, (volts.1 + drop.1) / 2.0),
                    ((volts.0 - drop.0) / 2.0, (volts.1 - drop.1) / 2.0),
                )
            })
            .collect();
        let sent = waves[0].0;
        waves.iter().map(|(_, back)| ratio(*back, sent)).collect()
    }
}

/// The even line that does the same as what is between two ports.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Between {
    pub seconds: f64,
    pub ohms: f64,
}

/// From S11 and S21 between resistors of `ohms`, at a frequency at which the way
/// is short for a wave. The phase of S21 alone is no delay: when the line has
/// another impedance than the resistors, it also has what goes to and fro.
pub fn line_between(back: Phasor, through: Phasor, ohms: f64, hertz: f64) -> Option<Between> {
    let sent = ratio((1.0, 0.0), through);
    let returned = ratio(back, through);
    // The loss is a conductivity here, which at a low frequency counts for much.
    let leak = -returned.0;
    let coil = (sent.1 + returned.1) / (1.0 + leak);
    let plate = sent.1 - returned.1 - coil * leak;
    // Noise in the place of a line.
    if !(coil > 0.0 && plate > 0.0) {
        return None;
    }
    let turn = (coil * plate).sqrt().atan2(sent.0 - leak);
    Some(Between {
        seconds: turn / (2.0 * PI * hertz),
        ohms: ohms * (coil / plate).sqrt(),
    })
}

fn ends(lines: &[f64]) -> (f64, f64) {
    (lines[0], lines[lines.len() - 1])
}

/// The number of the line that is nearest to a place.
pub fn position(lines: &[f64], at: f64) -> usize {
    let above = lines.partition_point(|line| *line < at);
    let below = above.saturating_sub(1);
    match lines.get(above) {
        Some(line) if line - at < at - lines[below] => above,
        Some(_) if above == 0 => 0,
        _ => below,
    }
}

pub fn nearest(lines: &[f64], at: f64) -> f64 {
    lines[position(lines, at)]
}

fn boxes<'a>(priority: u8, blocks: impl IntoIterator<Item = &'a Block>) -> String {
    let mut own = String::new();
    for [x, y, z] in blocks {
        write!(
            own,
            "<Box Priority=\"{priority}\"><P1 X=\"{:.6}\" Y=\"{:.6}\" Z=\"{:.6}\"/><P2 X=\"{:.6}\" Y=\"{:.6}\" Z=\"{:.6}\"/></Box>",
            x.0, y.0, z.0, x.1, y.1, z.1
        )
        .expect("a string");
    }
    own
}

fn ratio(a: Phasor, b: Phasor) -> Phasor {
    let size = b.0 * b.0 + b.1 * b.1;
    (
        (a.0 * b.0 + a.1 * b.1) / size,
        (a.1 * b.0 - a.0 * b.1) / size,
    )
}

pub fn magnitude(own: Phasor) -> f64 {
    own.0.hypot(own.1)
}

pub fn decibels(own: Phasor) -> f64 {
    20.0 * magnitude(own).max(1e-10).log10()
}

impl Signal {
    /// A file of a probe: lines with a time and one or more values. Of more than
    /// one value it takes the first.
    pub fn parse(text: &str) -> Result<Self, SignalError> {
        let mut own = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('%') {
                continue;
            }
            let mut words = line.split_whitespace().map(str::parse);
            let (Some(Ok(time)), Some(Ok(value))) = (words.next(), words.next()) else {
                return Err(SignalError(line.chars().take(60).collect()));
            };
            own.times.push(time);
            own.values.push(value);
        }
        if own.times.len() < 2 {
            return Err(SignalError("it is empty".into()));
        }
        Ok(own)
    }

    /// Its part at one frequency.
    pub fn at(&self, hertz: f64) -> Phasor {
        let turn = |index: usize| {
            let (sin, cos) = (-2.0 * PI * hertz * self.times[index]).sin_cos();
            (self.values[index] * cos, self.values[index] * sin)
        };
        let mut sum = (0.0, 0.0);
        let mut before = turn(0);
        for index in 1..self.times.len() {
            let here = turn(index);
            let half = (self.times[index] - self.times[index - 1]) / 2.0;
            sum.0 += (before.0 + here.0) * half;
            sum.1 += (before.1 + here.1) * half;
            before = here;
        }
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waves() -> Waves {
        Waves {
            lines: [
                vec![0.0, 1.0, 2.0, 3.0],
                vec![0.0, 0.5, 1.0],
                vec![-1.0, 0.0, 0.1, 0.2, 1.0],
            ],
            slabs: vec![Slab {
                bottom: 0.0,
                top: 0.2,
                epsilon: 4.0,
            }],
            metal: vec![[(0.0, 3.0), (0.5, 0.5), (0.2, 0.2)]],
            ports: vec![
                WavePort {
                    block: [(1.0, 1.0), (0.5, 0.5), (0.0, 0.2)],
                    is_pad_up: true,
                },
                WavePort {
                    block: [(2.0, 2.0), (0.5, 0.5), (0.0, 0.2)],
                    is_pad_up: false,
                },
            ],
            ohms: 50.0,
            hertz: 5e9,
            travel_seconds: 1e-11,
        }
    }

    #[test]
    fn the_file_has_the_grid_the_copper_and_the_ports() {
        let own = waves();
        assert_eq!(own.cells(), 60);
        // 0.1 mm in the smallest direction: about a third of a picosecond.
        assert!((own.step_seconds() - 3.26e-13).abs() < 5e-15);
        let xml = own.xml();
        assert!(
            xml.contains("<ZLines Qty=\"5\">-1.000000,0.000000,0.100000"),
            "{xml}"
        );
        assert_eq!(xml.matches("<LumpedElement").count(), 2);
        // Only the first sends, and from the pad down.
        assert_eq!(xml.matches("<Excitation Name").count(), 1);
        assert!(xml.contains("Excite=\"0,0,-1\""));
        assert!(xml.contains("Name=\"ut2\" Number=\"0\" Type=\"0\" Weight=\"1\""));
        let current = "Name=\"it1\" Number=\"0\" Type=\"1\" Weight=\"1\" NormDir=\"2\"><Primitives><Box Priority=\"0\"><P1 X=\"0.500000\" Y=\"0.250000\" Z=\"0.150000\"/>";
        assert!(xml.contains(current), "{xml}");
    }

    #[test]
    fn a_matched_line_sends_nothing_back() {
        let own = waves();
        let pulse = |delay: f64, size: f64| {
            let times: Vec<f64> = (0..4000).map(|step| f64::from(step) * 1e-12).collect();
            let shape = |time: &f64| {
                let own = (time - 1e-9 - delay) / 1e-10;
                size * (-own * own).exp()
            };
            Signal {
                values: times.iter().map(shape).collect(),
                times,
            }
        };
        let signals = [
            [pulse(0.0, 1.0), pulse(0.0, 0.02)],
            [pulse(1e-10, 0.5), pulse(1e-10, -0.01)],
        ];
        let back = own.scattering(&signals, 1e9);
        assert!(magnitude(back[0]) < 1e-9);
        assert!((magnitude(back[1]) - 0.5).abs() < 1e-6);
        assert!((decibels(back[1]) + 6.02).abs() < 0.01);
        // A tenth of a nanosecond is 36 degrees at 1 GHz.
        let degrees = back[1].1.atan2(back[1].0).to_degrees();
        assert!((degrees + 36.0).abs() < 0.01, "{degrees}");
    }

    /// S11 and S21 of an even line between two resistors of 50 ohms. `leak` is
    /// what goes through its insulation, as a share of what its capacitance takes.
    fn scattered(ohms: f64, seconds: f64, leak: f64, hertz: f64) -> (Phasor, Phasor) {
        let times = |a: Phasor, b: Phasor| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
        let root = |own: Phasor| {
            let size = magnitude(own);
            (
                ((size + own.0) / 2.0).sqrt(),
                own.1.signum() * ((size - own.0) / 2.0).sqrt(),
            )
        };
        let turn = 2.0 * PI * hertz * seconds;
        // Per ohm of the line: a coil, and a capacitance beside a resistance.
        let (coil, plate) = ((0.0, turn), (leak * turn, turn));
        let way = root(times(coil, plate));
        let line = root(ratio(coil, plate));
        let (sin, cos) = way.1.sin_cos();
        let sinh = (way.0.sinh() * cos, way.0.cosh() * sin);
        let cosh = (way.0.cosh() * cos, way.0.sinh() * sin);
        let size = ohms / 50.0;
        let b = times(times(line, sinh), (size, 0.0));
        let c = times(ratio(sinh, line), (1.0 / size, 0.0));
        let all = (2.0 * cosh.0 + b.0 + c.0, 2.0 * cosh.1 + b.1 + c.1);
        (ratio((b.0 - c.0, b.1 - c.1), all), ratio((2.0, 0.0), all))
    }

    #[test]
    fn the_delay_is_that_of_the_line_whatever_its_impedance() {
        // At 125 MHz the conductivity of FR4 at 2.5 GHz takes 0.4 of the current.
        for leak in [0.0, 0.36] {
            for ohms in [30.0, 50.0, 75.0, 125.0] {
                for seconds in [20e-12, 60e-12, 300e-12] {
                    let (back, through) = scattered(ohms, seconds, leak, 125e6);
                    let own = line_between(back, through, 50.0, 125e6).unwrap();
                    let name = format!("{ohms} ohms, {seconds} s, {leak}: {own:?}");
                    assert!((own.seconds / seconds - 1.0).abs() < 3e-3, "{name}");
                    assert!((own.ohms / ohms - 1.0).abs() < 3e-3, "{name}");
                }
            }
        }
        // What the phase of S21 says for 125 ohms.
        let (_, through) = scattered(125.0, 60e-12, 0.0, 125e6);
        let phase = -through.1.atan2(through.0) / (2.0 * PI * 125e6);
        assert!((phase / 60e-12 - 1.45).abs() < 0.01, "{phase}");
        assert_eq!(line_between((0.9, 0.0), (1.0, 0.1), 50.0, 1e9), None);
    }

    #[test]
    fn a_probe_file_is_read_without_its_head() {
        let text = "% time-domain voltage\n% t/s\tvoltage\n0\t0.5\n1e-12\t-2.5e-1\n";
        let own = Signal::parse(text).unwrap();
        assert_eq!(own.values, [0.5, -0.25]);
        assert!(Signal::parse("% nothing\n").is_err());
        assert!(Signal::parse("1 x\n2 3").is_err());
    }

    #[test]
    fn the_nearest_line_is_found_at_the_ends_too() {
        let lines = [0.0, 1.0, 3.0];
        for (at, wanted) in [(-5.0, 0), (0.4, 0), (0.6, 1), (2.1, 2), (9.0, 2)] {
            assert_eq!(position(&lines, at), wanted, "{at}");
        }
    }
}
