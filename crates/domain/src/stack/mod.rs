//! Two boards that are plugged together: how the other one lies on this one, which
//! pins meet, and whether their nets belong together. Each board can be right
//! alone and the two wrong together, and no file of either says so.
//!
//! A place without a word about it is one of this board. [`Fit::place`] leads
//! there from the other board, as [`Placed`] does from a footprint: a board that
//! is turned over lies like a part on the back.

mod fit;
mod nets;

pub use fit::{Boards, Doubt, Fit, Met, Numbering, IN_PLACE_MM};
pub use nets::{has_net, Nets, Reason, Verdict};

use crate::footprint::{Footprint, PadKind};
use crate::geometry::{distance, Point, Window};
use crate::names::natural;

/// Pads with one number that are closer to each other are one pin.
const ONE_PIN_MM: f64 = 2.0;

/// A pad of a connector.
#[derive(Debug, Clone, PartialEq)]
pub struct Contact {
    pub number: String,
    /// Empty when it has none.
    pub net: String,
    /// On its own board.
    pub at: Point,
}

/// A connector on its own board.
#[derive(Debug, Clone, PartialEq)]
pub struct Connector {
    pub reference: String,
    /// Degrees, as in the board file.
    pub turn: f64,
    pub on_back: bool,
    /// Soldered to one side only. One with pins through the board can be put in
    /// from both sides, whatever the board file says.
    pub is_smd: bool,
    /// In the order of their numbers.
    pub contacts: Vec<Contact>,
}

/// A connector of this board, and the one of the other board that it goes into.
#[derive(Debug, Clone, PartialEq)]
pub struct Mate {
    pub own: Connector,
    pub other: Connector,
}

impl Connector {
    pub fn of(part: &Footprint) -> Self {
        let pads = part.pads.iter();
        let pads = pads.filter(|pad| !pad.number.is_empty() && pad.has_copper());
        let is_smd = pads.clone().all(|pad| pad.kind != PadKind::Through);
        let contacts = pads.map(|pad| Contact {
            number: pad.number.clone(),
            net: pad.net.clone().unwrap_or_default(),
            // The pin stands in the hole, and the copper can be beside it.
            at: part.place.on_board(match pad.drill {
                Some(_) => pad.at,
                None => pad.middle(),
            }),
        });
        let mut contacts: Vec<Contact> = contacts.collect();
        contacts.sort_by_cached_key(|pad| natural(&pad.number));
        // A pin can have a hole and pads around it, all with one number. The tabs of
        // a connector have one too, but they are not at the same place.
        contacts.dedup_by(|own, last| {
            own.number == last.number && distance(own.at, last.at) < ONE_PIN_MM
        });
        Self {
            reference: part.reference.clone(),
            turn: part.place.turn,
            on_back: part.place.on_back,
            is_smd,
            contacts,
        }
    }

    pub fn has(&self, number: &str) -> bool {
        self.contacts.iter().any(|own| own.number == number)
    }

    /// The middle of the pads that `counts` says yes to. It is the middle between
    /// the outer ones: the pads of an SMD header can stand left and right in turn,
    /// and then the mean of all is beside the row.
    fn middle(&self, counts: impl Fn(&Contact) -> bool) -> Point {
        let pads = self.contacts.iter().filter(|own| counts(own));
        Window::around(pads.map(|own| own.at)).center()
    }
}

impl Mate {
    /// The middle of each connector, by the pads that both have: a header can be
    /// longer than what is plugged into it.
    fn middles(&self) -> (Point, Point) {
        let is_shared = |pad: &Contact| self.own.has(&pad.number) && self.other.has(&pad.number);
        let is_any = self.own.contacts.iter().any(is_shared);
        let counts = |pad: &Contact| !is_any || is_shared(pad);
        (self.own.middle(counts), self.other.middle(counts))
    }

    /// Whether connectors on these sides are plugged into each other only when the
    /// other board is turned over: a front faces a front then.
    fn is_turned_over(&self) -> bool {
        self.own.on_back == self.other.on_back
    }
}

#[cfg(test)]
mod tests;
