//! Text as tiny-skia paths, from one embedded font.
//!
//! The font is DejaVu Sans, cut down to what `assets/README.md` says. A character
//! it does not have is drawn as the font's empty-box glyph.

use std::sync::OnceLock;

use tiny_skia::{Path, PathBuilder};
use ttf_parser::{Face, OutlineBuilder};

pub(crate) static SANS: &[u8] = include_bytes!("../assets/DejaVuSans-Report.ttf");

fn face() -> &'static Face<'static> {
    static FACE: OnceLock<Face<'static>> = OnceLock::new();
    FACE.get_or_init(|| Face::parse(SANS, 0).expect("the embedded font parses"))
}

/// The size of a line of text at `size` pixels per em.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub width: f32,
    /// Above the baseline.
    pub ascent: f32,
    /// Below the baseline, positive.
    pub descent: f32,
}

pub fn measure(text: &str, size: f32) -> Metrics {
    let face = face();
    let scale = size / f32::from(face.units_per_em());
    let width = text
        .chars()
        .map(|c| f32::from(advance(face, c)) * scale)
        .sum();
    Metrics {
        width,
        ascent: f32::from(face.ascender()) * scale,
        descent: -f32::from(face.descender()) * scale,
    }
}

/// `text` with its baseline starting at (`x`, `baseline`).
pub fn text_path(text: &str, size: f32, x: f32, baseline: f32) -> Option<Path> {
    let face = face();
    let scale = size / f32::from(face.units_per_em());
    let mut pen = Pen {
        path: PathBuilder::new(),
        x,
        y: baseline,
        scale,
    };
    for c in text.chars() {
        face.outline_glyph(face.glyph_index(c).unwrap_or_default(), &mut pen);
        pen.x += f32::from(advance(face, c)) * scale;
    }
    pen.path.finish()
}

/// Horizontal advance of `c`, in font units. A missing character is the
/// font's empty-box glyph, measured and drawn the same way.
fn advance(face: &Face, c: char) -> u16 {
    let id = face.glyph_index(c).unwrap_or_default();
    face.glyph_hor_advance(id)
        .unwrap_or(face.units_per_em() / 2)
}

/// Glyph outlines in font units, flipped so Y grows downward like the picture.
struct Pen {
    path: PathBuilder,
    x: f32,
    y: f32,
    scale: f32,
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.scale, self.y - y * self.scale)
    }
}

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.line_to(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x1, y1) = self.at(x1, y1);
        let (x, y) = self.at(x, y);
        self.path.quad_to(x1, y1, x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x1, y1) = self.at(x1, y1);
        let (x2, y2) = self.at(x2, y2);
        let (x, y) = self.at(x, y);
        self.path.cubic_to(x1, y1, x2, y2, x, y);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_has_width_and_a_path_with_polish_letters() {
        let short = measure("R1", 16.0);
        let long = measure("R1 → zażółć", 16.0);
        assert!(
            short.width > 10.0 && long.width > short.width * 3.0,
            "{short:?} {long:?}"
        );
        assert!(short.ascent > 10.0 && short.descent > 2.0, "{short:?}");
        let path = text_path("Ł", 32.0, 0.0, 32.0).expect("a glyph outline");
        let bounds = path.bounds();
        assert!(bounds.top() < 32.0 && bounds.bottom() <= 33.0, "{bounds:?}");
    }

    #[test]
    fn no_letter_vanishes() {
        // The last one is in no font of a program like this.
        for letter in ["\u{2212}", "Ω", "µ", "≤", "°", "\u{E000}"] {
            let drawn = text_path(letter, 32.0, 0.0, 32.0);
            assert!(drawn.is_some(), "{letter}");
        }
    }
}
