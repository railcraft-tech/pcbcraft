//! The table of contents. It has no title of its own: a report can be in any
//! language, and a list of headings with pages says what it is.

use super::blocks::Heading;
use super::page::{Area, Goal, Mark, Piece};
use super::style::{Look, BODY, LINE};
use super::text::{baseline, unadorned, Text};

/// A report with fewer headings or pages needs none.
const LEAST_HEADINGS: usize = 4;
const LEAST_PAGES: usize = 3;
/// So many stay on one page. Of a report with more, the lowest level is left out.
const MOST_ENTRIES: usize = 40;
const DEEPEST: usize = 2;
const INDENT: f32 = 14.0;
/// Room for the number of a page.
const NUMBER: f32 = 30.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub text: String,
    /// How many headings it stands below. A level that is left out does not count.
    pub depth: usize,
}

/// One entry for each heading, in the same order.
pub fn entries(headings: &[Heading]) -> Vec<Entry> {
    let mut open: Vec<u8> = Vec::new();
    let entry = |heading: &Heading| {
        while open.last().is_some_and(|level| *level >= heading.level) {
            open.pop();
        }
        open.push(heading.level);
        Entry {
            text: heading.text.clone(),
            depth: open.len() - 1,
        }
    };
    headings.iter().map(entry).collect()
}

pub fn is_needed(entries: &[Entry], pages: usize) -> bool {
    entries.len() >= LEAST_HEADINGS && pages >= LEAST_PAGES
}

pub fn table(entries: &[Entry], width: f32) -> Vec<Piece> {
    let is_in = |entry: &Entry, deepest: usize| entry.depth <= deepest;
    let count = |deepest: usize| entries.iter().filter(|own| is_in(own, deepest)).count();
    let fitting = (1..=DEEPEST).rev().find(|own| count(*own) <= MOST_ENTRIES);
    let deepest = fitting.unwrap_or(0);
    let shown = entries.iter().enumerate();
    let mut out: Vec<Piece> = shown
        .filter(|(_, entry)| is_in(entry, deepest))
        .map(|(heading, entry)| line(heading, entry, width))
        .collect();
    if let Some(first) = out.first_mut() {
        first.above = 12.0;
    }
    out
}

/// The heading, a line that leads to the right, and its page.
fn line(heading: usize, entry: &Entry, width: f32) -> Piece {
    let look = Look {
        bold: entry.depth == 0,
        ..BODY
    };
    let indent = entry.depth as f32 * INDENT;
    let text = unadorned(&entry.text);
    let text = Text::new(&text, look).cut(width - indent - NUMBER);
    let foot = baseline(look);
    let start = indent + text.width + 6.0;
    let mut piece = Piece::new(look.line_height() + 1.5, text.marks);
    piece.above = if entry.depth == 0 { 3.0 } else { 0.0 };
    piece.shift(indent, 0.0);
    let area = Area {
        x: 0.0,
        y: 0.0,
        width,
        height: piece.height,
    };
    piece.marks.extend([
        Mark::fill(
            start,
            foot - 0.5,
            (width - NUMBER + 6.0 - start).max(0.0),
            0.5,
            LINE,
        ),
        Mark::PageOf {
            right: width,
            baseline: foot,
            heading,
        },
        Mark::Link {
            area,
            to: Goal::Heading(heading),
        },
    ]);
    piece
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headings(levels: &[u8]) -> Vec<Heading> {
        let heading = |level: &u8| Heading {
            text: format!("level {level}"),
            level: *level,
        };
        levels.iter().map(heading).collect()
    }

    fn depths(levels: &[u8]) -> Vec<usize> {
        let own = entries(&headings(levels));
        own.iter().map(|entry| entry.depth).collect()
    }

    #[test]
    fn the_sections_below_the_title_stand_beside_the_next_file() {
        assert_eq!(depths(&[2, 3, 2, 1, 2]), [0, 1, 0, 0, 1]);
        assert_eq!(depths(&[1, 4, 4, 3, 2]), [0, 1, 1, 1, 1]);
    }

    #[test]
    fn a_long_table_leaves_out_the_lowest_level() {
        let few = entries(&headings(&[1, 2, 3, 4]));
        assert_eq!(table(&few, 400.0).len(), 3);
        let many = entries(&headings(&[1, 2, 3, 3, 3, 3, 3].repeat(8)));
        assert_eq!(table(&many, 400.0).len(), 16);
        assert!(is_needed(&few, 3) && !is_needed(&few, 2) && !is_needed(&few[..3], 9));
    }
}
