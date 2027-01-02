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

/// Where the middle of the pen goes for each letter from `!` on, in steps: from
/// where the letter starts to its left and its right end, and from the line up
/// to its lower and its upper end. Measured from KiCad's drawings.
#[rustfmt::skip]
const DRAWN: [[i8; 4]; 94] = [
    [4, 6, 0, 21], [4, 12, 17, 21], [2, 19, -4, 23], [4, 16, -3, 24], [4, 20, 0, 21], [5, 22, 0, 21],
    [4, 6, 17, 21], [5, 11, -8, 24], [3, 9, -8, 24], [3, 13, 12, 21], [5, 21, 0, 16], [4, 6, -3, 1],
    [5, 21, 8, 8], [4, 6, 0, 2], [2, 20, -5, 22], [4, 16, 0, 21], [4, 16, 0, 21], [3, 16, 0, 21],
    [3, 16, 0, 21], [4, 17, 0, 22], [4, 16, 0, 21], [4, 16, 0, 21], [3, 17, 0, 21], [4, 16, 0, 21],
    [4, 16, 0, 21], [4, 6, 0, 13], [4, 6, -3, 13], [5, 21, 2, 14], [5, 21, 5, 11], [5, 21, 2, 14],
    [4, 14, 0, 21], [4, 23, -3, 17], [2, 16, 0, 21], [5, 17, 0, 21], [4, 17, 0, 21], [5, 17, 0, 21],
    [5, 15, 0, 21], [5, 15, 0, 21], [4, 17, 0, 21], [5, 17, 0, 21], [5, 5, 0, 21], [3, 11, 0, 21],
    [5, 17, 0, 21], [5, 15, 0, 21], [5, 19, 0, 21], [5, 17, 0, 21], [4, 18, 0, 21], [5, 17, 0, 21],
    [4, 19, -2, 21], [5, 17, 0, 21], [4, 16, 0, 21], [2, 14, 0, 21], [5, 17, 0, 21], [2, 16, 0, 21],
    [3, 21, 0, 21], [3, 17, 0, 21], [2, 16, 0, 21], [3, 17, 0, 21], [6, 11, -7, 23], [-2, 16, -4, 23],
    [3, 8, -7, 23], [2, 10, 19, 22], [0, 16, -2, -2], [2, 5, 19, 22], [4, 14, 0, 14], [5, 15, 0, 21],
    [4, 14, 0, 14], [4, 14, 0, 21], [4, 14, 0, 14], [2, 10, 0, 21], [4, 14, -7, 14], [5, 14, 0, 21],
    [4, 6, 0, 21], [1, 6, -7, 21], [5, 13, 0, 21], [5, 8, 0, 21], [5, 23, 0, 14], [5, 14, 0, 14],
    [4, 15, 0, 14], [5, 15, -7, 14], [4, 14, -7, 14], [5, 11, 0, 14], [4, 13, 0, 14], [2, 10, 0, 21],
    [5, 14, 0, 14], [3, 13, 0, 14], [3, 19, 0, 14], [3, 14, 0, 14], [3, 13, -7, 14], [3, 14, 0, 14],
    [4, 11, -8, 24], [10, 10, -7, 23], [3, 10, -8, 24], [2, 12, 8, 10],
];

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

/// How the letters of a text are drawn, in millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letters {
    pub width: f64,
    pub height: f64,
    pub pen: f64,
    /// They lean to the right by an eighth of their height.
    pub is_italic: bool,
}

/// How far the middle of the pen goes from the anchor of a text, in millimetres: to its
/// left, right, upper, and lower end. The room that the font leaves beside a letter is
/// not in it. `None` for a text with marked parts, such as a bar over some letters, or
/// with a letter that nobody measured.
pub fn strokes(text: &str, letters: Letters, across: Align, down: Align) -> Option<[f64; 4]> {
    let Letters {
        width, height, pen, ..
    } = letters;
    let steps = |own: i8| f64::from(own) / STEPS as f64;
    let lean = if letters.is_italic { height / 8.0 } else { 0.0 };
    // They lean around a line that is one step above their feet.
    let leans = |own: i8| steps(own - 1) * lean;
    let text = shown(text);
    let lines: Vec<&str> = text.split('\n').collect();
    // These factors are KiCad's own, and its letters stand a step lower.
    let block = 1.17 + LINE * (lines.len() - 1) as f64;
    let first = 1.0 + 1.0 / STEPS as f64;
    let first = match down {
        Align::Start => first,
        Align::Centre => first - block / 2.0,
        Align::End => first - block,
    };
    let mut ends: Option<[f64; 4]> = None;
    for (index, line) in lines.iter().enumerate() {
        let foot = (first + LINE * index as f64) * height - pen * 0.052;
        let length = advance(line) * width;
        let mut at = match across {
            Align::Start => pen / 1.52,
            Align::Centre => -length / 2.0,
            Align::End => -length - pen / 1.52,
        };
        for letter in line.chars() {
            if letter != ' ' {
                let place = u32::from(letter).checked_sub(u32::from('!'))?;
                let [left, right, low, high] = *DRAWN.get(place as usize)?;
                let own = [
                    at + steps(left) * width + leans(low),
                    at + steps(right) * width + leans(high),
                    foot - steps(high) * height,
                    foot - steps(low) * height,
                ];
                ends = Some(ends.map_or(own, |ends| {
                    [
                        ends[0].min(own[0]),
                        ends[1].max(own[1]),
                        ends[2].min(own[2]),
                        ends[3].max(own[3]),
                    ]
                }));
            }
            at += f64::from(width_of(letter)) / STEPS as f64 * width;
        }
    }
    let is_marked = ["~{", "_{", "^{"].iter().any(|mark| text.contains(mark));
    ends.filter(|_| !is_marked)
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

    /// The places are those in a Gerber file that KiCad made of these texts, in
    /// the size 2.1 mm, where a step is a tenth of a millimetre.
    #[test]
    fn the_pen_goes_where_kicad_draws() {
        let letters = |pen| Letters {
            width: 2.1,
            height: 2.1,
            pen,
            is_italic: false,
        };
        let is = |text: &str, pen: f64, across, down, wanted: [f64; 4]| {
            let ends = strokes(text, letters(pen), across, down).unwrap();
            for (own, wanted) in ends.iter().zip(wanted) {
                assert!((own - wanted).abs() < 1e-4, "{text} {ends:?}");
            }
        };
        let middle = Align::Centre;
        is("HH", 0.1, middle, middle, [-1.7, 1.7, -1.1337, 0.9663]);
        is("C25", 0.1, middle, middle, [-2.65, 2.65, -1.1337, 0.9663]);
        is("C25", 0.315, middle, middle, [-2.65, 2.65, -1.1449, 0.9551]);
        let after = [0.5658, 5.8658, -1.2337, 0.9663];
        is("R24", 0.1, Align::Start, middle, after);
        let before = [-5.6658, -0.3658, -1.2337, 0.9663];
        is("R24", 0.1, Align::End, middle, before);
        let above = [0.2658, 1.6658, -2.3622, -0.2622];
        is("A", 0.1, Align::Start, Align::End, above);
        for text in ["~{CS}", "V_{CC}", "10k\u{3a9}", " "] {
            assert_eq!(strokes(text, letters(0.1), middle, middle), None, "{text}");
        }
        // The pen keeps narrow letters as far from the anchor as wide ones.
        let narrow = Letters {
            width: 1.05,
            ..letters(0.1)
        };
        let [left, ..] = strokes("R24", narrow, Align::Start, middle).unwrap();
        assert!((left - 0.0658 - 0.25).abs() < 1e-4, "{left}");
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
