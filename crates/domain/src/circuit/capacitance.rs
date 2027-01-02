//! A capacitance that falls with the voltage, as that of a ceramic capacitor does.

use super::netlist::voltage_of;
use super::{refuse, Circuit, Element, Fallible, Part, RawPlot};

/// The share of its value that a capacitor keeps, at voltages that grow. Between
/// two of them it is a straight line, and outside of them it is flat. The sign of
/// the voltage does not matter.
#[derive(Debug, Clone, PartialEq)]
pub struct BiasCurve(Vec<(f64, f64)>);

/// Less than this across a capacitor is no voltage to speak of, in volts.
const NO_VOLTS: f64 = 0.01;

impl BiasCurve {
    pub fn new(mut points: Vec<(f64, f64)>) -> Fallible<Self> {
        points.sort_by(|one, other| one.0.total_cmp(&other.0));
        if points.len() < 2 {
            refuse!("a share at one voltage alone says nothing of the others: give two or more, from 0 V on");
        }
        for (volts, share) in &points {
            if *volts < 0.0 {
                refuse!("the voltages count from 0 V on, and hold for both directions");
            }
            if !(*share > 0.0 && *share <= 1.0) {
                refuse!("at {volts} V it keeps a share above 0 and up to 1");
            }
        }
        if let Some(twice) = points.windows(2).find(|own| own[0].0 == own[1].0) {
            refuse!("there are two shares at {} V", twice[0].0);
        }
        Ok(Self(points))
    }

    /// The last voltage that somebody gave a share for.
    pub fn known_to(&self) -> f64 {
        self.0[self.0.len() - 1].0
    }

    /// What one farad holds at a voltage, in coulombs.
    pub(super) fn charge(&self, volts: f64) -> f64 {
        let size = volts.abs();
        let (first, share) = self.0[0];
        let mut charge = share * size.min(first);
        for pair in self.0.windows(2).filter(|own| own[0].0 < size) {
            let ((from, share), (to, next)) = (pair[0], pair[1]);
            let over = size.min(to) - from;
            charge += over * (share + (next - share) / (to - from) * over / 2.0);
        }
        let (last, share) = self.0[self.0.len() - 1];
        (charge + share * (size - last).max(0.0)).copysign(volts)
    }

    /// The voltage at a charge, as an expression for ngspice: the other way around
    /// than [`Self::charge`]. `held` is what it says there for one farad.
    pub(super) fn volts_at(&self, held: &str) -> String {
        let (first, share) = self.0[0];
        let (size, sign) = (format!("abs({held})"), format!("sgn({held})"));
        let mut text = String::new();
        if first > 0.0 {
            text += &format!("{size} < {:e} ? {held} / {share:e} : (", share * first);
        }
        for pair in self.0.windows(2) {
            let ((from, share), (to, next)) = (pair[0], pair[1]);
            let bend = 2.0 * (next - share) / (to - from);
            // The charge beyond the point where this piece begins, and the voltage
            // that it adds.
            let more = |over: &str, size: &str| {
                let root = format!("sqrt({:e} + ({bend:e}) * {size})", share * share);
                format!("2 * {over} / ({share:e} + {root})")
            };
            let piece = match from == 0.0 {
                // The sign has a step at 0 V, and a simulator wants the slope there.
                true => more(held, &size),
                false => {
                    let over = format!("({size} - {:e})", self.charge(from));
                    format!("{sign} * ({from:e} + {})", more(&over, &over))
                }
            };
            text += &format!("{size} < {:e} ? {piece} : (", self.charge(to));
        }
        let (last, share) = self.0[self.0.len() - 1];
        let charge = self.charge(last);
        text += &format!("{sign} * ({last:e} + ({size} - {charge:e}) / {share:e})");
        text + &")".repeat(self.0.len() - usize::from(first == 0.0))
    }
}

impl Circuit {
    /// The capacitors whose capacitance depends on their voltage.
    pub(super) fn biased(&self) -> impl Iterator<Item = (&Part, &BiasCurve)> {
        let parts = self.parts().iter();
        parts.filter_map(|part| match &part.element {
            Element::Capacitor { curve, .. } => Some((part, curve.as_ref()?)),
            _ => None,
        })
    }

    pub fn has_bias_curves(&self) -> bool {
        self.biased().next().is_some()
    }

    /// Over frequency each capacitor is as it is at the voltage across it. Without
    /// any voltage one with a curve would count in full, as if nobody had given one.
    pub(super) fn check_bias(&self) -> Fallible<()> {
        let is_fed = self.parts().iter().any(|part| match &part.element {
            Element::Voltage(drive) | Element::Current(drive) => drive.settled() != 0.0,
            _ => false,
        });
        let names: Vec<&str> = self.biased().map(|(part, _)| &*part.name).collect();
        if !is_fed && !names.is_empty() {
            refuse!(
                "over frequency a capacitor is as it is at the voltage across it, and no \
                 source gives one here, so {} would count in full. Give a source its voltage, \
                 or keeps one number: the share that is left in use",
                names.join(", ")
            );
        }
        Ok(())
    }

    /// Those with a curve that have no voltage across them when everything has come
    /// to rest. `plot` is the answer to [`super::Analysis::Rest`].
    pub fn without_bias(&self, plot: &RawPlot) -> Fallible<Vec<&str>> {
        let all = self.bias_at_rest(plot)?.into_iter();
        let none = all.filter(|(.., volts)| *volts < NO_VOLTS);
        Ok(none.map(|(name, ..)| name).collect())
    }

    /// Those that have a higher voltage at rest than the last one of their curve,
    /// each with that last one.
    pub fn bias_beyond_the_curve(&self, plot: &RawPlot) -> Fallible<Vec<(&str, f64)>> {
        let all = self.bias_at_rest(plot)?.into_iter();
        let all = all.map(|(name, curve, volts)| (name, curve.known_to(), volts));
        let beyond = all.filter(|(_, known, volts)| *volts > known + NO_VOLTS);
        Ok(beyond.map(|(name, known, _)| (name, known)).collect())
    }

    /// Those with a curve, and the voltage across each.
    fn bias_at_rest(&self, plot: &RawPlot) -> Fallible<Vec<(&str, &BiasCurve, f64)>> {
        let nets = self.nets();
        let volts = |net: &str| -> Fallible<f64> {
            let Some(index) = nets
                .iter()
                .position(|own| *own == net && net != self.ground)
            else {
                return Ok(0.0);
            };
            let name = voltage_of(index);
            let own = plot.column(&name).and_then(|own| plot.real[own].first());
            match own {
                Some(volts) => Ok(*volts),
                None => refuse!("the simulator gave no {name} at rest"),
            }
        };
        let own = self.biased().map(|(part, curve)| {
            let across = volts(&part.nets[0])? - volts(&part.nets[1])?;
            Ok((&*part.name, curve, across.abs()))
        });
        own.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{circuit, part, resistor};
    use super::super::Drive;
    use super::*;

    fn curve(points: &[(f64, f64)]) -> Fallible<BiasCurve> {
        BiasCurve::new(points.into())
    }

    #[test]
    fn the_charge_goes_on_where_a_piece_ends() {
        // The order does not matter.
        let own = curve(&[(20.0, 0.25), (0.0, 1.0), (10.0, 0.5)]).unwrap();
        assert_eq!(own.known_to(), 20.0);
        let charges = [0.0, 5.0, 10.0, 20.0, 24.0, -20.0].map(|volts| own.charge(volts));
        assert_eq!(charges, [0.0, 4.375, 7.5, 11.25, 12.25, -11.25]);
        assert_eq!(
            own.volts_at("v(w)"),
            "abs(v(w)) < 7.5e0 ? 2 * v(w) / (1e0 + sqrt(1e0 + (-1e-1) * abs(v(w)))) : \
             (abs(v(w)) < 1.125e1 ? sgn(v(w)) * (1e1 + 2 * (abs(v(w)) - 7.5e0) / \
             (5e-1 + sqrt(2.5e-1 + (-5e-2) * (abs(v(w)) - 7.5e0)))) : \
             (sgn(v(w)) * (2e1 + (abs(v(w)) - 1.125e1) / 2.5e-1)))"
        );
        // Below the first point it is flat as well.
        let own = curve(&[(10.0, 0.5), (20.0, 0.25)]).unwrap();
        assert_eq!([5.0, 20.0].map(|volts| own.charge(volts)), [2.5, 8.75]);
        let text = own.volts_at("v(w)");
        let begin = "abs(v(w)) < 5e0 ? v(w) / 5e-1 : (abs(v(w)) < 8.75e0 ? sgn(v(w)) * (1e1 + ";
        assert!(
            text.starts_with(begin) && text.ends_with(" / 2.5e-1)))"),
            "{text}"
        );
    }

    #[test]
    fn a_curve_that_says_nothing_is_refused() {
        for (points, wanted) in [
            (&[(22.0, 0.2)][..], "two or more"),
            (&[(0.0, 1.0), (-22.0, 0.2)], "from 0 V on"),
            (&[(0.0, 1.0), (22.0, 0.0)], "at 22 V"),
            (&[(0.0, 1.5), (22.0, 1.0)], "at 0 V"),
            (&[(0.0, 1.0), (22.0, f64::NAN)], "at 22 V"),
            (
                &[(0.0, 1.0), (22.0, 0.2), (22.0, 0.3)],
                "two shares at 22 V",
            ),
        ] {
            let err = curve(points).unwrap_err().to_string();
            assert!(err.contains(wanted), "{err}");
        }
    }

    #[test]
    fn a_sweep_needs_a_voltage_across_a_capacitor_with_a_curve() {
        let own = |volts| {
            let bent = Element::Capacitor {
                farads: 1e-6,
                curve: Some(curve(&[(0.0, 1.0), (20.0, 0.2)]).unwrap()),
                esr: None,
                esl: None,
                start: None,
            };
            circuit(vec![
                part("V1", ["A", "GND"], Element::Voltage(Drive::Constant(volts))),
                part("R1", ["A", "B"], resistor(1.0)),
                part("C1", ["B", "GND"], bent.clone()),
                part("C2", ["A", "B"], bent),
            ])
        };
        let err = own(0.0).check_bias().unwrap_err().to_string();
        assert!(err.contains("C1, C2 would count in full"), "{err}");
        own(20.0).check_bias().unwrap();
        // At rest no current flows through R1, so there is nothing across C2.
        let plot = RawPlot {
            names: ["v(n1)", "v(n3)"].map(String::from).into(),
            real: vec![vec![20.0], vec![20.0]],
            ..RawPlot::default()
        };
        assert_eq!(own(20.0).without_bias(&plot).unwrap(), ["C2"]);
        let beyond = own(20.0);
        let beyond = beyond.bias_beyond_the_curve(&plot).unwrap();
        assert!(beyond.is_empty(), "{beyond:?}");
    }
}
