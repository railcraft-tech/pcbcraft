//! The letters of a report: DejaVu Sans, its bold, and its monospaced face, cut
//! down to what European languages and electronics need (`assets/README.md`).
//! Slanted text is the upright face, slanted: that is how the oblique faces of
//! DejaVu are drawn.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use ttf_parser::Face as Parsed;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Face {
    Regular,
    Bold,
    Code,
}

/// Stands where no face has a letter.
const UNKNOWN: char = '\u{fffd}';

/// Signs that agents like, and what says the same in one colour.
const ALIKE: [(char, char); 3] = [('✅', '✔'), ('❌', '✘'), ('❗', '!')];

/// They change how their neighbours look, and are nothing by themselves.
const INVISIBLE: [char; 6] = [
    '\u{ad}', '\u{200b}', '\u{200d}', '\u{2060}', '\u{fe0e}', '\u{fe0f}',
];

impl Face {
    pub const ALL: [Self; 3] = [Self::Regular, Self::Bold, Self::Code];

    pub fn name(self) -> &'static str {
        match self {
            Self::Regular => "DejaVuSans",
            Self::Bold => "DejaVuSans-Bold",
            Self::Code => "DejaVuSansMono",
        }
    }

    pub fn file(self) -> &'static [u8] {
        match self {
            Self::Regular => include_bytes!("../../assets/DejaVuSans-Report.ttf"),
            Self::Bold => include_bytes!("../../assets/DejaVuSans-Bold-Report.ttf"),
            Self::Code => include_bytes!("../../assets/DejaVuSansMono-Report.ttf"),
        }
    }

    pub fn parsed(self) -> &'static Parsed<'static> {
        static FACES: OnceLock<[Parsed<'static>; 3]> = OnceLock::new();
        let faces = FACES.get_or_init(|| {
            Self::ALL.map(|face| Parsed::parse(face.file(), 0).expect("an embedded font parses"))
        });
        &faces[self as usize]
    }

    /// The number of `letter` in this face.
    pub fn glyph(self, letter: char) -> Option<u16> {
        self.parsed().glyph_index(letter).map(|glyph| glyph.0)
    }

    /// The width of `letter` for text of the size 1.
    pub fn width(self, letter: char) -> f32 {
        let face = self.parsed();
        let glyph = face.glyph_index(letter).unwrap_or_default();
        let width = face.glyph_hor_advance(glyph).unwrap_or_default();
        f32::from(width) / f32::from(face.units_per_em())
    }
}

/// Which letter is drawn for `letter`, and in which face: another one when
/// `wanted` does not have it. `None` for a letter that nobody sees.
pub fn drawn(wanted: Face, letter: char) -> Option<(char, Face)> {
    if INVISIBLE.contains(&letter) {
        return None;
    }
    if letter == '\n' {
        return Some((letter, wanted));
    }
    let alike = ALIKE.iter().find(|(own, _)| *own == letter);
    let letter = alike.map_or(letter, |(_, alike)| *alike);
    let face = [wanted, Face::Regular]
        .into_iter()
        .find(|face| face.glyph(letter).is_some());
    Some(face.map_or((UNKNOWN, Face::Regular), |face| (letter, face)))
}

/// The letters that no face has, and how often each of them is in `texts`.
pub fn unknown<'a>(texts: impl Iterator<Item = &'a str>) -> BTreeMap<char, usize> {
    let mut found = BTreeMap::new();
    for letter in texts.flat_map(str::chars) {
        let is_unknown = drawn(Face::Regular, letter) == Some((UNKNOWN, Face::Regular));
        if is_unknown && letter != UNKNOWN {
            *found.entry(letter).or_default() += 1;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_face_has_the_letters_and_signs_of_a_report() {
        let wanted = "zażółć gęślą jaźń ŁĄŚĆŹŻ äöüß éèçñ șțőű Čžř æøå Ж \
                      Ω\u{2126} µ\u{3bc} λ π Δ ² ³ ° ± × ≤ ≥ ≈ √ ∞ – — → ✓ ✗ ⚠ ☐ ☑ • … „” € ‰ ⌀ �";
        for face in Face::ALL {
            let missing: String = wanted
                .chars()
                .filter(|letter| face.glyph(*letter).is_none())
                .collect();
            assert_eq!(missing, "", "{face:?}");
        }
    }

    #[test]
    fn a_letter_that_no_face_has_is_counted_and_gets_a_sign() {
        assert_eq!(drawn(Face::Bold, 'a'), Some(('a', Face::Bold)));
        assert_eq!(drawn(Face::Bold, '✅'), Some(('✔', Face::Bold)));
        assert_eq!(drawn(Face::Code, '漢'), Some((UNKNOWN, Face::Regular)));
        assert_eq!(drawn(Face::Code, '\u{fe0f}'), None);
        let found = unknown(["⚠\u{fe0f} 漢\n", "a漢🔴"].into_iter());
        assert_eq!(found, BTreeMap::from([('漢', 2), ('🔴', 1)]));
    }
}
