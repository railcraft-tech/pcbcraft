//! A font inside a PDF. The code of a letter in the pages is its number in Unicode,
//! so that a viewer can search and copy the text, also where one drawing stands for
//! two letters, such as Ω and the sign for ohms.

use std::collections::BTreeSet;

use lopdf::{dictionary, Document, Object, ObjectId, Stream};

use super::fonts::Face;

/// Marks a font that does not have all its letters.
const CUT_DOWN: &str = "PCBCRT";

pub fn embed(document: &mut Document, face: Face, letters: &BTreeSet<char>) -> ObjectId {
    let name = Object::from(format!("{CUT_DOWN}+{}", face.name()).as_str());
    let file = Stream::new(
        dictionary! { "Length1" => face.file().len() as i64 },
        face.file().to_vec(),
    );
    let file = document.add_object(file);
    let descriptor = document.add_object(descriptor(face, name.clone(), file));
    let glyphs = document.add_object(Stream::new(dictionary! {}, glyphs(face, letters)));
    let to_unicode = Stream::new(dictionary! {}, to_unicode(letters).into_bytes());
    let to_unicode = document.add_object(to_unicode);
    let own = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "CIDFontType2",
        "BaseFont" => name.clone(),
        "CIDSystemInfo" => dictionary! {
            "Registry" => Object::string_literal("Adobe"),
            "Ordering" => Object::string_literal("Identity"),
            "Supplement" => 0,
        },
        "FontDescriptor" => descriptor,
        "W" => widths(face, letters),
        "CIDToGIDMap" => glyphs,
    });
    document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type0",
        "BaseFont" => name,
        "Encoding" => "Identity-H",
        "DescendantFonts" => vec![own.into()],
        "ToUnicode" => to_unicode,
    })
}

fn descriptor(face: Face, name: Object, file: ObjectId) -> lopdf::Dictionary {
    let parsed = face.parsed();
    let part = |own: i16| i64::from(own) * 1000 / i64::from(parsed.units_per_em());
    let edges = parsed.global_bounding_box();
    let edges = [edges.x_min, edges.y_min, edges.x_max, edges.y_max];
    let edges: Vec<Object> = edges.map(|own| part(own).into()).to_vec();
    // 1: all letters are equally wide. 4: letters beyond those of Latin.
    let flags = if face == Face::Code { 5 } else { 4 };
    dictionary! {
        "Type" => "FontDescriptor",
        "FontName" => name,
        "Flags" => flags,
        "FontBBox" => edges,
        "ItalicAngle" => 0,
        "Ascent" => part(parsed.ascender()),
        "Descent" => part(parsed.descender()),
        "CapHeight" => 729,
        "StemV" => if face == Face::Bold { 160 } else { 90 },
        "FontFile2" => file,
    }
}

/// The number of the drawing for each code, two bytes each.
fn glyphs(face: Face, letters: &BTreeSet<char>) -> Vec<u8> {
    let last = letters.last().map_or(0, |letter| *letter as usize);
    let mut out = vec![0; 2 * (last + 1)];
    for letter in letters {
        let at = 2 * *letter as usize;
        let glyph = face.glyph(*letter).unwrap_or_default();
        out[at..at + 2].copy_from_slice(&glyph.to_be_bytes());
    }
    out
}

fn widths(face: Face, letters: &BTreeSet<char>) -> Vec<Object> {
    let entry = |letter: &char| {
        let width = Object::Real(face.width(*letter) * 1000.0);
        [Object::from(*letter as i64), vec![width].into()]
    };
    letters.iter().flat_map(entry).collect()
}

/// Says that each code is the number of its letter. A list has at most 100 entries.
fn to_unicode(letters: &BTreeSet<char>) -> String {
    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let letters: Vec<u32> = letters.iter().map(|letter| *letter as u32).collect();
    for some in letters.chunks(100) {
        out += &format!("{} beginbfchar\n", some.len());
        for code in some {
            out += &format!("<{code:04X}> <{code:04X}>\n");
        }
        out += "endbfchar\n";
    }
    out + "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n"
}
