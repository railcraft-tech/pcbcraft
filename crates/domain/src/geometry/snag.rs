//! Parts that KiCad's API cannot move.

use super::Placement;

/// Something in a footprint that KiCad loses when the part comes back through
/// its API, or that pcbcraft cannot turn there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Snag {
    Group,
    Dimension,
    Table,
    ComponentClasses,
    Stackup,
    /// KiCad keeps these settings for a keepout, though they have no effect.
    KeepoutFill,
    LockedZone,
    BoxBorder,
    HatchedDrawing,
    TextBox,
    RoundRectangle,
    Picture,
}

impl Snag {
    pub const ALL: [Self; 12] = [
        Self::Group,
        Self::Dimension,
        Self::Table,
        Self::ComponentClasses,
        Self::Stackup,
        Self::KeepoutFill,
        Self::LockedZone,
        Self::BoxBorder,
        Self::HatchedDrawing,
        Self::TextBox,
        Self::RoundRectangle,
        Self::Picture,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Group => "it has a group, which KiCad would lose",
            Self::Dimension => "it has a dimension, which KiCad would lose",
            Self::Table => "it has a table, which KiCad would lose",
            Self::ComponentClasses => "it has component classes, which KiCad would lose",
            Self::Stackup => "it has a stackup of its own, which KiCad would lose",
            Self::KeepoutFill => {
                "it has a keepout with other fill settings than KiCad's defaults, which KiCad would reset"
            }
            Self::LockedZone => "it has a locked zone, which KiCad would unlock",
            Self::BoxBorder => {
                "it has a text box with a border of its own style, which KiCad would reset"
            }
            Self::HatchedDrawing => "it has a hatched drawing, whose hatching KiCad would lose",
            Self::TextBox => "it has a text box, which pcbcraft turns only by 90 degrees",
            Self::RoundRectangle => {
                "it has a rectangle with round corners, which pcbcraft turns only by 90 degrees"
            }
            Self::Picture => "it has a picture, which pcbcraft can neither turn nor turn over",
        }
    }

    /// Whether it is in the way of this move.
    pub fn stops(self, from: Placement, to: Placement) -> bool {
        let flips = from.back != to.back;
        // KiCad turns a part over first, and then its angle is the opposite.
        let turn = if flips {
            to.rotation + from.rotation
        } else {
            to.rotation - from.rotation
        };
        let off = |step: f64| {
            let rest = turn.rem_euclid(step);
            rest.min(step - rest) > 1e-7
        };
        match self {
            Self::TextBox | Self::RoundRectangle => off(90.0),
            // Which way up KiCad turns it over is its own setting, so the angle
            // that is left to turn is not known before.
            Self::Picture => flips || off(360.0),
            _ => true,
        }
    }

    /// Whether it is in the way when the text of the board file is changed. A
    /// text loses nothing, and most things in it are relative to the part.
    pub fn stops_in_file(self, from: Placement, to: Placement) -> bool {
        match self {
            Self::Dimension | Self::Table => true,
            Self::TextBox | Self::Picture => {
                from.back != to.back || (to.rotation - from.rotation).rem_euclid(360.0) > 1e-7
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Point;

    #[test]
    fn some_are_only_in_the_way_of_a_turn() {
        let stops = |snag: Snag, from: f64, (to, back): (f64, bool)| {
            let place = |rotation, back| Placement {
                at: Point::new(0.0, 0.0),
                rotation,
                back,
            };
            snag.stops(place(from, false), place(to, back))
        };
        assert!(stops(Snag::Group, 0.0, (0.0, false)));
        for (to, all_right) in [(45.0, true), (-45.0, true), (315.0, true), (90.0, false)] {
            assert_eq!(!stops(Snag::TextBox, 45.0, (to, false)), all_right, "{to}");
        }
        // Turned over, 30 degrees are -30.
        assert!(!stops(Snag::RoundRectangle, 30.0, (60.0, true)));
        assert!(stops(Snag::RoundRectangle, 30.0, (30.0, true)));
        assert!(!stops(Snag::Picture, 30.0, (390.0, false)));
        assert!(stops(Snag::Picture, 30.0, (120.0, false)));
        assert!(stops(Snag::Picture, 0.0, (0.0, true)));
    }

    #[test]
    fn a_text_keeps_what_kicad_loses() {
        let place = |x, rotation| Placement {
            at: Point::new(x, 0.0),
            rotation,
            back: false,
        };
        let stops =
            |snag: Snag, rotation| snag.stops_in_file(place(0.0, 0.0), place(1.0, rotation));
        assert!(!stops(Snag::Group, 90.0) && !stops(Snag::RoundRectangle, 45.0));
        assert!(!stops(Snag::TextBox, 0.0) && stops(Snag::TextBox, 90.0));
        assert!(stops(Snag::Dimension, 0.0));
    }
}
