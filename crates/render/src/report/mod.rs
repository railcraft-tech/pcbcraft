//! A report as PDF: one or more texts, set on A4.

mod blocks;
mod contents;
mod embedded;
mod file;
mod fonts;
mod page;
mod picture;
mod style;
mod table;
#[cfg(test)]
mod tests;
mod text;

use std::collections::BTreeMap;

use anyhow::Result;
use pcbcraft_domain::document::{plain, Block, Document};

use blocks::{title, Layout, Pictures};
use file::{write, Report};
use page::{paginate, Mark, Piece};
use style::{ABOVE_TEXT, LINE, MARGIN_TEXT, PAGE_HEIGHT, SIDE_MARGIN, TOP_MARGIN, WIDTH};
use text::{baseline, unadorned, Text};

pub use picture::ReportPicture;

/// One text of a report, with its pictures by the names that it has for them.
pub struct Part {
    pub document: Document,
    pub pictures: BTreeMap<String, ReportPicture>,
}

pub struct ReportPdf {
    pub bytes: Vec<u8>,
    pub pages: usize,
    /// The letters that no font has, and how often each of them is in the texts.
    /// `�` stands for them.
    pub unknown_letters: BTreeMap<char, usize>,
}

/// Sets `parts` under `name`, each from a new page on.
pub fn report_pdf(name: &str, parts: &[Part]) -> Result<ReportPdf> {
    let report = laid_out(name, parts);
    let sources = parts.iter().flat_map(|part| part.document.texts());
    Ok(ReportPdf {
        bytes: write(&report)?,
        pages: report.pages.len(),
        unknown_letters: fonts::unknown(sources.chain([name])),
    })
}

fn laid_out<'a>(name: &'a str, parts: &'a [Part]) -> Report<'a> {
    let mut text = Vec::new();
    let mut headings = Vec::new();
    let mut pictures: Vec<&ReportPicture> = Vec::new();
    let own_name = unadorned(name);
    let (mut heading, mut start) = (own_name.as_slice(), 0);
    let first = parts.first().and_then(|part| part.document.blocks.first());
    if let Some(Block::Heading { text, .. }) = first {
        // It says the same, so it is not set twice.
        if plain(text) == name {
            (heading, start) = (text, 1);
        }
    }
    for (at, part) in parts.iter().enumerate() {
        let blocks = &part.document.blocks[if at == 0 { start } else { 0 }..];
        let numbers = pictures.len()..;
        pictures.extend(part.pictures.values());
        let named = part.pictures.iter().zip(numbers);
        let mut layout = Layout {
            pictures: named
                .map(|((name, own), number)| (name.as_str(), (number, own)))
                .collect::<Pictures>(),
            headings: &mut headings,
            lists: 0,
        };
        let mut own = layout.blocks(blocks, WIDTH, style::BODY);
        if let Some(first) = own.first_mut() {
            first.begins_page = at > 0;
            first.above = ABOVE_TEXT;
        }
        text.append(&mut own);
    }
    let top = title(heading, WIDTH);
    let entries = contents::entries(&headings);
    let mut pages = paginate(all(&top, Vec::new(), &text));
    if contents::is_needed(&entries, pages.len()) {
        pages = paginate(all(&top, contents::table(&entries, WIDTH), &text));
    }
    let places = finish(&mut pages, name, headings.len());
    Report {
        name,
        pages,
        pictures,
        entries,
        places,
    }
}

fn all(top: &[Piece], contents: Vec<Piece>, text: &[Piece]) -> Vec<Piece> {
    let own = top.iter().cloned().chain(contents);
    own.chain(text.iter().cloned()).collect()
}

/// Where a heading stands.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Place {
    page: usize,
    y: f32,
}

/// Moves everything to its place on the paper, adds what stands in the margins, and
/// fills in the numbers of pages, which nobody knows before.
fn finish(pages: &mut [Vec<Mark>], name: &str, headings: usize) -> Vec<Place> {
    let mut places = vec![Place::default(); headings];
    for (page, marks) in pages.iter_mut().enumerate() {
        for mark in marks {
            mark.shift(SIDE_MARGIN, TOP_MARGIN);
            if let Mark::Heading { y, heading } = mark {
                places[*heading] = Place { page, y: *y };
            }
        }
    }
    let count = pages.len();
    for (at, marks) in pages.iter_mut().enumerate() {
        for mark in marks.iter_mut() {
            if let Mark::PageOf {
                right,
                baseline,
                heading,
            } = *mark
            {
                let number = (places[heading].page + 1).to_string();
                *mark = ending_at(right, baseline, &number, style::BODY);
            }
        }
        marks.extend(margins(name, at, count));
    }
    places
}

/// The header and the footer. The first page has the name in large letters.
fn margins(name: &str, at: usize, count: usize) -> Vec<Mark> {
    let mut out = Vec::new();
    if at > 0 {
        let name = unadorned(name);
        let mut header = Piece::new(0.0, Text::new(&name, MARGIN_TEXT).cut(WIDTH).marks);
        header.shift(SIDE_MARGIN, 32.0);
        out.append(&mut header.marks);
        out.push(Mark::fill(SIDE_MARGIN, 48.0, WIDTH, 0.5, LINE));
    }
    let number = format!("{} / {count}", at + 1);
    let foot = PAGE_HEIGHT - 38.0 + baseline(MARGIN_TEXT);
    out.push(ending_at(SIDE_MARGIN + WIDTH, foot, &number, MARGIN_TEXT));
    out
}

fn ending_at(right: f32, baseline: f32, text: &str, look: style::Look) -> Mark {
    let face = fonts::Face::Regular;
    let width: f32 = text.chars().map(|own| face.width(own)).sum();
    Mark::Text {
        x: right - width * look.size,
        baseline,
        text: text.into(),
        face,
        slanted: false,
        size: look.size,
        color: look.color,
    }
}
