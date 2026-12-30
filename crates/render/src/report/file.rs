//! Writes the pages as a PDF file. It has no date and no random name in it, so the
//! same report is the same file.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream, StringFormat};

use super::contents::Entry;
use super::embedded::embed;
use super::fonts::Face;
use super::page::{Area, Goal, Mark};
use super::picture::ReportPicture;
use super::style::{Color, PAGE_HEIGHT, PAGE_WIDTH};
use super::Place;

/// How far the top of a slanted letter leans to the right, as in DejaVu Sans Oblique.
const SLANT: f32 = 0.194;
/// A viewer shows this much above a heading that it goes to.
const ABOVE_GOAL: f32 = 12.0;

pub struct Report<'a> {
    pub name: &'a str,
    pub pages: Vec<Vec<Mark>>,
    pub pictures: Vec<&'a ReportPicture>,
    /// For each heading, as `places`.
    pub entries: Vec<Entry>,
    pub places: Vec<Place>,
}

pub fn write(report: &Report) -> Result<Vec<u8>> {
    let mut document = Document::with_version("1.7");
    let resources = document.new_object_id();
    let tree = document.new_object_id();
    let pages: Vec<ObjectId> = report
        .pages
        .iter()
        .map(|_| document.new_object_id())
        .collect();
    let goals: Vec<Object> = report.places.iter().map(|own| goal(own, &pages)).collect();
    for (marks, page) in report.pages.iter().zip(&pages) {
        let drawn = Content {
            operations: drawn(marks),
        };
        let drawn = Stream::new(dictionary! {}, drawn.encode()?);
        let drawn = document.add_object(drawn);
        document.set_object(
            *page,
            dictionary! {
                "Type" => "Page",
                "Parent" => tree,
                "Contents" => drawn,
                "Annots" => links(marks, &goals),
            },
        );
    }
    let pages: Vec<Object> = pages.into_iter().map(Object::from).collect();
    document.set_object(
        tree,
        dictionary! {
            "Type" => "Pages",
            "Count" => pages.len() as i64,
            "Kids" => pages,
            "MediaBox" => vec![0.into(), 0.into(), PAGE_WIDTH.into(), PAGE_HEIGHT.into()],
            "Resources" => resources,
        },
    );
    let own = dictionary! {
        "Font" => fonts(&mut document, &report.pages),
        "XObject" => pictures(&mut document, &report.pictures),
    };
    document.set_object(resources, own);
    let mut catalog = dictionary! {
        "Type" => "Catalog",
        "Pages" => tree,
        "ViewerPreferences" => dictionary! { "DisplayDocTitle" => true },
    };
    if !report.entries.is_empty() {
        catalog.set(
            "Outlines",
            bookmarks(&mut document, &report.entries, &goals),
        );
        catalog.set("PageMode", "UseOutlines");
    }
    let catalog = document.add_object(catalog);
    let about = document.add_object(dictionary! {
        "Title" => text(report.name),
        "Creator" => text("pcbcraft"),
    });
    document.trailer.set("Root", catalog);
    document.trailer.set("Info", about);
    document.compress();
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).context("writing the PDF")?;
    Ok(bytes)
}

/// Text outside of the pages.
fn text(own: &str) -> Object {
    let units = std::iter::once(0xfeff).chain(own.encode_utf16());
    let bytes = units.flat_map(u16::to_be_bytes).collect();
    Object::String(bytes, StringFormat::Hexadecimal)
}

fn goal(place: &Place, pages: &[ObjectId]) -> Object {
    let y = PAGE_HEIGHT - place.y + ABOVE_GOAL;
    let page = pages[place.page].into();
    vec![page, "XYZ".into(), Object::Null, y.into(), Object::Null].into()
}

/// Paper first, ink last: what lies behind a text covers nothing.
fn drawn(marks: &[Mark]) -> Vec<Operation> {
    let mut out = Vec::new();
    for mark in marks {
        match mark {
            Mark::Fill { area, color } => {
                out.push(ink(*color));
                out.push(Operation::new("re", corners(area, area.width, area.height)));
                out.push(Operation::new("f", Vec::new()));
            }
            Mark::Picture { area, picture } => {
                let name = picture_name(*picture);
                let [x, y, width, height] = numbers(area);
                let matrix = [width, 0.0, 0.0, height, x, y];
                out.push(Operation::new("q", Vec::new()));
                out.push(Operation::new("cm", matrix.map(Object::from).to_vec()));
                out.push(Operation::new("Do", vec![name.as_str().into()]));
                out.push(Operation::new("Q", Vec::new()));
            }
            _ => {}
        }
    }
    marks.iter().for_each(|mark| write_text(mark, &mut out));
    out
}

fn write_text(mark: &Mark, out: &mut Vec<Operation>) {
    let Mark::Text {
        x,
        baseline,
        text,
        face,
        slanted,
        size,
        color,
    } = mark
    else {
        return;
    };
    let lean = if *slanted { SLANT } else { 0.0 };
    let matrix = [1.0, 0.0, lean, 1.0, *x, PAGE_HEIGHT - baseline];
    let codes = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let codes = Object::String(codes, StringFormat::Hexadecimal);
    let font = font_name(*face);
    out.extend([
        Operation::new("BT", Vec::new()),
        ink(*color),
        Operation::new("Tf", vec![font.as_str().into(), (*size).into()]),
        Operation::new("Tm", matrix.map(Object::from).to_vec()),
        Operation::new("Tj", vec![codes]),
        Operation::new("ET", Vec::new()),
    ]);
}

fn ink(color: Color) -> Operation {
    let parts = color.map(|own| Object::from((f32::from(own) / 2.55).round() / 100.0));
    Operation::new("rg", parts.to_vec())
}

/// Left, bottom, width, and height. In a PDF `y` grows upward.
fn numbers(area: &Area) -> [f32; 4] {
    let bottom = PAGE_HEIGHT - area.y - area.height;
    [area.x, bottom, area.width, area.height]
}

fn corners(area: &Area, right: f32, top: f32) -> Vec<Object> {
    let [x, y, ..] = numbers(area);
    [x, y, right, top].map(Object::from).to_vec()
}

fn links(marks: &[Mark], goals: &[Object]) -> Vec<Object> {
    let link = |mark: &Mark| {
        let Mark::Link { area, to } = mark else {
            return None;
        };
        let [x, y, width, height] = numbers(area);
        let mut own = dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => corners(area, x + width, y + height),
            "Border" => vec![0.into(), 0.into(), 0.into()],
        };
        match to {
            Goal::Heading(heading) => own.set("Dest", goals[*heading].clone()),
            Goal::Web(address) => own.set(
                "A",
                dictionary! {
                    "S" => "URI",
                    "URI" => Object::string_literal(in_ascii(address)),
                },
            ),
        }
        Some(own.into())
    };
    marks.iter().filter_map(link).collect()
}

/// An address with `%C5%82` for `ł`: a PDF takes no other letters there.
fn in_ascii(address: &str) -> String {
    let letter = |byte: u8| match byte {
        b'!'..=b'~' => char::from(byte).to_string(),
        _ => format!("%{byte:02X}"),
    };
    address.bytes().map(letter).collect()
}

fn font_name(face: Face) -> String {
    format!("F{}", face as usize)
}

fn fonts(document: &mut Document, pages: &[Vec<Mark>]) -> Dictionary {
    let mut out = Dictionary::new();
    for face in Face::ALL {
        let mut letters = BTreeSet::new();
        for mark in pages.iter().flatten() {
            match mark {
                Mark::Text {
                    text, face: own, ..
                } if *own == face => letters.extend(text.chars()),
                _ => {}
            }
        }
        if !letters.is_empty() {
            out.set(font_name(face), embed(document, face, &letters));
        }
    }
    out
}

fn picture_name(number: usize) -> String {
    format!("P{number}")
}

fn pictures(document: &mut Document, pictures: &[&ReportPicture]) -> Dictionary {
    let mut out = Dictionary::new();
    for (number, picture) in pictures.iter().enumerate() {
        let (width, height) = (i64::from(picture.width), i64::from(picture.height));
        let own = dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => width,
            "Height" => height,
            "ColorSpace" => "DeviceRGB",
            "BitsPerComponent" => 8,
            "Interpolate" => true,
            "Filter" => "FlateDecode",
            // 15: each row says with which filter of PNG it is packed.
            "DecodeParms" => dictionary! {
                "Predictor" => 15,
                "Colors" => 3,
                "BitsPerComponent" => 8,
                "Columns" => width,
            },
        };
        let own = document.add_object(Stream::new(own, picture.packed.clone()));
        out.set(picture_name(number), own);
    }
    out
}

/// The headings as a tree, and the number of its root.
fn bookmarks(document: &mut Document, entries: &[Entry], goals: &[Object]) -> ObjectId {
    let root = document.new_object_id();
    let ids: Vec<ObjectId> = entries.iter().map(|_| document.new_object_id()).collect();
    let id = |at: Option<usize>| at.map(|at| Object::from(ids[at]));
    for (at, entry) in entries.iter().enumerate() {
        let above = (0..at).rev().find(|own| entries[*own].depth < entry.depth);
        let beside = |own: &usize| entries[*own].depth == entry.depth;
        let start = above.map_or(0, |above| above + 1);
        let before = (start..at).rev().find(beside);
        let end = (at + 1..entries.len()).find(|own| entries[*own].depth < entry.depth);
        let after = (at + 1..end.unwrap_or(entries.len())).find(beside);
        let mut own = dictionary! {
            "Title" => text(&entry.text),
            "Dest" => goals[at].clone(),
            "Parent" => id(above).unwrap_or(root.into()),
        };
        for (key, value) in [("Prev", id(before)), ("Next", id(after))] {
            if let Some(value) = value {
                own.set(key, value);
            }
        }
        set_inside(&mut own, entries, &ids, Some(at));
        document.set_object(ids[at], own);
    }
    let mut own = dictionary! { "Type" => "Outlines" };
    set_inside(&mut own, entries, &ids, None);
    document.set_object(root, own);
    root
}

/// Adds the first and the last bookmark below `parent`, and how many there are.
fn set_inside(own: &mut Dictionary, entries: &[Entry], ids: &[ObjectId], parent: Option<usize>) {
    let (start, depth) = parent.map_or((0, 0), |at| (at + 1, entries[at].depth + 1));
    let below = (start..entries.len()).take_while(|at| entries[*at].depth >= depth);
    let inside: Vec<usize> = below.filter(|at| entries[*at].depth == depth).collect();
    if let (Some(first), Some(last)) = (inside.first(), inside.last()) {
        own.set("First", ids[*first]);
        own.set("Last", ids[*last]);
        // Below zero: closed until somebody opens it.
        let count = inside.len() as i64;
        own.set("Count", if parent.is_some() { -count } else { count });
    }
}
