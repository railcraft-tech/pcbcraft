//! Voltages and currents over time, and what somebody wants to know of them.

use std::borrow::Cow;
use std::ops::Range;

use super::netlist::{current_of, voltage_of};
use super::{refuse, Circuit, Diode, Disturbance, Element, Fallible, RawPlot};
use crate::chart::Scale;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    /// Between a net and the ground.
    Net(String),
    /// Of the first net against the second.
    Between(String, String),
    /// Into the first end of a part and out of the second.
    Current(String),
}

impl Signal {
    /// `VIN`, or `I(L1)`.
    pub fn parse(text: &str) -> Self {
        let inner = text.trim().strip_prefix(['I', 'i']);
        let inner = inner.and_then(|rest| rest.strip_prefix('(')?.strip_suffix(')'));
        match inner {
            Some(part) => Self::Current(part.trim().to_string()),
            None => Self::Net(text.trim().to_string()),
        }
    }
}

/// For a person.
impl std::fmt::Display for Signal {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Net(net) => write!(f, "{net}"),
            Self::Between(one, other) => write!(f, "{one} to {other}"),
            Self::Current(part) => write!(f, "I({part})"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transient {
    circuit: Circuit,
    time: Vec<f64>,
    /// In the order of [`Circuit::nets`]. The ground is empty.
    voltages: Vec<Vec<f64>>,
    /// In the order of the parts.
    currents: Vec<Vec<f64>>,
}

/// A stretch of time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stretch {
    pub from: f64,
    pub to: f64,
}

impl Stretch {
    pub fn length(self) -> f64 {
        self.to - self.from
    }
}

/// A curve between two times.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub max: f64,
    pub max_at: f64,
    pub min: f64,
    pub min_at: f64,
    pub mean: f64,
    pub rms: f64,
    pub first: f64,
    pub last: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crossing {
    pub time: f64,
    pub is_rising: bool,
}

impl Summary {
    /// Of a curve with a point or more. Between two of them it is a straight line.
    pub fn of(points: &[(f64, f64)]) -> Self {
        let (mut max, mut min) = (points[0], points[0]);
        for point in points {
            if point.1 > max.1 {
                max = *point;
            }
            if point.1 < min.1 {
                min = *point;
            }
        }
        let over = |area: fn(f64, f64) -> f64| -> f64 {
            let steps = points.windows(2);
            steps
                .map(|own| (own[1].0 - own[0].0) * area(own[0].1, own[1].1))
                .sum()
        };
        let time = points[points.len() - 1].0 - points[0].0;
        Self {
            max: max.1,
            max_at: max.0,
            min: min.1,
            min_at: min.0,
            mean: over(|a, b| (a + b) / 2.0) / time,
            rms: (over(|a, b| (a * a + a * b + b * b) / 3.0) / time).sqrt(),
            first: points[0].1,
            last: points[points.len() - 1].1,
        }
    }
}

impl Transient {
    /// `time` is what was asked for. A result that ends before it is none.
    pub fn new(circuit: Circuit, mut plot: RawPlot, time: f64) -> Fallible<Self> {
        let mut take = |name: &str| match plot.column(name) {
            Some(column) => Ok(std::mem::take(&mut plot.real[column])),
            None => refuse!("the simulator gave no {name}"),
        };
        let own_time = take("time")?;
        let end = own_time.last().copied().unwrap_or(0.0);
        if end < time * (1.0 - 1e-6) {
            refuse!("the simulator stopped at {end:.4e} s of {time:.4e} s");
        }
        if own_time.windows(2).any(|pair| pair[1] < pair[0]) {
            refuse!("the time of the result goes back");
        }
        let mut voltages = Vec::new();
        for (index, net) in circuit.nets().into_iter().enumerate() {
            voltages.push(match net == circuit.ground {
                true => Vec::new(),
                false => take(&voltage_of(index))?,
            });
        }
        let mut currents = Vec::new();
        for (index, part) in circuit.parts().iter().enumerate() {
            currents.push(take(&current_of(index, &part.element))?);
        }
        Ok(Self {
            time: own_time,
            voltages,
            currents,
            circuit,
        })
    }

    pub fn circuit(&self) -> &Circuit {
        &self.circuit
    }

    pub fn end(&self) -> f64 {
        self.time.last().copied().unwrap_or(0.0)
    }

    pub fn steps(&self) -> usize {
        self.time.len()
    }

    fn voltage(&self, net: &str) -> Fallible<Cow<'_, [f64]>> {
        let net = self.circuit.known_net(net)?;
        if net == self.circuit.ground {
            return Ok(vec![0.0; self.time.len()].into());
        }
        let nets = self.circuit.nets();
        let index = nets.iter().position(|own| *own == net);
        Ok((&self.voltages[index.expect("a known net")]).into())
    }

    fn curve(&self, signal: &Signal) -> Fallible<Cow<'_, [f64]>> {
        match signal {
            Signal::Net(net) => self.voltage(net),
            Signal::Between(one, other) => {
                let (one, other) = (self.voltage(one)?, self.voltage(other)?);
                Ok(one.iter().zip(&*other).map(|(a, b)| a - b).collect())
            }
            Signal::Current(part) => Ok((&self.currents[self.circuit.index(part)?]).into()),
        }
    }

    /// The points of a curve from one time to another, both included.
    fn piece(&self, curve: &[f64], from: f64, to: f64) -> Fallible<Vec<(f64, f64)>> {
        let end = self.end();
        // The last step may end a rounding error before the time asked for.
        let slack = end * 1e-6;
        if !(from >= 0.0 && from < to && to <= end + slack) {
            refuse!("a piece of the time lies between 0 and {end:.4e} s, and from is before to");
        }
        let mut piece = vec![(from, self.value(curve, from))];
        let inner = self.time.iter().zip(curve);
        let inner = inner.filter(|(time, _)| **time > from && **time < to);
        piece.extend(inner.map(|(time, value)| (*time, *value)));
        piece.push((to.min(end.max(from)), self.value(curve, to)));
        Ok(piece)
    }

    /// Between two points a curve is a straight line.
    fn value(&self, curve: &[f64], time: f64) -> f64 {
        let after = self.time.partition_point(|own| *own < time);
        if after == 0 {
            return curve[0];
        }
        if after == self.time.len() {
            return curve[after - 1];
        }
        let (t0, t1) = (self.time[after - 1], self.time[after]);
        let share = if t1 > t0 {
            (time - t0) / (t1 - t0)
        } else {
            1.0
        };
        curve[after - 1] + share * (curve[after] - curve[after - 1])
    }

    pub fn summary(&self, signal: &Signal, from: f64, to: f64) -> Fallible<Summary> {
        let piece = self.piece(&self.curve(signal)?, from, to)?;
        Ok(Summary::of(&piece))
    }

    pub fn at(&self, signal: &Signal, time: f64) -> Fallible<f64> {
        let end = self.end();
        if !(time >= 0.0 && time <= end * (1.0 + 1e-6)) {
            refuse!("the time goes from 0 to {end:.4e} s");
        }
        Ok(self.value(&self.curve(signal)?, time))
    }

    /// When a signal goes through a level.
    pub fn crossings(&self, signal: &Signal, level: f64) -> Fallible<Vec<Crossing>> {
        let curve = self.curve(signal)?;
        let mut crossings = Vec::new();
        for index in 1..curve.len() {
            let (a, b) = (curve[index - 1], curve[index]);
            if (a < level) == (b < level) {
                continue;
            }
            let (t0, t1) = (self.time[index - 1], self.time[index]);
            crossings.push(Crossing {
                time: t0 + (level - a) / (b - a) * (t1 - t0),
                is_rising: b > a,
            });
        }
        Ok(crossings)
    }

    /// The longest time without a break that a signal is above a level, or below
    /// it. `None` when it never is.
    pub fn longest_beyond(
        &self,
        signal: &Signal,
        level: f64,
        is_above: bool,
        (from, to): (f64, f64),
    ) -> Fallible<Option<Stretch>> {
        let piece = self.piece(&self.curve(signal)?, from, to)?;
        // By how much it is beyond.
        let by = |value: f64| {
            if is_above {
                value - level
            } else {
                level - value
            }
        };
        let mut longest: Option<Stretch> = None;
        let mut since = (by(piece[0].1) > 0.0).then_some(from);
        let mut ends = |from: f64, to: f64| {
            let own = Stretch { from, to };
            if to > from && longest.is_none_or(|old| own.length() > old.length()) {
                longest = Some(own);
            }
        };
        for pair in piece.windows(2) {
            let ((t0, before), (t1, after)) = (pair[0], pair[1]);
            let (before, after) = (by(before), by(after));
            let crossing = || t0 + before / (before - after) * (t1 - t0);
            match since {
                None if after > 0.0 => since = Some(crossing()),
                Some(start) if after <= 0.0 => {
                    ends(start, crossing());
                    since = None;
                }
                _ => {}
            }
        }
        if let Some(start) = since {
            ends(start, piece[piece.len() - 1].0);
        }
        Ok(longest)
    }

    /// What a part takes in, in joules, from one time to another. For a source
    /// it is below 0.
    pub fn energy(&self, part: &str, from: f64, to: f64) -> Fallible<f64> {
        let index = self.circuit.index(part)?;
        let [a, b] = &self.circuit.parts()[index].nets;
        let across = self.curve(&Signal::Between(a.clone(), b.clone()))?;
        let across = self.piece(&across, from, to)?;
        let through = self.piece(&self.currents[index], from, to)?;
        // Both are straight lines between two points, so their product has this area.
        let steps = across.windows(2).zip(through.windows(2));
        let areas = steps.map(|(v, i)| {
            let (time, v, i) = (v[1].0 - v[0].0, [v[0].1, v[1].1], [i[0].1, i[1].1]);
            let sum = 2.0 * (v[0] * i[0] + v[1] * i[1]) + v[0] * i[1] + v[1] * i[0];
            sum / 6.0 * time
        });
        Ok(areas.sum())
    }

    /// Clamps that carry more than the current which their voltage is known for,
    /// each with what it carries and with that current.
    pub fn beyond_the_datasheet(&self) -> Vec<(&str, f64, f64)> {
        let parts = self.circuit.parts().iter().zip(&self.currents);
        let beyond = parts.filter_map(|(part, current)| {
            let Element::Diode(diode) = &part.element else {
                return None;
            };
            let known = diode.breakdown?.known_to?;
            let into = |own: &f64| match diode.forward {
                Some(_) => -own,
                None => own.abs(),
            };
            let most = current.iter().map(into).fold(0.0, f64::max);
            (most > known).then_some((&*part.name, most, known))
        });
        beyond.collect()
    }

    /// Capacitors that get a higher voltage than the last one of their curve.
    pub fn beyond_the_curve(&self) -> Vec<(&str, f64)> {
        let beyond = self.circuit.biased().filter_map(|(part, curve)| {
            let [a, b] = &part.nets;
            let across = self.curve(&Signal::Between(a.clone(), b.clone())).ok()?;
            let most = across
                .iter()
                .fold(0.0, |most: f64, own| most.max(own.abs()));
            (most > curve.known_to()).then_some((&*part.name, curve.known_to()))
        });
        beyond.collect()
    }

    /// The share of the charge of a pulse that goes through each diode, the largest
    /// first. What flows before the pulse comes is no part of it. Charge that flows
    /// back counts as well, because a burst brings none that stays. Empty when nothing
    /// comes in at the port.
    pub fn shares_of_diodes(&self, port: &str) -> Vec<(&str, &Diode, f64)> {
        let charge = |current: &[f64]| -> f64 {
            let rest = current.first().copied().unwrap_or_default();
            let change: Vec<f64> = current.iter().map(|own| own - rest).collect();
            let steps = self.time.windows(2).zip(change.windows(2));
            steps
                .map(|(time, own)| (time[1] - time[0]) * (own[0].abs() + own[1].abs()) / 2.0)
                .sum()
        };
        let parts = || self.circuit.parts().iter().zip(&self.currents);
        let mut pulse = vec![0.0; self.time.len()];
        for (part, current) in parts().filter(|(part, _)| Disturbance::is_generator(&part.name)) {
            // A current goes into the first end of a part.
            let sign = match part.nets.iter().position(|net| net == port) {
                Some(0) => -1.0,
                Some(_) => 1.0,
                None => continue,
            };
            let sums = pulse.iter_mut().zip(current);
            sums.for_each(|(sum, own)| *sum += sign * own);
        }
        let all = charge(&pulse);
        let shares = parts().filter_map(|(part, current)| match &part.element {
            Element::Diode(diode) if all > 0.0 => Some((&*part.name, diode, charge(current) / all)),
            _ => None,
        });
        let mut shares: Vec<_> = shares.collect();
        shares.sort_by(|one, other| other.2.total_cmp(&one.2));
        shares
    }

    /// At most about `count` points of a curve. The highest and the lowest of
    /// each stretch are among them, so no peak gets lost.
    pub fn points(
        &self,
        signal: &Signal,
        (from, to): (f64, f64),
        count: usize,
        scale: Scale,
    ) -> Fallible<Vec<(f64, f64)>> {
        let all = self.piece(&self.curve(signal)?, from, to)?;
        if all.len() <= count {
            return Ok(all);
        }
        let values: Vec<f64> = all.iter().map(|point| point.1).collect();
        let kept = match scale {
            Scale::Linear => with_peaks(&values, count),
            Scale::Logarithmic => {
                if from <= 0.0 {
                    refuse!("a logarithmic axis has no 0, so it begins later");
                }
                // Each stretch is as wide on the axis as every other.
                let stretches = (count / 2).max(1);
                let place = |stretch: usize| {
                    let share = stretch as f64 / stretches as f64;
                    let time = from * (to / from).powf(share);
                    all.partition_point(|point| point.0 < time)
                };
                peaks_of(
                    &values,
                    (0..stretches).map(|own| place(own)..place(own + 1)),
                )
            }
        };
        Ok(kept.into_iter().map(|index| all[index]).collect())
    }
}

/// The places of at most about `count` values. The highest and the lowest of
/// each stretch are among them, so no peak gets lost, and so are both ends.
pub fn with_peaks(values: &[f64], count: usize) -> Vec<usize> {
    if values.len() <= count {
        return (0..values.len()).collect();
    }
    let stretches = (count / 2).max(1);
    let place = |stretch: usize| stretch * values.len() / stretches;
    peaks_of(values, (0..stretches).map(|own| place(own)..place(own + 1)))
}

/// The places of the highest and the lowest value of each part, and of both ends.
fn peaks_of(values: &[f64], parts: impl Iterator<Item = Range<usize>>) -> Vec<usize> {
    let mut kept = vec![0];
    for part in parts {
        let by_value = |a: &usize, b: &usize| values[*a].total_cmp(&values[*b]);
        let highest = part.clone().max_by(by_value);
        let (Some(one), Some(other)) = (highest, part.min_by(by_value)) else {
            continue;
        };
        kept.push(one.min(other));
        if one != other {
            kept.push(one.max(other));
        }
    }
    kept.push(values.len() - 1);
    kept.dedup();
    kept
}

#[cfg(test)]
mod tests {
    use super::super::tests::{circuit, part, resistor};
    use super::super::{Beyond, Breakdown, Drive};
    use super::*;

    /// 2 Ω at a voltage of 0, 10, 0, and -10 V at 0, 1, 2, and 3 s.
    fn result() -> Transient {
        result_of("R1", resistor(2.0))
    }

    /// The same for any part that takes as much as 2 Ω.
    fn result_of(name: &str, element: Element) -> Transient {
        let own = circuit(vec![
            part("V1", ["A", "GND"], Element::Voltage(Drive::Constant(0.0))),
            part(name, ["A", "GND"], element),
        ]);
        let plot = RawPlot {
            names: ["time", "v(n1)", "i(vs1)", "i(vi2)"]
                .map(String::from)
                .into(),
            real: vec![
                vec![0.0, 1.0, 2.0, 3.0],
                vec![0.0, 10.0, 0.0, -10.0],
                vec![0.0, -5.0, 0.0, 5.0],
                vec![0.0, 5.0, 0.0, -5.0],
            ],
            ..RawPlot::default()
        };
        Transient::new(own, plot, 3.0).unwrap()
    }

    #[test]
    fn a_curve_is_summed_up_for_a_part_of_the_time() {
        let result = result();
        let all = result.summary(&Signal::parse("A"), 0.0, 3.0).unwrap();
        assert_eq!(
            (all.max, all.max_at, all.min, all.min_at),
            (10.0, 1.0, -10.0, 3.0)
        );
        assert!((all.mean - 5.0 / 3.0).abs() < 1e-12, "{}", all.mean);
        assert!(
            (all.rms - (100.0_f64 / 3.0).sqrt()).abs() < 1e-12,
            "{}",
            all.rms
        );
        let piece = result.summary(&Signal::parse("I(R1)"), 1.5, 2.5).unwrap();
        assert_eq!((piece.first, piece.last, piece.mean), (2.5, -2.5, 0.0));
        assert!(result.summary(&Signal::parse("A"), 1.0, 4.0).is_err());
        assert!(result.summary(&Signal::parse("A"), 2.0, 1.0).is_err());
    }

    #[test]
    fn a_clamp_may_carry_more_than_its_datasheet_speaks_of() {
        let clamp = |forward, known_to| {
            let breakdown = Breakdown {
                volts: 5.0,
                ohms: Some(1.0),
                known_to: Some(known_to),
                beyond: Beyond::Straight,
            };
            let diode = Diode {
                forward,
                breakdown: Some(breakdown),
                capacitance: None,
            };
            result_of("D1", Element::Diode(diode))
        };
        for forward in [Some((0.9, 1.0)), None] {
            let result = clamp(forward, 4.0);
            assert_eq!(result.beyond_the_datasheet(), [("D1", 5.0, 4.0)]);
            assert_eq!(clamp(forward, 5.0).beyond_the_datasheet(), []);
        }
    }

    #[test]
    fn the_charge_of_a_pulse_is_divided_among_the_diodes() {
        let diode = |breakdown: Option<f64>| {
            Element::Diode(Diode {
                forward: Some((0.9, 1.0)),
                breakdown: breakdown.map(|volts| Breakdown {
                    volts,
                    ohms: None,
                    known_to: None,
                    beyond: Beyond::Straight,
                }),
                capacitance: None,
            })
        };
        let pulse = Element::Current(Drive::Constant(0.0));
        let own = circuit(vec![
            part("event discharge", ["GND", "A"], pulse),
            part("event generator", ["A", "GND"], resistor(330.0)),
            part("event feed", ["event supply", "A"], resistor(1.0)),
            part("clamp", ["GND", "A"], diode(Some(24.0))),
            part("bridge", ["A", "GND"], diode(None)),
        ]);
        let names = [
            "time", "v(n2)", "v(n3)", "i(vi1)", "i(vi2)", "i(vi3)", "i(vi4)", "i(vi5)",
        ];
        let from = |rest: [f64; 5], amperes: [f64; 5]| {
            let mut real = vec![vec![0.0, 1.0], vec![1.0; 2], vec![1.0; 2]];
            let both = rest.into_iter().zip(amperes);
            real.extend(both.map(|(rest, own)| vec![rest, rest + own]));
            let plot = RawPlot {
                names: names.map(String::from).into(),
                real,
                ..RawPlot::default()
            };
            Transient::new(own.clone(), plot, 1.0).unwrap()
        };
        let result = |amperes| from([0.0; 5], amperes);
        // 10 A less the 2 A that stay in the generator. The supply is no pulse.
        let some = result([10.0, 2.0, 5.0, -0.4, 6.0]);
        let shares = some.shares_of_diodes("A");
        let shares: Vec<_> = shares.iter().map(|(name, _, own)| (*name, *own)).collect();
        assert_eq!(shares, [("bridge", 0.75), ("clamp", 0.05)]);
        // 5 A went through the bridge before, and go on.
        let steady = from([0.0, 0.0, 0.0, 0.0, 5.0], [10.0, 2.0, 5.0, -0.4, 0.0]);
        let shares = steady.shares_of_diodes("A");
        let shares: Vec<_> = shares.iter().map(|(name, _, own)| (*name, *own)).collect();
        assert_eq!(shares, [("clamp", 0.05), ("bridge", 0.0)]);
        assert!(result([0.0; 5]).shares_of_diodes("A").is_empty());
    }

    #[test]
    fn levels_energy_and_differences() {
        let result = result();
        let crossings = result.crossings(&Signal::parse("A"), 5.0).unwrap();
        let crossings: Vec<_> = crossings
            .iter()
            .map(|own| (own.time, own.is_rising))
            .collect();
        assert_eq!(crossings, [(0.5, true), (1.5, false)]);
        // v²/R of a line from 0 to 10 V is 50 W · 1 s / 3, three times.
        let energy = |part, from, to| result.energy(part, from, to).unwrap();
        assert!((energy("R1", 0.0, 3.0) - 50.0).abs() < 1e-12);
        assert!((energy("V1", 0.0, 3.0) + 50.0).abs() < 1e-12);
        // The first half of the last line: (5 V)²/2 Ω · 0.5 s / 3.
        assert!((energy("R1", 2.0, 2.5) - 12.5 * 0.5 / 3.0).abs() < 1e-12);
        let turned = Signal::Between("GND".into(), "A".into());
        assert_eq!(result.at(&turned, 0.5).unwrap(), -5.0);
        let err = result.at(&Signal::parse("B"), 0.5).unwrap_err().to_string();
        assert!(err.contains("no net 'B'"), "{err}");
    }

    #[test]
    fn the_longest_time_beyond_a_level() {
        let result = result();
        let longest = |level, is_above, window| {
            let own = result.longest_beyond(&Signal::parse("A"), level, is_above, window);
            own.unwrap().map(|own| (own.from, own.to))
        };
        assert_eq!(longest(5.0, true, (0.0, 3.0)), Some((0.5, 1.5)));
        // Up to the end, although nobody knows how long it goes on.
        assert_eq!(longest(5.0, false, (0.0, 3.0)), Some((1.5, 3.0)));
        assert_eq!(longest(5.0, true, (1.0, 1.2)), Some((1.0, 1.2)));
        assert_eq!(longest(10.0, true, (0.0, 3.0)), None);
        assert_eq!(longest(0.0, false, (0.0, 3.0)), Some((2.0, 3.0)));
    }

    #[test]
    fn fewer_points_keep_the_peaks() {
        let result = result();
        let points = |window: (f64, f64), count: usize| {
            let own = result.points(&Signal::parse("A"), window, count, Scale::Linear);
            own.unwrap()
        };
        assert_eq!(points((0.0, 3.0), 100).len(), 4);
        assert_eq!(
            points((0.0, 3.0), 2),
            [(0.0, 0.0), (1.0, 10.0), (3.0, -10.0)]
        );
        assert_eq!(
            points((0.5, 1.5), 100),
            [(0.5, 5.0), (1.0, 10.0), (1.5, 5.0)]
        );
    }

    #[test]
    fn decades_of_time_keep_as_many_points_of_the_first_as_of_the_last() {
        let own = circuit(vec![part("R1", ["A", "GND"], resistor(2.0))]);
        let time: Vec<f64> = (0..=10_000).map(f64::from).collect();
        let plot = RawPlot {
            names: ["time", "v(n1)", "i(vi1)"].map(String::from).into(),
            real: vec![time.clone(), time.clone(), time],
            ..RawPlot::default()
        };
        let result = Transient::new(own, plot, 10_000.0).unwrap();
        let early = |scale: Scale| {
            let points = result.points(&Signal::parse("A"), (1.0, 10_000.0), 100, scale);
            let points = points.unwrap();
            assert_eq!(points.last(), Some(&(10_000.0, 10_000.0)));
            assert!(
                points.windows(2).all(|own| own[0].0 < own[1].0),
                "{points:?}"
            );
            points.iter().filter(|point| point.0 <= 100.0).count()
        };
        assert!(early(Scale::Linear) < 4);
        assert!(early(Scale::Logarithmic) > 30);
        let from_0 = result.points(&Signal::parse("A"), (0.0, 9.0), 4, Scale::Logarithmic);
        assert!(from_0.unwrap_err().to_string().contains("no 0"));
    }

    #[test]
    fn a_result_that_ends_early_is_refused() {
        let own = circuit(vec![part("R1", ["A", "GND"], resistor(2.0))]);
        let plot = RawPlot {
            names: ["time", "v(n1)", "i(vi1)"].map(String::from).into(),
            real: vec![vec![0.0, 1.0]; 3],
            ..RawPlot::default()
        };
        let err = Transient::new(own.clone(), plot.clone(), 2.0).unwrap_err();
        assert!(err.to_string().contains("stopped at"), "{err}");
        let mut other = plot;
        other.names[1] = "v(n9)".into();
        let err = Transient::new(own, other, 1.0).unwrap_err();
        assert!(err.to_string().contains("gave no v(n1)"), "{err}");
    }
}
