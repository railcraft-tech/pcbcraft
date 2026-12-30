//! Text as lines of a given width.

use std::ops::Range;

use pcbcraft_domain::document::{Span, Style};

use super::fonts::{drawn, Face};
use super::page::{Area, Goal, Mark, Piece};
use super::style::{Look, ACCENT, CODE_WASH};

/// Letters of one width look larger than others of the same size.
const CODE_SIZE: f32 = 0.9;
/// A word that is too long for a line is cut behind one of these, if it has them.
const SEAMS: &str = "/\\_.-,:;=";

struct Letter {
    letter: char,
    face: Face,
    width: f32,
    /// Which of the styles it has.
    style: usize,
}

/// A text that is measured and can be cut into lines.
pub struct Text<'a> {
    look: Look,
    styles: Vec<&'a Style>,
    letters: Vec<Letter>,
}

/// One line, with its marks from the top left corner on.
pub struct Line {
    pub width: f32,
    pub marks: Vec<Mark>,
}

impl<'a> Text<'a> {
    pub fn new(spans: &'a [Span], look: Look) -> Self {
        let mut text = Self {
            look,
            styles: spans.iter().map(|span| &span.style).collect(),
            letters: Vec::new(),
        };
        for (at, span) in spans.iter().enumerate() {
            let size = text.size(at);
            let face = match &span.style {
                Style { code: true, .. } => Face::Code,
                Style { bold: true, .. } => Face::Bold,
                _ if look.bold => Face::Bold,
                _ => Face::Regular,
            };
            let letters = span.text.chars().filter_map(|letter| drawn(face, letter));
            text.letters.extend(letters.map(|(letter, face)| Letter {
                letter,
                face,
                width: face.width(letter) * size,
                style: at,
            }));
        }
        text
    }

    fn size(&self, style: usize) -> f32 {
        let factor = if self.styles[style].code {
            CODE_SIZE
        } else {
            1.0
        };
        self.look.size * factor
    }

    /// Its width when no line is broken that does not have to be.
    pub fn widest_line(&self) -> f32 {
        self.widest(|letter| letter == '\n')
    }

    pub fn widest_word(&self) -> f32 {
        self.widest(|letter| [' ', '\n'].contains(&letter))
    }

    fn widest(&self, is_end: impl Fn(char) -> bool) -> f32 {
        let parts = self.letters.split(|letter| is_end(letter.letter));
        parts.map(width_of).fold(0.0, f32::max)
    }

    pub fn lines(&self, width: f32) -> Vec<Line> {
        let parts = self.parts(width).into_iter();
        parts.map(|part| self.line(part)).collect()
    }

    /// How high it is in a column of this width, and how many of its lines end
    /// within a word.
    pub fn measure(&self, width: f32) -> (f32, usize) {
        let parts = self.parts(width);
        let is_cut = |part: &&Range<usize>| {
            let next = self.letters.get(part.end);
            next.is_some_and(|next| ![' ', '\n'].contains(&next.letter))
        };
        let height = parts.len() as f32 * self.look.line_height();
        (height, parts.iter().filter(is_cut).count())
    }

    /// Which letters stand on which line.
    fn parts(&self, width: f32) -> Vec<Range<usize>> {
        let mut parts = Vec::new();
        let mut start = 0;
        for part in self.letters.split(|letter| letter.letter == '\n') {
            let end = start + part.len();
            let mut rest = start..end;
            loop {
                let line = self.first_line(rest.clone(), width);
                rest = self.without_spaces(line.end..end);
                parts.push(line);
                if rest.is_empty() {
                    break;
                }
            }
            start = end + 1;
        }
        parts
    }

    /// The one line, cut with `…` when it is wider than `width`.
    pub fn cut(mut self, width: f32) -> Line {
        let mark = Face::Regular.width('…') * self.look.size;
        if width_of(&self.letters) > width {
            let end = self.fitting(0..self.letters.len(), width - mark);
            self.letters.truncate(end);
            if let Some(last) = self.letters.last() {
                self.letters.push(Letter {
                    letter: '…',
                    face: Face::Regular,
                    width: mark,
                    ..*last
                });
            }
        }
        self.line(0..self.letters.len())
    }

    fn without_spaces(&self, part: Range<usize>) -> Range<usize> {
        let is_space = |at: &usize| self.letters[*at].letter == ' ';
        let spaces = part.clone().take_while(is_space).count();
        part.start + spaces..part.end
    }

    /// Where the letters from `part.start` on stop to fit into `width`.
    fn fitting(&self, part: Range<usize>, width: f32) -> usize {
        let mut left = width + 0.01;
        for at in part.clone() {
            left -= self.letters[at].width;
            if left < 0.0 {
                return at;
            }
        }
        part.end
    }

    fn first_line(&self, part: Range<usize>, width: f32) -> Range<usize> {
        let start = part.start;
        let end = self.fitting(part.clone(), width);
        let word = self.without_spaces(start..end).start;
        let is_space = |at: &usize| self.letters[*at].letter == ' ';
        let is_seam = |at: &usize| SEAMS.contains(self.letters[*at].letter);
        let is_good = |at: &usize| is_space(at) && !self.is_in_quantity(*at);
        if end == part.end || is_good(&end) {
            return start..end;
        }
        // Not near the start: a short line in a column of long ones looks torn.
        let middle = start + (end - start) / 2;
        let cut = (word..end)
            .rfind(is_good)
            .or_else(|| (word..=end).rfind(is_space))
            .or_else(|| (middle..end).rfind(is_seam).map(|at| at + 1))
            .unwrap_or(end);
        start..cut.max(start + 1)
    }

    /// Whether the space at `at` is one of those in `≤ 20 MHz`: between a sign or a
    /// number and a word that is short enough for a unit.
    fn is_in_quantity(&self, at: usize) -> bool {
        let before = at.checked_sub(1).map(|at| self.letters[at].letter);
        let behind = self.letters[at + 1..].iter().map(|own| own.letter);
        let word = behind.take_while(|letter| ![' ', '\n'].contains(letter));
        let is_bound = |own: char| own.is_ascii_digit() || "≤≥<>±≈".contains(own);
        before.is_some_and(is_bound) && (1..=4).contains(&word.count())
    }

    fn line(&self, part: Range<usize>) -> Line {
        let letters = &self.letters[part];
        let trailing = letters.iter().rev().take_while(|own| own.letter == ' ');
        let letters = &letters[..letters.len() - trailing.count()];
        let mut marks = Vec::new();
        let mut x = 0.0;
        for run in letters.chunk_by(|one, other| (one.face, one.style) == (other.face, other.style))
        {
            self.run(run, x, &mut marks);
            x += width_of(run);
        }
        Line { width: x, marks }
    }

    /// Letters that look the same, with what is behind them.
    fn run(&self, run: &[Letter], x: f32, marks: &mut Vec<Mark>) {
        let Some(Letter { face, style, .. }) = run.first() else {
            return;
        };
        let (own, size) = (self.styles[*style], self.size(*style));
        let height = self.look.line_height();
        let baseline = baseline(self.look);
        let width = width_of(run);
        let web = own.link.as_ref().filter(|link| is_web(link));
        let color = if web.is_some() {
            ACCENT
        } else {
            self.look.color
        };
        if own.code && self.look.has_washes {
            let top = baseline - size;
            marks.push(Mark::fill(
                x - 0.8,
                top,
                width + 1.6,
                size * 1.32,
                CODE_WASH,
            ));
        }
        marks.push(Mark::Text {
            x,
            baseline,
            text: run.iter().map(|own| own.letter).collect(),
            face: *face,
            slanted: own.italic,
            size,
            color,
        });
        if own.struck {
            marks.push(Mark::fill(
                x,
                baseline - size * 0.3,
                width,
                size * 0.07,
                color,
            ));
        }
        if let Some(address) = web {
            let area = Area {
                x,
                y: 0.0,
                width,
                height,
            };
            let to = Goal::Web(address.clone());
            marks.push(Mark::Link { area, to });
        }
    }
}

/// The lines as pieces. One line of a paragraph is not left alone.
pub fn pieces(lines: Vec<Line>, look: Look) -> Vec<Piece> {
    let count = lines.len();
    let piece = |(at, line): (usize, Line)| Piece {
        keeps_next: at + 1 < count && (at == 0 || at + 2 == count),
        ..Piece::new(look.line_height(), line.marks)
    };
    lines.into_iter().enumerate().map(piece).collect()
}

/// From the top of a line to the foot of its letters.
pub fn baseline(look: Look) -> f32 {
    let face = Face::Regular.parsed();
    let part = |height: i16| f32::from(height) / f32::from(face.units_per_em()) * look.size;
    let (above, below) = (part(face.ascender()), -part(face.descender()));
    (look.line_height() - above - below) / 2.0 + above
}

fn width_of(letters: &[Letter]) -> f32 {
    letters.iter().map(|letter| letter.width).sum()
}

fn is_web(link: &str) -> bool {
    let link = link.to_ascii_lowercase();
    link.starts_with("http://") || link.starts_with("https://")
}

/// Text without any looks of its own.
pub fn unadorned(text: &str) -> Vec<Span> {
    vec![Span {
        text: text.into(),
        style: Style::default(),
    }]
}

#[cfg(test)]
mod tests {
    use super::super::style::{BODY, CELL};
    use super::*;

    fn code(text: &str) -> Span {
        Span {
            text: text.into(),
            style: Style {
                code: true,
                ..Style::default()
            },
        }
    }

    fn written(lines: &[Line]) -> Vec<String> {
        let text = |mark: &Mark| match mark {
            Mark::Text { text, .. } => Some(text.clone()),
            _ => None,
        };
        let line = |line: &Line| line.marks.iter().filter_map(text).collect();
        lines.iter().map(line).collect()
    }

    #[test]
    fn a_line_breaks_between_words_and_keeps_to_its_width() {
        let spans = unadorned("one two  three\nfour");
        let text = Text::new(&spans, BODY);
        let lines = text.lines(text.widest_word() + 1.0);
        assert_eq!(written(&lines), ["one", "two", "three", "four"]);
        assert_eq!(written(&text.lines(500.0)), ["one two  three", "four"]);
    }

    #[test]
    fn a_number_stays_with_its_unit() {
        let spans = unadorned("a clock of ≤ 20 MHz is near");
        let text = Text::new(&spans, BODY);
        let whole = Text::new(&unadorned("a clock of ≤ 20"), BODY).widest_line();
        let lines = written(&text.lines(whole + 1.0));
        assert_eq!(lines, ["a clock of", "≤ 20 MHz is", "near"]);
        assert_eq!(written(&text.lines(26.0))[3..5], ["≤ 20", "MHz"]);
    }

    #[test]
    fn a_long_word_is_cut_and_nothing_of_it_is_lost() {
        let sum = "0123456789abcdef".repeat(4);
        let spans = [code(&sum)];
        let text = Text::new(&spans, CELL);
        for width in [200.0, 90.0, 17.0, 1.0] {
            let lines = text.lines(width);
            assert!(lines.len() > 1);
            assert!(width < 5.0 || lines.iter().all(|line| line.width <= width + 0.02));
            assert_eq!(written(&lines).concat(), sum);
        }
    }

    #[test]
    fn a_path_is_cut_behind_a_slash() {
        let spans = unadorned("see tests/pcbcraft/emc-of-the-supply.json");
        let text = Text::new(&spans, BODY);
        let path = Text::new(&spans, BODY).widest_word();
        let lines = written(&text.lines(path * 0.55));
        assert_eq!(lines, ["see", "tests/pcbcraft/emc-", "of-the-supply.json"]);
    }

    #[test]
    fn empty_lines_stay_and_a_title_that_is_too_long_is_cut() {
        let spans = unadorned("a\n\nb");
        assert_eq!(
            written(&Text::new(&spans, BODY).lines(50.0)),
            ["a", "", "b"]
        );
        let spans = unadorned("A very long title of a report");
        let line = Text::new(&spans, BODY).cut(60.0);
        assert!(line.width <= 60.0);
        assert_eq!(written(&[line]), ["A very lon…"]);
    }

    #[test]
    fn only_an_address_of_the_web_can_be_clicked() {
        let link = |address: &str| Span {
            text: "page".into(),
            style: Style {
                link: Some(address.into()),
                ..Style::default()
            },
        };
        for (address, count) in [("https://a.eu", 1), ("other.md", 0), ("#part", 0)] {
            let spans = [link(address)];
            let lines = Text::new(&spans, BODY).lines(100.0);
            let is_link = |mark: &&Mark| matches!(mark, Mark::Link { .. });
            assert_eq!(lines[0].marks.iter().filter(is_link).count(), count);
        }
    }
}
