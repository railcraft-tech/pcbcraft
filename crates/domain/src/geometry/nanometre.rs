//! Lengths in the steps that KiCad counts in.

/// What two things lose at most that are on a limit, because the board file has
/// each place as a whole nanometre.
const ROUNDED_MM: f64 = 1e-6;

/// Without the fractions of a nanometre. No board file has them. They come from
/// calculating, and fall one way or the other with the place on the board.
pub fn whole_nm(mm: f64) -> f64 {
    (mm * 1e6).round() / 1e6
}

/// Whether a length is under a limit. What a factory asks for is compared here,
/// so that the same gap is judged alike wherever it is.
pub fn is_below(mm: f64, limit: f64) -> bool {
    whole_nm(limit - mm) > ROUNDED_MM
}

#[cfg(test)]
mod tests {
    use super::super::{distance, Point};
    use super::*;

    #[test]
    fn a_length_on_a_limit_is_not_below_it_wherever_it_is_measured() {
        let gap_at = |x: f64| (x + 0.305) - (x + 0.3);
        let gaps: Vec<f64> = (0..200).map(|step| gap_at(step as f64 * 0.73)).collect();
        assert!(gaps.iter().any(|gap| *gap < 0.005), "{gaps:?}");
        assert!(gaps.iter().any(|gap| *gap > 0.005), "{gaps:?}");
        for gap in gaps {
            assert!(!is_below(gap, 0.005), "{gap}");
            assert!(!is_below(0.005, gap), "{gap}");
            assert!(is_below(gap - 2e-6, 0.005), "{gap}");
        }
    }

    #[test]
    fn two_places_in_a_board_file_keep_the_limit_that_they_were_put_at() {
        let in_file = |x: f64, y: f64| Point::new(whole_nm(x), whole_nm(y));
        let mut shortest = f64::INFINITY;
        for step in 0..900 {
            let angle = f64::from(step) * 0.1_f64.to_radians();
            let (x, y) = (27.0 + f64::from(step) * 1e-3 / 7.0, 21.0);
            let other = in_file(x + 0.5 * angle.cos(), y + 0.5 * angle.sin());
            let apart = distance(in_file(x, y), other);
            shortest = f64::min(shortest, apart);
            assert!(!is_below(apart, 0.5), "{apart}");
        }
        assert!(shortest < 0.5 - 0.5e-6, "{shortest}");
    }

    #[test]
    fn what_has_no_length_is_below_nothing() {
        assert!(!is_below(f64::INFINITY, 0.1));
        assert!(!is_below(f64::NAN, 0.1));
    }
}
