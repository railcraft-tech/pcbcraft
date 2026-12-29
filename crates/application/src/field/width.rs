//! The width of a track for an impedance, from any program that solves fields.

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_domain::field::{Cut, Impedance};
use pcbcraft_domain::stackup::Line;

use super::{impedance::solve, short, Left, MASK_AND_SIDES};
use crate::ports::{FieldSolver, FoundWidth, ImpedanceCalculator, LineQuestion};

/// Widths to look between.
const NARROWEST: f64 = 0.03;
const WIDEST: f64 = 8.0;
/// The bricks change with the width, so no answer is much finer than this.
const CLOSE_ENOUGH: f64 = 0.0005;
const STEPS: usize = 12;

/// Solves fields to calculate impedances.
pub struct FieldCalculator<'a> {
    pub solver: &'a dyn FieldSolver,
    pub left: Left<'a>,
}

impl FieldCalculator<'_> {
    fn field(&self, line: &Line) -> Result<Impedance> {
        let (stack, cut) = Cut::of_line(line).context("the line has no plane")?;
        solve(self.solver, &stack, &cut, self.left)
    }

    /// The impedance falls about evenly with the logarithm of the width, so a
    /// straight line through the last two answers leads to the next width.
    fn width(&self, line: &Line, ohms: f64) -> Result<FoundWidth> {
        let near = line.planes()[0].mm;
        let mut width = near.clamp(NARROWEST, WIDEST);
        let mut before: Option<(f64, f64)> = None;
        for _ in 0..STEPS {
            let own = self.field(&line.with_width(width))?;
            let off = own.ohms - ohms;
            if off.abs() < CLOSE_ENOUGH * ohms {
                return Ok(answer(width, own));
            }
            let is_end = match off > 0.0 {
                true => width >= WIDEST,
                false => width <= NARROWEST,
            };
            if is_end {
                bail!(
                    "no width from {NARROWEST} to {WIDEST} mm gives {ohms} Ω: {width} mm has {} Ω",
                    short(own.ohms)
                );
            }
            let at = width.ln();
            let falls = match before {
                Some((other, ohms)) if other != at => (own.ohms - ohms) / (at - other),
                _ => -own.ohms / 2.0,
            };
            // Never uphill, and never too far at once.
            let falls = falls.min(-own.ohms / 10.0);
            before = Some((at, own.ohms));
            width = (at - (off / falls).clamp(-2.0, 2.0)).exp();
            width = width.clamp(NARROWEST, WIDEST);
        }
        bail!("found no width for {ohms} Ω in {STEPS} tries")
    }
}

fn answer(width_mm: f64, own: Impedance) -> FoundWidth {
    FoundWidth {
        width_mm,
        ohms: own.ohms,
        epsilon_eff: Some(own.epsilon),
    }
}

impl ImpedanceCalculator for FieldCalculator<'_> {
    fn epsilon(&self) -> Option<f64> {
        None
    }

    fn check(&self, question: &LineQuestion) -> Result<()> {
        let track = question.line.track;
        if question.ohms.is_none() {
            ensure!(
                (NARROWEST..=WIDEST).contains(&track.width),
                "a width is from {NARROWEST} to {WIDEST} mm here"
            );
        }
        for gap in [track.gap, track.ground_gap].into_iter().flatten() {
            ensure!(
                (0.03..=3.0).contains(&gap),
                "a gap is from 0.03 to 3 mm here"
            );
        }
        Ok(())
    }

    fn solve(&self, questions: &[LineQuestion]) -> Result<Vec<Result<FoundWidth>>> {
        let own = questions.iter().map(|own| match own.ohms {
            Some(ohms) => self.width(&own.line, ohms),
            None => Ok(answer(own.line.track.width, self.field(&own.line)?)),
        });
        Ok(own.collect())
    }

    fn assumes(&self, _: &Line) -> Vec<String> {
        vec![MASK_AND_SIDES.into()]
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use pcbcraft_domain::field::Diffusion;
    use pcbcraft_domain::stackup::{Side, Track};

    use super::*;

    /// All of the field is in the bricks around the track, so a wider one has
    /// more of it. It counts its runs.
    struct Plates(AtomicUsize);

    impl FieldSolver for Plates {
        fn solve(&self, question: &Diffusion, _: Duration) -> Result<Vec<f64>> {
            self.0.fetch_add(1, Ordering::Relaxed);
            let bricks = &question.bricks;
            let nodes = bricks.nodes();
            let mut own = vec![0.0; nodes.len()];
            for face in question.faces.iter().filter(|face| face.edge == 0) {
                for node in bricks.face_nodes(&nodes, face.brick, face.side) {
                    own[node as usize] = 1.0;
                }
            }
            Ok(own)
        }
    }

    fn line(width: f64) -> Line {
        Line {
            layer: 0,
            track: Track {
                width,
                gap: None,
                ground_gap: None,
            },
            copper_mm: 0.035,
            base: Side {
                mm: 0.2,
                epsilon: 4.3,
                plane: 1,
            },
            cover: None,
        }
    }

    #[test]
    fn the_width_that_is_found_has_the_impedance() {
        let plates = Plates(AtomicUsize::new(0));
        let own = FieldCalculator {
            solver: &plates,
            left: &|| Duration::from_secs(1),
        };
        let given = LineQuestion {
            line: line(0.4),
            ohms: None,
        };
        let there = own.solve(&[given]).unwrap().remove(0).unwrap();
        let wanted = LineQuestion {
            line: line(0.0),
            ohms: Some(there.ohms),
        };
        plates.0.store(0, Ordering::Relaxed);
        let back = own.solve(&[wanted]).unwrap().remove(0).unwrap();
        assert!((back.ohms - there.ohms).abs() < 0.001 * there.ohms);
        let runs = plates.0.load(Ordering::Relaxed);
        assert!(runs <= 2 * STEPS, "{runs}");
        let far = LineQuestion {
            line: line(0.0),
            ohms: Some(5000.0),
        };
        let err = own.solve(&[far]).unwrap().remove(0).unwrap_err();
        assert!(err.to_string().contains("no width"), "{err}");
    }
}
