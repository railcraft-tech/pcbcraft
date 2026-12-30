//! Whether the nets of two pins that meet belong together, by their names. A name
//! only says so much, so what is certain is kept apart from what is not.

use std::collections::BTreeMap;

use crate::names::{is_made_up, is_unconnected};
use crate::net::roles::{is_ground, is_power, leaf, rail_volts};

/// Supplies with names that are closer than this are one: 3.3 V and `3V3`.
const SAME_VOLTS: f64 = 0.05;
/// What sends on one board receives on the other.
const CROSSED: [(&str, &str); 6] = [
    ("TX", "RX"),
    ("TXD", "RXD"),
    ("DOUT", "DIN"),
    ("SDO", "SDI"),
    ("RTS", "CTS"),
    ("DTR", "DSR"),
];

/// The nets of all pins that meet.
#[derive(Debug, Clone)]
pub struct Nets<'a> {
    /// The net of this board and that of the other one. Empty without one.
    pub pairs: Vec<(&'a str, &'a str)>,
    /// Nets that are called differently on purpose: that of this board, and what
    /// it may be on the other one.
    pub known: &'a BTreeMap<String, Vec<String>>,
    /// The other names are those of the pins of a module, such as `GP4` or `SDA`.
    /// They say what a pin can do, and not what is on it.
    pub are_functions: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Right,
    /// Nothing is on one of the pins.
    Open,
    /// The names say nothing about each other: KiCad made one up, or a signal is
    /// on a pin of a module that can do many things.
    Unknown,
    /// A supply or a ground meets something that is no reason to doubt it: a pin for
    /// signals of a module, or a net that nobody gave a name.
    Strap,
    Doubtful(Reason),
    Wrong(Reason),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reason {
    /// A supply is on a ground.
    Short,
    /// Two supplies with other voltages: that of this board first.
    Volts(f64, f64),
    /// [`Nets::known`] says something else.
    Known,
    /// The other board has the net of this one, but where this pair meets.
    OtherHasIt(usize),
    /// This board has the net of the other one, but where this pair meets.
    OwnHasIt(usize),
    /// The ground of each board meets a signal of the other one.
    Grounds,
    /// A supply or a ground is on a signal.
    Rail,
    /// Nothing but the names is against it.
    Names,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ground,
    Supply,
    Signal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Alike {
    /// But for the sheet, the case, and how the words are put together.
    Same,
    /// One says more than the other: `SDA` and `I2C_SDA`.
    Partly,
    /// `SDA` and `I2C_SDA1`.
    Loosely,
    /// One sends and the other receives.
    Crossed,
}

impl Kind {
    fn of(net: &str) -> Self {
        // The minus of a battery is no supply, and VEE is the ground of many circuits.
        let can_be_ground = || net.ends_with('-') || net.to_ascii_uppercase().contains("VEE");
        if is_ground(net) {
            Self::Ground
        } else if is_power(net) && !can_be_ground() {
            Self::Supply
        } else {
            Self::Signal
        }
    }
}

impl Nets<'_> {
    pub fn judged(&self) -> Vec<Verdict> {
        let mut found: Vec<Verdict> = (0..self.pairs.len()).map(|own| self.judge(own)).collect();
        // One ground on a signal can be a strap that says which board this is. In
        // both directions it is a connector that is turned or mirrored.
        let is_doubtful = |pair: usize, on_own: bool| {
            let (own, other) = self.pairs[pair];
            let wanted = match on_own {
                true => (Kind::Ground, Kind::Signal),
                false => (Kind::Signal, Kind::Ground),
            };
            matches!(found[pair], Verdict::Strap | Verdict::Doubtful(_))
                && self.kinds(own, other) == wanted
                // A name that KiCad made up is often that of a pin that says which
                // board this is.
                && !is_made_up(own)
                && !is_made_up(other)
        };
        let of = |on_own| (0..found.len()).filter(move |own| is_doubtful(*own, on_own));
        let (own, other): (Vec<usize>, Vec<usize>) = (of(true).collect(), of(false).collect());
        if !own.is_empty() && !other.is_empty() {
            for pair in own.into_iter().chain(other) {
                found[pair] = Verdict::Wrong(Reason::Grounds);
            }
        }
        found
    }

    /// Whether the names speak for it that these two belong together. It asks no
    /// other pair, so it can be asked before anybody knows which pins meet.
    pub fn agree(&self, own: &str, other: &str) -> bool {
        if let Some(known) = self.known_of(own) {
            return known.iter().any(|name| is_called(other, name));
        }
        match self.kinds(own, other) {
            (Kind::Ground, Kind::Ground) => true,
            (Kind::Supply, Kind::Supply) => volts_apart(own, other).is_none(),
            (Kind::Signal, Kind::Signal) => self.alike(own, other).is_some(),
            _ => false,
        }
    }

    /// One pair among the others, but without what [`Self::judged`] sees in all of them.
    fn judge(&self, pair: usize) -> Verdict {
        let (own, other) = self.pairs[pair];
        if !has_net(own) || !has_net(other) {
            return Verdict::Open;
        }
        let kinds = self.kinds(own, other);
        if let (Kind::Ground, Kind::Supply) | (Kind::Supply, Kind::Ground) = kinds {
            return Verdict::Wrong(Reason::Short);
        }
        if self.known_of(own).is_some() {
            return match self.agree(own, other) {
                true => Verdict::Right,
                false => Verdict::Wrong(Reason::Known),
            };
        }
        if let Some((one, two)) = volts_apart(own, other) {
            return Verdict::Wrong(Reason::Volts(one, two));
        }
        let alike = self.alike(own, other);
        // `5V_EN` is no 5 V.
        let is_kind = kinds.0 == kinds.1;
        match alike {
            Some(Alike::Same | Alike::Crossed) => return Verdict::Right,
            Some(_) if is_kind && self.are_functions => return Verdict::Right,
            _ => {}
        }
        match self.are_functions {
            true => self.judge_module(pair, kinds),
            false => self.judge_board(pair, kinds),
        }
    }

    /// Two nets that are not called the same. The other board has a name for all of
    /// them, so one that is at another pin is there on purpose.
    fn judge_board(&self, pair: usize, kinds: (Kind, Kind)) -> Verdict {
        let (own, other) = self.pairs[pair];
        let other_has = self.other_has(own, pair).map(Reason::OtherHasIt);
        let own_has = self.own_has(other, pair).map(Reason::OwnHasIt);
        let is_made_up = is_made_up(own) || is_made_up(other);
        let is_partly = self.alike(own, other).is_some();
        match kinds {
            // Two grounds are one somewhere, but not where these pins are when both
            // boards keep them apart.
            (Kind::Ground, Kind::Ground) => {
                let both = other_has.zip(own_has);
                both.map_or(Verdict::Right, |(reason, _)| Verdict::Doubtful(reason))
            }
            (Kind::Supply, Kind::Supply) => {
                let is_as_high = rail_volts(own).zip(rail_volts(other)).is_some();
                match other_has.or(own_has) {
                    Some(reason) if is_as_high => Verdict::Doubtful(reason),
                    Some(reason) => Verdict::Wrong(reason),
                    None if is_as_high || is_partly => Verdict::Right,
                    None => Verdict::Doubtful(Reason::Names),
                }
            }
            (Kind::Signal, Kind::Signal) => match other_has.or(own_has) {
                _ if is_made_up => Verdict::Unknown,
                Some(reason) => Verdict::Wrong(reason),
                None if is_partly => Verdict::Right,
                None => Verdict::Doubtful(Reason::Names),
            },
            _ if is_made_up => Verdict::Strap,
            // The signal that meets a supply or a ground.
            (Kind::Signal, _) => other_has.map_or(Verdict::Doubtful(Reason::Rail), Verdict::Wrong),
            _ => own_has.map_or(Verdict::Doubtful(Reason::Rail), Verdict::Wrong),
        }
    }

    /// A net on a pin that is not called like it. Most pins can do many things, so it
    /// is only wrong when two nets would be right the other way round.
    fn judge_module(&self, pair: usize, kinds: (Kind, Kind)) -> Verdict {
        let (own, other) = self.pairs[pair];
        let (other_has, own_has) = (self.other_has(own, pair), self.own_has(other, pair));
        match kinds {
            (Kind::Signal, Kind::Signal) => match other_has.zip(own_has) {
                Some((at, _)) if !is_made_up(own) => Verdict::Doubtful(Reason::OtherHasIt(at)),
                _ => Verdict::Unknown,
            },
            (Kind::Signal, _) if is_made_up(own) => Verdict::Strap,
            (Kind::Signal, _) => match other_has {
                Some(at) => Verdict::Wrong(Reason::OtherHasIt(at)),
                None => Verdict::Doubtful(Reason::Rail),
            },
            (_, Kind::Signal) => match own_has {
                Some(at) if self.kinds(own, self.pairs[at].1).1 != Kind::Signal => {
                    Verdict::Wrong(Reason::OwnHasIt(at))
                }
                _ => Verdict::Strap,
            },
            _ => Verdict::Right,
        }
    }

    /// The note behind the name of a pin says something about it, but not what it is:
    /// `LED(3.3v)`.
    fn kinds(&self, own: &str, other: &str) -> (Kind, Kind) {
        let bare = other.split('(').next().filter(|own| !own.trim().is_empty());
        let other = bare.filter(|_| self.are_functions).unwrap_or(other);
        (Kind::of(own), Kind::of(other))
    }

    fn known_of(&self, own: &str) -> Option<&Vec<String>> {
        let mut known = self.known.iter();
        known
            .find(|(name, _)| is_called(own, name))
            .map(|own| own.1)
    }

    /// The pair in which the other board has a net of this one, apart from this pair.
    fn other_has(&self, own: &str, but: usize) -> Option<usize> {
        self.place_of(but, |(_, name)| self.is_one(own, name))
    }

    fn own_has(&self, other: &str, but: usize) -> Option<usize> {
        self.place_of(but, |(name, _)| self.is_one(name, other))
    }

    fn place_of(&self, but: usize, is_it: impl Fn((&str, &str)) -> bool) -> Option<usize> {
        let mut pairs = self.pairs.iter().enumerate();
        pairs.position(|(at, pair)| at != but && is_it(*pair))
    }

    /// Whether these are surely one net. A pin of a module is only called `SDA`.
    fn is_one(&self, own: &str, other: &str) -> bool {
        match self.alike(own, other) {
            Some(Alike::Same) => has_net(own) && has_net(other),
            Some(Alike::Partly) => self.are_functions,
            _ => false,
        }
    }

    fn alike(&self, own: &str, other: &str) -> Option<Alike> {
        let own = words(leaf(own));
        let other = words(match self.are_functions {
            // `GP4/SDA` is no net on a sheet.
            true => other,
            false => leaf(other),
        });
        alike(&own, &other).or_else(|| {
            let crossed: Vec<String> = own.iter().map(|word| crossed(word)).collect();
            let is_crossed = crossed != own && alike(&crossed, &other).is_some();
            is_crossed.then_some(Alike::Crossed)
        })
    }
}

/// Whether something is on a pin.
pub fn has_net(net: &str) -> bool {
    !net.trim().is_empty() && !is_unconnected(net)
}

/// Whether a person who writes `name` can mean this net.
fn is_called(net: &str, name: &str) -> bool {
    net == name || leaf(net) == name
}

fn volts_apart(own: &str, other: &str) -> Option<(f64, f64)> {
    let volts = rail_volts(own).zip(rail_volts(other))?;
    ((volts.0 - volts.1).abs() > SAME_VOLTS).then_some(volts)
}

fn alike(own: &[String], other: &[String]) -> Option<Alike> {
    if own.is_empty() || other.is_empty() {
        return None;
    }
    if own.concat() == other.concat() {
        return Some(Alike::Same);
    }
    let (short, long) = match own.len() <= other.len() {
        true => (own, other),
        false => (other, own),
    };
    // A number alone is the number of a pin.
    let has_letter = |word: &String| word.contains(|own: char| own.is_ascii_alphabetic());
    if !short.iter().any(has_letter) {
        return None;
    }
    let is_loosely_in = |word: &String| long.iter().any(|own| is_word(own, word));
    if short.iter().all(|word| long.contains(word)) {
        Some(Alike::Partly)
    } else {
        short.iter().all(is_loosely_in).then_some(Alike::Loosely)
    }
}

/// `SDA` is also `SDA1`, but `LED1` is not `LED2`.
fn is_word(one: &str, two: &str) -> bool {
    one == two || one == without_digits(two) || without_digits(one) == two
}

fn without_digits(word: &str) -> &str {
    word.trim_end_matches(|own: char| own.is_ascii_digit())
}

/// The words of a name in capitals. The halves of a pair are `P` and `N`,
/// whether they are written as `D+`, `DP`, or `D_P`, and what is active low has
/// no other name for that.
fn words(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let is_mark = |own: char| !own.is_ascii_alphanumeric();
    for part in name.split(is_mark).filter(|part| !part.is_empty()) {
        let mut letters = part.chars();
        let is_low = letters.next() == Some('n')
            && letters.next().is_some_and(|own| own.is_ascii_uppercase());
        let word = part[usize::from(is_low)..].to_ascii_uppercase();
        match word.as_str() {
            "DP" => words.extend(["D".into(), "P".into()]),
            "DM" | "DN" => words.extend(["D".into(), "N".into()]),
            "M" if words.last().is_some_and(|last| last == "D") => words.push("N".into()),
            _ => words.push(word),
        }
    }
    match name.trim_end().chars().last() {
        Some('+') => words.push("P".into()),
        Some('-') => words.push("N".into()),
        _ => {}
    }
    words
}

/// `RX1` for `TX1`.
fn crossed(word: &str) -> String {
    let bare = without_digits(word);
    let digits = &word[bare.len()..];
    let other = CROSSED.iter().find_map(|(one, two)| match bare {
        _ if bare == *one => Some(two),
        _ if bare == *two => Some(one),
        _ => None,
    });
    other.map_or_else(|| word.to_string(), |other| format!("{other}{digits}"))
}
