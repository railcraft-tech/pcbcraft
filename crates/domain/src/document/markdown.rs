//! Reads Markdown: CommonMark with the tables, check boxes, and struck text of
//! GitHub, which agents write as a matter of course.

use pulldown_cmark::{Alignment, BlockQuoteKind, Event, OffsetIter, Options, Parser, Tag, TagEnd};

use super::addresses::linked;
use super::{plain, Block, Cell, Document, Picture, Side, Span, Style, Table};

pub fn from_markdown(text: &str) -> Document {
    let text = text.trim_start_matches('\u{feff}');
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM;
    let mut reader = Reader {
        text,
        events: Parser::new_ext(text, options).into_offset_iter(),
        raw_html: Vec::new(),
    };
    let blocks = reader.blocks();
    reader.raw_html.dedup();
    Document {
        blocks,
        raw_html: reader.raw_html,
    }
}

struct Reader<'a> {
    text: &'a str,
    events: OffsetIter<'a>,
    raw_html: Vec<usize>,
}

impl Reader<'_> {
    /// Everything up to the end of what is open, for example of an item.
    fn blocks(&mut self) -> Vec<Block> {
        let mut flow = Flow::default();
        while let Some((event, place)) = self.events.next() {
            // `2.4~2.5 GHz` and `7~8 mm` on one line are ranges and nothing struck.
            let is_struck = self.text[place.clone()].starts_with("~~");
            match event {
                Event::Start(Tag::Strikethrough) | Event::End(TagEnd::Strikethrough)
                    if !is_struck =>
                {
                    flow.add("~");
                }
                Event::Start(tag) => self.open(tag, place.start, &mut flow),
                Event::End(TagEnd::Paragraph | TagEnd::HtmlBlock) => flow.end_paragraph(),
                Event::End(TagEnd::Emphasis) => flow.style.italic = false,
                Event::End(TagEnd::Strong) => flow.style.bold = false,
                Event::End(TagEnd::Strikethrough) => flow.style.struck = false,
                Event::End(TagEnd::Link) => flow.style.link = None,
                Event::End(_) => break,
                Event::Text(text) => flow.add(&text),
                Event::Code(text) => flow.add_code(&text),
                Event::SoftBreak => flow.add(" "),
                Event::HardBreak => flow.add("\n"),
                Event::Rule => flow.push(Block::Rule),
                Event::TaskListMarker(done) => flow.add(if done { "☑ " } else { "☐ " }),
                Event::Html(html) | Event::InlineHtml(html) => {
                    self.html(&html, place.start, &mut flow);
                }
                Event::InlineMath(text)
                | Event::DisplayMath(text)
                | Event::FootnoteReference(text) => flow.add(&text),
            }
        }
        flow.end_paragraph();
        flow.done
    }

    fn open(&mut self, tag: Tag, start: usize, flow: &mut Flow) {
        match tag {
            Tag::Emphasis => flow.style.italic = true,
            Tag::Strong => flow.style.bold = true,
            Tag::Strikethrough => flow.style.struck = true,
            Tag::Link { dest_url, .. } => flow.style.link = Some(dest_url.to_string()),
            Tag::Heading { level, .. } => {
                let mut inside = self.blocks().into_iter();
                if let Some(Block::Paragraph(text)) = inside.next() {
                    let level = level as u8;
                    flow.push(Block::Heading { level, text });
                }
                inside.for_each(|block| flow.push(block));
            }
            Tag::BlockQuote(kind) => {
                let label = kind.map(|kind| Block::Paragraph(vec![label(kind)]));
                let inside = label.into_iter().chain(self.blocks()).collect();
                flow.push(Block::Quote(inside));
            }
            Tag::CodeBlock(_) => {
                let text = self.plain_text().replace('\t', "    ");
                flow.push(Block::Code(text.trim_end().to_string()));
            }
            Tag::List(first) => {
                let mut items = Vec::new();
                while let Some((Event::Start(_), _)) = self.events.next() {
                    items.push(self.blocks());
                }
                flow.push(Block::List { first, items });
            }
            Tag::Table(columns) => {
                let table = self.table(&columns);
                flow.push(Block::Table(table));
            }
            Tag::Image {
                dest_url, title, ..
            } => {
                let caption = self.plain_text();
                let caption = if caption.trim().is_empty() {
                    title.to_string()
                } else {
                    caption
                };
                flow.push(Block::Picture(Picture {
                    source: dest_url.to_string(),
                    caption: caption.trim().to_string(),
                    line: self.line(start),
                }));
            }
            // The others belong to extensions that are not turned on.
            _ => flow.end_paragraph(),
        }
    }

    fn table(&mut self, columns: &[Alignment]) -> Table {
        let columns = columns.iter().map(|column| match column {
            Alignment::None | Alignment::Left => Side::Left,
            Alignment::Center => Side::Middle,
            Alignment::Right => Side::Right,
        });
        let mut rows = Vec::new();
        while let Some((Event::Start(_), _)) = self.events.next() {
            let mut row: Vec<Cell> = Vec::new();
            while let Some((Event::Start(_), _)) = self.events.next() {
                row.push(self.blocks());
            }
            rows.push(row);
        }
        let mut rows = rows.into_iter();
        Table {
            columns: columns.collect(),
            head: rows.next().unwrap_or_default(),
            rows: rows.collect(),
        }
    }

    /// The text up to the end of what is open, without its looks.
    fn plain_text(&mut self) -> String {
        let mut text = String::new();
        let mut depth = 1;
        while depth > 0 {
            match self.events.next() {
                Some((Event::Start(_), _)) => depth += 1,
                Some((Event::End(_), _)) => depth -= 1,
                Some((Event::Text(own) | Event::Code(own), _)) => text += &own,
                Some((Event::SoftBreak | Event::HardBreak, _)) => text.push(' '),
                Some(_) => {}
                None => break,
            }
        }
        text
    }

    /// `<br>` is a new line. Any other HTML stays visible, because somebody wrote
    /// something with it. A comment is not meant for a reader.
    fn html(&mut self, html: &str, start: usize, flow: &mut Flow) {
        let name = html.trim().to_ascii_lowercase().replace([' ', '/'], "");
        if name == "<br>" {
            flow.add("\n");
        } else if !name.starts_with("<!--") {
            self.raw_html.push(self.line(start));
            flow.add(&html.replace('\n', " "));
        }
    }

    fn line(&self, offset: usize) -> usize {
        self.text[..offset].matches('\n').count() + 1
    }
}

fn label(kind: BlockQuoteKind) -> Span {
    let text = match kind {
        BlockQuoteKind::Note => "Note",
        BlockQuoteKind::Tip => "Tip",
        BlockQuoteKind::Important => "Important",
        BlockQuoteKind::Warning => "Warning",
        BlockQuoteKind::Caution => "Caution",
    };
    Span {
        text: text.into(),
        style: Style {
            bold: true,
            ..Style::default()
        },
    }
}

/// The blocks that are read, and the paragraph that is still open.
#[derive(Default)]
struct Flow {
    done: Vec<Block>,
    open: Vec<Span>,
    style: Style,
}

impl Flow {
    fn add(&mut self, text: &str) {
        self.add_as(text, self.style.clone());
    }

    fn add_code(&mut self, text: &str) {
        let code = true;
        let style = self.style.clone();
        self.add_as(text, Style { code, ..style });
    }

    /// Text comes in pieces, cut at every escaped letter.
    fn add_as(&mut self, text: &str, style: Style) {
        let mut text = text.replace('\t', " ");
        let last = self.open.last();
        if last.is_some_and(|last| last.text.ends_with('\n')) {
            text = text.trim_start_matches(' ').to_string();
        }
        match self.open.last_mut() {
            Some(last) if last.style == style => last.text += &text,
            _ => self.open.push(Span { text, style }),
        }
    }

    fn push(&mut self, block: Block) {
        self.end_paragraph();
        self.done.push(block);
    }

    fn end_paragraph(&mut self) {
        let mut text = std::mem::take(&mut self.open);
        if plain(&text).is_empty() {
            return;
        }
        if let Some(first) = text.first_mut() {
            first.text = first.text.trim_start().to_string();
        }
        if let Some(last) = text.last_mut() {
            last.text.truncate(last.text.trim_end().len());
        }
        let text = text.into_iter().flat_map(linked).collect();
        self.done.push(Block::Paragraph(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<Block> {
        from_markdown(text).blocks
    }

    /// The text with a letter for each look: `b` bold, `i` italic, `c` code, `s`
    /// struck, `l` a link.
    fn looks(block: &Block) -> String {
        let Block::Paragraph(text) = block else {
            panic!("{block:?} is no paragraph");
        };
        let span = |span: &Span| {
            let own = &span.style;
            let marks = [
                (own.bold, 'b'),
                (own.italic, 'i'),
                (own.code, 'c'),
                (own.struck, 's'),
                (own.link.is_some(), 'l'),
            ];
            let marks: String = marks
                .iter()
                .filter(|(is, _)| *is)
                .map(|own| own.1)
                .collect();
            format!("{marks}[{}]", span.text)
        };
        text.iter().map(span).collect()
    }

    #[test]
    fn a_paragraph_keeps_its_looks_and_joins_its_lines() {
        let blocks =
            read("**R1** is\n*not* `R_2`, ~~gone~~ ***both***  \nnext [page](https://a.eu)");
        assert_eq!(
            looks(&blocks[0]),
            "b[R1][ is ]i[not][ ]c[R_2][, ]s[gone][ ]bi[both][\nnext ]l[page]"
        );
    }

    #[test]
    fn escaped_letters_and_ranges_are_text() {
        let blocks = read(r"SPI\_CLK \*5\* \<b\> 2.4~2.5 GHz, 7~8 mm");
        assert_eq!(looks(&blocks[0]), "[SPI_CLK *5* <b> 2.4~2.5 GHz, 7~8 mm]");
    }

    #[test]
    fn lists_nest_and_keep_their_numbers() {
        let blocks = read("- one\n  - inside\n- [x] done\n\n3. three\n4. four\n");
        let Block::List { first: None, items } = &blocks[0] else {
            panic!("{blocks:?}");
        };
        assert_eq!(looks(&items[0][0]), "[one]");
        let Block::List { items: inside, .. } = &items[0][1] else {
            panic!("{items:?}");
        };
        assert_eq!(looks(&inside[0][0]), "[inside]");
        assert_eq!(looks(&items[1][0]), "[☑ done]");
        assert!(matches!(&blocks[1], Block::List { first: Some(3), items } if items.len() == 2));
    }

    #[test]
    fn a_cell_has_lines_escapes_and_pictures() {
        let blocks = read("| A | B |\n|---|--:|\n| x\\|y<br>z | ![front](a.png) |\n| 1 |\n");
        let Block::Table(table) = &blocks[0] else {
            panic!("{blocks:?}");
        };
        assert_eq!(table.columns, [Side::Left, Side::Right]);
        assert_eq!(looks(&table.head[1][0]), "[B]");
        assert_eq!(looks(&table.rows[0][0][0]), "[x|y\nz]");
        assert!(matches!(&table.rows[0][1][0], Block::Picture(own) if own.source == "a.png"));
        assert_eq!(table.rows[1], [read("1"), Vec::new()]);
    }

    #[test]
    fn a_picture_in_a_sentence_stands_on_its_own() {
        let document =
            from_markdown("# T\n\nBefore ![the *front*](a%20b.png)\nafter\n\n> ![](c.png \"C\")");
        assert_eq!(looks(&document.blocks[1]), "[Before]");
        assert_eq!(looks(&document.blocks[3]), "[after]");
        let picture = |source: &str, caption: &str, line| Picture {
            source: source.into(),
            caption: caption.into(),
            line,
        };
        let pictures: Vec<Picture> = document.pictures().into_iter().cloned().collect();
        let wanted = [
            picture("a%20b.png", "the front", 3),
            picture("c.png", "C", 6),
        ];
        assert_eq!(pictures, wanted);
    }

    #[test]
    fn html_stays_visible_with_its_line_and_a_comment_does_not() {
        let document =
            from_markdown("one <b>two</b><br/>\n three\n\n<!-- note -->\n\n<div>four</div>\n");
        assert_eq!(looks(&document.blocks[0]), "[one <b>two</b>\nthree]");
        assert_eq!(looks(&document.blocks[1]), "[<div>four</div>]");
        assert_eq!(document.blocks.len(), 2);
        assert_eq!(document.raw_html, [1, 6]);
    }

    #[test]
    fn a_call_out_says_what_it_is() {
        let blocks = read("> [!WARNING]\n> Hot.\n\n> plain");
        let Block::Quote(inside) = &blocks[0] else {
            panic!("{blocks:?}");
        };
        assert_eq!(looks(&inside[0]), "b[Warning]");
        assert_eq!(looks(&inside[1]), "[Hot.]");
        assert!(matches!(&blocks[1], Block::Quote(inside) if inside.len() == 1));
    }

    #[test]
    fn code_keeps_its_lines_and_the_title_is_the_first_heading() {
        let document =
            from_markdown("\u{feff}text\r\n\r\n```sh\r\na\r\n\tb\r\n```\r\n\r\n## `Q1` *hot*\r\n");
        assert_eq!(document.blocks[1], Block::Code("a\n    b".into()));
        assert_eq!(document.title().as_deref(), Some("Q1 hot"));
    }
}
