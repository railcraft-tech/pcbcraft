//! Tables: how wide the columns are, and the rows as pieces.

use std::rc::Rc;

use pcbcraft_domain::document::{Block, Cell, Side, Table};

use super::blocks::{aligned, size_of, Layout};
use super::page::{Mark, Piece};
use super::picture::ReportPicture;
use super::style::{Look, ACCENT, CELL, HEAD_CELL, HEIGHT, LINE, SHADE};
use super::text::{pieces, Text};

/// Room around the content of a cell.
const SIDE: f32 = 5.0;
const ENDS: f32 = 3.2;
const BETWEEN: f32 = 4.0;
/// A picture in a cell is not made smaller than this for the sake of others.
const SMALLEST_PICTURE: f32 = 60.0;

/// The letters of a table with many columns are smaller, by these factors.
const SIZES: [f32; 3] = [1.0, 0.9, 0.8];
/// A word that takes more than this part of the table may be cut.
const LONG_WORD: f32 = 0.25;

/// What a column would like to have.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Wish {
    /// So that no word has to be cut.
    least: f32,
    /// So that no line has to be broken.
    most: f32,
}

impl Wish {
    fn and(self, other: Self) -> Self {
        Self {
            least: self.least.max(other.least),
            most: self.most.max(other.most),
        }
    }
}

/// What stands in a cell, ready to be measured.
enum Content<'a> {
    Text(Text<'a>),
    Picture(&'a ReportPicture),
}

impl Content<'_> {
    fn wish(&self) -> Wish {
        match self {
            Self::Text(text) => Wish {
                least: text.widest_word(),
                most: text.widest_line(),
            },
            Self::Picture(picture) => {
                let most = size_of(picture, f32::INFINITY).width;
                Wish {
                    least: most.min(SMALLEST_PICTURE),
                    most,
                }
            }
        }
    }

    /// How high it is, and how many words are cut.
    fn measure(&self, width: f32) -> (f32, usize) {
        match self {
            Self::Text(text) => text.measure(width),
            Self::Picture(picture) => (size_of(picture, width).height, 0),
        }
    }
}

/// How a table shares out its width when not everything fits.
#[derive(Debug, Clone, Copy)]
struct Way {
    /// Which part of the table a long word can claim for its column.
    word: f32,
    /// How much more a column with more text gets: 0 for nothing, 1 for as much as
    /// it has more text.
    text: f32,
}

/// None of them is good for every table, so all are tried.
const WAYS: [Way; 8] = {
    const fn way(word: f32, text: f32) -> Way {
        Way { word, text }
    }
    [
        way(1.0, 0.5),
        way(1.0, 1.0),
        way(0.35, 0.5),
        way(0.35, 1.0),
        way(LONG_WORD, 0.5),
        way(LONG_WORD, 1.0),
        way(0.15, 0.5),
        way(0.15, 1.0),
    ]
};
/// A cut word is as bad as a table that is higher by this.
const CUT: f32 = 9.0;

/// Something in a cell, with its top edge.
type Placed = (f32, Piece);

impl Layout<'_> {
    pub fn table(&mut self, table: &Table, width: f32) -> Vec<Piece> {
        let (widths, size) = self.widths(table, width);
        let head = self.head(table, &widths, size);
        let head_height = head.as_ref().map_or(0.0, |head| head.height);
        let repeated = head.clone().filter(|head| head.height < HEIGHT / 3.0);
        let repeated = repeated.map(|mut head| {
            head.keeps_next = false;
            Rc::new(head)
        });
        // A frame around the table takes some room as well.
        let room = HEIGHT - head_height - 4.0 * BETWEEN - 20.0;
        let mut out: Vec<Piece> = head.into_iter().collect();
        for row in &table.rows {
            let cells = self.cells(row, &table.columns, &widths, CELL.scaled(size));
            for mut piece in row_pieces(cells, width, room) {
                piece.head = repeated.clone();
                out.push(piece);
            }
        }
        out
    }

    /// The first row, or nothing when nobody wrote anything into it.
    fn head(&mut self, table: &Table, widths: &[f32], size: f32) -> Option<Piece> {
        if table.head.iter().all(Vec::is_empty) {
            return None;
        }
        let cells = self.cells(&table.head, &table.columns, widths, HEAD_CELL.scaled(size));
        let width = widths.iter().sum();
        let mut head = Piece::new(0.0, Vec::new());
        for piece in row_pieces(cells, width, f32::INFINITY) {
            head = piece;
        }
        let shade = Mark::fill(0.0, 0.0, width, head.height, SHADE);
        let line = Mark::fill(0.0, head.height - 0.9, width, 0.9, ACCENT);
        head.marks.splice(0..0, [shade]);
        head.marks.push(line);
        head.keeps_next = true;
        Some(head)
    }

    /// The width of each column, and the size of the letters: smaller ones when there
    /// are so many columns that common words would be cut.
    fn widths(&self, table: &Table, width: f32) -> (Vec<f32>, f32) {
        let mut out = (Vec::new(), 1.0);
        for size in SIZES {
            let rows = self.measured(table, size);
            let mut wishes = vec![Wish::default(); table.columns.len()];
            for row in &rows {
                for (cell, wish) in row.iter().zip(&mut wishes) {
                    *wish = cell.iter().map(Content::wish).fold(*wish, Wish::and);
                }
            }
            for wish in &mut wishes {
                wish.least += 2.0 * SIDE;
                wish.most += 2.0 * SIDE;
            }
            let ways = WAYS.iter().map(|way| shared(&wishes, width, *way));
            let judged = ways.map(|widths| (badness(&rows, &widths), widths));
            let best = judged.min_by(|one, other| one.0.total_cmp(&other.0));
            out = (best.map(|(_, widths)| widths).unwrap_or_default(), size);
            let words = wishes.iter().map(|wish| wish.least.min(width * LONG_WORD));
            if words.sum::<f32>() <= width {
                break;
            }
        }
        out
    }

    /// All cells, the head first.
    fn measured<'b>(&'b self, table: &'b Table, size: f32) -> Vec<Vec<Vec<Content<'b>>>> {
        let head = std::iter::once((&table.head, HEAD_CELL.scaled(size)));
        let rows = table.rows.iter().map(|row| (row, CELL.scaled(size)));
        head.chain(rows)
            .map(|(row, look)| row.iter().map(|cell| self.contents(cell, look)).collect())
            .collect()
    }

    fn contents<'b>(&'b self, cell: &'b Cell, look: Look) -> Vec<Content<'b>> {
        let content = |block: &'b Block| match block {
            Block::Paragraph(text) => Some(Content::Text(Text::new(text, look))),
            Block::Picture(picture) => {
                let own = self.pictures.get(picture.source.as_str())?;
                Some(Content::Picture(own.1))
            }
            _ => None,
        };
        cell.iter().filter_map(content).collect()
    }

    fn cells(
        &mut self,
        row: &[Cell],
        sides: &[Side],
        widths: &[f32],
        look: Look,
    ) -> Vec<Vec<Placed>> {
        let mut out = Vec::new();
        let mut left = SIDE;
        for ((cell, side), width) in row.iter().zip(sides).zip(widths) {
            let mut own: Vec<Placed> = Vec::new();
            let mut y = ENDS;
            for block in cell {
                if !own.is_empty() {
                    y += BETWEEN;
                }
                for mut piece in self.in_cell(block, width - 2.0 * SIDE, look, *side) {
                    piece.shift(left, 0.0);
                    let height = piece.height;
                    own.push((y, piece));
                    y += height;
                }
            }
            out.push(own);
            left += width;
        }
        out
    }

    fn in_cell(&mut self, block: &Block, width: f32, look: Look, side: Side) -> Vec<Piece> {
        match block {
            Block::Paragraph(text) => {
                let lines = Text::new(text, look).lines(width);
                pieces(aligned(lines, width, side), look)
            }
            Block::Picture(picture) => self.picture(picture, width).into_iter().collect(),
            _ => Vec::new(),
        }
    }
}

/// A row as one piece, or as several when it is higher than `room`.
fn row_pieces(cells: Vec<Vec<Placed>>, width: f32, room: f32) -> Vec<Piece> {
    let bottom = |(top, piece): &Placed| top + piece.height;
    let all: Vec<Placed> = cells.into_iter().flatten().collect();
    let height = all.iter().map(bottom).fold(ENDS, f32::max) + ENDS;
    let mut cuts = Vec::new();
    if height > room {
        cuts.extend(all.iter().map(bottom).filter(|cut| {
            let is_through = |own: &Placed| own.0 < cut - 0.01 && bottom(own) > cut + 0.01;
            *cut < height - 2.0 * ENDS && !all.iter().any(is_through)
        }));
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|one, other| (*one - *other).abs() < 0.01);
    }
    cuts.push(height);
    let mut out: Vec<Piece> = Vec::new();
    let mut top = 0.0;
    for cut in &cuts {
        out.push(Piece::new(cut - top, Vec::new()));
        top = *cut;
    }
    for (y, mut piece) in all {
        let at = cuts.iter().position(|cut| y < cut - 0.01).unwrap_or(0);
        let top = if at == 0 { 0.0 } else { cuts[at - 1] };
        piece.shift(0.0, y - top);
        out[at].marks.append(&mut piece.marks);
    }
    if let Some(last) = out.last_mut() {
        let line = Mark::fill(0.0, last.height - 0.5, width, 0.5, LINE);
        last.marks.push(line);
    }
    out
}

/// The height of a table, and what its cut words add to that.
fn badness(rows: &[Vec<Vec<Content>>], widths: &[f32]) -> f32 {
    let mut out = 0.0;
    for row in rows {
        let mut highest: f32 = 0.0;
        for (cell, width) in row.iter().zip(widths) {
            let own = cell.iter().map(|own| own.measure(width - 2.0 * SIDE));
            let (height, cuts) = own.fold((0.0, 0), |sum, own| (sum.0 + own.0, sum.1 + own.1));
            highest = highest.max(height);
            out += cuts as f32 * CUT;
        }
        out += highest;
    }
    out
}

/// Shares `width` out among columns. Each gets what it asks for up to a level that
/// is higher for those with much text, so that long texts do not press short ones
/// together. When not even the longest words fit, the widest columns give way.
fn shared(wishes: &[Wish], width: f32, way: Way) -> Vec<f32> {
    let most: f32 = wishes.iter().map(|wish| wish.most).sum();
    if most <= width {
        let factor = if most > 0.0 { width / most } else { 0.0 };
        return wishes.iter().map(|wish| wish.most * factor).collect();
    }
    let word = |wish: &Wish| wish.least.min(width * way.word);
    let is_tight = wishes.iter().map(word).sum::<f32>() >= width;
    let own = |wish: &Wish, level: f32| {
        if is_tight {
            word(wish).min(level)
        } else {
            let text = level * wish.most.powf(way.text);
            wish.most.min(text).max(word(wish))
        }
    };
    let (mut low, mut high) = (0.0, most);
    for _ in 0..40 {
        let level = (low + high) / 2.0;
        let taken: f32 = wishes.iter().map(|wish| own(wish, level)).sum();
        if taken > width {
            high = level;
        } else {
            low = level;
        }
    }
    wishes.iter().map(|wish| own(wish, low)).collect()
}
