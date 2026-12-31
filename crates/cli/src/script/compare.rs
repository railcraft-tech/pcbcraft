//! What Rhai leaves unsaid: a number or a boolean is never equal to a text.
//! `ARGS.save == "1"` is false after `--arg save=1`, and the script goes the
//! wrong way in silence. The answer stays, because a script can rely on it, and
//! a note says why.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt::Display;
use std::rc::Rc;
use std::str::FromStr;

use rhai::{NativeCallContext, FLOAT, INT};
use serde_json::Value;

use super::api::Registrar;
use super::Session;

/// Whether `source` has a text that reads as one of `args`, which is a number or
/// a boolean. Only then the engine asks for the operators below. It has to give
/// up its shortcut for that, and arithmetic takes three times as long.
pub fn are_needed(args: &serde_json::Map<String, Value>, source: &str) -> bool {
    let mut args = args
        .values()
        .filter(|own| own.is_number() || own.is_boolean());
    args.any(|own| source.contains(&format!("\"{own}\"")))
}

pub fn register(registrar: &mut Registrar, session: &Rc<Session>) {
    let notes = Rc::new(Notes {
        session: Rc::clone(session),
        said: RefCell::default(),
    });
    beside_text::<INT>(registrar, &notes, "number");
    beside_text::<FLOAT>(registrar, &notes, "number");
    beside_text::<bool>(registrar, &notes, "boolean");
}

/// Compares values of type `T` with texts, on either side.
fn beside_text<T>(registrar: &mut Registrar, notes: &Rc<Notes>, kind: &'static str)
where
    T: Display + FromStr + PartialEq + Clone + 'static,
{
    for (operator, answer) in [("==", false), ("!=", true)] {
        let own = Rc::clone(notes);
        let left = move |context: NativeCallContext, value: T, text: &str| {
            own.unequal(&context, kind, &value, text);
            answer
        };
        let own = Rc::clone(notes);
        let right = move |context: NativeCallContext, text: &str, value: T| {
            own.unequal(&context, kind, &value, text);
            answer
        };
        registrar.operator(operator, left);
        registrar.operator(operator, right);
    }
}

struct Notes {
    session: Rc<Session>,
    /// One example per operator position and type.
    said: RefCell<BTreeSet<(Option<String>, Option<usize>, Option<usize>, &'static str)>>,
}

impl Notes {
    /// Only a text that reads as the same value is worth a word. A script may
    /// ask whether a width is `"auto"` or a number.
    fn unequal<T>(&self, context: &NativeCallContext, kind: &'static str, value: &T, text: &str)
    where
        T: Display + FromStr + PartialEq,
    {
        if !text.parse::<T>().is_ok_and(|read| read == *value) {
            return;
        }
        let position = context.call_position();
        let source = context.call_source();
        if !self.said.borrow_mut().insert((
            source.map(str::to_string),
            position.line(),
            position.position(),
            kind,
        )) {
            return;
        }
        let file = source.map(|file| format!("{file}, "));
        let line = position.line();
        let line = line.map(|line| format!("line {line}: "));
        let note = format!(
            "{}{}the {kind} {value} is not equal to the text \"{text}\". Compare with {value} \
             without quotes. --arg KEY={value} gives a {kind}, and --arg 'KEY=\"{value}\"' a text",
            file.unwrap_or_default(),
            line.unwrap_or_default(),
        );
        self.session.note(&note);
    }
}
