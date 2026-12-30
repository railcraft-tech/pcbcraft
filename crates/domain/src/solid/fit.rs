//! Whether the 3D model of a part is where the part is.

use super::{Extent, Solid, Tree, Vector};
use crate::footprint::Footprint;
use crate::geometry::{BarePlate, Point, Window};

/// A model whose middle is farther beside its part than this share of its own
/// size is not the model of this part, or its offset is wrong. The models of
/// KiCad's demo boards and of real ones are at most 0.12 beside it, connectors at
/// the edge of the board and modules with an antenna among them.
const BESIDE: f64 = 0.25;
/// A model may be this far into the board or above it: many are drawn with their
/// leads a little too low. Of a flat part it is a quarter of its height.
const LEEWAY_MM: f64 = 0.2;
const LEAST_LEEWAY_MM: f64 = 0.1;
/// A model that takes up more than this of the board under it is in the board:
/// the balls or the leads of a part without holes, or the body of one with holes.
/// Pins are in their holes, but a switch can go through the board with a part of
/// its body.
const SHARE: f64 = 0.05;
const SHARE_BESIDE_HOLES: f64 = 0.25;
/// Places that are looked at along each side of a part, and how far the levels
/// below the surface are apart.
const LOOKS: usize = 16;
const STEP_MM: f64 = 0.05;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// How far the middle of the model is from the middle of the part, as KiCad
    /// counts the offset of a model: x to the right and y up.
    pub beside_mm: Option<[f64; 2]>,
    pub height: Option<Height>,
    /// How far it may be in the board or above it.
    pub leeway_mm: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Height {
    /// Nothing of it comes closer to the board.
    Above(f64),
    /// As deep as more of it than the pins is in the board.
    Into(f64),
}

impl Fit {
    /// `models` is everything that is shown of the part, in the frame of the part.
    /// Two of them can be the halves of one, or a socket and what is in it, which
    /// reaches out of the part.
    pub fn of(part: &Footprint, models: &[&Solid], board: &BarePlate) -> Option<Self> {
        let mut model = Solid::default();
        models.iter().for_each(|own| model.add(own));
        let extent = model.extent()?;
        let leeway_mm = (extent.size().z * 0.25).clamp(LEAST_LEEWAY_MM, LEEWAY_MM);
        let mut alone = models.iter().filter_map(|own| own.extent());
        let beside_mm = beside(part, &extent);
        Some(Self {
            beside_mm: beside_mm.filter(|_| alone.all(|own| beside(part, &own).is_some())),
            height: height(part, model, &extent, board, leeway_mm),
            leeway_mm,
        })
    }
}

/// The pads, the courtyard, and the drawing of the body have their middles at
/// different places when a part has all its pins at one end. One that fits is
/// enough.
fn beside(part: &Footprint, model: &Extent) -> Option<[f64; 2]> {
    let pads = part.pads.iter().map(|pad| pad.window());
    let drawn = |layer: &'static str| {
        let own = part.drawings.iter();
        let own = own.filter(move |own| own.layer == layer && own.kind != "text");
        own.map(|own| own.window())
    };
    let areas = [
        middle(pads),
        middle(drawn("F.CrtYd")),
        middle(drawn("F.Fab")),
    ];
    let (own, size) = (model.middle(), model.size());
    let away = |area: Point| {
        let by = [own.x - area.x, area.y - own.y];
        let share = (by[0].abs() / size.x.max(1e-6)).max(by[1].abs() / size.y.max(1e-6));
        (share, by)
    };
    let nearest = areas.into_iter().flatten().map(away);
    let (share, by) = nearest.min_by(|one, two| one.0.total_cmp(&two.0))?;
    (share > BESIDE && by[0].hypot(by[1]) > LEEWAY_MM).then_some(by)
}

fn middle(windows: impl Iterator<Item = Window>) -> Option<Point> {
    let mut corners = windows.flat_map(|own| own.corners()).peekable();
    corners.peek()?;
    Some(Window::around(corners).center())
}

fn height(
    part: &Footprint,
    model: Solid,
    extent: &Extent,
    board: &BarePlate,
    leeway: f64,
) -> Option<Height> {
    let size = extent.size();
    if extent.min.z > leeway {
        return Some(Height::Above(extent.min.z));
    }
    if -extent.min.z <= leeway {
        return None;
    }
    let along = |index: usize| (index as f64 + 0.5) / LOOKS as f64;
    let looks = (0..LOOKS).flat_map(|x| (0..LOOKS).map(move |y| (along(x), along(y))));
    let places = looks.map(|(x, y)| {
        let (x, y) = (extent.min.x + x * size.x, extent.min.y + y * size.y);
        (Point::new(x, y), part.place.on_board(Point::new(x, y)))
    });
    let places: Vec<Point> = places
        .filter(|(_, at)| board.has(*at))
        .map(|(own, _)| own)
        .collect();
    let limit = match part.pads.iter().any(|pad| pad.drill.is_some()) {
        true => SHARE_BESIDE_HOLES,
        false => SHARE,
    };
    let model = Tree::new(model);
    let share = |depth: f64| {
        let is_in = |at: &&Point| model.holds(Vector::new(at.x, at.y, -depth));
        places.iter().filter(is_in).count() as f64 / (LOOKS * LOOKS) as f64
    };
    if share(leeway) <= limit {
        return None;
    }
    let lowest = (-extent.min.z).min(board.thickness_mm);
    let mut depth = leeway;
    while depth + STEP_MM < lowest && share(depth + STEP_MM) > limit {
        depth += STEP_MM;
    }
    // The bottom of the body is between two levels.
    let is_all = lowest - depth <= STEP_MM;
    Some(Height::Into(if is_all { lowest } else { depth }))
}

#[cfg(test)]
mod tests {
    use super::super::tests::block;
    use super::*;
    use crate::footprint::{Drawing, Pad, PadKind, Placed};
    use crate::geometry::{rectangle, Edges, Outline};

    fn pad(x: f64, drill: Option<f64>) -> Pad {
        Pad {
            number: "1".into(),
            pin_name: None,
            kind: if drill.is_some() {
                PadKind::Through
            } else {
                PadKind::Smd
            },
            at: Point::new(x, 0.0),
            turn: 0.0,
            shape: "rect".into(),
            size: (1.0, 1.0),
            drill: drill.map(|own| (own, own)),
            offset: Point::new(0.0, 0.0),
            corner: 0.0,
            layers: Vec::new(),
            parts: Vec::new(),
            net: None,
            pin_type: None,
            usage: None,
        }
    }

    /// Two pads that are 4 mm apart, in the middle of a board or on its back.
    fn part(drill: Option<f64>, on_back: bool) -> Footprint {
        let place = Placed {
            at: Point::new(50.0, 50.0),
            turn: 90.0,
            on_back,
        };
        Footprint {
            place,
            pads: vec![pad(-2.0, drill), pad(2.0, drill)],
            ..Footprint::default()
        }
    }

    /// How a block of 6 by 2 mm fits, whose lowest corner is at a place.
    fn fits(part: &Footprint, at: [f64; 3], height: f64) -> (Option<[f64; 2]>, Option<Height>) {
        let pins: Vec<Outline> = part
            .pads
            .iter()
            .filter_map(|pad| {
                let radius = pad.drill?.0 / 2.0;
                Some(Outline::Circle {
                    center: part.place.on_board(pad.at),
                    radius,
                })
            })
            .collect();
        let outline = rectangle(Point::new(50.0, 50.0), 80.0, 80.0);
        let board = BarePlate {
            edges: Edges {
                boards: vec![&outline],
                cutouts: Vec::new(),
            },
            holes: pins.iter().collect(),
            thickness_mm: 1.6,
        };
        let mut model = block(at, [6.0, 2.0, height]);
        if !pins.is_empty() {
            for x in [-2.0, 2.0] {
                model.add(&block([x - 0.3, -0.3, -3.0], [0.6, 0.6, 3.5]));
            }
        }
        let fit = Fit::of(part, &[&model], &board).unwrap();
        (fit.beside_mm, fit.height)
    }

    fn near(height: Option<Height>, expected: Height) -> bool {
        match (height, expected) {
            (Some(Height::Above(own)), Height::Above(mm)) => (own - mm).abs() < 0.051,
            (Some(Height::Into(own)), Height::Into(mm)) => (own - mm).abs() < 0.051,
            _ => false,
        }
    }

    #[test]
    fn a_model_that_lies_on_its_pads_fits_on_both_sides() {
        for on_back in [false, true] {
            assert_eq!(
                fits(&part(None, on_back), [-3.0, -1.0, 0.0], 2.0),
                (None, None)
            );
            assert_eq!(
                fits(&part(Some(1.0), on_back), [-3.0, -1.0, 0.0], 2.0),
                (None, None)
            );
        }
        // A little too low, and a little beside.
        assert_eq!(
            fits(&part(None, false), [-2.5, -0.8, -0.15], 2.0),
            (None, None)
        );
    }

    #[test]
    fn a_model_beside_its_part_is_found_with_the_way_that_its_offset_is_wrong() {
        let (beside, height) = fits(&part(None, false), [-1.0, -4.0, 0.0], 2.0);
        assert_eq!((beside, height), (Some([2.0, 3.0]), None));
        // Its pins are at one end, and the body has a courtyard around it.
        let mut own = part(None, false);
        own.drawings = vec![Drawing {
            kind: "rect".into(),
            layer: "F.CrtYd".into(),
            points: vec![Point::new(-1.0, -4.5), Point::new(5.0, -1.5)],
            sizes: Vec::new(),
            is_filled: false,
            text: String::new(),
        }];
        assert_eq!(fits(&own, [-1.0, -4.0, 0.0], 2.0), (None, None));
    }

    #[test]
    fn a_socket_on_its_pads_fits_with_a_long_module_in_it() {
        let outline = rectangle(Point::new(50.0, 50.0), 80.0, 80.0);
        let board = BarePlate {
            edges: Edges {
                boards: vec![&outline],
                cutouts: Vec::new(),
            },
            holes: Vec::new(),
            thickness_mm: 1.6,
        };
        let part = part(None, false);
        let socket = block([-3.0, -1.0, 0.0], [6.0, 2.0, 2.0]);
        let module = block([-3.0, 0.0, 2.0], [6.0, 20.0, 1.0]);
        let beside = |models: &[&Solid]| Fit::of(&part, models, &board).unwrap().beside_mm;
        assert_eq!(beside(&[&socket, &module]), None);
        assert!(beside(&[&module]).is_some());
        assert!(beside(&[&module, &module]).is_some());
    }

    #[test]
    fn a_model_in_the_board_or_above_it_is_found() {
        let smd = part(None, false);
        let height = |part: &Footprint, z: f64, height: f64| fits(part, [-3.0, -1.0, z], height).1;
        assert!(near(height(&smd, -0.65, 1.3), Height::Into(0.65)));
        assert!(near(height(&smd, 1.2, 1.3), Height::Above(1.2)));
        // A quarter of a flat part is much.
        assert!(near(height(&smd, -0.15, 0.3), Height::Into(0.15)));
        assert!(near(
            height(&part(None, true), -0.5, 1.0),
            Height::Into(0.5)
        ));
        // Its pins go through the board anyway.
        assert!(near(
            height(&part(Some(1.0), false), -1.0, 5.0),
            Height::Into(1.0)
        ));
    }
}
