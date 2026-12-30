//! An item of a board as a text with gaps, so that each copy only fills in its
//! places, names, and ids.

use pcbcraft_domain::panel::Names;
use sha2::{Digest, Sha256};

use super::texts::{Piece, Shown};
use crate::draft::mm;
use crate::form::Form;
use crate::layout::quoted;

/// What stands in a gap.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Bit {
    Text(String),
    /// Nanometres on the board.
    X(i64),
    Y(i64),
    Net(String),
    Part(String),
    /// Of a text that shows something of a part.
    Shown(Piece),
    /// `seed` makes the new id, and `of` is the id of the thing on the board that
    /// a finding about it is compared with.
    Id {
        seed: String,
        of: String,
    },
}

impl Bit {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }

    pub fn id(id: &str) -> Self {
        Self::Id {
            seed: id.into(),
            of: id.into(),
        }
    }
}

/// Where a copy is and what it is called.
#[derive(Debug, Clone, Copy)]
pub(super) struct Place {
    pub number: usize,
    /// Nanometres.
    pub by: [i64; 2],
    pub names: Names,
}

#[derive(Debug, Default)]
pub(super) struct Template(Vec<Bit>);

/// Gaps in the text of an item, by where they are.
#[derive(Debug, Default)]
pub(super) struct Gaps(Vec<(usize, usize, Vec<Bit>)>);

impl Gaps {
    pub fn put(&mut self, (start, end): (usize, usize), bits: Vec<Bit>) {
        self.0.push((start, end, bits));
    }

    /// Takes a form out, with the empty space before it.
    pub fn remove(&mut self, text: &str, form: Form) {
        let start = text[..form.start].trim_end().len();
        self.put((start, form.end), Vec::new());
    }

    /// The text from one place to another with these gaps. Those outside of it
    /// do not count, and no two may be at the same letters.
    pub fn template(mut self, text: &str, form: Form) -> Template {
        self.0.sort_by_key(|(start, end, _)| (*start, *end));
        let mut bits = Vec::new();
        let mut done = form.start;
        for (start, end, own) in self.0 {
            bits.push(Bit::text(&text[done..start]));
            bits.extend(own);
            done = end;
        }
        bits.push(Bit::text(&text[done..form.end]));
        Template(bits)
    }
}

impl Template {
    pub fn of(bits: Vec<Bit>) -> Self {
        Self(bits)
    }

    pub fn into_bits(self) -> Vec<Bit> {
        self.0
    }

    /// With the names that the parts have in the copy, where a text is about one.
    pub fn with_parts(self, shown: &Shown) -> Self {
        let bits = self.0.into_iter().flat_map(|bit| {
            let pieces = match &bit {
                Bit::Text(text) => shown.pieces(text),
                _ => None,
            };
            match pieces {
                Some(pieces) => pieces.into_iter().map(Bit::Shown).collect(),
                None => vec![bit],
            }
        });
        Self(bits.collect())
    }

    pub fn nets(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter_map(|bit| match bit {
            Bit::Net(net) => Some(net.as_str()),
            _ => None,
        })
    }

    /// Writes the item of one copy, and tells `known` each new id with the old one.
    pub fn write(&self, place: &Place, out: &mut String, known: &mut impl FnMut(String, &str)) {
        for bit in &self.0 {
            match bit {
                Bit::Text(text) => out.push_str(text),
                Bit::X(nm) => out.push_str(&millimetres(nm + place.by[0])),
                Bit::Y(nm) => out.push_str(&millimetres(nm + place.by[1])),
                Bit::Net(net) => out.push_str(&quoted(&place.names.net(place.number, net))),
                Bit::Part(part) => out.push_str(&quoted(&place.names.part(place.number, part))),
                Bit::Shown(own) => out.push_str(&own.of_copy(place.names, place.number)),
                Bit::Id { seed, of } => {
                    let id = new_id(&format!("{seed} {}", place.number));
                    out.push_str(&quoted(&id));
                    known(id, of);
                }
            }
        }
    }
}

pub(super) fn nanometres(mm: f64) -> i64 {
    (mm * 1e6).round() as i64
}

fn millimetres(nm: i64) -> String {
    mm(nm as f64 / 1e6)
}

/// The same id each time, so a panel that is made again changes only where the
/// board did.
pub(super) fn new_id(seed: &str) -> String {
    let digest = Sha256::digest(seed.as_bytes());
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest[..16]);
    uuid::Builder::from_random_bytes(bytes)
        .into_uuid()
        .to_string()
}
