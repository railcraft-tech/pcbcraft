//! A text with headings, tables, and pictures, as somebody wrote it in Markdown.
//! What it looks like on a page is decided elsewhere.

mod addresses;
mod markdown;

pub use markdown::from_markdown;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Document {
    pub blocks: Vec<Block>,
    /// The lines with HTML, which stands in the text as it was written.
    pub raw_html: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Heading {
        /// 1 for the largest.
        level: u8,
        text: Vec<Span>,
    },
    Paragraph(Vec<Span>),
    List {
        /// The number of the first item. A list without one has bullets.
        first: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    Quote(Vec<Block>),
    Code(String),
    Table(Table),
    Picture(Picture),
    Rule,
}

/// A piece of text that looks the same from end to end. `\n` begins a new line.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub struck: bool,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub columns: Vec<Side>,
    pub head: Vec<Cell>,
    pub rows: Vec<Vec<Cell>>,
}

/// Paragraphs and pictures.
pub type Cell = Vec<Block>;

/// To which side the text of a column goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Left,
    Middle,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// The file, as the text names it.
    pub source: String,
    pub caption: String,
    /// Where it stands in the text, for messages.
    pub line: usize,
}

impl Document {
    /// The text of the first heading, wherever it stands.
    pub fn title(&self) -> Option<String> {
        self.blocks.iter().find_map(|block| match block {
            Block::Heading { text, .. } => Some(plain(text)),
            _ => None,
        })
    }

    /// Every picture, also those in lists, quotes, and tables.
    pub fn pictures(&self) -> Vec<&Picture> {
        let mut found = Vec::new();
        visit(&self.blocks, &mut |block| {
            if let Block::Picture(picture) = block {
                found.push(picture);
            }
        });
        found
    }

    /// All that is written, piece by piece.
    pub fn texts(&self) -> Vec<&str> {
        let mut found = Vec::new();
        visit(&self.blocks, &mut |block| match block {
            Block::Heading { text, .. } | Block::Paragraph(text) => {
                found.extend(text.iter().map(|span| span.text.as_str()));
            }
            Block::Code(text) => found.push(text),
            Block::Picture(picture) => found.push(&picture.caption),
            Block::List { .. } | Block::Quote(_) | Block::Table(_) | Block::Rule => {}
        });
        found
    }
}

/// Shows `see` every block, with those inside others.
fn visit<'a>(blocks: &'a [Block], see: &mut impl FnMut(&'a Block)) {
    for block in blocks {
        see(block);
        match block {
            Block::Quote(inside) => visit(inside, see),
            Block::List { items, .. } => items.iter().for_each(|item| visit(item, see)),
            Block::Table(table) => {
                let cells = table.head.iter().chain(table.rows.iter().flatten());
                cells.for_each(|cell| visit(cell, see));
            }
            Block::Heading { .. }
            | Block::Paragraph(_)
            | Block::Code(_)
            | Block::Picture(_)
            | Block::Rule => {}
        }
    }
}

/// The text without its looks, on one line.
pub fn plain(text: &[Span]) -> String {
    let text: String = text.iter().map(|span| span.text.as_str()).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
