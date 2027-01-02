//! What is printed on a board beside the copper: the texts and lines of the
//! silkscreen, and of the layers for notes.

use std::ops::Range;

use super::{
    footprint_motion, map_outline, opposite_layer, rectangle, rotate_point, stadium, BoardGeometry,
    Outline, Placement, Point, Shape, Source,
};
use crate::schematic::{mm, strokes, units, Align, Letters, Style};

/// A text or a line of the board file. Of a footprint only the texts are
/// listed, because its lines are the business of its library.
#[derive(Debug, Clone, PartialEq)]
pub struct Print {
    /// None when the file has none, as in parts that came from a library
    /// without ids. Nothing can change such a text, because nothing names it.
    pub id: Option<String>,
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
    pub is_italic: bool,
    /// Drawn in a font of the system and not in the one of KiCad, whose letters are
    /// known.
    pub has_other_font: bool,
    /// Drawn the other way round when it would stand on its head, as KiCad does
    /// it with the texts of footprints.
    pub stays_upright: bool,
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
    pub fn has_id(&self, id: &str) -> bool {
        self.id.as_deref() == Some(id)
    }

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
        let letters = self.measured().unwrap_or_else(|| self.estimated());
        map_outline(&letters, |point| {
            let turned = rotate_point(point, Point::new(0.0, 0.0), -self.drawn_rotation());
            Point::new(turned.x + self.at.x, turned.y + self.at.y)
        })
    }

    /// The box of a text whose letters are known, around its anchor.
    fn measured(&self) -> Option<Outline> {
        if self.has_other_font {
            return None;
        }
        let pen = self.stroke.unwrap_or(self.height / 8.0);
        let letters = Letters {
            width: self.width,
            height: self.height,
            pen,
            is_italic: self.is_italic,
        };
        let [left, right, top, bottom] = strokes(&self.words, letters, self.across, self.down)?;
        let side = if self.is_mirrored { -1.0 } else { 1.0 };
        let middle = Point::new((left + right) / 2.0 * side, (top + bottom) / 2.0);
        Some(rectangle(middle, right - left + pen, bottom - top + pen))
    }

    /// The box of any other text. It is somewhat too wide.
    fn estimated(&self) -> Outline {
        let style = Style {
            size: units(self.height),
            ..Style::aligned(self.across, self.down)
        };
        let ink = style.ink(&self.words);
        // The measure is for letters as wide as high, with a pen of an eighth.
        let across = self.width / self.height * if self.is_mirrored { -1.0 } else { 1.0 };
        let usual = mm(style.pen());
        let pen = self.stroke.map_or(0.0, |pen| (pen - usual).max(0.0));
        // It leaves the room beside the letters at their left end alone, and has
        // their feet a step of the font too high.
        let middle = Point::new(
            (mm(ink.min.x + ink.max.x) / 2.0 + self.height * 0.1) * across,
            mm(ink.min.y + ink.max.y) / 2.0 + self.height / 21.0,
        );
        let lean = if self.is_italic {
            self.height / 4.0
        } else {
            0.0
        };
        rectangle(
            middle,
            mm(ink.max.x - ink.min.x) * across.abs() + pen + lean,
            mm(ink.max.y - ink.min.y) + pen,
        )
    }

    fn drawn_rotation(&self) -> f64 {
        let is_on_its_head = self.rotation > 90.0 && self.rotation <= 270.0;
        match self.stays_upright && is_on_its_head {
            true => self.rotation - 180.0,
            false => self.rotation,
        }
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
    use super::super::{outline_window, Window};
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
            is_italic: false,
            has_other_font: false,
            stays_upright: true,
            is_hidden: false,
        }
    }

    fn print(layer: &str) -> Print {
        Print {
            id: Some("t".into()),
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
    fn a_text_of_a_part_is_never_on_its_head() {
        let long = |rotation: f64, stays_upright: bool| {
            let text = Text {
                across: Align::Start,
                rotation,
                stays_upright,
                ..text()
            };
            outline_window(&text.outline())
        };
        // From the anchor to the right, or to the left when it may be turned.
        let is_right = |own: Window| own.x_min > 12.0 && own.x_max > 13.0;
        let is_left = |own: Window| own.x_max < 12.0 && own.x_min < 11.0;
        assert!(is_right(long(0.0, true)) && is_right(long(180.0, true)));
        assert!(is_right(long(0.0, false)) && is_left(long(180.0, false)));
        assert_eq!(long(90.0, true), long(270.0, true));
        assert_ne!(long(90.0, false), long(270.0, false));
        // KiCad draws the letters of "HH" 1.62 mm wide around the middle and
        // their feet 0.457 mm below it, with a pen of 0.1 mm.
        let middle = Text {
            words: "HH".into(),
            stroke: Some(0.1),
            ..text()
        };
        let own = outline_window(&middle.outline());
        assert!((own.x_min + own.x_max - 24.0).abs() < 1e-4, "{own:?}");
        assert!((own.x_max - 12.86).abs() < 1e-3, "{own:?}");
        assert!((own.y_max - 10.507).abs() < 1e-3, "{own:?}");
        assert!((own.y_min - 9.407).abs() < 1e-3, "{own:?}");
        // Italic letters lean to the right: KiCad draws the upper end of the last one
        // 0.119 mm further there, and the feet of the first 0.006 mm further left.
        let italic = Text {
            is_italic: true,
            ..middle.clone()
        };
        let lean = outline_window(&italic.outline());
        assert!((lean.x_max - own.x_max - 0.119).abs() < 1e-3, "{lean:?}");
        assert!((own.x_min - lean.x_min - 0.006).abs() < 1e-3, "{lean:?}");
        let back = Text {
            is_mirrored: true,
            ..italic.clone()
        };
        let back = outline_window(&back.outline());
        assert!((back.x_min + lean.x_max - 24.0).abs() < 1e-6, "{back:?}");
        // Nobody knows the letters of another font.
        let other = Text {
            has_other_font: true,
            ..middle.clone()
        };
        assert!(outline_window(&other.outline()).width() > own.width());
        // With a letter that nobody measured the box has room to spare.
        let words = "HH\u{e9}".into();
        let other = outline_window(&Text { words, ..middle }.outline());
        assert!(other.y_max > own.y_max && other.width() > own.width());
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
        // The pen stays as thick as it was.
        let letters = |own: Window| own.width() - 0.15;
        assert!((letters(large) - 2.0 * letters(small)).abs() < 1e-9);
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
