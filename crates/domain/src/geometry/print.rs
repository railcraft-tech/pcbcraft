//! What is printed on a board beside the copper: the texts and lines of the
//! silkscreen, and of the layers for notes.

use std::ops::Range;

use super::{
    footprint_motion, map_outline, opposite_layer, rectangle, rotate_point, stadium, BoardGeometry,
    Outline, Placement, Point, Shape, Source,
};
use crate::schematic::{mm, units, Align, Style};

/// A text or a line of the board file. Of a footprint only the texts are
/// listed, because its lines are the business of its library.
#[derive(Debug, Clone, PartialEq)]
pub struct Print {
    pub id: String,
    pub layer: String,
    /// The part whose footprint has it.
    pub part: Option<String>,
    pub locked: bool,
    /// Its places in [`BoardGeometry::shapes`].
    /// A hidden text has none.
    pub shapes: Range<usize>,
    /// Lines have none.
    pub text: Option<Text>,
}

/// A text as it is on the board, whatever footprint it is in.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub words: String,
    /// Which field of its part it shows: `Reference`, `Value`, or another.
    pub field: Option<String>,
    pub at: Point,
    /// The angle KiCad shows, counter-clockwise on a screen.
    pub rotation: f64,
    /// Of the letters.
    pub height: f64,
    pub width: f64,
    pub stroke: Option<f64>,
    pub across: Align,
    pub down: Align,
    /// To be read from the back.
    pub is_mirrored: bool,
    pub is_hidden: bool,
}

/// How a text is to change. What is left out stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Restyle {
    pub at: Option<Point>,
    pub rotation: Option<f64>,
    pub height: Option<f64>,
    pub stroke: Option<f64>,
    pub is_hidden: Option<bool>,
}

/// Something to print that the board does not have yet.
#[derive(Debug, Clone, PartialEq)]
pub enum NewPrint {
    Text {
        layer: String,
        text: Text,
    },
    /// Straight pieces through `points`.
    Line {
        layer: String,
        width: f64,
        points: Vec<Point>,
    },
}

/// One change of what is printed.
#[derive(Debug, Clone, PartialEq)]
pub enum PrintChange {
    Add(NewPrint),
    /// The text with this id. Its new place is where it would be if its part
    /// still lay where the board file has it, so it goes along with the part.
    Restyle {
        id: String,
        look: Restyle,
    },
    /// Texts and lines that belong to no part.
    Erase {
        ids: Vec<String>,
    },
}

/// Whether what is on a layer is printed or a note, so that no copper, hole, or
/// opening depends on it.
pub fn is_print_layer(layer: &str) -> bool {
    layer.ends_with(".SilkS")
        || layer.ends_with(".Fab")
        || layer.starts_with("User.")
        || ["Dwgs.User", "Cmts.User", "Eco1.User", "Eco2.User"].contains(&layer)
}

impl BoardGeometry {
    /// The text or line that a shape is of, by its index in [`Self::shapes`].
    pub fn print_with(&self, index: usize) -> Option<&Print> {
        let mut prints = self.prints.iter();
        prints.find(|print| print.shapes.contains(&index))
    }
}

impl Print {
    /// The same after its part went from one place to another.
    pub fn moved(&self, from: Placement, to: Placement) -> Self {
        let layer = match from.back != to.back {
            true => opposite_layer(&self.layer, &[]),
            false => self.layer.clone(),
        };
        let has_face = layer != self.layer;
        let text = self.text.as_ref();
        Self {
            text: text.map(|text| text.moved(from, to, has_face)),
            layer,
            ..self.clone()
        }
    }

    /// What it looks like when it is a text that is seen.
    pub fn shape(&self) -> Option<Shape> {
        let text = self.text.as_ref().filter(|text| !text.is_hidden)?;
        let mut shape = text.shape(&self.layer);
        shape.reference.clone_from(&self.part);
        Some(shape)
    }
}

impl Text {
    /// The box around the letters.
    pub fn outline(&self) -> Outline {
        let style = Style {
            size: units(self.height),
            ..Style::aligned(self.across, self.down)
        };
        let ink = style.ink(&self.words);
        // Around the anchor when the text is centred on it: KiCad turns a text
        // that would stand on its head by 180 degrees.
        let sides = |least: i64, most: i64, align: Align| match align {
            Align::Centre => (-most.max(-least), most.max(-least)),
            _ => (least, most),
        };
        let (left, right) = sides(ink.min.x, ink.max.x, style.across);
        let (top, bottom) = sides(ink.min.y, ink.max.y, style.down);
        // The measure is for letters as wide as high, with a pen of an eighth.
        let across = self.width / self.height * if self.is_mirrored { -1.0 } else { 1.0 };
        let usual = mm(style.pen());
        let pen = self.stroke.map_or(0.0, |pen| (pen - usual).max(0.0));
        let middle = Point::new(mm(left + right) / 2.0 * across, mm(top + bottom) / 2.0);
        let letters = rectangle(
            middle,
            mm(right - left) * across.abs() + pen,
            mm(bottom - top) + pen,
        );
        map_outline(&letters, |point| {
            let turned = rotate_point(point, Point::new(0.0, 0.0), -self.rotation);
            Point::new(turned.x + self.at.x, turned.y + self.at.y)
        })
    }

    fn shape(&self, layer: &str) -> Shape {
        let mut shape = Shape::printed(layer, self.stroke, self.outline());
        shape.text_height_mm = Some(self.height);
        shape
    }

    /// The text after its part went from one place to another. On a layer that
    /// both faces have it is mirrored on the other face, so that it can be read
    /// from there.
    fn moved(&self, from: Placement, to: Placement, has_face: bool) -> Self {
        let own = self.rotation - from.rotation;
        let turns_over = from.back != to.back;
        let rotation = match turns_over {
            true => to.rotation + 180.0 - own,
            false => to.rotation + own,
        };
        Self {
            at: footprint_motion(from, to)(self.at),
            rotation: rotation.rem_euclid(360.0),
            is_mirrored: self.is_mirrored != (turns_over && has_face),
            ..self.clone()
        }
    }
}

impl Restyle {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// This change, and then another.
    pub fn then(&self, next: &Self) -> Self {
        Self {
            at: next.at.or(self.at),
            rotation: next.rotation.or(self.rotation),
            height: next.height.or(self.height),
            stroke: next.stroke.or(self.stroke),
            is_hidden: next.is_hidden.or(self.is_hidden),
        }
    }

    /// The text with this change. Letters keep how wide they are for their
    /// height.
    pub fn on(&self, text: &Text) -> Text {
        let height = self.height.unwrap_or(text.height);
        Text {
            at: self.at.unwrap_or(text.at),
            rotation: self
                .rotation
                .map_or(text.rotation, |angle| angle.rem_euclid(360.0)),
            height,
            width: text.width * height / text.height,
            stroke: self.stroke.or(text.stroke),
            is_hidden: self.is_hidden.unwrap_or(text.is_hidden),
            ..text.clone()
        }
    }
}

impl NewPrint {
    pub fn layer(&self) -> &str {
        match self {
            Self::Text { layer, .. } | Self::Line { layer, .. } => layer,
        }
    }

    /// Itself, or its straight lines one by one, as a board file has them.
    pub fn pieces(&self) -> Vec<Self> {
        let Self::Line {
            layer,
            width,
            points,
        } = self
        else {
            return vec![self.clone()];
        };
        let ends = points.windows(2).filter(|ends| ends[0] != ends[1]);
        let pieces = ends.map(|ends| Self::Line {
            layer: layer.clone(),
            width: *width,
            points: ends.to_vec(),
        });
        pieces.collect()
    }

    pub fn shapes(&self) -> Vec<Shape> {
        match self {
            Self::Text { layer, text } => vec![text.shape(layer)],
            Self::Line {
                layer,
                width,
                points,
            } => points
                .windows(2)
                .map(|ends| Shape::printed(layer, Some(*width), stadium(ends[0], ends[1], *width)))
                .collect(),
        }
    }
}

impl Shape {
    /// Something printed. No rule about copper is about it.
    fn printed(layer: &str, width: Option<f64>, outline: Outline) -> Self {
        let mut shape = Self::area(Source::Graphic, layer, outline);
        shape.blocks = false;
        shape.width = width.filter(|width| *width > 0.0);
        shape
    }
}

#[cfg(test)]
mod tests {
    use super::super::outline_window;
    use super::*;

    fn text() -> Text {
        Text {
            words: "R1".into(),
            field: Some("Reference".into()),
            at: Point::new(12.0, 10.0),
            rotation: 0.0,
            height: 1.0,
            width: 1.0,
            stroke: Some(0.15),
            across: Align::Centre,
            down: Align::Centre,
            is_mirrored: false,
            is_hidden: false,
        }
    }

    fn print(layer: &str) -> Print {
        Print {
            id: "t".into(),
            layer: layer.into(),
            part: Some("R1".into()),
            locked: false,
            shapes: 0..1,
            text: Some(text()),
        }
    }

    fn at(x: f64, y: f64, rotation: f64, back: bool) -> Placement {
        Placement {
            at: Point::new(x, y),
            rotation,
            back,
        }
    }

    #[test]
    fn a_text_goes_along_with_its_part_and_back_again() {
        let (home, away) = (at(10.0, 10.0, 0.0, false), at(20.0, 5.0, 90.0, false));
        let moved = print("F.SilkS").moved(home, away);
        let own = moved.text.as_ref().unwrap();
        assert!((own.at.x - 20.0).abs() < 1e-9 && (own.at.y - 3.0).abs() < 1e-9);
        assert_eq!((own.rotation, own.is_mirrored), (90.0, false));
        for away in [away, at(20.0, 5.0, 30.0, true)] {
            let there = print("F.SilkS").moved(home, away);
            let again = there.moved(away, home);
            let (again, first) = (again.text.unwrap(), text());
            assert!((again.at.x - first.at.x).abs() < 1e-9);
            assert!((again.at.y - first.at.y).abs() < 1e-9);
            assert_eq!(again.rotation, first.rotation);
            assert_eq!(again.is_mirrored, first.is_mirrored);
        }
    }

    #[test]
    fn a_text_is_mirrored_only_on_a_layer_that_both_faces_have() {
        let (home, back) = (at(10.0, 10.0, 0.0, false), at(10.0, 10.0, 0.0, true));
        let silk = print("F.SilkS").moved(home, back);
        assert_eq!(silk.layer, "B.SilkS");
        assert!(silk.text.unwrap().is_mirrored);
        let note = print("Cmts.User").moved(home, back);
        assert_eq!(note.layer, "Cmts.User");
        assert!(!note.text.unwrap().is_mirrored);
    }

    #[test]
    fn larger_letters_keep_their_proportions() {
        let narrow = Text {
            width: 0.8,
            ..text()
        };
        let look = Restyle {
            height: Some(2.0),
            ..Restyle::default()
        };
        let large = look.on(&narrow);
        assert_eq!((large.height, large.width), (2.0, 1.6));
        let (small, large) = (
            outline_window(&narrow.outline()),
            outline_window(&large.outline()),
        );
        assert!(large.x_max - large.x_min > 1.9 * (small.x_max - small.x_min));
    }

    #[test]
    fn a_hidden_text_has_no_shape() {
        let look = Restyle {
            is_hidden: Some(true),
            ..Restyle::default()
        };
        let mut print = print("F.SilkS");
        assert_eq!(print.shape().unwrap().reference.as_deref(), Some("R1"));
        print.text = Some(look.on(&text()));
        assert_eq!(print.shape(), None);
    }
}
