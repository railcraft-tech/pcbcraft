//! How large a text is in the font that KiCad draws schematics with.

use super::place::{Area, Spot};

/// Letters are drawn on a square of this many steps, which has the text size.
const STEPS: i64 = 21;

/// The width of each letter in steps, by blocks of Unicode: the first letter of
/// the block, then one width after the other. Measured from KiCad's drawings.
#[rustfmt::skip]
const WIDTHS: [(u32, &[u8]); 7] = [
    // ASCII
    (0x20, &[
        16, 10, 16, 21, 20, 24, 26, 10, 14, 14, 16, 26, 10, 26, 10, 22, 20, 20, 20, 20, 20, 20, 20, 20,
        20, 20, 10, 10, 26, 26, 26, 18, 27, 18, 21, 21, 21, 19, 18, 21, 22, 10, 16, 21, 17, 24, 22, 22,
        21, 22, 21, 20, 16, 22, 18, 24, 20, 18, 20, 14, 14, 14, 12, 16, 8, 19, 19, 18, 19, 18, 12, 19,
        19, 10, 10, 17, 11, 28, 19, 19, 19, 19, 13, 17, 12, 19, 16, 22, 17, 16, 17, 14, 20, 14, 15,
    ]),
    // Latin
    (0xa0, &[
        16, 10, 18, 19, 21, 24, 10, 18, 12, 36, 15, 20, 26, 0, 36, 12, 16, 26, 16, 16, 8, 22, 23, 16,
        10, 16, 14, 20, 22, 22, 22, 18, 18, 18, 18, 18, 18, 18, 26, 21, 19, 19, 19, 19, 10, 10, 10, 10,
        21, 22, 22, 22, 22, 22, 22, 26, 22, 22, 22, 22, 22, 18, 21, 23, 19, 19, 19, 19, 19, 19, 28, 18,
        18, 18, 18, 18, 10, 10, 12, 12, 19, 19, 19, 19, 19, 19, 19, 26, 19, 19, 19, 19, 19, 16, 19, 16,
        18, 19, 18, 19, 18, 19, 21, 18, 21, 18, 21, 18, 21, 18, 21, 29, 21, 19, 19, 18, 19, 18, 19, 18,
        19, 18, 19, 18, 21, 19, 21, 19, 21, 19, 21, 19, 22, 19, 22, 19, 10, 10, 10, 10, 10, 10, 10, 10,
        10, 10, 26, 20, 16, 10, 21, 17, 17, 17, 11, 17, 11, 17, 17, 17, 15, 17, 11, 22, 19, 22, 19, 22,
        19, 29, 22, 19, 22, 19, 22, 19, 22, 19, 27, 29, 21, 13, 21, 13, 21, 13, 20, 17, 20, 17, 20, 17,
        20, 17, 16, 12, 16, 14, 16, 12, 22, 19, 22, 19, 22, 19, 22, 19, 22, 19, 22, 19, 24, 22, 18, 16,
        16, 20, 17, 20, 17, 20, 17, 12,
    ]),
    // Greek
    (0x386, &[
        20, 16, 25, 28, 16, 0, 27, 0, 27, 30, 11, 18, 21, 18, 18, 19, 20, 22, 24, 10, 21, 18, 24, 22,
        19, 22, 22, 21, 0, 19, 16, 18, 22, 20, 22, 24, 10, 18, 21, 17, 19, 11, 19, 21, 19, 16, 19, 17,
        18, 19, 19, 11, 17, 16, 22, 17, 18, 19, 23, 20, 18, 20, 20, 19, 22, 17, 22, 22, 12, 19, 19, 19,
        22,
    ]),
    // Cyrillic
    (0x400, &[
        19, 19, 24, 18, 21, 20, 10, 10, 16, 33, 33, 24, 21, 22, 20, 22, 18, 21, 21, 18, 24, 19, 32, 20,
        22, 22, 21, 22, 24, 22, 22, 22, 21, 21, 16, 20, 22, 20, 22, 20, 30, 30, 23, 29, 21, 21, 30, 21,
        19, 19, 18, 15, 19, 18, 24, 16, 20, 20, 17, 18, 22, 19, 19, 19, 19, 18, 14, 16, 22, 17, 19, 18,
        24, 24, 18, 24, 17, 18, 26, 18, 18, 18, 17, 15, 18, 17, 10, 12, 10, 25, 26, 17, 17, 20, 16, 21,
    ]),
    // Dashes and quotes
    (0x2010, &[
        12, 12, 20, 12, 24, 24, 20, 16, 10, 10, 10, 10, 16, 16, 16, 16, 18, 18, 26, 26, 10, 20, 30,
    ]),
    // Arrows
    (0x2190, &[
        26, 26, 26, 26, 26, 26,
    ]),
    // Comparisons
    (0x2248, &[
        26, 26, 26, 26, 26, 26, 26, 26, 26, 26, 26, 26, 34, 34, 26, 26, 26, 26, 26, 26, 26, 26, 26, 26,
        26, 26, 26, 26, 26, 26,
    ]),
];

/// A letter that the table does not have, such as a Chinese one.
const UNKNOWN_WIDTH: u8 = 31;

/// How many steps a letter reaches below the line.
fn depth(letter: char) -> i64 {
    match letter {
        'Q' | '_' => 2,
        '$' | ',' | ';' | '@' => 3,
        '#' | '\\' | '/' => 5,
        'g' | 'j' | 'p' | 'q' | 'y' | '[' | ']' | '|' => 7,
        '(' | ')' | '{' | '}' => 8,
        _ => 0,
    }
}

/// From one line of a text to the next, in text sizes.
const LINE: f64 = 1.61;

/// The part of the text size that a raised or lowered letter has.
const SMALL: f64 = 0.8;

/// Where the anchor of a text is, along one axis: at its left or upper end, in
/// the middle, or at the other end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Align {
    Start,
    #[default]
    Centre,
    End,
}

/// The look of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Style {
    pub size: i64,
    pub bold: bool,
    pub across: Align,
    pub down: Align,
}

impl Style {
    /// KiCad's usual text size, 1.27 mm.
    pub const SIZE: i64 = 12_700;

    pub fn aligned(across: Align, down: Align) -> Self {
        Self {
            size: Self::SIZE,
            bold: false,
            across,
            down,
        }
    }

    /// From one line of a text to the next.
    pub fn line(self) -> i64 {
        (self.size as f64 * LINE).round() as i64
    }

    pub fn pen(self) -> i64 {
        self.size / if self.bold { 5 } else { 8 }
    }

    /// Where the letters are when the anchor is at zero and the text is not
    /// turned.
    pub fn ink(self, text: &str) -> Area {
        let size = self.size as f64;
        let pen = self.pen() as f64;
        let lines: Vec<String> = shown(text).split('\n').map(str::to_string).collect();
        // These factors are KiCad's own.
        let step = size * LINE;
        let block = size * 1.17 + step * (lines.len() - 1) as f64;
        let first = size
            - pen * 0.052
            - match self.down {
                Align::Start => 0.0,
                Align::Centre => block / 2.0,
                Align::End => block,
            };
        let widths = lines.iter().map(|line| advance(line) * size);
        let width = widths.fold(0.0, f64::max);
        let left = match self.across {
            Align::Start => pen / 1.52,
            Align::Centre => -width / 2.0,
            Align::End => -width - pen / 1.52,
        };
        let bar = if text.contains("~{") { 1.23 } else { 1.0 };
        let last = lines.last().map_or("", String::as_str);
        let low = last.chars().map(depth).max().unwrap_or(0);
        let bottom = first + step * (lines.len() - 1) as f64 + size * low as f64 / STEPS as f64;
        let spot = |x: f64, y: f64| Spot::new(x.round() as i64, y.round() as i64);
        // The last letter ends before the space that follows it.
        Area::between(
            spot(left, first - size * bar),
            spot(left + (width - size * 0.2).max(0.0), bottom),
        )
        .grown(self.pen() / 2)
    }

    /// The area KiCad counts for the text. It is somewhat larger than the ink,
    /// and fields and labels are placed by it.
    pub fn block(self, text: &str) -> Area {
        let size = self.size as f64;
        let pen = self.pen() as f64;
        let text = shown(text);
        let lines: Vec<&str> = text.split('\n').collect();
        let widths = lines.iter().map(|line| advance(line) * size);
        let width = widths.fold(0.0, f64::max) - size * 0.2 + pen * 3.0;
        let line = size + pen * 3.0;
        let slack = line * 0.17;
        let mut height = line + slack + size * LINE * (lines.len() - 1) as f64;
        if text.contains("~{") {
            height += line / 6.0;
        }
        let left = match self.across {
            Align::Start => 0.0,
            Align::Centre => -width / 2.0,
            Align::End => -width,
        };
        let top = match self.down {
            Align::Start => -slack,
            Align::Centre => -height / 2.0,
            Align::End => slack - height,
        };
        let spot = |x: f64, y: f64| Spot::new(x.round() as i64, y.round() as i64);
        Area::between(spot(left, top), spot(left + width, top + height))
    }
}

/// How far the pen gets with a line of text, in text sizes.
fn advance(line: &str) -> f64 {
    let mut steps = 0.0;
    // One entry for each open brace of a marked part: its size.
    let mut sizes = vec![1.0];
    let mut letters = line.chars().peekable();
    while let Some(letter) = letters.next() {
        let size = sizes.last().copied().unwrap_or(1.0);
        if matches!(letter, '~' | '_' | '^') && letters.peek() == Some(&'{') {
            letters.next();
            sizes.push(if letter == '~' { size } else { size * SMALL });
        } else if letter == '}' && sizes.len() > 1 {
            sizes.pop();
        } else {
            steps += f64::from(width_of(letter)) * size;
        }
    }
    steps / STEPS as f64
}

fn width_of(letter: char) -> u8 {
    let code = u32::from(letter);
    let block = WIDTHS.iter().find_map(|(first, widths)| {
        let index = code.checked_sub(*first)?;
        widths.get(index as usize)
    });
    block.copied().unwrap_or(UNKNOWN_WIDTH)
}

/// Letters that KiCad stores by name in names and labels.
const NAMED: [(&str, &str); 14] = [
    ("{slash}", "/"),
    ("{backslash}", "\\"),
    ("{dblquote}", "\""),
    ("{quote}", "'"),
    ("{lt}", "<"),
    ("{gt}", ">"),
    ("{bar}", "|"),
    ("{colon}", ":"),
    ("{comma}", ","),
    ("{space}", " "),
    ("{dollar}", "$"),
    ("{tab}", "\t"),
    ("{return}", "\n"),
    ("{brace}", "{"),
];

/// A stored text as KiCad shows it.
pub fn shown(text: &str) -> String {
    let mut text = text.to_string();
    if text.contains('{') {
        for (name, letter) in NAMED {
            if text.contains(name) {
                text = text.replace(name, letter);
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::super::place::mm;
    use super::*;

    #[test]
    fn a_text_is_as_wide_as_its_letters() {
        let style = Style::aligned(Align::Start, Align::End);
        let gnd = style.ink("GND");
        // KiCad's drawing of it is 3.39 mm wide, without the space beside the
        // first letter.
        assert!((mm(gnd.width()) - 3.77).abs() < 0.02, "{}", mm(gnd.width()));
        assert!(style.ink("GNDD").width() > gnd.width());
        assert_eq!(style.ink("~{GND}").width(), gnd.width());
        assert!(style.ink("~{GND}").height() > gnd.height());
        assert!(style.ink("V_{CC}").width() < style.ink("VCC").width());
        assert_eq!(style.ink("A{slash}B"), style.ink("A/B"));
        assert!(style.ink("a\nb").height() > 2 * Style::SIZE);
    }

    #[test]
    fn the_anchor_is_where_the_alignment_says() {
        let at = |across, down| Style::aligned(across, down).ink("R12");
        assert!(at(Align::Start, Align::End).min.x > 0);
        assert!(at(Align::End, Align::End).max.x < 0);
        let middle = at(Align::Centre, Align::Centre);
        assert!(middle.holds(Spot::default()));
        assert!(at(Align::Start, Align::End).max.y < 0);
        assert!(at(Align::Start, Align::Start).max.y > 0);
    }
}
