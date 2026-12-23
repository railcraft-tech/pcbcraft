//! Finds forms in the text of a KiCad file, to read or replace only a few of them.

use crate::net::{parse_sexp, SExpr};

/// Where one parenthesised form lies in the text of a file, so it can be
/// replaced without writing the rest anew.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Form {
    pub start: usize,
    /// Just past the closing parenthesis.
    pub end: usize,
}

impl Form {
    pub fn first(text: &str) -> Option<Self> {
        Self::at(text, 0)
    }

    /// The next form from a place on.
    pub fn at(text: &str, from: usize) -> Option<Self> {
        scan(text, from, text.len(), |_| false)
    }

    pub fn text(self, text: &str) -> &str {
        &text[self.start..self.end]
    }

    pub fn head(self, text: &str) -> &str {
        let inside = self.text(text)[1..].trim_start();
        let end = inside
            .find(|c: char| c.is_whitespace() || c == '(' || c == ')')
            .unwrap_or(inside.len());
        &inside[..end]
    }

    pub fn children(self, text: &str) -> Vec<Self> {
        forms(text, self.start + 1, self.end - 1)
    }

    /// Where the string at a place among the strings of the form is, with its
    /// quotes.
    pub fn string_span(self, text: &str, index: usize) -> Option<(usize, usize)> {
        let mut strings = Vec::new();
        let bytes = text.as_bytes();
        let mut at = self.start + 1;
        while strings.len() <= index && at < self.end && !matches!(bytes[at], b'(' | b')') {
            let start = at;
            if bytes[at] == b'"' {
                at = after_string(bytes, at, self.end);
                strings.push((start, at));
            } else {
                at += 1;
            }
        }
        strings.get(index).copied()
    }

    pub fn string(self, text: &str, index: usize) -> Option<String> {
        let (start, end) = self.string_span(text, index)?;
        match parse_sexp(&text[start..end]) {
            Ok(SExpr::Atom(string)) => Some(string),
            _ => None,
        }
    }

    /// Its first child with a name.
    pub fn child(self, text: &str, name: &str) -> Option<Self> {
        let mut children = self.children(text).into_iter();
        children.find(|child| child.head(text) == name)
    }

    /// The bare numbers right after the head.
    pub fn numbers(self, text: &str) -> Vec<f64> {
        let spans = self.number_spans(text).into_iter();
        spans
            .map_while(|(start, end)| text[start..end].parse().ok())
            .collect()
    }

    /// Where those numbers are.
    pub fn number_spans(self, text: &str) -> Vec<(usize, usize)> {
        let ends_word = |c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"');
        let mut at = self.start + 1;
        let mut words = std::iter::from_fn(|| {
            let rest = &text[at..self.end];
            let start = at + (rest.len() - rest.trim_start().len());
            let length = text[start..self.end].find(ends_word)?;
            at = start + length;
            (length > 0).then_some((start, at))
        });
        words.next();
        let is_number = |(start, end): &(usize, usize)| text[*start..*end].parse::<f64>().is_ok();
        words.take_while(is_number).collect()
    }
}

/// Changes at several places of a text, to be made at once.
#[derive(Debug, Default)]
pub(crate) struct Edits(Vec<(usize, usize, String)>);

impl Edits {
    pub fn replace(&mut self, form: Form, new: impl Into<String>) {
        self.replace_span((form.start, form.end), new);
    }

    pub fn replace_span(&mut self, (start, end): (usize, usize), new: impl Into<String>) {
        self.0.push((start, end, new.into()));
    }

    /// What is inserted at one place stays in the order it was given.
    pub fn insert(&mut self, at: usize, new: impl Into<String>) {
        self.replace_span((at, at), new);
    }

    /// Takes a form out, with the empty space before it.
    pub fn remove(&mut self, text: &str, form: Form) {
        let start = text[..form.start].trim_end().len();
        self.replace_span((start, form.end), "");
    }

    /// The text with all changes. No two of them may be at the same letters.
    pub fn made_in(mut self, text: &str) -> String {
        self.0.sort_by_key(|(start, end, _)| (*start, *end));
        let mut out = String::with_capacity(text.len());
        let mut done = 0;
        for (start, end, new) in self.0 {
            out.push_str(&text[done..start]);
            out.push_str(&new);
            done = end;
        }
        out.push_str(&text[done..]);
        out
    }
}

/// The forms directly between `from` and `to`. Parentheses in strings do not count.
fn forms(text: &str, from: usize, to: usize) -> Vec<Form> {
    let mut found = Vec::new();
    scan(text, from, to, |form| {
        found.push(form);
        true
    });
    found
}

/// Goes from form to form until `goes_on` says no, and hands back the last one.
fn scan(text: &str, from: usize, to: usize, mut goes_on: impl FnMut(Form) -> bool) -> Option<Form> {
    let bytes = text.as_bytes();
    let (mut depth, mut start, mut index) = (0_usize, 0, from);
    while index < to {
        match bytes[index] {
            b'"' => {
                index = after_string(bytes, index, to);
                continue;
            }
            b'(' => {
                if depth == 0 {
                    start = index;
                }
                depth += 1;
            }
            b')' if depth > 0 => {
                depth -= 1;
                let end = index + 1;
                if depth == 0 && !goes_on(Form { start, end }) {
                    return Some(Form { start, end });
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

/// The place just past a string that starts at a quote.
fn after_string(bytes: &[u8], quote: usize, to: usize) -> usize {
    let mut index = quote + 1;
    while index < to && bytes[index] != b'"' {
        index += if bytes[index] == b'\\' { 2 } else { 1 };
    }
    index + 1
}
