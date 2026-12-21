//! Marks drawn over a picture of the board: lines, arrows, outlines, labels.
//!
//! Positions are board millimetres when the picture has a
//! [`PixelFrame`](crate::geometry::PixelFrame), and pixels when it has none.

use thiserror::Error;

use crate::geometry::{Outline, Point};

#[derive(Debug, Error, PartialEq)]
pub enum OverlayError {
    #[error("colour '{0}' is not #rgb, #rrggbb, #rrggbbaa, or a colour name")]
    BadColor(String),
    #[error(
        "length '{0}' is not a number of millimetres or pixels, for example 0.2, 0.2mm, or 3px"
    )]
    BadLength(String),
    #[error("mark: {0}")]
    BadMark(String),
}

/// One thing drawn, with how it is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub shape: MarkShape,
    pub style: Style,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MarkShape {
    Line {
        from: Point,
        to: Point,
    },
    Polyline {
        points: Vec<Point>,
    },
    /// A line with a head at `to`.
    Arrow {
        from: Point,
        to: Point,
    },
    Circle {
        centre: Point,
        radius: Length,
    },
    Rect {
        min: Point,
        max: Point,
    },
    Polygon {
        points: Vec<Point>,
    },
    /// An outline from the board geometry, arcs included.
    Outline(Outline),
    /// Text on a filled tag whose top-left corner is `at`.
    Label {
        at: Point,
        text: String,
    },
    /// A filled circle centred on `at` with short text inside, such as a step number.
    Marker {
        at: Point,
        text: String,
    },
}

impl MarkShape {
    /// The `kind` a script writes for this shape.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Line { .. } => "line",
            Self::Polyline { .. } => "polyline",
            Self::Arrow { .. } => "arrow",
            Self::Circle { .. } => "circle",
            Self::Rect { .. } => "rect",
            Self::Polygon { .. } => "polygon",
            Self::Outline(_) => "outline",
            Self::Label { .. } => "label",
            Self::Marker { .. } => "marker",
        }
    }
}

/// Every `kind` of mark, in documentation order.
pub const MARK_KINDS: &[&str] = &[
    "line", "polyline", "arrow", "circle", "rect", "polygon", "outline", "label", "marker",
];

/// A distance on the picture: board millimetres, or pixels that stay the same at any zoom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Length {
    Mm(f64),
    Px(f64),
}

impl Length {
    /// `0.2` and `0.2mm` are millimetres, `3px` is pixels. Negative lengths are refused.
    pub fn parse(text: &str) -> Result<Self, OverlayError> {
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let lower = compact.to_ascii_lowercase();
        let (number, make): (&str, fn(f64) -> Self) = if let Some(n) = lower.strip_suffix("px") {
            (n, Self::Px)
        } else if let Some(n) = lower.strip_suffix("mm") {
            (n, Self::Mm)
        } else {
            (&lower, Self::Mm)
        };
        match number.parse::<f64>() {
            Ok(value) if value.is_finite() && value >= 0.0 => Ok(make(value)),
            _ => Err(OverlayError::BadLength(text.to_string())),
        }
    }

    /// Pixels at `px_per_mm`.
    pub fn pixels(self, px_per_mm: f64) -> f64 {
        match self {
            Self::Mm(mm) => mm * px_per_mm,
            Self::Px(px) => px,
        }
    }
}

/// Red, green, blue, alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

/// Colour names a script may use instead of hex.
pub const COLOR_NAMES: &[(&str, Rgba)] = &[
    ("black", Rgba(0, 0, 0, 255)),
    ("white", Rgba(255, 255, 255, 255)),
    ("red", Rgba(255, 59, 48, 255)),
    ("orange", Rgba(255, 149, 0, 255)),
    ("yellow", Rgba(255, 214, 10, 255)),
    ("lime", Rgba(50, 215, 75, 255)),
    ("green", Rgba(0, 160, 60, 255)),
    ("cyan", Rgba(0, 229, 255, 255)),
    ("blue", Rgba(10, 132, 255, 255)),
    ("purple", Rgba(175, 82, 222, 255)),
    ("magenta", Rgba(255, 45, 210, 255)),
    ("pink", Rgba(255, 105, 180, 255)),
    ("gray", Rgba(142, 142, 147, 255)),
    ("grey", Rgba(142, 142, 147, 255)),
];

impl Rgba {
    pub fn parse(text: &str) -> Result<Self, OverlayError> {
        let trimmed = text.trim();
        if let Some(hex) = trimmed.strip_prefix('#') {
            let digits: Vec<u8> = hex
                .chars()
                .map(|c| c.to_digit(16).map(|d| d as u8))
                .collect::<Option<_>>()
                .ok_or_else(|| OverlayError::BadColor(text.to_string()))?;
            let pair = |i: usize| digits[i] * 16 + digits[i + 1];
            return match digits.len() {
                3 => Ok(Self(digits[0] * 17, digits[1] * 17, digits[2] * 17, 255)),
                6 => Ok(Self(pair(0), pair(2), pair(4), 255)),
                8 => Ok(Self(pair(0), pair(2), pair(4), pair(6))),
                _ => Err(OverlayError::BadColor(text.to_string())),
            };
        }
        let lower = trimmed.to_ascii_lowercase();
        COLOR_NAMES
            .iter()
            .find(|(name, _)| *name == lower)
            .map(|(_, rgba)| *rgba)
            .ok_or_else(|| OverlayError::BadColor(text.to_string()))
    }

    /// Black or white, whichever reads better on this colour.
    pub fn contrast(self) -> Self {
        let luminance =
            0.299 * f64::from(self.0) + 0.587 * f64::from(self.1) + 0.114 * f64::from(self.2);
        if luminance > 150.0 {
            Self(0, 0, 0, 255)
        } else {
            Self(255, 255, 255, 255)
        }
    }
}

/// How a mark is drawn. Every field has a default, so a script sets only what it needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub color: Rgba,
    /// Stroke width.
    pub width: Length,
    /// Fill of closed shapes. Labels and markers are always filled, with `color` when this is empty.
    pub fill: Option<Rgba>,
    /// Multiplies the alpha of every colour, from 0 to 1.
    pub opacity: f64,
    /// Dash and gap lengths of the stroke.
    pub dash: Option<(Length, Length)>,
    /// Text height of labels and markers.
    pub text_size: Length,
}

/// Every key of a style map, in documentation order.
pub const STYLE_KEYS: &[&str] = &["color", "width", "fill", "opacity", "dash", "text_size"];

impl Default for Style {
    fn default() -> Self {
        Self {
            color: Rgba(255, 59, 48, 255),
            width: Length::Px(3.0),
            fill: None,
            opacity: 1.0,
            dash: None,
            text_size: Length::Px(16.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_are_millimetres_unless_they_say_pixels() {
        assert_eq!(Length::parse("0.2").unwrap(), Length::Mm(0.2));
        assert_eq!(Length::parse("0.2 mm").unwrap(), Length::Mm(0.2));
        assert_eq!(Length::parse("3px").unwrap(), Length::Px(3.0));
        assert!(Length::parse("-1").is_err());
        assert!(Length::parse("2in").is_err());
        assert_eq!(Length::Mm(0.5).pixels(10.0), 5.0);
        assert_eq!(Length::Px(3.0).pixels(10.0), 3.0);
    }

    #[test]
    fn colours_are_hex_or_names() {
        assert_eq!(Rgba::parse("#fff").unwrap(), Rgba(255, 255, 255, 255));
        assert_eq!(Rgba::parse("#00e5ff").unwrap(), Rgba(0, 229, 255, 255));
        assert_eq!(Rgba::parse("#00e5ff80").unwrap(), Rgba(0, 229, 255, 128));
        assert_eq!(Rgba::parse("Cyan").unwrap(), Rgba(0, 229, 255, 255));
        assert!(Rgba::parse("#12345").is_err());
        assert!(Rgba::parse("teal-ish").is_err());
        assert_eq!(
            Rgba::parse("yellow").unwrap().contrast(),
            Rgba(0, 0, 0, 255)
        );
        assert_eq!(
            Rgba::parse("blue").unwrap().contrast(),
            Rgba(255, 255, 255, 255)
        );
    }

    #[test]
    fn every_shape_has_a_listed_kind() {
        let p = Point::new(0.0, 0.0);
        let shapes = [
            MarkShape::Line { from: p, to: p },
            MarkShape::Polyline { points: vec![] },
            MarkShape::Arrow { from: p, to: p },
            MarkShape::Circle {
                centre: p,
                radius: Length::Mm(1.0),
            },
            MarkShape::Rect { min: p, max: p },
            MarkShape::Polygon { points: vec![] },
            MarkShape::Outline(Outline::Circle {
                center: p,
                radius: 1.0,
            }),
            MarkShape::Label {
                at: p,
                text: String::new(),
            },
            MarkShape::Marker {
                at: p,
                text: String::new(),
            },
        ];
        let kinds: Vec<&str> = shapes.iter().map(MarkShape::kind).collect();
        assert_eq!(kinds, MARK_KINDS);
    }
}
