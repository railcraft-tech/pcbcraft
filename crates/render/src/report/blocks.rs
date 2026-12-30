//! The blocks of a text as pieces of a page. Every piece begins at the left edge,
//! and whoever puts it into something moves it there.

use std::collections::BTreeMap;
use std::rc::Rc;

use pcbcraft_domain::document::{plain, Block, Picture, Side, Span};

use super::page::{Area, Mark, Piece};
use super::picture::ReportPicture;
use super::style::{
    above_heading, heading, Color, Look, ACCENT, CAPTION, HEIGHT, INK, LINE, TITLE, WASH,
};
use super::text::{pieces, unadorned, Line, Text};

/// The room between two blocks, below a heading, and between the items of a list.
const BETWEEN: f32 = 7.0;
const BELOW_HEADING: f32 = 6.0;
const BETWEEN_ITEMS: f32 = 3.0;
const AROUND_FIGURE: f32 = 12.0;
const ABOVE_CAPTION: f32 = 6.0;
/// Lists and quotes in each other stop to move to the right at this width.
const NARROWEST: f32 = 90.0;
/// A pixel of a picture is no larger than on a screen.
const PIXEL: f32 = 0.75;
/// A picture leaves room for the heading above it.
const HIGHEST_PICTURE: f32 = HEIGHT * 0.62;

/// The pictures of one text by the names that it has for them, with their numbers.
pub type Pictures<'a> = BTreeMap<&'a str, (usize, &'a ReportPicture)>;

/// A heading, for the table of contents and the bookmarks.
#[derive(Debug, Clone, PartialEq)]
pub struct Heading {
    pub text: String,
    pub level: u8,
}

pub struct Layout<'a> {
    pub pictures: Pictures<'a>,
    pub headings: &'a mut Vec<Heading>,
    /// How many lists are open.
    pub lists: usize,
}

/// What lies behind a quote or a block of code.
struct Frame {
    bar: Option<Color>,
    side: f32,
    ends: f32,
}

const QUOTE: Frame = Frame {
    bar: Some(ACCENT),
    side: 13.0,
    ends: 8.0,
};
const CODE: Frame = Frame {
    bar: None,
    side: 9.0,
    ends: 7.0,
};

impl Layout<'_> {
    pub fn blocks(&mut self, blocks: &[Block], width: f32, look: Look) -> Vec<Piece> {
        let mut out: Vec<Piece> = Vec::new();
        let mut before = None;
        for block in blocks {
            let mut own = self.block(block, width, look);
            if let Some(first) = own.first_mut() {
                first.above = self.room(before, block);
                before = Some(block);
            }
            out.extend(own);
        }
        out
    }

    fn room(&self, before: Option<&Block>, block: &Block) -> f32 {
        let is_figure = |own: &Block| matches!(own, Block::Table(_) | Block::Picture(_));
        match (before, block) {
            (_, Block::Heading { level, .. }) => above_heading(*level),
            (Some(Block::Heading { .. }), _) => BELOW_HEADING,
            _ if is_figure(block) || before.is_some_and(is_figure) => AROUND_FIGURE,
            _ if self.lists > 0 => BETWEEN_ITEMS,
            _ => BETWEEN,
        }
    }

    fn block(&mut self, block: &Block, width: f32, look: Look) -> Vec<Piece> {
        match block {
            Block::Heading { level, text } => self.heading(*level, text, width),
            Block::Paragraph(text) => paragraph(text, width, look),
            Block::List { first, items } => self.list(*first, items, width, look),
            Block::Quote(inside) => {
                let inside = self.blocks(inside, narrower(width, 2.0 * QUOTE.side), look);
                framed(inside, width, &QUOTE)
            }
            Block::Code(text) => {
                let lines = code_lines(text, width - 2.0 * CODE.side, look);
                framed(lines, width, &CODE)
            }
            Block::Table(table) => self.table(table, width),
            Block::Picture(picture) => self.picture(picture, width).into_iter().collect(),
            Block::Rule => vec![Piece::new(
                1.0,
                vec![Mark::fill(0.0, 0.0, width, 0.7, LINE)],
            )],
        }
    }

    fn heading(&mut self, level: u8, text: &[Span], width: f32) -> Vec<Piece> {
        let look = heading(level);
        let mut own = pieces(Text::new(text, look).lines(width), look);
        own.iter_mut().for_each(|piece| piece.keeps_next = true);
        if let Some(first) = own.first_mut() {
            let heading = self.headings.len();
            first.marks.push(Mark::Heading { y: 0.0, heading });
        }
        self.headings.push(Heading {
            text: plain(text),
            level,
        });
        own
    }

    fn list(
        &mut self,
        first: Option<u64>,
        items: &[Vec<Block>],
        width: f32,
        look: Look,
    ) -> Vec<Piece> {
        let signs: Vec<Line> = (0..items.len() as u64)
            .map(|at| match first {
                Some(first) => format!("{}.", first.saturating_add(at)),
                None if self.lists % 2 == 0 => "•".into(),
                None => "–".into(),
            })
            .map(|sign| Text::new(&unadorned(&sign), look).cut(width))
            .collect();
        let widest = signs.iter().map(|sign| sign.width).fold(0.0, f32::max);
        let inside = narrower(width, (widest + 5.0).max(13.0));
        self.lists += 1;
        let mut out = Vec::new();
        for (item, sign) in items.iter().zip(signs) {
            let mut own = self.blocks(item, inside, look);
            if own.is_empty() {
                own.push(Piece::new(look.line_height(), Vec::new()));
            }
            own.iter_mut()
                .for_each(|piece| piece.shift(width - inside, 0.0));
            // A box to tick is a sign of its own.
            if !begins_with_box(item) {
                own[0].marks.splice(0..0, sign.marks);
            }
            own[0].above = BETWEEN_ITEMS;
            out.extend(own);
        }
        self.lists -= 1;
        out
    }

    /// A picture with its caption, or nothing when nobody gave it.
    pub fn picture(&mut self, picture: &Picture, width: f32) -> Option<Piece> {
        let (number, own) = *self.pictures.get(picture.source.as_str())?;
        let area = Area {
            x: 0.0,
            y: 0.0,
            ..size_of(own, width)
        };
        let mark = Mark::Picture {
            area,
            picture: number,
        };
        let mut out = Piece::new(area.height, vec![mark]);
        let caption = unadorned(&picture.caption);
        if !picture.caption.is_empty() {
            out.height += ABOVE_CAPTION;
            for line in pieces(Text::new(&caption, CAPTION).lines(width), CAPTION) {
                add_below(&mut out, line);
            }
        }
        Some(out)
    }
}

fn begins_with_box(item: &[Block]) -> bool {
    matches!(item.first(), Some(Block::Paragraph(text)) if text[0].text.starts_with(['☐', '☑']))
}

/// The size of a picture in a column of this width, at the place 0, 0.
pub fn size_of(picture: &ReportPicture, width: f32) -> Area {
    let own = [picture.width, picture.height].map(|side| side as f32 * PIXEL);
    let scale = (width / own[0]).min(HIGHEST_PICTURE / own[1]).min(1.0);
    Area {
        x: 0.0,
        y: 0.0,
        width: own[0] * scale,
        height: own[1] * scale,
    }
}

pub fn add_below(piece: &mut Piece, mut next: Piece) {
    next.shift(0.0, piece.height);
    piece.height += next.height;
    piece.marks.append(&mut next.marks);
}

fn paragraph(text: &[Span], width: f32, look: Look) -> Vec<Piece> {
    let mut own = pieces(Text::new(text, look).lines(width), look);
    // "The limits are:" belongs to what comes behind it.
    if plain(text).ends_with(':') {
        if let Some(last) = own.last_mut() {
            last.keeps_next = true;
        }
    }
    own
}

/// Moves lines to the side to which their column goes.
pub fn aligned(mut lines: Vec<Line>, width: f32, side: Side) -> Vec<Line> {
    for line in &mut lines {
        let room = (width - line.width).max(0.0);
        let right = match side {
            Side::Left => continue,
            Side::Middle => room / 2.0,
            Side::Right => room,
        };
        let mut own = Piece::new(0.0, std::mem::take(&mut line.marks));
        own.shift(right, 0.0);
        line.marks = own.marks;
    }
    lines
}

fn code_lines(text: &str, width: f32, look: Look) -> Vec<Piece> {
    let look = Look {
        size: look.size * 0.88,
        color: INK,
        ..look
    };
    // As plain text in the face of code: the frame is all that lies behind it.
    let mut span = unadorned(text);
    span[0].style.code = true;
    let mut lines = Text::new(&span, look).lines(width);
    let is_wash = |mark: &Mark| matches!(mark, Mark::Fill { .. });
    lines
        .iter_mut()
        .for_each(|line| line.marks.retain(|mark| !is_wash(mark)));
    pieces(lines, look)
}

fn framed(mut pieces: Vec<Piece>, width: f32, frame: &Frame) -> Vec<Piece> {
    let last = pieces.len().saturating_sub(1);
    for (at, piece) in pieces.iter_mut().enumerate() {
        let above = if at == 0 { frame.ends } else { piece.above };
        let below = if at == last { frame.ends } else { 0.0 };
        piece.above = 0.0;
        frame.put_behind(piece, width, above, below);
        if let Some(head) = &mut piece.head {
            frame.put_behind(Rc::make_mut(head), width, 0.0, 0.0);
        }
    }
    pieces
}

impl Frame {
    fn put_behind(&self, piece: &mut Piece, width: f32, above: f32, below: f32) {
        let head = piece.head.take();
        piece.shift(self.side, above);
        piece.head = head;
        piece.height += above + below;
        let mut behind = vec![Mark::fill(0.0, 0.0, width, piece.height, WASH)];
        behind.extend(
            self.bar
                .map(|bar| Mark::fill(0.0, 0.0, 2.5, piece.height, bar)),
        );
        piece.marks.splice(0..0, behind);
    }
}

fn narrower(width: f32, by: f32) -> f32 {
    if width - by < NARROWEST {
        width
    } else {
        width - by
    }
}

/// The title at the top of the first page.
pub fn title(text: &[Span], width: f32) -> Vec<Piece> {
    let mut own = pieces(Text::new(text, TITLE).lines(width), TITLE);
    let rule = Mark::fill(0.0, 6.0, 54.0, 2.5, ACCENT);
    own.push(Piece::new(14.0, vec![rule]));
    own.iter_mut().for_each(|piece| piece.keeps_next = true);
    own
}
