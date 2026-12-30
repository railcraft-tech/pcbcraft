//! Whole reports: what stands on which page, and what a viewer finds in the file.

use lopdf::{Document as Pdf, Object};
use pcbcraft_domain::document::from_markdown;

use super::fonts::Face;
use super::page::{Area, Goal};
use super::style::{BOTTOM_MARGIN, HEIGHT};
use super::*;

const WORDS: &str = "The clock runs beside the connector for a long way. ";

fn part(text: &str) -> Part {
    Part {
        document: from_markdown(text),
        pictures: BTreeMap::new(),
    }
}

/// A black picture.
fn picture(width: u32, height: u32) -> ReportPicture {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    let mut writer = encoder.write_header().unwrap();
    let pixels = vec![0; (width * height) as usize];
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    ReportPicture::from_png(&png).unwrap()
}

fn texts(page: &[Mark]) -> Vec<&str> {
    let text = |mark: &'_ Mark| matches!(mark, Mark::Text { .. });
    let text = page.iter().filter(|mark| text(mark));
    text.filter_map(|mark| match mark {
        Mark::Text { text, .. } => Some(text.as_str()),
        _ => None,
    })
    .collect()
}

/// The number of the page on which `wanted` stands.
fn page_of(report: &Report, wanted: &str) -> usize {
    let is_there = |page: &Vec<Mark>| texts(page).contains(&wanted);
    let page = report.pages.iter().position(is_there);
    page.unwrap_or_else(|| panic!("{wanted} is on no page"))
}

/// The lowest place that is taken by text, without the footer.
fn lowest(page: &[Mark]) -> f32 {
    let foot = |mark: &Mark| match mark {
        Mark::Text { baseline, size, .. } if *baseline < PAGE_HEIGHT - 45.0 => {
            Some(baseline + size * 0.25)
        }
        _ => None,
    };
    page.iter().filter_map(foot).fold(0.0, f32::max)
}

#[test]
fn a_table_repeats_its_head_and_loses_no_row() {
    let rows: String = (0..150).map(|row| format!("| row{row} | x |\n")).collect();
    let parts = [part(&format!("# T\n\n| Name | Value |\n|---|---|\n{rows}"))];
    let report = laid_out("T", &parts);
    assert!(report.pages.len() > 3);
    for page in &report.pages {
        let heads = texts(page).iter().filter(|own| **own == "Name").count();
        assert_eq!(heads, 1);
        assert!(lowest(page) <= PAGE_HEIGHT - BOTTOM_MARGIN);
    }
    let all = report.pages.iter().flat_map(|page| texts(page));
    assert_eq!(all.filter(|own| own.starts_with("row")).count(), 150);
}

#[test]
fn a_row_is_cut_only_when_it_is_higher_than_a_page() {
    let short = format!("| a | {} |\n", WORDS.repeat(12));
    let rows = short.repeat(20);
    let parts = [part(&format!("| A | B |\n|---|---|\n{rows}"))];
    let report = laid_out("T", &parts);
    for page in &report.pages[1..] {
        // The head of the table, and then the beginning of a row.
        assert_eq!(texts(page)[..3], ["A", "B", "a"]);
    }

    let long = WORDS.repeat(300);
    let parts = [part(&format!(
        "| A | B |\n|---|---|\n| a | {long} |\n| b | end |"
    ))];
    let report = laid_out("T", &parts);
    assert!(report.pages.len() > 2);
    assert!(report
        .pages
        .iter()
        .all(|page| lowest(page) <= PAGE_HEIGHT - BOTTOM_MARGIN));
    let clocks = |page: &Vec<Mark>| texts(page).concat().matches("clock").count();
    assert_eq!(report.pages.iter().map(clocks).sum::<usize>(), 300);
    assert_eq!(page_of(&report, "end"), report.pages.len() - 1);
}

#[test]
fn a_long_word_leaves_room_for_the_other_columns() {
    let sum = "0123456789abcdef".repeat(4);
    let text = format!(
        "| Sum | Why |\n|---|---|\n| `{sum}{sum}` | {} |",
        WORDS.repeat(3)
    );
    let parts = [part(&text)];
    let report = laid_out("T", &parts);
    let why = report.pages[0].iter().find_map(|mark| match mark {
        Mark::Text { x, text, .. } if text == "Why" => Some(*x),
        _ => None,
    });
    assert!(why.unwrap() < SIDE_MARGIN + WIDTH * 0.75, "{why:?}");
}

#[test]
fn a_picture_fits_the_page_and_keeps_its_caption() {
    let text = format!(
        "{}\n\n![caption](a.png)\n\n![small](b.png)",
        WORDS.repeat(40)
    );
    let mut own = part(&text);
    own.pictures.insert("a.png".into(), picture(400, 3000));
    own.pictures.insert("b.png".into(), picture(40, 40));
    let parts = [own];
    let report = laid_out("T", &parts);
    let areas = |page: &Vec<Mark>| -> Vec<Area> {
        let area = |mark: &Mark| match mark {
            Mark::Picture { area, .. } => Some(*area),
            _ => None,
        };
        page.iter().filter_map(area).collect()
    };
    let high = areas(&report.pages[page_of(&report, "caption")])[0];
    assert!(
        high.height < HEIGHT && high.height > HEIGHT / 2.0,
        "{high:?}"
    );
    assert!((high.height / high.width - 7.5).abs() < 0.01, "{high:?}");
    let small = areas(&report.pages[page_of(&report, "small")]);
    let small = small.last().unwrap();
    assert_eq!((small.width, small.height), (30.0, 30.0));
}

#[test]
fn the_contents_lead_to_the_pages_of_the_headings() {
    let long = WORDS.repeat(80);
    let first = format!("# Review\n\n{long}\n\n## One\n\n{long}\n\n### Inside\n\n{long}\n");
    let parts = [
        part(&first),
        part(&format!("# Record\n\n{long}\n\n## Files\n\nend")),
    ];
    let report = laid_out("Review", &parts);
    let front = texts(&report.pages[0]);
    assert_eq!(front.iter().filter(|own| **own == "Review").count(), 1);
    for heading in ["One", "Inside", "Record", "Files"] {
        let at = front.iter().position(|own| *own == heading).unwrap();
        let is_there = |page: &Vec<Mark>| texts(page).contains(&heading);
        let page = report.pages.iter().rposition(is_there).unwrap();
        assert_eq!(front[at + 1], (page + 1).to_string(), "{heading}");
    }
    let goals = report.pages[0].iter().filter_map(|mark| match mark {
        Mark::Link {
            to: Goal::Heading(heading),
            ..
        } => Some(*heading),
        _ => None,
    });
    assert_eq!(goals.collect::<Vec<_>>(), [0, 1, 2, 3]);
}

#[test]
fn a_short_report_has_no_contents_and_a_title_of_its_own() {
    let parts = [part("# One\n\ntext\n\n## A\n\n## B\n\n## C\n\n## D")];
    let report = laid_out("Another title", &parts);
    let all = texts(&report.pages[0]);
    let wanted = ["Another title", "One", "text", "A", "B", "C", "D", "1 / 1"];
    assert_eq!(all, wanted);
}

#[test]
fn a_file_with_nothing_in_it_is_a_page_with_a_title() {
    let report = report_pdf("empty", &[part("")]).unwrap();
    assert_eq!(report.pages, 1);
}

#[test]
fn a_viewer_finds_the_bookmarks_as_a_tree() {
    let parts = [part("# T\n\n## Żółw\n\n### In\n\n## B\n\n# C")];
    let bytes = report_pdf("T", &parts).unwrap().bytes;
    let pdf = Pdf::load_mem(&bytes).unwrap();
    let outlines = pdf.catalog().unwrap().get(b"Outlines").unwrap();
    let root = pdf
        .get_dictionary(outlines.as_reference().unwrap())
        .unwrap();
    let title = |own: &lopdf::Dictionary| {
        let bytes = own.get(b"Title").unwrap().as_str().unwrap();
        let units = bytes.chunks(2).skip(1);
        let units: Vec<u16> = units
            .map(|own| u16::from_be_bytes([own[0], own[1]]))
            .collect();
        String::from_utf16(&units).unwrap()
    };
    let next = |own: &lopdf::Dictionary, key: &[u8]| {
        let id = own.get(key).and_then(Object::as_reference).ok()?;
        pdf.get_dictionary(id).ok().cloned()
    };
    let first = next(root, b"First").unwrap();
    assert_eq!(title(&first), "Żółw");
    assert_eq!(title(&next(&first, b"First").unwrap()), "In");
    let second = next(&first, b"Next").unwrap();
    assert_eq!(title(&second), "B");
    let last = next(&second, b"Next").unwrap();
    assert_eq!(title(&last), "C");
    assert_eq!(title(&next(root, b"Last").unwrap()), "C");
    assert!(next(&last, b"Next").is_none());
}

#[test]
fn a_letter_is_searched_by_its_own_number_and_drawn_by_that_of_the_font() {
    let bytes = report_pdf("T", &[part("5 \u{2126} and 5 \u{3a9}")])
        .unwrap()
        .bytes;
    let pdf = Pdf::load_mem(&bytes).unwrap();
    let streams = pdf.objects.values().filter_map(|own| own.as_stream().ok());
    let streams: Vec<Vec<u8>> = streams
        .filter_map(|own| own.decompressed_content().ok())
        .collect();
    let is_there = |wanted: &str| {
        let wanted = wanted.as_bytes();
        let has = |own: &Vec<u8>| own.windows(wanted.len()).any(|part| part == wanted);
        streams.iter().any(has)
    };
    for letter in ['\u{2126}', '\u{3a9}'] {
        let code = format!("{:04X}", letter as u32);
        assert!(is_there(&format!("<{code}> <{code}>\n")), "{code}");
        let glyph = Face::Regular.glyph(letter).unwrap().to_be_bytes();
        let at = 2 * letter as usize;
        assert!(streams
            .iter()
            .any(|own| own.get(at..at + 2) == Some(&glyph)));
    }
}

#[test]
fn the_same_report_is_the_same_file() {
    let own = || {
        let mut own = part("# T\n\n![a](a.png) **b** `c` [d](https://a.eu/ł)");
        own.pictures.insert("a.png".into(), picture(50, 50));
        report_pdf("T", &[own]).unwrap().bytes
    };
    assert!(own() == own());
}
