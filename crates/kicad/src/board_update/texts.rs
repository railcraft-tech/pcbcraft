//! How the fields of a footprint look on the board, where somebody may have
//! hidden, moved, or shrunk them.

use std::collections::{BTreeSet, HashMap};

use anyhow::{Context, Result};

use super::footprint::{property, set_property, with_missing_ids};
use super::placed::FILTERS;
use crate::draft::mm;
use crate::form::{Edits, Form};
use crate::geometry::{hidden, stays_upright};
use crate::net::{parse_sexp, SExpr};
use crate::print::set_hidden;

/// What a field says of its look, besides whether it is seen.
const LOOK: [&str; 3] = ["at", "layer", "effects"];

/// Millimetres or degrees. KiCad rounds what it writes, and more so after it
/// turned a part.
const SAME: f64 = 0.005;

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

/// A part that is made anew at the same place, with the fields that only the old
/// one has. Those that `stays` names are where they were and look as they did.
/// Whoever hid another one does not want to see it, so that stays too.
pub(super) fn with_texts_of(new: &str, old: &str, stays: impl Fn(&str) -> bool) -> Result<String> {
    let there: HashMap<String, Form> = fields(new)?.into_iter().collect();
    let root = Form::first(new).context("the footprint has no content")?;
    let layer = root.child(new, "layer").map(|own| own.end);
    let ends = there.values().map(|own| own.end).chain(layer);
    let last = ends.max().unwrap_or(root.end - 1);
    let mut edits = Edits::default();
    for (name, own) in fields(old)? {
        match there.get(&name) {
            _ if name == FILTERS => {}
            Some(form) if stays(&name) => {
                let mut value = Edits::default();
                set_property(old, own, &property(new, *form)?.1, &mut value);
                // Its place in the old text becomes one of a text of its own.
                let text = value.made_in(&old[..own.end]);
                edits.replace(*form, text[own.start..].to_string());
            }
            Some(form) => {
                let is_hidden = hidden(&parse_sexp(own.text(old))?);
                set_hidden(new, *form, is_hidden, &mut edits)?;
            }
            None => edits.insert(last, format!("\n\t\t{}", own.text(old))),
        }
    }
    // The old texts may have none, and then nothing could ever change them.
    Ok(with_missing_ids(&edits.made_in(new)))
}

/// The fields of a part that are at another place than in its library, or look
/// different there. `part` lies as in a library. Without one, all of them can be.
pub(super) fn changed_by_hand(part: &str, library: Option<&str>) -> Result<BTreeSet<String>> {
    let usual = library.map_or_else(|| Ok(Vec::new()), fields)?;
    let usual: HashMap<String, Form> = usual.into_iter().collect();
    let mut changed = BTreeSet::new();
    for (name, own) in fields(part)? {
        let is_usual = match (usual.get(&name), library) {
            (Some(usual), Some(library)) => looks_alike(part, own, library, *usual)?,
            _ => false,
        };
        if !is_usual {
            changed.insert(name);
        }
    }
    Ok(changed)
}

/// Which of the texts `names` somebody sees, and in another place or look than in
/// the old part.
pub(super) fn reset_texts(new: &str, old: &str, names: &BTreeSet<String>) -> Result<Vec<String>> {
    let there: HashMap<String, Form> = fields(new)?.into_iter().collect();
    let mut reset = Vec::new();
    for (name, own) in fields(old)? {
        let Some(form) = there.get(&name).filter(|_| names.contains(&name)) else {
            continue;
        };
        let is_seen = !hidden(&parse_sexp(own.text(old))?);
        if is_seen && !looks_alike(old, own, new, *form)? {
            reset.push(name);
        }
    }
    Ok(reset)
}

/// Whether two fields have the same place, layer, and letters. What only one of
/// them says is not compared.
fn looks_alike(one: &str, own: Form, other: &str, usual: Form) -> Result<bool> {
    let turn = |text: &str, field: Form| {
        let at = field.child(text, "at");
        let angle = at.and_then(|at| at.numbers(text).get(2).copied());
        angle.unwrap_or_default()
    };
    let half = (turn(one, own) - turn(other, usual) - 180.0).rem_euclid(360.0);
    let is_half = half.min(360.0 - half) <= SAME;
    // KiCad turns a text that would stand on its head by half a turn, and then it
    // begins at its other end.
    let is_turned = is_half && stays_upright(&parse_sexp(own.text(one))?);
    for look in LOOK {
        let (Some(own), Some(usual)) = (own.child(one, look), usual.child(other, look)) else {
            continue;
        };
        let is_same = match look {
            "at" => is_same_place(&own.numbers(one), &usual.numbers(other), is_turned),
            _ => {
                let own = parse_sexp(own.text(one))?;
                let own = if is_turned { from_other_end(own) } else { own };
                is_same(&own, &parse_sexp(usual.text(other))?)
            }
        };
        if !is_same {
            return Ok(false);
        }
    }
    Ok(true)
}

/// What a text says of its look, with the alignment of one that is turned by half.
fn from_other_end(look: SExpr) -> SExpr {
    let SExpr::List(items) = look else {
        return look;
    };
    let is_justify = matches!(items.first(), Some(SExpr::Atom(own)) if own == "justify");
    let items = items.into_iter().map(|own| match own {
        SExpr::Atom(word) if is_justify => SExpr::Atom(match word.as_str() {
            "left" => "right".into(),
            "right" => "left".into(),
            "top" => "bottom".into(),
            "bottom" => "top".into(),
            _ => word,
        }),
        own => from_other_end(own),
    });
    SExpr::List(items.collect())
}

/// The angle can be missing, and a full turn changes nothing. Nor does half a turn of
/// a text that `is_turned` by KiCad.
fn is_same_place(one: &[f64], other: &[f64], is_turned: bool) -> bool {
    let apart = |index: usize| {
        let of = |place: &[f64]| place.get(index).copied().unwrap_or(0.0);
        of(one) - of(other)
    };
    let turn = apart(2).rem_euclid(360.0);
    let is_same_way = is_turned || turn.min(360.0 - turn) <= SAME;
    apart(0).abs() <= SAME && apart(1).abs() <= SAME && is_same_way
}

/// The same words, and numbers that differ only by how they are rounded.
fn is_same(one: &SExpr, other: &SExpr) -> bool {
    match (one, other) {
        (SExpr::Atom(one), SExpr::Atom(other)) => {
            let numbers = one.parse::<f64>().ok().zip(other.parse::<f64>().ok());
            one == other || numbers.is_some_and(|(one, other)| (one - other).abs() <= SAME)
        }
        (SExpr::List(one), SExpr::List(other)) => {
            one.len() == other.len()
                && one
                    .iter()
                    .zip(other)
                    .all(|(one, other)| is_same(one, other))
        }
        _ => false,
    }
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
