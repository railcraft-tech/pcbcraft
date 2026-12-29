//! The stackups of JLCPCB, and its calculator for impedances. Both are what the
//! page <https://jlcpcb.com/pcb-impedance-calculator> asks its server.

mod cache;
mod calculator;
mod catalog;
mod lines;
mod socket;

use std::cell::RefCell;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

use crate::http::post_json;
use cache::{Cache, Kept, TABLES};
use socket::Socket;

const SERVER: &str = "https://jlcpcb.com/api/";

pub struct Jlcpcb {
    cache: Cache,
    /// To the calculator, from the first question on.
    socket: RefCell<Option<Socket>>,
}

impl Jlcpcb {
    /// Answers are kept in `cache` for some days. With `refresh` the server is
    /// asked again.
    pub fn new(cache: PathBuf, refresh: bool) -> Self {
        Self {
            cache: Cache {
                dir: cache,
                refresh,
            },
            socket: RefCell::default(),
        }
    }

    /// Something that seldom changes.
    fn table(&self, path: &str, body: &Value) -> Result<Kept> {
        let question = json!({"path": path, "body": body});
        self.cache.or_ask(&question, TABLES, || ask(path, body))
    }
}

/// Asks the server, which wraps its answers in two ways.
fn ask(path: &str, body: &Value) -> Result<Value> {
    let whole = post_json(&format!("{SERVER}{path}"), body).context("JLCPCB does not answer")?;
    opened(whole).with_context(|| format!("JLCPCB refused {path}"))
}

fn opened(mut whole: Value) -> Result<Value> {
    let is_good = whole["result"] == "success" || whole["code"] == 200;
    if !is_good {
        match whole["message"].as_str() {
            Some(why) => bail!("{why}"),
            None => bail!("the answer has another form than before"),
        }
    }
    let name = if whole.get("body").is_some() {
        "body"
    } else {
        "data"
    };
    Ok(whole[name].take())
}

/// A name that nobody else has.
fn unique() -> String {
    let random = || RandomState::new().build_hasher().finish();
    let (a, b) = (random(), random());
    // The form of a UUID of version 4.
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xfff,
        0x8000 | (b >> 48) & 0x3fff,
        b & 0xffff_ffff_ffff
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_forms_of_an_answer_are_opened() {
        let own = opened(json!({"result": "success", "body": {"4": [1.6]}})).unwrap();
        assert_eq!(own["4"][0], 1.6);
        let own = opened(json!({"code": 200, "data": [1], "message": null})).unwrap();
        assert_eq!(own, json!([1]));
        let err = opened(json!({"code": 500, "message": "busy"})).unwrap_err();
        assert_eq!(err.to_string(), "busy");
        assert!(opened(json!({"hello": 1})).is_err());
    }

    #[test]
    fn a_name_has_the_form_of_a_uuid() {
        let own = unique();
        let lengths: Vec<usize> = own.split('-').map(str::len).collect();
        assert_eq!(lengths, [8, 4, 4, 4, 12]);
        assert_ne!(own, unique());
    }
}
