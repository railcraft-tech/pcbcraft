//! How much of an edge on one line appears on a line beside it, without a program
//! that solves the field.

use std::f64::consts::PI;

/// Two equal lines side by side, in millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SideBySide {
    pub width: f64,
    /// Between their middles.
    pub apart: f64,
    /// Of the copper.
    pub thickness: f64,
    /// To the nearest plane.
    pub height: f64,
    /// To the plane on the other side, when there is one.
    pub cover: Option<f64>,
}

impl SideBySide {
    /// The part of an edge that comes back on the quiet line at the near end, when
    /// the two run together for longer than the edge: a quarter of how much of the
    /// inductance and of the capacitance they share, taken as those of thin wires
    /// over a plane, or between two. A strip counts as a wire of a quarter of its
    /// width and its thickness. The field of real strips gives up to a fifth more.
    pub fn near_end(&self) -> f64 {
        let radius = (self.width + self.thickness) / 4.0;
        let height = self.height + self.thickness / 2.0;
        let (mutual, own) = match self.cover {
            None => {
                let image = 2.0 * height;
                (
                    (1.0 + (image / self.apart).powi(2)).ln(),
                    2.0 * (image / radius).ln(),
                )
            }
            Some(cover) => {
                let between = height + cover + self.thickness / 2.0;
                let turn = (2.0 * PI * height / between).cos();
                let field = |apart: f64| {
                    let own = (PI * apart / between).cosh();
                    ((own - turn) / (own - 1.0)).ln()
                };
                (field(self.apart), field(radius))
            }
        };
        (mutual / own / 2.0).clamp(0.0, 0.5)
    }

    /// The same for a run of `mm`, along which the signal takes `delay` picoseconds
    /// for each, and an edge of `edge` picoseconds. A run is long when the signal
    /// needs half the edge for it.
    pub fn near_end_of(&self, mm: f64, delay: f64, edge: f64) -> f64 {
        self.near_end() * (2.0 * mm * delay / edge).min(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(width: f64, gap: f64, height: f64, cover: Option<f64>) -> SideBySide {
        SideBySide {
            width,
            apart: gap + width,
            thickness: 0.035,
            height,
            cover,
        }
    }

    #[test]
    fn the_near_end_is_at_most_a_fifth_below_that_of_real_strips() {
        // By the method of moments, with strips of 35 µm.
        for (width, gap, height, real) in [
            (0.2, 0.41, 1.53, 0.216),
            (0.3, 1.0, 1.53, 0.136),
            (0.2, 0.2, 0.2104, 0.116),
            (0.2, 0.1, 0.2104, 0.178),
            (0.3, 0.6, 0.2104, 0.036),
            (0.3, 0.15, 0.1, 0.071),
        ] {
            let own = lines(width, gap, height, None).near_end();
            assert!(
                own < real && own > 0.8 * real,
                "{width} {gap} {height}: {own}"
            );
        }
    }

    #[test]
    fn a_second_plane_far_away_changes_nothing_and_a_near_one_much() {
        let open = lines(0.2, 0.2, 0.2, None).near_end();
        let far = lines(0.2, 0.2, 0.2, Some(50.0)).near_end();
        assert!((open - far).abs() < 1e-3, "{open} {far}");
        let covered = lines(0.2, 0.2, 0.2, Some(0.2)).near_end();
        assert!(covered < 0.6 * open, "{covered} {open}");
    }

    #[test]
    fn a_short_run_gives_only_its_share() {
        let own = lines(0.2, 0.41, 1.5, None);
        let share = own.near_end_of(30.0, 5.5, 1000.0) / own.near_end();
        assert!((share - 0.33).abs() < 1e-9);
        assert_eq!(own.near_end_of(200.0, 5.5, 1000.0), own.near_end());
    }
}
