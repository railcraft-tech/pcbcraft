//! What a spectrum analyser, an EMI receiver, or a simulation gives over
//! frequency, and the line that it has to stay below. All levels of one
//! comparison are decibels of the same unit.

mod comparison;
mod frequency;
mod level;
mod limit_line;
mod table;

pub use comparison::{Comparison, Excess, Gap, Question, Verdict};
pub use frequency::{Frequency, Harmonics};
pub use level::{Level, LevelUnit, Quantity};
pub use limit_line::{smallest, Band, LimitLine, Margin};
pub use table::{read_table, Columns, Table};

use anyhow::{ensure, Context, Result};

/// How a receiver makes one number of a signal that is not steady.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detector {
    Peak,
    QuasiPeak,
    Average,
    Rms,
}

impl Detector {
    pub const ALL: [Self; 4] = [Self::Peak, Self::QuasiPeak, Self::Average, Self::Rms];

    pub fn name(self) -> &'static str {
        match self {
            Self::Peak => "peak",
            Self::QuasiPeak => "quasi-peak",
            Self::Average => "average",
            Self::Rms => "rms",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|own| own.name() == name)
    }

    /// Whether it never reads less than another one, whatever the signal is. They
    /// agree on a steady tone. Of quasi-peak and rms nobody can say which is more.
    pub fn is_never_below(self, other: Self) -> bool {
        self == other
            || matches!(
                (self, other),
                (Self::Peak, _) | (Self::QuasiPeak | Self::Rms, Self::Average)
            )
    }
}

/// How something was measured, or has to be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Receiver {
    pub detector: Detector,
    /// In hertz.
    pub bandwidth: f64,
}

/// How far another receiver can be from a reading, in decibels. `None` when it
/// can be any distance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub lower: Option<f64>,
    pub higher: Option<f64>,
}

impl Receiver {
    /// Where the reading of `wanted` is, seen from one of this receiver. A wider
    /// bandwidth lets more through: nothing more of a tone, and in the worst case,
    /// short pulses, as many times more as it is wider.
    pub fn bounds(&self, wanted: &Self) -> Bounds {
        self.bounds_with(wanted, 20.0 * (self.bandwidth / wanted.bandwidth).log10())
    }

    /// The same beside frequencies about which the limit does not speak, or where
    /// it is higher. A strong signal there may come in through the side of the
    /// filter, and there two filters are farther apart than in the middle. It is
    /// taken to be at most one bandwidth of this receiver away: from there on its
    /// filter leaves nothing of a signal that is not 24 dB above.
    pub fn bounds_beside(&self, wanted: &Self) -> Bounds {
        let own = self.bounds(wanted);
        let side = SIDE_DECIBELS * ((self.bandwidth / wanted.bandwidth).powi(2) - 1.0);
        let beside = self.bounds_with(wanted, side);
        let larger = |one: Option<f64>, other: Option<f64>| Some(one?.max(other?));
        Bounds {
            lower: larger(own.lower, beside.lower),
            higher: larger(own.higher, beside.higher),
        }
    }

    /// `more` is by how much this receiver may read more than the other one, or
    /// below 0 by how much less.
    fn bounds_with(&self, wanted: &Self, more: f64) -> Bounds {
        let is_never_below = |one: Detector, other: Detector| one.is_never_below(other);
        Bounds {
            lower: is_never_below(wanted.detector, self.detector).then_some(more.max(0.0)),
            higher: is_never_below(self.detector, wanted.detector).then_some((-more).max(0.0)),
        }
    }
}

/// What a filter with the shape of a bell takes off one bandwidth away from its
/// middle, when it takes 6 dB off at half of it.
const SIDE_DECIBELS: f64 = 24.08;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub hertz: f64,
    pub level: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    points: Vec<Point>,
    /// By how much each level may be lower than it says, because a factor is not
    /// the same everywhere on the way that a point speaks for.
    doubts: Vec<f64>,
    pub receiver: Receiver,
    /// Whether a point is the highest value on the way to its neighbours, as the
    /// peak detector of a sweep gives it, and not only the one at its frequency.
    pub is_swept: bool,
}

impl Trace {
    pub fn new(points: Vec<Point>, receiver: Receiver, is_swept: bool) -> Result<Self> {
        ensure!(!points.is_empty(), "the trace has no points");
        ensure!(
            receiver.bandwidth > 0.0 && receiver.bandwidth.is_finite(),
            "a bandwidth is above 0"
        );
        ensure!(
            !is_swept || receiver.detector == Detector::Peak,
            "only a peak detector gives the highest value between two points"
        );
        let mut own: Vec<Point> = Vec::with_capacity(points.len());
        for point in points {
            ensure!(
                point.hertz > 0.0 && point.hertz.is_finite() && point.level.is_finite(),
                "a point has a frequency above 0 and a level"
            );
            match own.last_mut() {
                // Where two ranges of a receiver meet.
                Some(last) if last.hertz == point.hertz => last.level = last.level.max(point.level),
                Some(last) => {
                    ensure!(last.hertz < point.hertz, "the frequencies have to grow");
                    own.push(point);
                }
                None => own.push(point),
            }
        }
        Ok(Self {
            doubts: vec![0.0; own.len()],
            points: own,
            receiver,
            is_swept,
        })
    }

    /// Adds the same to every level.
    pub fn shift(&mut self, decibels: f64) {
        self.points.iter_mut().for_each(|own| own.level += decibels);
    }

    /// Adds what a cable or a probe does, `sign` times. Points for which nobody
    /// knows it are gone afterwards, and their number comes back. A point of a
    /// sweep gets the most that the curve has on its way.
    pub fn add(&mut self, curve: &Curve, sign: f64) -> usize {
        let before = self.points.len();
        let added: Vec<Option<[f64; 2]>> = (0..before)
            .map(|index| {
                curve.at(self.points[index].hertz)?;
                let [from, to] = self.span(index);
                let [one, other] = curve.extremes(from, to).map(|own| own * sign);
                Some([one.min(other), one.max(other)])
            })
            .collect();
        let own = std::mem::take(&mut self.points).into_iter();
        let own = own.zip(std::mem::take(&mut self.doubts)).zip(added);
        for ((point, doubt), added) in own {
            let Some([least, most]) = added else {
                continue;
            };
            self.points.push(Point {
                level: point.level + most,
                ..point
            });
            self.doubts.push(doubt + most - least);
        }
        before - self.points.len()
    }

    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// From the first point to the last.
    pub fn range(&self) -> [f64; 2] {
        let last = self.points.len() - 1;
        [self.points[0].hertz, self.points[last].hertz]
    }

    /// The frequencies that a point speaks for.
    fn span(&self, index: usize) -> [f64; 2] {
        let own = self.points[index].hertz;
        if !self.is_swept {
            return [own; 2];
        }
        let before = index.checked_sub(1).map(|own| self.points[own].hertz);
        let after = self.points.get(index + 1).map(|next| next.hertz);
        [before.unwrap_or(own), after.unwrap_or(own)]
    }

    /// How far beside its frequency a tone can be that a point shows.
    fn reach(&self, index: usize) -> f64 {
        let own = self.points[index].hertz;
        let [from, to] = self.span(index);
        (own - from).max(to - own) + self.receiver.bandwidth / 2.0
    }
}

/// What a cable or a probe does, in decibels over frequency.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve(Vec<Point>);

impl Curve {
    pub fn new(points: Vec<Point>) -> Result<Self> {
        ensure!(points.len() > 1, "a curve needs two points or more");
        let grows = points
            .windows(2)
            .all(|pair| pair[0].hertz < pair[1].hertz && pair[0].hertz > 0.0);
        ensure!(grows, "the frequencies of a curve have to grow");
        Ok(Self(points))
    }

    /// `None` outside of its points, because nobody knows how it goes on.
    pub fn at(&self, hertz: f64) -> Option<f64> {
        let after = self.0.iter().position(|own| own.hertz >= hertz)?;
        if self.0[after].hertz == hertz {
            return Some(self.0[after].level);
        }
        let before = self.0[after.checked_sub(1)?];
        Some(between(before, self.0[after], hertz))
    }

    pub fn range(&self) -> [f64; 2] {
        let last = self.0.len() - 1;
        [self.0[0].hertz, self.0[last].hertz]
    }

    /// The lowest and the highest value from one frequency to another, as far as
    /// the curve goes.
    fn extremes(&self, from: f64, to: f64) -> [f64; 2] {
        let [first, last] = self.range();
        let ends = [from, to].map(|end| self.at(end.clamp(first, last)));
        let inner = self.0.iter();
        let inner = inner.filter(|own| (from..=to).contains(&own.hertz));
        let values = ends.into_iter().flatten().chain(inner.map(|own| own.level));
        values.fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], own| {
            [low.min(own), high.max(own)]
        })
    }
}

/// On the straight line through two points, with the frequency on a logarithmic
/// axis.
fn between(one: Point, other: Point, hertz: f64) -> f64 {
    let decades = |to: f64| (to / one.hertz).log10();
    one.level + (other.level - one.level) * decades(hertz) / decades(other.hertz)
}

/// Something in the product with a frequency of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub name: String,
    pub hertz: f64,
}

/// By chance a peak fits a harmonic of a low frequency nearly always. It is said
/// only when at most this share of all frequencies would fit.
const CHANCE: f64 = 0.2;

/// Which source has a harmonic at this frequency, give or take `reach`, and
/// how many times higher it is. The lowest harmonic is the likeliest.
pub fn harmonic_at(hertz: f64, reach: f64, sources: &[Source]) -> Option<(&Source, u32)> {
    let fits = sources.iter().filter_map(|own| {
        let order = (hertz / own.hertz).round();
        let is_near = (hertz - order * own.hertz).abs() <= reach;
        let says_something = 2.0 * reach <= CHANCE * own.hertz;
        (order >= 1.0 && is_near && says_something).then_some((own, order as u32))
    });
    fits.min_by_key(|(_, order)| *order)
}

/// A frequency as somebody reads it from an analyser: `1.5023 MHz`.
pub fn shown_hertz(hertz: f64) -> String {
    let (factor, unit) = match hertz {
        own if own >= 1e9 => (1e9, "GHz"),
        own if own >= 1e6 => (1e6, "MHz"),
        own if own >= 1e3 => (1e3, "kHz"),
        _ => (1.0, "Hz"),
    };
    let text = format!("{:.4}", hertz / factor);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} {unit}")
}

/// The number that stands for a unit of frequency, such as 1e6 for `MHz`.
pub fn hertz_in(unit: &str) -> Result<f64> {
    crate::circuit::read(&format!("1{unit}"), crate::circuit::Unit::Hertz)
        .ok()
        .filter(|own| *own >= 1.0)
        .with_context(|| format!("'{unit}' is no unit of frequency such as MHz"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receiver(detector: Detector, bandwidth: f64) -> Receiver {
        Receiver {
            detector,
            bandwidth,
        }
    }

    #[test]
    fn a_detector_says_something_about_another_one_in_one_direction() {
        let bounds = |own, wanted| receiver(own, 9e3).bounds(&receiver(wanted, 9e3));
        let known = |own, wanted| {
            let own = bounds(own, wanted);
            (own.lower.is_some(), own.higher.is_some())
        };
        use Detector::{Average, Peak, QuasiPeak, Rms};
        for own in Detector::ALL {
            assert_eq!(known(own, own), (true, true), "{own:?}");
            assert_eq!(Detector::named(own.name()), Some(own));
        }
        for wanted in [QuasiPeak, Average, Rms] {
            assert_eq!(known(Peak, wanted), (false, true), "{wanted:?}");
            assert_eq!(known(wanted, Peak), (true, false), "{wanted:?}");
        }
        assert_eq!(known(Average, QuasiPeak), (true, false));
        assert_eq!(known(QuasiPeak, Rms), (false, false));
    }

    #[test]
    fn another_bandwidth_moves_the_reading_in_one_direction() {
        let peak = |bandwidth| receiver(Detector::Peak, bandwidth);
        let wide = peak(10e3).bounds(&peak(9e3));
        assert!((wide.lower.unwrap() - 0.915).abs() < 1e-3, "{wide:?}");
        assert_eq!(wide.higher, Some(0.0));
        let narrow = peak(100e3).bounds(&peak(120e3));
        assert_eq!(narrow.lower, Some(0.0));
        assert!((narrow.higher.unwrap() - 1.584).abs() < 1e-3, "{narrow:?}");
    }

    #[test]
    fn two_filters_are_farther_apart_at_their_sides() {
        let peak = |bandwidth| receiver(Detector::Peak, bandwidth);
        let narrow = peak(100e3).bounds_beside(&peak(120e3));
        assert_eq!(narrow.lower, Some(0.0));
        assert!((narrow.higher.unwrap() - 7.36).abs() < 0.01, "{narrow:?}");
        let wide = peak(10e3).bounds_beside(&peak(9e3));
        assert!((wide.lower.unwrap() - 5.65).abs() < 0.01, "{wide:?}");
        assert_eq!(wide.higher, Some(0.0));
        assert_eq!(
            peak(9e3).bounds_beside(&peak(9e3)),
            peak(9e3).bounds(&peak(9e3))
        );
        // Pulses make more of a difference when one is far narrower.
        let far = peak(1e3).bounds_beside(&peak(120e3));
        assert!((far.higher.unwrap() - 41.6).abs() < 0.1, "{far:?}");
        let average = receiver(Detector::Average, 9e3);
        assert_eq!(average.bounds_beside(&peak(9e3)).higher, None);
    }

    #[test]
    fn a_factor_counts_on_the_whole_way_of_a_sweep() {
        let point = |(hertz, level)| Point { hertz, level };
        let curve = Curve::new([(1e6, 0.0), (2e6, 10.0), (4e6, 0.0)].map(point).into());
        let curve = curve.unwrap();
        let peak = receiver(Detector::Peak, 9e3);
        let added = |is_swept, sign| {
            let points = [(1e6, 50.0), (4e6, 50.0), (9e6, 50.0)].map(point);
            let mut own = Trace::new(points.into(), peak, is_swept).unwrap();
            assert_eq!(own.add(&curve, sign), 1);
            own.shift(1.0);
            let levels: Vec<f64> = own.points().iter().map(|own| own.level).collect();
            (levels, own.doubts)
        };
        assert_eq!(added(false, 1.0), (vec![51.0, 51.0], vec![0.0, 0.0]));
        assert_eq!(added(true, 1.0), (vec![61.0, 61.0], vec![10.0, 10.0]));
        assert_eq!(added(true, -1.0), (vec![51.0, 51.0], vec![10.0, 10.0]));
    }

    #[test]
    fn a_trace_has_growing_frequencies_and_keeps_the_higher_of_two_values() {
        let points = |own: &[(f64, f64)]| {
            let own = own.iter().map(|(hertz, level)| Point {
                hertz: *hertz,
                level: *level,
            });
            own.collect::<Vec<_>>()
        };
        let peak = receiver(Detector::Peak, 1.0);
        let own = Trace::new(points(&[(1.0, 3.0), (2.0, 5.0), (2.0, 4.0)]), peak, false);
        assert_eq!(own.unwrap().points(), points(&[(1.0, 3.0), (2.0, 5.0)]));
        for wrong in [&[(2.0, 0.0), (1.0, 0.0)][..], &[], &[(0.0, 1.0)]] {
            assert!(Trace::new(points(wrong), peak, false).is_err(), "{wrong:?}");
        }
        let average = receiver(Detector::Average, 1.0);
        assert!(Trace::new(points(&[(1.0, 0.0)]), average, true).is_err());
    }

    #[test]
    fn a_curve_is_straight_over_the_logarithm_and_ends() {
        let ends = [(1e6, 10.0), (1e8, 30.0)].map(|(hertz, level)| Point { hertz, level });
        let curve = Curve::new(ends.into()).unwrap();
        assert!((curve.at(1e7).unwrap() - 20.0).abs() < 1e-9);
        assert_eq!((curve.at(1e6), curve.at(1e8)), (Some(10.0), Some(30.0)));
        assert_eq!((curve.at(9e5), curve.at(2e8)), (None, None));
    }

    #[test]
    fn a_peak_fits_a_harmonic_only_when_that_is_no_chance() {
        let sources = [("U3", 500e3), ("/CLK", 25e6)].map(|(name, hertz)| Source {
            name: name.into(),
            hertz,
        });
        let found = |hertz, reach| {
            let found = harmonic_at(hertz, reach, &sources)?;
            Some((&*found.0.name, found.1))
        };
        assert_eq!(found(1.502e6, 4.5e3), Some(("U3", 3)));
        assert_eq!(found(1.51e6, 4.5e3), None);
        assert_eq!(found(25e6, 4.5e3), Some(("/CLK", 1)));
        // 120 kHz are a quarter of the way to the next harmonic of U3.
        assert_eq!(found(75.02e6, 60e3), Some(("/CLK", 3)));
        assert_eq!(found(60.5e6, 60e3), None);
        assert_eq!(found(100e3, 4.5e3), None);
    }

    #[test]
    fn a_frequency_is_shown_as_an_analyser_does() {
        for (hertz, wanted) in [
            (150e3, "150 kHz"),
            (1.50234e6, "1.5023 MHz"),
            (50.0, "50 Hz"),
            (2.4e9, "2.4 GHz"),
        ] {
            assert_eq!(shown_hertz(hertz), wanted);
        }
        assert_eq!(hertz_in("MHz").unwrap(), 1e6);
        assert!(hertz_in("dBm").is_err());
    }
}
