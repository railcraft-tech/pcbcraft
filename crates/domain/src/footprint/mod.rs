//! A footprint as it is drawn, the same way for one on a board and for one of a
//! library: as if the part lay on the front, not turned. So the two can be
//! compared, and a rule can ask what a pad has without knowing the side.

mod compare;
mod metal;

pub use compare::{alike, changes, differences, Differences};
pub use metal::{Metal, ScrewHole, METAL_FIELD};

use crate::geometry::{opposite_layer, rotate_point, stadium, Outline, Point, Window};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Footprint {
    /// Empty for one of a library.
    pub reference: String,
    /// `Library:Name`.
    pub id: String,
    pub place: Placed,
    pub is_in_bom: bool,
    pub is_in_position_file: bool,
    /// Marked "do not populate".
    pub is_unfitted: bool,
    /// What the field [`METAL_FIELD`] says, when the part has it.
    pub metal: Option<String>,
    /// Its type says that it is soldered: SMD or through-hole, and not another.
    pub is_soldered: bool,
    /// Some of its pads join two nets on purpose.
    pub ties_nets: bool,
    pub pads: Vec<Pad>,
    /// What is drawn apart from the pads and the fields of the part.
    pub drawings: Vec<Drawing>,
    /// What it looks like in space.
    pub models: Vec<Model>,
}

impl Footprint {
    /// Whether the machine of an assembly places it. This is what the position
    /// file of KiCad has without the parts that are not fitted.
    pub fn is_placed(&self) -> bool {
        self.is_in_position_file && !self.is_unfitted
    }
}

/// A 3D model of a footprint, as KiCad has it: x to the right, y up on the screen,
/// and z away from the board.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// As it is written, with its variables: `${KIPRJMOD}/case.step`.
    pub file: String,
    /// Millimetres.
    pub offset: [f64; 3],
    pub scale: [f64; 3],
    /// Degrees.
    pub turn: [f64; 3],
    /// KiCad shows it neither in the 3D view nor in an export.
    pub is_hidden: bool,
}

/// Where a footprint is on the board.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub at: Point,
    /// Degrees, as in the board file.
    pub turn: f64,
    pub on_back: bool,
}

impl Default for Placed {
    fn default() -> Self {
        Self {
            at: Point::new(0.0, 0.0),
            turn: 0.0,
            on_back: false,
        }
    }
}

impl Placed {
    /// A place in the footprint as a place on the board.
    pub fn on_board(&self, own: Point) -> Point {
        let y = if self.on_back { -own.y } else { own.y };
        let turned = rotate_point(Point::new(own.x, y), Point::new(0.0, 0.0), -self.turn);
        Point::new(turned.x + self.at.x, turned.y + self.at.y)
    }

    /// A place on the board as a place in the footprint.
    pub fn in_footprint(&self, on_board: Point) -> Point {
        let from = Point::new(on_board.x - self.at.x, on_board.y - self.at.y);
        let own = rotate_point(from, Point::new(0.0, 0.0), self.turn);
        Point::new(own.x, if self.on_back { -own.y } else { own.y })
    }

    /// The layer of the board that a layer of the footprint lies on.
    pub fn layer(&self, own: &str) -> String {
        if self.on_back {
            opposite_layer(own, &[])
        } else {
            own.to_string()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadKind {
    Smd,
    /// Soldered by hand or not at all, such as the contacts of a card edge.
    Contact,
    Through,
    /// A hole without copper in it.
    Hole,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pad {
    /// Empty for a hole, or for an opening that belongs to another pad.
    pub number: String,
    pub kind: PadKind,
    /// `rect`, `roundrect`, `custom`, ...
    pub shape: String,
    pub at: Point,
    /// Degrees, relative to the footprint.
    pub turn: f64,
    pub size: (f64, f64),
    /// From the hole to the middle of the copper.
    pub offset: Point,
    /// Width and height.
    pub drill: Option<(f64, f64)>,
    /// The radius of the corners as a part of the shorter side.
    pub corner: f64,
    /// As they are written: `F.Cu`, `*.Mask`.
    pub layers: Vec<String>,
    /// What a custom pad is put together from.
    pub parts: Vec<Drawing>,
    pub net: Option<String>,
    /// The name of the pin in the symbol, such as `VBUS`.
    pub pin_name: Option<String>,
    /// The electrical type of the pin in the symbol, such as `input`.
    pub pin_type: Option<String>,
    /// What KiCad knows about its use, such as `heatsink`.
    pub usage: Option<String>,
}

impl Pad {
    /// Whether it lies on a layer such as `F.Mask`, which `*.Mask` also names.
    pub fn is_on(&self, layer: &str) -> bool {
        let Some((side, name)) = layer.split_once('.') else {
            return self.layers.iter().any(|own| own == layer);
        };
        self.layers.iter().any(|own| {
            own.split_once('.').is_some_and(|(own_side, own_name)| {
                own_name == name
                    && (own_side == side
                        || own_side == "*"
                        || (own_side == "F&B" && matches!(side, "F" | "B")))
            })
        })
    }

    pub fn has_copper(&self) -> bool {
        self.layers.iter().any(|layer| layer.ends_with(".Cu"))
    }

    /// The middle of its copper, in the footprint.
    pub fn middle(&self) -> Point {
        let offset = rotate_point(self.offset, Point::new(0.0, 0.0), -self.turn);
        Point::new(self.at.x + offset.x, self.at.y + offset.y)
    }

    /// Its hole, in the footprint.
    pub fn hole(&self) -> Option<Outline> {
        let (width, height) = self.drill?;
        let half = (width - height) / 2.0;
        let axis = match half > 0.0 {
            true => Point::new(half, 0.0),
            false => Point::new(0.0, half),
        };
        let axis = rotate_point(axis, Point::new(0.0, 0.0), -self.turn);
        let end = |by: f64| Point::new(self.at.x + axis.x * by, self.at.y + axis.y * by);
        Some(stadium(end(-1.0), end(1.0), width.min(height)))
    }

    /// The upright rectangle around it, in the footprint.
    pub fn window(&self) -> Window {
        let middle = self.middle();
        let turned = |at: Point| rotate_point(at, Point::new(0.0, 0.0), -self.turn);
        let (x, y) = (self.size.0 / 2.0, self.size.1 / 2.0);
        let mut corners = [(x, y), (-x, y), (x, -y), (-x, -y)]
            .map(|(x, y)| Point::new(x, y))
            .to_vec();
        corners.extend(
            self.parts
                .iter()
                .flat_map(|part| part.points.iter().copied()),
        );
        let corners = corners.into_iter().map(turned);
        Window::around(corners.map(|at| Point::new(at.x + middle.x, at.y + middle.y)))
    }
}

/// A line, an area, or a text of a footprint.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    /// `line`, `rect`, `circle`, `arc`, `poly`, `text`, ...
    pub kind: String,
    pub layer: String,
    /// The corners. A circle has its middle, a rectangle two corners.
    pub points: Vec<Point>,
    /// The width of the line, the radius, the size of the letters.
    pub sizes: Vec<f64>,
    pub is_filled: bool,
    pub text: String,
}

impl Drawing {
    /// The upright rectangle around it, in the footprint.
    pub fn window(&self) -> Window {
        let radius = match self.kind.as_str() {
            "circle" => self.sizes.first().copied().unwrap_or(0.0),
            _ => 0.0,
        };
        Window::around(self.points.iter().copied()).grown(radius)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::outline_window;

    #[test]
    fn a_long_hole_turns_with_its_pad() {
        let mut pad = Pad {
            number: "1".into(),
            pin_name: None,
            kind: PadKind::Through,
            shape: "oval".into(),
            at: Point::new(5.0, 1.0),
            turn: 0.0,
            size: (2.0, 3.0),
            offset: Point::new(0.5, 0.0),
            drill: Some((0.8, 1.6)),
            corner: 0.0,
            layers: Vec::new(),
            parts: Vec::new(),
            net: None,
            pin_type: None,
            usage: None,
        };
        let size = |pad: &Pad| {
            let window = outline_window(&pad.hole().unwrap());
            let middle = window.center();
            assert!((middle.x - pad.at.x).hypot(middle.y - pad.at.y) < 1e-9);
            [window.width(), window.height()].map(|own| (own * 1000.0).round() / 1000.0)
        };
        assert_eq!(size(&pad), [0.8, 1.6]);
        pad.turn = 90.0;
        assert_eq!(size(&pad), [1.6, 0.8]);
        pad.drill = Some((1.0, 1.0));
        assert_eq!(size(&pad), [1.0, 1.0]);
        pad.drill = None;
        assert!(pad.hole().is_none());
    }
}
