//! A trace against a limit line: what is above, what may be, and what the trace
//! does not show.

use anyhow::{ensure, Result};

use super::{shown_hertz, smallest, Bounds, Frequency, LimitLine, Margin, Receiver, Trace};

/// What is left over when numbers are rounded.
const ROUNDING: f64 = 1e-6;

/// What is asked of a trace.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Question {
    /// How the limit wants it to be measured.
    pub wanted: Receiver,
    /// How far below the limit a level has to be, in decibels.
    pub reserve: f64,
    /// Looks only at this frequency and its multiples, wherever they can be.
    pub harmonics_of: Option<Frequency>,
}

/// What a trace says about a limit at one place, the worst last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    Below,
    /// Below the limit, but closer than the reserve.
    InReserve,
    /// A receiver as the limit wants it may be above, and may not be.
    Open,
    /// A receiver as the limit wants it is above.
    Above,
}

/// Points beside each other that are not simply below the limit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Excess {
    /// The worst of them.
    pub verdict: Verdict,
    /// Where it is worst.
    pub margin: Margin,
    /// How far beside that point a tone can be that it shows.
    pub reach: f64,
}

/// A part of the limit about which the trace says nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    pub from: f64,
    pub to: f64,
    /// The largest distance between two points in it, when there are some that
    /// are too far apart.
    pub widest: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    /// Where the trace is closest to the limit, by its own numbers. `None` when no
    /// point has a limit.
    pub smallest: Option<Margin>,
    /// The smallest margin first.
    pub excesses: Vec<Excess>,
    pub gaps: Vec<Gap>,
    /// The harmonics that the trace does not have, by their number. Where one can be
    /// in a range, a gap says what is missing.
    pub missing: Vec<u32>,
    pub bounds: Bounds,
}

/// A point with the limits that it is held against.
struct Judged {
    margin: Margin,
    /// Above this one it is above, wherever in its span the signal is.
    highest_limit: f64,
    /// By how much the level may be lower.
    doubt: f64,
    reach: f64,
    /// Points of one place that lie beside each other are one peak.
    place: usize,
}

impl Comparison {
    pub fn new(trace: &Trace, line: &LimitLine, question: &Question) -> Result<Self> {
        let bounds = trace.receiver.bounds(&question.wanted);
        ensure!(
            bounds.lower.is_some() || bounds.higher.is_some(),
            "a {} trace says nothing about a limit for {}: either can be the higher one",
            trace.receiver.detector.name(),
            question.wanted.detector.name()
        );
        ensure!(question.reserve >= 0.0, "a reserve is not below 0");
        let (judged, missing, gaps) = match &question.harmonics_of {
            Some(of) => harmonics(trace, line, of)?,
            None => (whole(trace, line), Vec::new(), gaps(trace, line, false)),
        };
        let beside = trace.receiver.bounds_beside(&question.wanted);
        let mut excesses: Vec<Excess> = Vec::new();
        // The place of the last one, while the peak goes on.
        let mut goes_on = None;
        for own in &judged {
            let reach = own.reach + trace.receiver.bandwidth / 2.0;
            let bounds = match line.is_higher_beside(own.margin.point.hertz, reach) {
                true => beside,
                false => bounds,
            };
            let verdict = verdict(own, bounds, question.reserve);
            if verdict == Verdict::Below {
                goes_on = None;
                continue;
            }
            let found = Excess {
                verdict,
                margin: own.margin,
                reach: own.reach,
            };
            match excesses.last_mut() {
                Some(last) if goes_on == Some(own.place) => {
                    let is_closer = own.margin.decibels < last.margin.decibels;
                    if verdict > last.verdict || verdict == last.verdict && is_closer {
                        *last = found;
                    }
                }
                _ => excesses.push(found),
            }
            goes_on = Some(own.place);
        }
        excesses.sort_by(|one, other| one.margin.decibels.total_cmp(&other.margin.decibels));
        Ok(Self {
            smallest: smallest(judged.iter().map(|own| own.margin)),
            excesses,
            gaps,
            missing,
            bounds,
        })
    }

    /// Whether the trace shows for the whole limit that nothing is above it. A
    /// level in the reserve is still below.
    pub fn is_below(&self) -> bool {
        self.smallest.is_some()
            && self.bounds.higher.is_some()
            && self.gaps.is_empty()
            && self.missing.is_empty()
            && self
                .excesses
                .iter()
                .all(|own| own.verdict <= Verdict::InReserve)
    }
}

fn verdict(own: &Judged, bounds: Bounds, reserve: f64) -> Verdict {
    let level = own.margin.point.level;
    let is_above = bounds
        .lower
        .is_some_and(|lower| level - own.doubt - lower > own.highest_limit + ROUNDING);
    let room = bounds.higher.map(|higher| own.margin.decibels - higher);
    match room {
        _ if is_above => Verdict::Above,
        Some(room) if room + ROUNDING >= reserve => Verdict::Below,
        Some(room) if room + ROUNDING >= 0.0 => Verdict::InReserve,
        Some(_) => Verdict::Open,
        // Nothing here can be below, which is said once and not for each point.
        None => Verdict::Below,
    }
}

/// Every point that has a limit.
fn whole(trace: &Trace, line: &LimitLine) -> Vec<Judged> {
    let points = trace.points().iter().enumerate();
    let judged = points.filter_map(|(index, point)| {
        let [from, to] = trace.span(index);
        let [low, high] = line.extremes(from, to)?;
        Some(Judged {
            margin: Margin::new(*point, low),
            highest_limit: match trace.is_swept {
                // The signal may be where there is no limit.
                true if !line.covers(from, to) => f64::INFINITY,
                true => high,
                // At a step the lower limit is the one that counts.
                false => low,
            },
            doubt: trace.doubts[index],
            reach: trace.reach(index),
            place: 0,
        })
    });
    judged.collect()
}

/// The points beside each harmonic, the harmonics that have none, and where the
/// trace has a gap in the range of one.
fn harmonics(
    trace: &Trace,
    line: &LimitLine,
    of: &Frequency,
) -> Result<(Vec<Judged>, Vec<u32>, Vec<Gap>)> {
    let bandwidth = trace.receiver.bandwidth;
    ensure!(
        bandwidth <= of.hertz * (1.0 + ROUNDING),
        "a bandwidth of {} does not tell one harmonic of {} from the next; without harmonics_of \
         the whole limit is looked at",
        shown_hertz(bandwidth),
        of.shown()
    );
    let [first, last] = line.range();
    let mut judged = Vec::new();
    let mut missing = Vec::new();
    let mut ranges = Vec::new();
    for (place, own) in of.harmonics(first, last)?.into_iter().enumerate() {
        if line.extremes(own.from, own.to).is_none() {
            continue;
        }
        let before = judged.len();
        for (index, point) in trace.points().iter().enumerate() {
            let away = (own.from - point.hertz).max(point.hertz - own.to);
            if away > trace.reach(index) * (1.0 + ROUNDING) {
                continue;
            }
            let [from, to] = trace.span(index);
            let [from, to] = [from, to].map(|end| end.clamp(own.from, own.to));
            let Some([low, high]) = line.extremes(from, to) else {
                continue;
            };
            judged.push(Judged {
                margin: Margin::new(*point, low),
                // At a step the lower limit is the one that counts.
                highest_limit: if from < to { high } else { low },
                doubt: trace.doubts[index],
                reach: trace.reach(index),
                place,
            });
        }
        match own.is_exact() {
            true if judged.len() == before => missing.push(own.numbers[0]),
            true => {}
            false => ranges.push([own.from, own.to]),
        }
    }
    ensure!(
        !judged.is_empty() || !missing.is_empty() || !ranges.is_empty(),
        "no harmonic of {} has a limit",
        of.shown()
    );
    let ranges = line.within(&ranges);
    let gaps = ranges.map(|own| gaps(trace, &own, true));
    Ok((judged, missing, gaps.unwrap_or_default()))
}

/// Where the line has a limit and the trace has nothing to say. A tone between two
/// points that are half a bandwidth apart is still seen by both. With `is_seen_beside`
/// a point that is not in a narrow band speaks for it when its filter reaches it.
fn gaps(trace: &Trace, line: &LimitLine, is_seen_beside: bool) -> Vec<Gap> {
    let points = trace.points();
    let half = trace.receiver.bandwidth / 2.0 * (1.0 + ROUNDING);
    // Between which points there is something missing, with how far apart they are.
    let mut holes: Vec<Gap> = Vec::new();
    for pair in points.windows(2) {
        let [from, to] = [pair[0].hertz, pair[1].hertz];
        if trace.is_swept || to - from <= half {
            continue;
        }
        match holes.last_mut() {
            Some(last) if last.to == from => {
                last.to = to;
                let widest = last.widest.unwrap_or(0.0).max(to - from);
                last.widest = Some(widest);
            }
            _ => holes.push(Gap {
                from,
                to,
                widest: Some(to - from),
            }),
        }
    }
    let [first, last] = [0, points.len() - 1].map(|index| {
        let own = points[index].hertz;
        // The first and the last point speak for a little more than themselves.
        (own, trace.reach(index) * (1.0 + ROUNDING))
    });
    let ends = [(0.0, first.0, first.1), (last.0, f64::INFINITY, last.1)];
    let mut found = Vec::new();
    for [from, to] in line.stretches() {
        for (start, stop, allowed) in ends {
            let (start, stop) = (from.max(start), to.min(stop));
            if stop - start > allowed {
                found.push(Gap {
                    from: start,
                    to: stop,
                    widest: None,
                });
            }
        }
        for hole in &holes {
            let (start, stop) = (from.max(hole.from), to.min(hole.to));
            if stop - start > half {
                found.push(Gap {
                    from: start,
                    to: stop,
                    widest: hole.widest,
                });
            }
        }
    }
    // A narrow band can lie between two points that are close enough otherwise.
    let spans = points.iter().enumerate().map(|(index, point)| {
        let [from, to] = trace.span(index);
        let reach = if is_seen_beside {
            trace.reach(index)
        } else {
            0.0
        };
        [from.min(point.hertz - reach), to.max(point.hertz + reach)]
    });
    let spans: Vec<[f64; 2]> = spans.collect();
    // Of a band that ends where the line begins there is only a point.
    for band in line.bands().iter().filter(|own| own.from < own.to) {
        let has_point = spans.iter().any(|[from, to]| band.touches(*from, *to));
        let is_known = |own: &Gap| own.from < band.to && band.from < own.to;
        if !has_point && !found.iter().any(is_known) {
            found.push(Gap {
                from: band.from,
                to: band.to,
                widest: None,
            });
        }
    }
    found.sort_by(|one, other| one.from.total_cmp(&other.from));
    found
}

#[cfg(test)]
mod tests {
    use super::super::{Band, Detector, Point};
    use super::*;

    const LIMIT: f64 = 56.0;

    fn receiver(detector: Detector, bandwidth: f64) -> Receiver {
        Receiver {
            detector,
            bandwidth,
        }
    }

    fn flat(from: f64, to: f64) -> LimitLine {
        let (start, stop) = (LIMIT, LIMIT);
        let band = Band {
            from,
            to,
            start,
            stop,
        };
        LimitLine::new(vec![band]).unwrap()
    }

    /// 40 dB everywhere from 1 to 1.1 MHz, and more at some points.
    fn trace(receiver: Receiver, step: f64, peaks: &[(f64, f64)]) -> Trace {
        let count = (100e3 / step).round() as u32;
        let points = (0..=count).map(|index| {
            let hertz = 1e6 + f64::from(index) * step;
            let peak = peaks.iter().find(|(own, _)| (own - hertz).abs() < 1.0);
            let level = peak.map_or(40.0, |(_, level)| *level);
            Point { hertz, level }
        });
        Trace::new(points.collect(), receiver, false).unwrap()
    }

    fn compared(own: &Trace, wanted: Receiver, reserve: f64) -> Comparison {
        let question = Question {
            wanted,
            reserve,
            harmonics_of: None,
        };
        Comparison::new(own, &flat(1e6, 1.1e6), &question).unwrap()
    }

    fn verdicts(own: &Comparison) -> Vec<Verdict> {
        own.excesses.iter().map(|own| own.verdict).collect()
    }

    #[test]
    fn a_detector_that_reads_more_proves_what_is_below_and_not_what_is_above() {
        let peak = receiver(Detector::Peak, 9e3);
        let quasi = receiver(Detector::QuasiPeak, 9e3);
        let low = compared(&trace(peak, 4e3, &[(1.04e6, 55.0)]), quasi, 0.0);
        assert!(low.is_below(), "{low:?}");
        assert_eq!(low.smallest.unwrap().decibels, 1.0);
        let high = compared(&trace(peak, 4e3, &[(1.04e6, 58.0)]), quasi, 0.0);
        assert_eq!(verdicts(&high), [Verdict::Open]);
        assert!(!high.is_below());
        let same = compared(&trace(peak, 4e3, &[(1.04e6, 58.0)]), peak, 0.0);
        assert_eq!(verdicts(&same), [Verdict::Above]);
    }

    #[test]
    fn a_detector_that_reads_less_proves_what_is_above_and_not_what_is_below() {
        let average = receiver(Detector::Average, 9e3);
        let quasi = receiver(Detector::QuasiPeak, 9e3);
        let low = compared(&trace(average, 4e3, &[]), quasi, 0.0);
        assert!(!low.is_below() && low.excesses.is_empty(), "{low:?}");
        let high = compared(&trace(average, 4e3, &[(1.04e6, 57.0)]), quasi, 0.0);
        assert_eq!(verdicts(&high), [Verdict::Above]);
        let rms = trace(receiver(Detector::Rms, 9e3), 4e3, &[]);
        let question = Question {
            wanted: quasi,
            reserve: 0.0,
            harmonics_of: None,
        };
        let err = Comparison::new(&rms, &flat(1e6, 1.1e6), &question).unwrap_err();
        assert!(err.to_string().contains("either can be"), "{err}");
    }

    #[test]
    fn another_bandwidth_leaves_open_what_it_can_change() {
        let peak = |bandwidth| receiver(Detector::Peak, bandwidth);
        // 10 kHz read up to 0.9 dB more than 9 kHz.
        let wide = |level| compared(&trace(peak(10e3), 4e3, &[(1.04e6, level)]), peak(9e3), 0.0);
        assert!(wide(56.0).is_below());
        assert_eq!(verdicts(&wide(56.5)), [Verdict::Open]);
        assert_eq!(verdicts(&wide(57.0)), [Verdict::Above]);
        // 10 kHz read up to 1.6 dB less than 12 kHz.
        let narrow = |level| {
            let own = trace(peak(10e3), 4e3, &[(1.04e6, level)]);
            compared(&own, peak(12e3), 0.0)
        };
        assert!(narrow(54.4).is_below());
        assert_eq!(verdicts(&narrow(55.0)), [Verdict::Open]);
        assert_eq!(verdicts(&narrow(56.1)), [Verdict::Above]);
    }

    #[test]
    fn points_beside_each_other_are_one_peak() {
        let peak = receiver(Detector::Peak, 9e3);
        let peaks = [
            (1.016e6, 53.0),
            (1.02e6, 57.0),
            (1.024e6, 59.0),
            (1.028e6, 52.0),
            (1.08e6, 52.0),
        ];
        let own = compared(&trace(peak, 4e3, &peaks), peak, 6.0);
        assert_eq!(verdicts(&own), [Verdict::Above, Verdict::InReserve]);
        assert_eq!(own.excesses[0].margin.point.hertz, 1.024e6);
        assert_eq!(own.smallest.unwrap().decibels, -3.0);
    }

    #[test]
    fn what_the_trace_does_not_show_is_a_gap() {
        let peak = receiver(Detector::Peak, 9e3);
        let gaps = |own: &Trace, from, to| {
            let question = Question {
                wanted: peak,
                reserve: 0.0,
                harmonics_of: None,
            };
            let own = Comparison::new(own, &flat(from, to), &question).unwrap();
            assert_eq!(own.is_below(), own.gaps.is_empty());
            own.gaps
        };
        let fine = trace(peak, 4e3, &[]);
        assert_eq!(gaps(&fine, 1e6, 1.1e6), []);
        // A few kilohertz at the end are still inside the filter.
        assert_eq!(gaps(&fine, 0.998e6, 1.102e6), []);
        let found = gaps(&fine, 0.9e6, 1.5e6);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!((found[0].from, found[0].to), (0.9e6, 1e6));
        assert_eq!((found[1].from, found[1].widest), (1.1e6, None));
        let coarse = trace(peak, 20e3, &[]);
        let found = gaps(&coarse, 1.01e6, 1.1e6);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].from, found[0].to), (1.01e6, 1.1e6));
        assert!((found[0].widest.unwrap() - 20e3).abs() < 1e-3);
        // Nothing of the trace is near the limit.
        let question = Question {
            wanted: peak,
            reserve: 0.0,
            harmonics_of: None,
        };
        let far = Comparison::new(&fine, &flat(5e6, 6e6), &question).unwrap();
        assert_eq!((far.smallest, far.gaps.len()), (None, 1));
        assert!(!far.is_below());
    }

    #[test]
    fn a_band_between_two_points_was_not_looked_at() {
        let peak = receiver(Detector::Peak, 9e3);
        let band = |from, to, level| Band {
            from,
            to,
            start: level,
            stop: level,
        };
        let compared = |own: &Trace, bands| {
            let question = Question {
                wanted: peak,
                reserve: 0.0,
                harmonics_of: None,
            };
            Comparison::new(own, &LimitLine::new(bands).unwrap(), &question).unwrap()
        };
        let places = |own: &Comparison| -> Vec<[f64; 2]> {
            own.gaps.iter().map(|own| [own.from, own.to]).collect()
        };
        // Points at 1.04 and 1.044 MHz, and a lower limit for a radio between them.
        let fine = trace(peak, 4e3, &[]);
        let alone = compared(&fine, vec![band(1.041e6, 1.043e6, 20.0)]);
        assert_eq!(places(&alone), [[1.041e6, 1.043e6]]);
        let bands = vec![
            band(1e6, 1.041e6, 56.0),
            band(1.041e6, 1.043e6, 20.0),
            band(1.043e6, 1.1e6, 56.0),
        ];
        let within = compared(&fine, bands);
        assert_eq!(places(&within), [[1.041e6, 1.043e6]]);
        assert!(!alone.is_below() && !within.is_below());
        // Points 20 kHz apart, and a band that is narrower than the filter.
        let coarse = trace(peak, 20e3, &[]);
        let narrow = compared(&coarse, vec![band(1.05e6, 1.053e6, 20.0)]);
        assert_eq!(places(&narrow), [[1.05e6, 1.053e6]]);
        // Beyond the last point of a sweep, but still inside its filter.
        let points = [1e6, 1.1e6].map(|hertz| Point { hertz, level: 40.0 });
        let sweep = Trace::new(points.into(), peak, true).unwrap();
        let after = compared(&sweep, vec![band(1.101e6, 1.103e6, 20.0)]);
        assert_eq!(places(&after), [[1.101e6, 1.103e6]]);
        // A sweep went through the band, and its highest value may be from beside it.
        let through = compared(&sweep, vec![band(1.05e6, 1.053e6, 20.0)]);
        assert_eq!(verdicts(&through), [Verdict::Open]);
    }

    #[test]
    fn a_point_of_a_sweep_speaks_for_the_way_to_its_neighbours() {
        let peak = receiver(Detector::Peak, 9e3);
        let band = |from, to, level| Band {
            from,
            to,
            start: level,
            stop: level,
        };
        let step = LimitLine::new(vec![band(1e6, 2e6, 56.0), band(2e6, 3e6, 60.0)]).unwrap();
        let compared = |level| {
            let points = [(1e6, 40.0), (1.95e6, 40.0), (2.05e6, level), (3e6, 40.0)];
            let points = points.map(|(hertz, level)| Point { hertz, level });
            let own = Trace::new(points.into(), peak, true).unwrap();
            let question = Question {
                wanted: peak,
                reserve: 0.0,
                harmonics_of: None,
            };
            Comparison::new(&own, &step, &question).unwrap()
        };
        assert!(compared(56.0).is_below());
        // The signal can be on either side of the step.
        assert_eq!(verdicts(&compared(58.0)), [Verdict::Open]);
        assert_eq!(verdicts(&compared(61.0)), [Verdict::Above]);
    }

    #[test]
    fn only_harmonics_count_when_they_are_asked_for() {
        let average = receiver(Detector::Rms, 5.0);
        let points = [
            (50.0, 100.0),
            (100.0, 40.0),
            (150.2, 58.0),
            (170.0, 90.0),
            (200.0, 30.0),
        ];
        let points = points.map(|(hertz, level)| Point { hertz, level });
        let own = Trace::new(points.into(), average, false).unwrap();
        let question = Question {
            wanted: average,
            reserve: 0.0,
            harmonics_of: Some(50.0.into()),
        };
        let found = Comparison::new(&own, &flat(100.0, 260.0), &question).unwrap();
        assert_eq!(verdicts(&found), [Verdict::Above]);
        assert_eq!(found.excesses[0].margin.point.hertz, 150.2);
        assert_eq!(found.missing, [5]);
        let question = Question {
            harmonics_of: Some(1e-3.into()),
            ..question
        };
        assert!(Comparison::new(&own, &flat(100.0, 260.0), &question).is_err());
        // With 5 Hz the harmonics of 4 Hz are not to be told apart.
        let question = Question {
            harmonics_of: Some(4.0.into()),
            ..question
        };
        let err = Comparison::new(&own, &flat(100.0, 260.0), &question).unwrap_err();
        assert!(err.to_string().contains("tell one harmonic"), "{err}");
    }

    #[test]
    fn a_converter_that_is_off_is_found_when_its_frequency_says_how_far() {
        let peak = receiver(Detector::Peak, 9e3);
        // Its second harmonic is at 1.04 MHz and not at 1 MHz.
        let own = trace(peak, 4e3, &[(1.04e6, 68.0), (1.08e6, 57.0)]);
        let found = |of: &str, from, to| {
            let question = Question {
                wanted: peak,
                reserve: 0.0,
                harmonics_of: Some(Frequency::read(of).unwrap()),
            };
            Comparison::new(&own, &flat(from, to), &question).unwrap()
        };
        assert!(found("500kHz", 1e6, 1.1e6).is_below());
        let near = found("500kHz ±5%", 1e6, 1.1e6);
        assert_eq!(verdicts(&near), [Verdict::Above], "{near:?}");
        assert_eq!(near.excesses[0].margin.decibels, -12.0);
        let far = found("500kHz ±20%", 1e6, 1.1e6);
        assert_eq!(verdicts(&far), [Verdict::Above; 2]);
        assert_eq!((far.gaps.len(), far.missing.len()), (0, 0));
        // Where it can be and nobody looked.
        let gap = found("500kHz ±20%", 0.95e6, 1.1e6);
        assert_eq!((gap.gaps[0].from, gap.gaps[0].to), (0.95e6, 1e6));
        // A range that is narrower than the filter, beside two points.
        let crystal = found("521kHz ±0.005%", 1e6, 1.1e6);
        assert_eq!((crystal.gaps.len(), verdicts(&crystal).len()), (0, 1));
    }

    #[test]
    fn beside_the_end_of_a_limit_another_bandwidth_leaves_more_open() {
        let peak = |bandwidth| receiver(Detector::Peak, bandwidth);
        let at = |hertz, level| {
            let own = trace(peak(8e3), 4e3, &[(hertz, level)]);
            verdicts(&compared(&own, peak(9e3), 0.0))
        };
        // 1 dB less in the middle, and up to 5 dB at the end.
        assert_eq!(at(1.04e6, 53.0), []);
        assert_eq!(at(1.004e6, 53.0), [Verdict::Open]);
        assert_eq!(at(1.004e6, 50.0), []);
    }

    #[test]
    fn a_factor_that_changes_on_the_way_of_a_sweep_leaves_open_what_is_above() {
        let peak = receiver(Detector::Peak, 9e3);
        let point = |(hertz, level)| Point { hertz, level };
        let curve = [(1e6, 0.0), (1.05e6, 6.0), (1.1e6, 0.0)].map(point);
        let curve = super::super::Curve::new(curve.into()).unwrap();
        let verdict = |level| {
            let points = [(1e6, level), (1.1e6, level)].map(point);
            let mut own = Trace::new(points.into(), peak, true).unwrap();
            own.add(&curve, 1.0);
            verdicts(&compared(&own, peak, 0.0))
        };
        assert_eq!(verdict(49.0), []);
        assert_eq!(verdict(52.0), [Verdict::Open]);
        assert_eq!(verdict(57.0), [Verdict::Above]);
    }
}
