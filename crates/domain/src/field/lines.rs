//! Lines of a grid that lie close where something changes, and far apart where
//! nothing does.

/// How far apart lines should be: `fine` at each feature, and `growth` more for
/// each millimetre away from it, up to `coarse`.
#[derive(Debug, Clone, Default)]
pub struct Sizes {
    pub fine: f64,
    pub coarse: f64,
    pub growth: f64,
    /// Places and spans that need fine lines, as the two ends.
    pub features: Vec<(f64, f64)>,
}

impl Sizes {
    pub fn at(&self, x: f64) -> f64 {
        let away = self.features.iter().map(|(from, to)| {
            let away = (from - x).max(x - to).max(0.0);
            self.fine + self.growth * away
        });
        away.fold(self.coarse, f64::min)
    }
}

/// Lines from the first of `fixed` to the last, with a line at each of them.
/// Of two that are closer than `gap` only the first stays.
pub fn lines(fixed: &[f64], sizes: &Sizes, gap: f64) -> Vec<f64> {
    let mut fixed = fixed.to_vec();
    fixed.sort_by(f64::total_cmp);
    let last = fixed.last().copied();
    let mut kept: Vec<f64> = Vec::new();
    for x in fixed {
        if kept.last().is_none_or(|before| x - before > gap.max(1e-7)) {
            kept.push(x);
        }
    }
    // The end of the grid is more important than the feature before it.
    if let (Some(last), true) = (last, kept.len() > 1) {
        *kept.last_mut().expect("there are two") = last;
    }
    let mut own = Vec::new();
    for pair in kept.windows(2) {
        own.push(pair[0]);
        between(pair[0], pair[1], sizes, &mut own);
    }
    own.extend(kept.last());
    own
}

/// Cells whose number is the integral of one over their size, each with the same
/// share of it.
fn between(from: f64, to: f64, sizes: &Sizes, own: &mut Vec<f64>) {
    const MOST: f64 = 20_000.0;
    let steps = ((to - from) / sizes.fine * 4.0).clamp(16.0, MOST) as usize;
    let step = (to - from) / steps as f64;
    let mut sums = Vec::with_capacity(steps + 1);
    let mut sum = 0.0;
    sums.push(sum);
    for index in 0..steps {
        sum += step / sizes.at(from + (index as f64 + 0.5) * step);
        sums.push(sum);
    }
    // A cell may be a little larger than asked for, but not much.
    let cells = (sum - 0.1).ceil().max(1.0) as usize;
    let mut index = 0;
    for cell in 1..cells {
        let wanted = sum * cell as f64 / cells as f64;
        while sums[index + 1] < wanted {
            index += 1;
        }
        let part = (wanted - sums[index]) / (sums[index + 1] - sums[index]);
        own.push(from + (index as f64 + part) * step);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_close_at_a_feature_and_grow_away_from_it() {
        let sizes = Sizes {
            fine: 0.01,
            coarse: 0.5,
            growth: 0.25,
            features: vec![(1.0, 1.0)],
        };
        let own = lines(&[0.0, 1.0, 5.0], &sizes, 0.0);
        assert_eq!((own[0], *own.last().unwrap()), (0.0, 5.0));
        let at = own.iter().position(|x| (x - 1.0).abs() < 1e-12).unwrap();
        assert!(own[at + 1] - own[at] < 0.013, "{own:?}");
        let sizes: Vec<f64> = own.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(sizes.iter().all(|size| *size > 0.0 && *size < 0.52));
        let steepest = sizes[at..].windows(2).map(|pair| pair[1] / pair[0]);
        assert!(steepest.fold(0.0, f64::max) < 1.35, "{sizes:?}");
    }

    #[test]
    fn a_line_too_close_to_another_goes_away_but_not_the_end() {
        let sizes = Sizes {
            fine: 1.0,
            coarse: 1.0,
            ..Sizes::default()
        };
        assert_eq!(lines(&[0.0, 0.01, 2.0, 1.99], &sizes, 0.1), [0.0, 1.0, 2.0]);
    }
}
