//! A limit over frequency, and how far a point is from it.

use anyhow::{ensure, Result};

use super::{between, Point};

/// A piece of a limit: one straight line on a logarithmic axis of frequency.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub from: f64,
    pub to: f64,
    /// The limit at `from`.
    pub start: f64,
    /// The limit at `to`.
    pub stop: f64,
}

/// How far a point is below its limit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margin {
    pub point: Point,
    pub limit: f64,
    /// In decibels, and below 0 when the point is above the limit.
    pub decibels: f64,
}

impl Margin {
    pub fn new(point: Point, limit: f64) -> Self {
        Self {
            point,
            limit,
            decibels: rounded(limit - point.level),
        }
    }
}

/// The point that is closest to its limit or highest above it. Of two that are
/// alike it is the one with the lower frequency.
pub fn smallest(margins: impl IntoIterator<Item = Margin>) -> Option<Margin> {
    margins.into_iter().reduce(|best, own| {
        let is_alike = (own.decibels - best.decibels).abs() < 1e-12;
        let is_lower = own.point.hertz < best.point.hertz;
        match own.decibels < best.decibels - 1e-12 || is_alike && is_lower {
            true => own,
            false => best,
        }
    })
}

/// Without what a rounding error adds.
fn rounded(decibels: f64) -> f64 {
    (decibels * 1e6).round() / 1e6
}

impl Band {
    pub fn has(&self, hertz: f64) -> bool {
        hertz + 1e-9 >= self.from && hertz <= self.to + 1e-9
    }

    /// Whether a part of it lies between two frequencies.
    pub(super) fn touches(&self, from: f64, to: f64) -> bool {
        self.from <= to + 1e-9 && self.to + 1e-9 >= from
    }

    /// The limit at a frequency inside.
    pub fn at(&self, hertz: f64) -> f64 {
        if self.start == self.stop
            || (self.to - self.from).abs() < 1e-9
            || (hertz - self.from).abs() <= 1e-6
        {
            return self.start;
        }
        if (hertz - self.to).abs() <= 1e-6 {
            return self.stop;
        }
        let ends = [(self.from, self.start), (self.to, self.stop)];
        let [one, other] = ends.map(|(hertz, level)| Point { hertz, level });
        rounded(between(one, other, hertz))
    }

    /// Of the points inside the one that is closest to the limit.
    pub fn smallest_margin(&self, points: &[Point]) -> Option<Margin> {
        let inside = points.iter().filter(|own| self.has(own.hertz));
        smallest(inside.map(|own| Margin::new(*own, self.at(own.hertz))))
    }

    /// The part between two frequencies.
    fn between(&self, from: f64, to: f64) -> Option<Self> {
        let (from, to) = (self.from.max(from), self.to.min(to));
        (from <= to).then(|| Self {
            from,
            to,
            start: self.at(from),
            stop: self.at(to),
        })
    }
}

/// Bands in the order of their frequencies. There may be a step between two of
/// them, and frequencies without a limit.
#[derive(Debug, Clone, PartialEq)]
pub struct LimitLine(Vec<Band>);

impl LimitLine {
    pub fn new(bands: Vec<Band>) -> Result<Self> {
        ensure!(!bands.is_empty(), "a limit needs a band");
        for own in &bands {
            ensure!(
                own.from > 0.0 && own.from < own.to && own.to.is_finite(),
                "a band goes from a frequency above 0 to a higher one"
            );
            ensure!(
                own.start.is_finite() && own.stop.is_finite(),
                "a limit is a number"
            );
        }
        let is_ordered = bands.windows(2).all(|pair| pair[0].to <= pair[1].from);
        ensure!(
            is_ordered,
            "the bands have to follow each other and must not overlap"
        );
        Ok(Self(bands))
    }

    pub fn bands(&self) -> &[Band] {
        &self.0
    }

    /// From the first frequency with a limit to the last.
    pub fn range(&self) -> [f64; 2] {
        [self.0[0].from, self.0[self.0.len() - 1].to]
    }

    /// Only what lies between two frequencies.
    pub fn between(&self, from: f64, to: f64) -> Result<Self> {
        let bands = self.0.iter().filter_map(|own| own.between(from, to));
        // A band that only touches the range has nothing in it.
        let bands: Vec<Band> = bands.filter(|own| own.from < own.to).collect();
        ensure!(
            !bands.is_empty(),
            "the limit has nothing between these frequencies"
        );
        Ok(Self(bands))
    }

    /// The lowest and the highest limit from one frequency to another. `None`
    /// where there is none.
    pub fn extremes(&self, from: f64, to: f64) -> Option<[f64; 2]> {
        let touched = self.0.iter().filter(|own| own.touches(from, to));
        let limits = touched.flat_map(|own| {
            let ends = [from, to].map(|end| end.clamp(own.from, own.to));
            ends.map(|end| own.at(end))
        });
        limits.fold(None, |found, own| {
            let [low, high] = found.unwrap_or([own; 2]);
            Some([low.min(own), high.max(own)])
        })
    }

    /// The limit at a frequency. Where two bands meet the lower one counts.
    pub fn at(&self, hertz: f64) -> Option<f64> {
        self.extremes(hertz, hertz).map(|[low, _]| low)
    }

    /// Whether there is a limit everywhere from one frequency to another.
    pub(super) fn covers(&self, from: f64, to: f64) -> bool {
        let mut stretches = self.stretches().into_iter();
        stretches.any(|[start, stop]| start <= from + 1e-9 && to <= stop + 1e-9)
    }

    /// The limit as lines to draw, one for each stretch, with an upright piece
    /// where it has a step.
    pub fn course(&self) -> Vec<Vec<Point>> {
        let ends = |own: &Band| {
            let point = |hertz, level| Point { hertz, level };
            [point(own.from, own.start), point(own.to, own.stop)]
        };
        let stretches = self.0.chunk_by(|one, next| one.to == next.from);
        stretches
            .map(|bands| bands.iter().flat_map(ends).collect())
            .collect()
    }

    /// Where there is a limit without a break, bands that meet taken together.
    pub fn stretches(&self) -> Vec<[f64; 2]> {
        let mut all: Vec<[f64; 2]> = Vec::new();
        for own in &self.0 {
            match all.last_mut() {
                Some(last) if last[1] == own.from => last[1] = own.to,
                _ => all.push([own.from, own.to]),
            }
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(from: f64, to: f64, start: f64, stop: f64) -> Band {
        Band {
            from,
            to,
            start,
            stop,
        }
    }

    /// Falls over the logarithm, then goes on flat, then has a step.
    fn line() -> LimitLine {
        LimitLine::new(vec![
            band(150e3, 500e3, 66.0, 56.0),
            band(500e3, 5e6, 56.0, 56.0),
            band(5e6, 30e6, 60.0, 60.0),
        ])
        .unwrap()
    }

    #[test]
    fn a_limit_is_straight_over_the_logarithm_and_the_lower_one_counts_at_a_step() {
        let line = line();
        let middle = (150e3f64 * 500e3).sqrt();
        for (hertz, wanted) in [
            (150e3, Some(66.0)),
            (middle, Some(61.0)),
            (500e3, Some(56.0)),
            (5e6, Some(56.0)),
            (5.1e6, Some(60.0)),
            (149e3, None),
            (31e6, None),
        ] {
            assert_eq!(line.at(hertz), wanted, "{hertz}");
        }
        assert_eq!(line.extremes(4.9e6, 5.1e6), Some([56.0, 60.0]));
        assert_eq!(line.stretches(), [[150e3, 30e6]]);
    }

    #[test]
    fn a_line_to_draw_goes_up_at_a_step_and_ends_at_a_gap() {
        let bands = vec![
            band(1.0, 2.0, 60.0, 50.0),
            band(2.0, 3.0, 55.0, 55.0),
            band(4.0, 5.0, 40.0, 40.0),
        ];
        let own = LimitLine::new(bands).unwrap().course();
        let pairs = |own: &Vec<Point>| -> Vec<_> {
            let own = own.iter();
            own.map(|own| (own.hertz, own.level)).collect()
        };
        assert_eq!(
            own.iter().map(pairs).collect::<Vec<_>>(),
            [
                vec![(1.0, 60.0), (2.0, 50.0), (2.0, 55.0), (3.0, 55.0)],
                vec![(4.0, 40.0), (5.0, 40.0)],
            ]
        );
    }

    #[test]
    fn a_part_of_a_line_has_the_same_limits() {
        let part = line().between(200e3, 5e6).unwrap();
        assert_eq!(part.range(), [200e3, 5e6]);
        assert_eq!(part.bands().len(), 2);
        assert_eq!(part.at(300e3), line().at(300e3));
        assert!(line().between(40e6, 50e6).is_err());
    }

    #[test]
    fn a_line_with_mistakes_is_refused() {
        for wrong in [
            vec![],
            vec![band(5.0, 1.0, 0.0, 0.0)],
            vec![band(1.0, 5.0, 0.0, 0.0), band(4.0, 9.0, 0.0, 0.0)],
            vec![band(0.0, 5.0, 0.0, 0.0)],
        ] {
            assert!(LimitLine::new(wrong.clone()).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn the_point_with_the_smallest_margin_is_not_the_highest_one() {
        let points = [(500e3, 68.0), (1e6, 61.0), (1.7e6, 61.0), (3e6, 90.0)];
        let points = points.map(|(hertz, level)| Point { hertz, level });
        let own = band(500e3, 1.8e6, 70.0, 60.0);
        let found = own.smallest_margin(&points).unwrap();
        assert_eq!(found.point, points[2]);
        assert!((found.decibels + 0.553).abs() < 1e-3, "{found:?}");
        assert_eq!(own.smallest_margin(&points[3..]), None);
    }
}
