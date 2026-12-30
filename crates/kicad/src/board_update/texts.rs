//! How the fields of a footprint look on the board, where somebody may have
//! hidden, moved, or shrunk them.

use anyhow::{Context, Result};

use super::footprint::property;
use crate::draft::mm;
use crate::form::{Edits, Form};
use crate::geometry::hidden;
use crate::net::parse_sexp;
use crate::print::set_hidden;

/// What a field says of its look, besides whether it is seen.
const LOOK: [&str; 3] = ["at", "layer", "effects"];

/// A definition with its fields as most of `parts` have them. These are the parts
/// of the board with this footprint, as they would be in a library. Each thing is
/// asked for by itself, because on a real board every text is a little different
/// somewhere. What no more than half of them have stays as the library says.
pub(super) fn with_texts_of_most(definition: &str, parts: &[String]) -> Result<String> {
    let parts = parts.iter().map(|part| Ok((part.as_str(), fields(part)?)));
    let parts: Vec<(&str, Vec<(String, Form)>)> = parts.collect::<Result<_>>()?;
    let placed = |name: &str| -> Vec<(&str, Form)> {
        let own = parts.iter().flat_map(|(text, fields)| {
            let fields = fields.iter().filter(|(own, _)| own == name);
            fields.map(|(_, field)| (*text, *field))
        });
        own.collect()
    };
    let mut edits = Edits::default();
    for (name, field) in fields(definition)? {
        for look in LOOK {
            let placed = placed(&name).into_iter();
            let placed = placed.filter_map(|(text, own)| look_of(text, own.child(text, look)?));
            let own = field.child(definition, look);
            if let (Some(own), Some(new)) = (own, most(&placed.collect::<Vec<_>>())) {
                edits.replace(own, new);
            }
        }
    }
    let text = edits.made_in(definition);
    let mut edits = Edits::default();
    for (name, field) in fields(&text)? {
        let placed = placed(&name).into_iter();
        let placed = placed.map(|(text, own)| Ok(hidden(&parse_sexp(own.text(text))?)));
        if let Some(is_hidden) = most(&placed.collect::<Result<Vec<_>>>()?) {
            set_hidden(&text, field, *is_hidden, &mut edits)?;
        }
    }
    Ok(edits.made_in(&text))
}

/// The fields of a footprint by their names.
fn fields(text: &str) -> Result<Vec<(String, Form)>> {
    let root = Form::first(text).context("the footprint has no content")?;
    let fields = root.children(text).into_iter();
    let fields = fields.filter(|child| child.head(text) == "property");
    fields
        .map(|field| Ok((property(text, field)?.0, field)))
        .collect()
}

/// A part of a field that can be compared. Places are a little off after a part
/// was turned.
fn look_of(text: &str, form: Form) -> Option<String> {
    if form.head(text) != "at" {
        return Some(form.text(text).to_string());
    }
    let numbers = form.numbers(text);
    let numbers = numbers.iter().map(|own| mm((own * 1e3).round() / 1e3));
    let numbers: Vec<String> = numbers.collect();
    (!numbers.is_empty()).then(|| format!("(at {})", numbers.join(" ")))
}

/// What more than half of them are.
fn most<T: PartialEq>(all: &[T]) -> Option<&T> {
    let count = |own: &T| all.iter().filter(|other| *other == own).count();
    all.iter().find(|own| 2 * count(own) > all.len())
}
