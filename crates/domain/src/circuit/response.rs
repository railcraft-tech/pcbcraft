//! What a net does over frequency.

use super::netlist::voltage_of;
use super::{refuse, Circuit, Fallible, RawPlot};

/// How large the voltage is and by how much it is ahead, at one frequency.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub hertz: f64,
    /// For 1 V or 1 A.
    pub size: f64,
    pub degrees: f64,
}

/// No simulator calculates less: 240 dB below 1 V.
const NOTHING: f64 = 1e-12;

#[derive(Debug, Clone, PartialEq)]
pub struct Response(Vec<Sample>);

impl Response {
    /// The voltage of a net against another one.
    pub fn new(circuit: &Circuit, plot: &RawPlot, net: &str, against: &str) -> Fallible<Self> {
        let find = |name: &str| match plot.column(name) {
            Some(column) if column < plot.imaginary.len() => Ok(column),
            _ => refuse!("the simulator gave no {name} over frequency"),
        };
        let nets = circuit.nets();
        let column = |net: &str| -> Fallible<Option<usize>> {
            let net = circuit.known_net(net)?;
            if net == circuit.ground {
                return Ok(None);
            }
            let index = nets.iter().position(|own| *own == net);
            find(&voltage_of(index.expect("a known net"))).map(Some)
        };
        let (net, against) = (column(net)?, column(against)?);
        let hertz = &plot.real[find("frequency")?];
        let part = |of: &[Vec<f64>], column: Option<usize>, row: usize| {
            column.map_or(0.0, |column| of[column][row])
        };
        let samples = hertz.iter().enumerate().map(|(row, hertz)| {
            let real = part(&plot.real, net, row) - part(&plot.real, against, row);
            let imaginary = part(&plot.imaginary, net, row) - part(&plot.imaginary, against, row);
            Sample {
                hertz: *hertz,
                size: real.hypot(imaginary),
                degrees: imaginary.atan2(real).to_degrees(),
            }
        });
        Ok(Self(samples.collect()))
    }

    pub fn samples(&self) -> &[Sample] {
        &self.0
    }

    /// How much larger it is than another one at the same frequencies.
    pub fn compared_with(&self, other: &Self) -> Fallible<Self> {
        let is_same = |(own, other): (&Sample, &Sample)| own.hertz == other.hertz;
        let mut pairs = self.0.iter().zip(&other.0);
        if self.0.len() != other.0.len() || !pairs.all(is_same) {
            refuse!("the two answers are for different frequencies");
        }
        let ratio = |(own, other): (&Sample, &Sample)| {
            if other.size <= NOTHING {
                refuse!(
                    "at {:.4e} Hz the other answer is 0, so nothing can be compared with it",
                    other.hertz
                );
            }
            Ok(Sample {
                hertz: own.hertz,
                size: own.size / other.size,
                degrees: own.degrees - other.degrees,
            })
        };
        let ratios: Fallible<_> = self.0.iter().zip(&other.0).map(ratio).collect();
        Ok(Self(ratios?))
    }

    /// Only what lies in one of these ranges, with their ends. Between two samples a
    /// curve is a straight line on logarithmic scales.
    pub fn within(&self, ranges: &[[f64; 2]]) -> Self {
        if self.0.is_empty() {
            return self.clone();
        }
        let samples = ranges.iter().flat_map(|[from, to]| {
            let inner = self.0.iter().copied();
            let inner = inner.filter(|own| *from < own.hertz && own.hertz < *to);
            let last = (from < to).then(|| self.at(*to));
            std::iter::once(self.at(*from)).chain(inner).chain(last)
        });
        Self(samples.collect())
    }

    /// The same answer with more samples. Where both have one the new one counts.
    pub fn with(&self, more: &Self) -> Self {
        let is_new = |own: &&Sample| more.0.iter().all(|other| other.hertz != own.hertz);
        let mut all: Vec<Sample> = self.0.iter().filter(is_new).copied().collect();
        all.extend(&more.0);
        all.sort_by(|one, other| one.hertz.total_cmp(&other.hertz));
        Self(all)
    }

    /// From the sample before a frequency to the one after it.
    pub fn around(&self, hertz: f64) -> [f64; 2] {
        let before = self.0.iter().rev().find(|own| own.hertz < hertz);
        let after = self.0.iter().find(|own| own.hertz > hertz);
        [before, after].map(|own| own.map_or(hertz, |own| own.hertz))
    }

    fn at(&self, hertz: f64) -> Sample {
        let after = self.0.partition_point(|own| own.hertz < hertz);
        let after = after.clamp(1, self.0.len().max(2) - 1);
        let (one, other) = (self.0[after - 1], self.0[after.min(self.0.len() - 1)]);
        let span = (other.hertz / one.hertz).ln();
        let share = match span > 0.0 {
            true => ((hertz / one.hertz).ln() / span).clamp(0.0, 1.0),
            false => 0.0,
        };
        let between = |from: f64, to: f64| from + share * (to - from);
        let floor = |own: f64| own.max(f64::MIN_POSITIVE).ln();
        Sample {
            hertz,
            size: between(floor(one.size), floor(other.size)).exp(),
            // From 179 to -179 degrees there is no line to go along.
            degrees: if share < 0.5 { one } else { other }.degrees,
        }
    }

    pub fn largest(&self) -> Option<Sample> {
        let samples = self.0.iter().copied();
        samples.max_by(|a, b| a.size.total_cmp(&b.size))
    }

    pub fn smallest(&self) -> Option<Sample> {
        let samples = self.0.iter().copied();
        samples.min_by(|a, b| a.size.total_cmp(&b.size))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{circuit, part, resistor};
    use super::*;

    /// A size that grows with the frequency.
    fn slope(factor: f64) -> Response {
        let samples = [10.0, 100.0, 1000.0].map(|hertz| Sample {
            hertz,
            size: hertz * factor,
            degrees: 90.0,
        });
        Response(samples.into())
    }

    #[test]
    fn one_answer_against_another() {
        let ratio = slope(3.0).compared_with(&slope(1.5)).unwrap();
        assert!(ratio.samples().iter().all(|own| own.size == 2.0));
        assert_eq!(ratio.largest().unwrap().degrees, 0.0);
        let other = Response(slope(1.0).0[1..].to_vec());
        assert!(slope(1.0).compared_with(&other).is_err());
        let error = slope(1.0).compared_with(&slope(0.0)).unwrap_err();
        assert!(
            error.to_string().contains("the other answer is 0"),
            "{error}"
        );
    }

    #[test]
    fn a_part_of_an_answer_has_its_ends() {
        let part = |ranges: &[[f64; 2]]| -> Vec<_> {
            let own = slope(2.0).within(ranges);
            let own = own.samples().iter();
            own.map(|own| (own.hertz, own.size.round())).collect()
        };
        let found = part(&[[30.0, 300.0], [900.0, 900.0]]);
        let wanted = [
            (30.0, 60.0),
            (100.0, 200.0),
            (300.0, 600.0),
            (900.0, 1800.0),
        ];
        assert_eq!(found, wanted);
        assert_eq!(part(&[[10.0, 100.0]]), [(10.0, 20.0), (100.0, 200.0)]);
        assert_eq!(slope(1.0).around(100.0), [10.0, 1000.0]);
        assert_eq!(slope(1.0).around(50.0), [10.0, 100.0]);
        assert_eq!(slope(1.0).around(1000.0), [100.0, 1000.0]);
    }

    #[test]
    fn more_samples_find_their_places() {
        let more = [50.0, 100.0].map(|hertz| Sample {
            hertz,
            size: 7.0,
            degrees: 0.0,
        });
        let all = slope(1.0).with(&Response(more.into()));
        let all: Vec<_> = all
            .samples()
            .iter()
            .map(|own| (own.hertz, own.size))
            .collect();
        assert_eq!(
            all,
            [(10.0, 10.0), (50.0, 7.0), (100.0, 7.0), (1000.0, 1000.0)]
        );
    }

    #[test]
    fn the_size_and_the_angle_of_a_voltage() {
        let own = circuit(vec![part("R1", ["A", "GND"], resistor(2.0))]);
        let plot = RawPlot {
            names: ["frequency", "v(n1)"].map(String::from).into(),
            real: vec![vec![10.0, 100.0], vec![3.0, 0.0]],
            imaginary: vec![vec![0.0, 0.0], vec![4.0, -1.0]],
            ..RawPlot::default()
        };
        let response = Response::new(&own, &plot, "A", "GND").unwrap();
        let largest = response.largest().unwrap();
        assert_eq!((largest.hertz, largest.size), (10.0, 5.0));
        assert_eq!(response.smallest().unwrap().degrees, -90.0);
        let turned = Response::new(&own, &plot, "GND", "A").unwrap();
        assert_eq!(turned.smallest().unwrap().degrees, 90.0);
    }
}
