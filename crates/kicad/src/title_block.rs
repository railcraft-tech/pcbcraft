//! The title block of a sheet and of a board, which have the same form.

use pcbcraft_domain::schematic::{Stamp, TitleBlock};

use crate::layout::quoted;
use crate::net::{atom_at, children, head, SExpr};
use crate::sexp_util::{child_atom, number_at};

pub(crate) fn title_block(block: &SExpr) -> TitleBlock {
    let text = |name: &str| child_atom(block, name).unwrap_or_default().to_string();
    let mut comments = Vec::new();
    for item in children(block) {
        let number = number_at(item, 1).filter(|_| head(item) == Some("comment"));
        let number = number.map(|number| number as usize);
        if let Some(number) = number.filter(|own| (1..=Stamp::MOST_COMMENTS).contains(own)) {
            let text = atom_at(item, 2).unwrap_or_default().to_string();
            comments.resize(comments.len().max(number), String::new());
            comments[number - 1] = text;
        }
    }
    while comments.last().is_some_and(String::is_empty) {
        comments.pop();
    }
    TitleBlock {
        title: text("title"),
        stamp: Stamp {
            date: text("date"),
            revision: text("rev"),
            company: text("company"),
            comments,
        },
    }
}

/// None when nothing is in it.
pub(crate) fn written(title: &str, stamp: &Stamp) -> Option<String> {
    let texts = [
        ("title", title),
        ("date", &stamp.date),
        ("rev", &stamp.revision),
        ("company", &stamp.company),
    ];
    let texts = texts.iter().filter(|(_, text)| !text.is_empty());
    let texts = texts.map(|(name, text)| format!("({name} {})", quoted(text)));
    let comments = stamp.comments.iter().enumerate();
    let comments = comments.filter(|(_, text)| !text.is_empty());
    let comments =
        comments.map(|(index, text)| format!("(comment {} {})", index + 1, quoted(text)));
    let all: String = texts.chain(comments).collect();
    (!all.is_empty()).then(|| format!("(title_block {all})"))
}
