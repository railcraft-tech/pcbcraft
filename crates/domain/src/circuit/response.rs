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
