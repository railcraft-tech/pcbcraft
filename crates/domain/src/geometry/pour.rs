//! Copper zones as the rules for filling them. What KiCad last filled them with
//! is in the shapes of the board.

use super::{map_outline, outline_window, rotate_point, Outline, Placement, Point, Window};

/// A copper zone of the board file.
#[derive(Debug, Clone, PartialEq)]
pub struct Pour {
    pub id: String,
    /// What the user calls it, often nothing.
    pub name: String,
    pub net: Option<String>,
    pub layers: Vec<String>,
    pub outline: Outline,
    pub holes: Vec<Outline>,
    /// The higher one is filled first, and the others keep away from it.
    pub priority: u32,
    /// The least distance to copper of other nets.
    pub gap_mm: f64,
    /// No place of the copper is narrower.
    pub min_width_mm: f64,
    pub pads: PadLink,
    pub thermal_gap_mm: f64,
    /// How wide a bridge to a pad may be.
    pub bridge_mm: f64,
    pub islands: IslandRule,
}

/// How the pads of the net are connected to a pour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadLink {
    Solid,
    /// By thin bridges.
    Thermal,
    /// Through pads by thin bridges, the others solidly.
    ThermalThrough,
    None,
}

/// How a pad is tied to a pour that leaves a gap around it: by four bridges
/// from its middle, a quarter turn apart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Relief {
    /// The angle of the pad on the board, as pcbnew shows it.
    pub turn: f64,
    /// The angle of the first bridge in the pad. `None` when it is not known,
    /// as for a pad of several shapes.
    pub first: Option<f64>,
    /// Instead of what the pour says.
    pub link: Option<PadLink>,
    pub gap_mm: Option<f64>,
    pub bridge_mm: Option<f64>,
}

impl Relief {
    /// The same after the part of the pad went elsewhere.
    pub fn moved(self, from: Placement, to: Placement) -> Self {
        let side = if from.back == to.back { 1.0 } else { -1.0 };
        Self {
            turn: side * (self.turn - from.rotation) + to.rotation,
            first: self.first.map(|first| side * first),
            ..self
        }
    }

    /// The box around the pad as it lies when it is not turned.
    fn own_window(&self, pad: &Outline) -> Window {
        let zero = Point::new(0.0, 0.0);
        outline_window(&map_outline(pad, |at| rotate_point(at, zero, self.turn)))
    }

    /// How narrow the pad is.
    pub fn narrow_side(&self, pad: &Outline) -> f64 {
        let window = self.own_window(pad);
        window.width().min(window.height())
    }

    /// Where the bridges end, `reach` away from the copper of the pad.
    pub fn ends(&self, pad: &Outline, reach: f64) -> Option<[Point; 4]> {
        let first = self.first?;
        let zero = Point::new(0.0, 0.0);
        let window = self.own_window(pad);
        let middle = window.center();
        let (wide, high) = (window.width() / 2.0 + reach, window.height() / 2.0 + reach);
        Some([0.0, 90.0, 180.0, 270.0].map(|quarter| {
            let (sin, cos) = (first + quarter).to_radians().sin_cos();
            let far = match pad {
                Outline::Circle { .. } => wide,
                Outline::Path(_) => {
                    let to = |half: f64, share: f64| match share.abs() < 1e-9 {
                        true => f64::INFINITY,
                        false => half / share.abs(),
                    };
                    to(wide, cos).min(to(high, sin))
                }
            };
            let end = Point::new(middle.x + far * cos, middle.y - far * sin);
            rotate_point(end, zero, -self.turn)
        }))
    }
}

/// What happens to pieces of a pour that no pad is connected to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IslandRule {
    Remove,
    Keep,
    /// Those smaller than this many square millimetres go.
    RemoveBelow(f64),
}

/// What a rule area does not allow in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Forbids {
    pub tracks: bool,
    pub vias: bool,
    pub pads: bool,
    pub pours: bool,
    pub parts: bool,
}

impl Forbids {
    pub fn anything(self) -> bool {
        self.tracks || self.vias || self.pads || self.pours || self.parts
    }
}

#[cfg(test)]
mod tests {
    use super::super::{footprint_motion, rectangle};
    use super::*;

    fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn relief(turn: f64, first: f64) -> Relief {
        Relief {
            turn,
            first: Some(first),
            link: None,
            gap_mm: None,
            bridge_mm: None,
        }
    }

    /// The same places, whichever comes first.
    fn assert_same(found: [Point; 4], wanted: [Point; 4]) {
        for own in wanted {
            let mut found = found.iter();
            let near = |at: &Point| (at.x - own.x).hypot(at.y - own.y) < 1e-6;
            assert!(found.any(near), "{own:?} is not in {found:?}");
        }
    }

    #[test]
    fn bridges_go_to_the_sides_of_a_pad() {
        // 2 mm wide and 1 mm high.
        let pad = rectangle(at(10.0, 5.0), 2.0, 1.0);
        let ends = relief(0.0, 90.0).ends(&pad, 0.5).unwrap();
        let wanted = [at(11.5, 5.0), at(8.5, 5.0), at(10.0, 6.0), at(10.0, 4.0)];
        assert_same(ends, wanted);
        // The same copper is a pad 1 mm wide and turned by 90 degrees.
        assert_same(relief(90.0, 90.0).ends(&pad, 0.5).unwrap(), wanted);
        // Aslant they end at the box around the pad, a round one has none.
        let ends = relief(0.0, 45.0).ends(&pad, 0.5).unwrap();
        assert_same(
            ends,
            [at(11.0, 4.0), at(9.0, 4.0), at(9.0, 6.0), at(11.0, 6.0)],
        );
        let round = Outline::Circle {
            center: at(0.0, 0.0),
            radius: 1.0,
        };
        let ends = relief(30.0, 45.0).ends(&round, 0.5).unwrap();
        assert!(ends
            .iter()
            .all(|end| (end.x.hypot(end.y) - 1.5).abs() < 1e-9));
        let unknown = Relief {
            first: None,
            ..relief(0.0, 0.0)
        };
        assert!(unknown.ends(&pad, 0.5).is_none());
    }

    #[test]
    fn bridges_move_with_the_part() {
        let from = Placement {
            at: at(3.0, 4.0),
            rotation: 20.0,
            back: false,
        };
        let pad = map_outline(&rectangle(at(1.0, 0.5), 2.0, 1.0), |point| {
            let turned = rotate_point(point, at(0.0, 0.0), -35.0);
            at(turned.x + 3.0, turned.y + 4.0)
        });
        let own = relief(35.0, 30.0);
        for (rotation, back) in [(110.0, false), (-70.0, true)] {
            let to = Placement {
                at: at(-6.0, 1.0),
                rotation,
                back,
            };
            let motion = footprint_motion(from, to);
            let moved = own.moved(from, to).ends(&map_outline(&pad, motion), 0.4);
            assert_same(moved.unwrap(), own.ends(&pad, 0.4).unwrap().map(motion));
        }
    }
}
