//! A footprint of a library as a part of the board, and changes of a part that
//! is there, in the text of the file.

use std::collections::{BTreeMap, HashMap};

use anyhow::{Context, Result};
use pcbcraft_domain::board_update::{Aspect, Difference, Marks, PadNet, WantedPart};
use pcbcraft_domain::geometry::Point;
use pcbcraft_domain::variant::Variation;
use uuid::Uuid;

use super::placed::FILTERS;
use crate::draft::{board_points, mm};
use crate::form::{Edits, Form};
use crate::geometry::hidden;
use crate::layout::{laid_out, quoted};
use crate::net::{atom_at, parse_sexp};
use crate::print::set_hidden;
use crate::sexp_util::gets_id;
use crate::variants::footprint_form;

/// What a part on a board has and one in a library does not, or has of its own.
pub(super) const OWN: [&str; 15] = [
    "version",
    "generator",
    "generator_version",
    "tedit",
    "uuid",
    "tstamp",
    "at",
    "transform",
    "path",
    "sheetname",
    "sheetfile",
    "units",
    "locked",
    "placed",
    "variant",
];

/// The marks that follow the schematic. The others say what the footprint is.
const MARKS: [&str; 3] = ["exclude_from_pos_files", "exclude_from_bom", "dnp"];

/// The mark of a part that no symbol belongs to.
pub(super) const BOARD_ONLY: &str = "board_only";

/// How KiCad sorts the words of `attr`.
const ATTRIBUTES: [&str; 8] = [
    "smd",
    "through_hole",
    BOARD_ONLY,
    "exclude_from_pos_files",
    "exclude_from_bom",
    "allow_missing_courtyard",
    "dnp",
    "allow_soldermask_bridges",
];

/// How a new part comes to the board.
pub(super) struct Placing<'a> {
    pub id: &'a str,
    pub at: [f64; 2],
    /// KiCad 11 writes a transformation in place of a position.
    pub is_transform: bool,
    pub is_locked: bool,
    /// It keeps the mark that no symbol belongs to it.
    pub is_board_only: bool,
}

/// A definition from a library as the part of the schematic, on the front and
/// not turned.
pub(super) fn on_board(definition: &str, part: &WantedPart, placing: &Placing) -> Result<String> {
    let text = &with_new_ids(definition);
    let root = Form::first(text).context("the footprint has no content")?;
    let children = root.children(text);
    let mut edits = Edits::default();
    let name = root.string_span(text, 0);
    edits.replace_span(
        name.context("the footprint has no name")?,
        quoted(&part.footprint),
    );
    let mut fields: Vec<&(String, String)> = part.fields.iter().collect();
    let mut last = None;
    let mut attributes = None;
    for child in &children {
        match child.head(text) {
            head if OWN.contains(&head) => edits.remove(text, *child),
            "property" => {
                let (name, _) = property(text, *child)?;
                match name.as_str() {
                    "Reference" => set_property(text, *child, &part.reference, &mut edits),
                    "Value" => set_property(text, *child, &part.value, &mut edits),
                    FILTERS => {
                        edits.remove(text, *child);
                        continue;
                    }
                    name => {
                        if let Some(own) = fields.iter().position(|(own, _)| own == name) {
                            set_property(text, *child, &fields.remove(own).1, &mut edits);
                        }
                    }
                }
                last = Some(*child);
            }
            "attr" => attributes = Some(*child),
            // In a library they are relative to it in every format.
            "zone" | "point" if !placing.is_transform => {
                let [x, y] = placing.at;
                let on_board = |own: Point| Point::new(own.x + x, own.y + y);
                board_points(text, *child, &on_board, &mut edits);
            }
            _ => {}
        }
    }
    for (pad, _, net) in pads_with_nets(text, &children, part)? {
        set_pad(text, pad, net.as_ref(), &mut edits);
    }
    let layer = root.child(text, "layer");
    let layer = layer.context("the footprint has no layer")?;
    let [x, y] = placing.at.map(mm);
    let place = if placing.is_transform {
        format!("(transform (translate {x} {y}) (rotate 0) (scale 1 1))")
    } else {
        format!("(at {x} {y})")
    };
    let lock = if placing.is_locked {
        "(locked yes)"
    } else {
        ""
    };
    edits.insert(layer.end, format!("{lock}(uuid \"{}\"){place}", placing.id));
    let new = fields
        .iter()
        .map(|(name, value)| field(name, value, 0.0, false));
    let mut own: String = new.collect();
    own.push_str(&origin(part));
    let mark = placing.is_board_only.then_some(BOARD_ONLY);
    match attributes {
        Some(form) => set_marks(text, form, mark, part, &mut edits),
        None => own.push_str(&attributes_of(mark.as_slice(), part.marks)),
    }
    edits.insert(last.unwrap_or(layer).end, own);
    edits.insert(end_of_drawing(text, root), forms_of(&part.variants));
    Ok(laid(&edits.made_in(text), 1))
}

/// Base64 data has line breaks that count, so such a footprint keeps its lines.
pub(super) fn laid(text: &str, depth: usize) -> String {
    if text.contains("(data |") {
        text.to_string()
    } else {
        laid_out(text, depth)
    }
}

/// Where KiCad writes the variants: behind all that is drawn.
fn end_of_drawing(text: &str, footprint: Form) -> usize {
    let fonts = footprint.child(text, "embedded_fonts");
    let end = fonts.map_or(footprint.end - 1, |fonts| fonts.start);
    text[..end].trim_end().len()
}

fn forms_of(variants: &BTreeMap<String, Variation>) -> String {
    variants.values().map(footprint_form).collect()
}

/// Which symbol a part is from. One without a symbol says nothing.
fn origin(part: &WantedPart) -> String {
    let mut text = String::new();
    if let Some(filters) = &part.filters {
        text.push_str(&format!("(property {FILTERS} {})", quoted(filters)));
    }
    let Some(path) = part.paths.first() else {
        return text;
    };
    text.push_str(&format!(
        "(path {})(sheetname {})(sheetfile {})",
        quoted(path),
        quoted(&part.sheet),
        quoted(&part.sheet_file)
    ));
    if !part.units.is_empty() {
        let units = part.units.iter().map(|(name, pins)| {
            let pins: Vec<String> = pins.iter().map(|pin| quoted(pin)).collect();
            format!("(unit (name {})(pins {}))", quoted(name), pins.join(" "))
        });
        text.push_str(&format!("(units {})", units.collect::<String>()));
    }
    text
}

/// A field that no one sees until somebody shows it.
fn field(name: &str, value: &str, angle: f64, is_back: bool) -> String {
    let (layer, mirror) = if is_back {
        ("B.Fab", " (justify mirror)")
    } else {
        ("F.Fab", "")
    };
    format!(
        "(property {} {} (at 0 0 {}) (unlocked yes) (layer \"{layer}\") (hide yes) (uuid \"{}\") \
         (effects (font (size 1 1) (thickness 0.15)){mirror}))",
        quoted(name),
        quoted(value),
        mm(angle),
        Uuid::new_v4(),
    )
}

/// The differences that a part on the board can take over as it is.
pub(super) struct InPlace<'a> {
    pub text: &'a str,
    pub form: Form,
    pub angle: f64,
    pub is_back: bool,
    /// What its variants change from now on.
    pub variants: BTreeMap<String, Variation>,
}

impl InPlace<'_> {
    pub fn update(
        &self,
        wanted: &WantedPart,
        differences: &[Difference],
        edits: &mut Edits,
    ) -> Result<()> {
        let Self { text, form, .. } = *self;
        let children = form.children(text);
        let mut properties: HashMap<String, Form> = HashMap::new();
        let mut last = form.child(text, "layer");
        for child in &children {
            if child.head(text) == "property" {
                properties.insert(property(text, *child)?.0, *child);
                last = Some(*child);
            }
        }
        let last = last.context("the footprint has no layer")?;
        let mut new = String::new();
        let mut set = |name: &str, value: &str, edits: &mut Edits| match properties.get(name) {
            Some(form) => set_property(text, *form, value, edits),
            None => new.push_str(&field(name, value, self.angle, self.is_back)),
        };
        let (mut marks, mut is_linked, mut has_variants) = (false, false, false);
        for Difference { what, to, .. } in differences {
            match what {
                Aspect::Reference => set("Reference", to, edits),
                Aspect::Value => set("Value", to, edits),
                Aspect::Field(name) => set(name, to, edits),
                Aspect::Unfitted | Aspect::NotInBom | Aspect::NotInPositions => marks = true,
                Aspect::Symbol => is_linked = true,
                Aspect::Variant(_) => has_variants = true,
                Aspect::Footprint | Aspect::Pad(_) => {}
            }
        }
        if is_linked {
            for child in &children {
                let head = child.head(text);
                let is_filter = properties
                    .get(FILTERS)
                    .is_some_and(|own| own.start == child.start);
                if is_filter || ["path", "sheetname", "sheetfile", "units"].contains(&head) {
                    edits.remove(text, *child);
                }
            }
            new.push_str(&origin(wanted));
        }
        if marks {
            match form.child(text, "attr") {
                Some(attributes) => set_marks(text, attributes, None, wanted, edits),
                None => new.push_str(&attributes_of(&[], wanted.marks)),
            }
        }
        if has_variants {
            for old in children.iter().filter(|own| own.head(text) == "variant") {
                edits.remove(text, *old);
            }
            let new = indented(&forms_of(&self.variants), 2);
            edits.insert(end_of_drawing(text, form), new);
        }
        let changed = |number: &str| {
            let mut pads = differences.iter();
            pads.any(|one| matches!(&one.what, Aspect::Pad(own) if own == number))
        };
        for (pad, number, net) in pads_with_nets(text, &children, wanted)? {
            if changed(&number) {
                set_pad(text, pad, net.as_ref(), edits);
            }
        }
        if !new.is_empty() {
            edits.insert(last.end, indented(&new, 2));
        }
        Ok(())
    }
}

/// Several forms, each on lines of its own.
fn indented(forms: &str, depth: usize) -> String {
    let list = format!("({forms})");
    let list = Form::first(&list).map_or_else(Vec::new, |root| {
        let children = root.children(&list).into_iter();
        children
            .map(|form| laid_out(form.text(&list), depth))
            .collect()
    });
    let tabs = "\t".repeat(depth);
    list.iter().map(|form| format!("\n{tabs}{form}")).collect()
}

/// The name and the value of a property.
pub(super) fn property(text: &str, form: Form) -> Result<(String, String)> {
    let item = parse_sexp(form.text(text))?;
    let word = |index| atom_at(&item, index).unwrap_or_default().to_string();
    Ok((word(1), word(2)))
}

pub(super) fn set_property(text: &str, form: Form, value: &str, edits: &mut Edits) {
    // The name of the filters has no quotes, those of fields have.
    if let Some(span) = form.string_span(text, 1) {
        edits.replace_span(span, quoted(value));
    }
}

/// The pads of a footprint with their numbers and the nets that they get. A
/// hole without copper has none.
fn pads_with_nets(
    text: &str,
    children: &[Form],
    part: &WantedPart,
) -> Result<Vec<(Form, String, Option<PadNet>)>> {
    let mut pads = Vec::new();
    for pad in children.iter().filter(|child| child.head(text) == "pad") {
        let item = parse_sexp(pad.text(text))?;
        if atom_at(&item, 2) != Some("np_thru_hole") {
            let number = atom_at(&item, 1).unwrap_or_default().to_string();
            pads.push((*pad, number));
        }
    }
    let nets = part.nets_of(pads.iter().map(|(_, number)| number.as_str()));
    let pads = pads.into_iter().zip(nets);
    Ok(pads
        .map(|((pad, number), net)| (pad, number, net))
        .collect())
}

/// The net of a pad, and what its pin is.
pub(super) fn set_pad(text: &str, pad: Form, net: Option<&PadNet>, edits: &mut Edits) {
    let children = pad.children(text);
    for child in &children {
        if ["net", "pinfunction", "pintype"].contains(&child.head(text)) {
            edits.remove(text, *child);
        }
    }
    let Some(net) = net else {
        return;
    };
    let words = [
        ("net", &net.net),
        ("pinfunction", &net.function),
        ("pintype", &net.kind),
    ];
    let words = words.into_iter().filter(|(_, word)| !word.is_empty());
    let words = words.map(|(name, word)| format!("\n\t\t\t({name} {})", quoted(word)));
    let id = children.iter().find(|child| child.head(text) == "uuid");
    let end = id.map_or(pad.end - 1, |id| id.start);
    let end = text[..end].trim_end().len();
    edits.insert(end, words.collect::<String>());
}

/// `more` is a word that the footprint gets besides its own ones.
fn set_marks(text: &str, form: Form, more: Option<&str>, part: &WantedPart, edits: &mut Edits) {
    let words = form.text(text).trim_matches(['(', ')']);
    let words = words.split_whitespace().skip(1);
    let mut words: Vec<&str> = words.filter(|word| Some(*word) != more).collect();
    words.extend(more);
    let own = Marks {
        is_not_in_positions: words.contains(&"exclude_from_pos_files"),
        ..Marks::default()
    };
    let new = attributes_of(&words, part.marks_on(own));
    if new.is_empty() {
        edits.remove(text, form);
    } else {
        edits.replace(form, new);
    }
}

/// `(attr smd dnp)`, or nothing without any word.
fn attributes_of(words: &[&str], marks: Marks) -> String {
    let set = [
        marks.is_not_in_positions,
        marks.is_not_in_bom,
        marks.is_unfitted,
    ];
    let set = MARKS.into_iter().zip(set).filter(|(_, is_set)| *is_set);
    let kept = words.iter().copied().filter(|word| !MARKS.contains(word));
    let mut words: Vec<&str> = kept.chain(set.map(|(word, _)| word)).collect();
    let place = |word: &str| ATTRIBUTES.iter().position(|own| *own == word);
    words.sort_by_key(|word| place(word).unwrap_or(ATTRIBUTES.len()));
    if words.is_empty() {
        String::new()
    } else {
        format!("(attr {})", words.join(" "))
    }
}

/// A part that is made anew at the same place, with the fields that only the old
/// one has. Whoever hid a text does not want to see it, so that stays. When it is
/// the same footprint, the texts are also where a person put them and look as they
/// did. In another one, the old place means nothing.
pub(super) fn with_texts_of(new: &str, old: &str, is_same: bool) -> Result<String> {
    let (root, before) = (Form::first(new), Form::first(old));
    let (Some(root), Some(before)) = (root, before) else {
        return Ok(new.to_string());
    };
    let mut there: HashMap<String, (Form, String)> = HashMap::new();
    let mut last = root.child(new, "layer").map_or(root.end - 1, |own| own.end);
    for child in root.children(new) {
        if child.head(new) == "property" {
            let (name, value) = property(new, child)?;
            there.insert(name, (child, value));
            last = child.end;
        }
    }
    let mut edits = Edits::default();
    for child in before.children(old) {
        if child.head(old) != "property" {
            continue;
        }
        let (name, _) = property(old, child)?;
        match there.get(&name) {
            _ if name == FILTERS => {}
            Some((form, value)) if is_same => {
                let mut own = Edits::default();
                set_property(old, child, value, &mut own);
                // Its place in the old text becomes one of a text of its own.
                let text = own.made_in(&old[..child.end]);
                edits.replace(*form, text[child.start..].to_string());
            }
            Some((form, _)) => {
                let is_hidden = hidden(&parse_sexp(child.text(old))?);
                set_hidden(new, *form, is_hidden, &mut edits)?;
            }
            None => edits.insert(last, format!("\n\t\t{}", child.text(old))),
        }
    }
    // The old texts may have none, and then nothing could ever change them.
    Ok(with_missing_ids(&edits.made_in(new)))
}

/// The text with other ids. Groups name those of their things, so they change too.
pub(super) fn with_ids(text: &str, mut new: impl FnMut() -> String) -> String {
    let mut ids: HashMap<&str, String> = HashMap::new();
    for rest in text.split("(uuid \"").skip(1) {
        if let Some((id, _)) = rest.split_once('"') {
            ids.entry(id).or_insert_with(&mut new);
        }
    }
    let words = text.split('"');
    let words = words.map(|word| ids.get(word).map_or(word, String::as_str));
    words.collect::<Vec<_>>().join("\"")
}

/// Every id in a library is there in each part that is made from it, so a part
/// gets its own. Many libraries have none.
fn with_new_ids(text: &str) -> String {
    with_missing_ids(&with_ids(text, || Uuid::new_v4().to_string()))
}

/// A footprint in which everything has an id that KiCad gives one.
fn with_missing_ids(text: &str) -> String {
    let mut edits = Edits::default();
    let things = Form::first(text).map_or_else(Vec::new, |root| root.children(text));
    for thing in things {
        let has_one = ["uuid", "tstamp"]
            .iter()
            .any(|name| thing.child(text, name).is_some());
        if gets_id(thing.head(text)) && !has_one {
            edits.insert(thing.end - 1, format!("(uuid \"{}\")", Uuid::new_v4()));
        }
    }
    edits.made_in(text)
}
