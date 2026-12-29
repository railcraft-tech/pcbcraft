//! The custom rules of a board, from its `.kicad_dru` file: what they forbid,
//! and which lengths they ask for instead of the net classes and the minimums
//! of the board. As in KiCad, later rules win over earlier ones, and any rule
//! that fits wins over the net classes and the minimums, whether it asks for
//! more or for less. Only a clearance of the pad's own is stronger.
//!
//! A condition is asked in two steps. [`Demands`] is what is left of all rules
//! once one thing is known, a track of a net on a layer for example. That is
//! worked out once for each and kept. The rest, about the other thing, is
//! asked for each pair.

mod condition;

pub use condition::{millimetres, parse_condition, AreaAsk, Expr, Nowhere, Places, Side, Yard};

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};

use self::condition::Sight;
use super::{ClearanceClass, ClearanceRules, PadForm, Shape, Source};
use crate::net_class::DEFAULT_CLASS;

#[derive(Debug, Clone, PartialEq)]
pub struct CustomRule {
    pub name: String,
    pub limit: Limit,
    pub layers: Layers,
    /// `(severity ignore)`: nobody hears of it when this rule is broken, or
    /// one that it takes the place of.
    pub is_ignored: bool,
    pub condition: Expr,
    /// Why pcbcraft leaves it out, when it does.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Limit {
    Disallow(Bans),
    Length(Quantity, Lengths),
    /// A constraint that pcbcraft does not measure, by its name.
    Other(String),
}

/// What a `disallow` is about, of the things that pcbcraft puts on a board.
/// Its vias go through all layers, so the other kinds are left out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Bans {
    pub tracks: bool,
    pub vias: bool,
    pub pads: bool,
    pub holes: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quantity {
    Clearance,
    HoleClearance,
    HoleToHole,
    EdgeClearance,
    TrackWidth,
    ViaDiameter,
    HoleSize,
    AnnularWidth,
    /// How wide copper has to be where two things of a net meet.
    ConnectionWidth,
}

/// Millimetres. What a rule leaves out comes from an earlier rule that fits.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Lengths {
    pub least: Option<f64>,
    pub best: Option<f64>,
    pub most: Option<f64>,
}

/// The copper layers that a rule holds on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Layers {
    All,
    Outer,
    Inner,
    /// One layer, or several by a pattern.
    Named(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemKind {
    Track,
    Via,
    Pad,
    Zone,
    Graphic,
    Text,
}

/// One thing on the board, or about to be there, as a condition sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Item<'a> {
    pub kind: ItemKind,
    pub net: Option<&'a str>,
    /// What its property `Layer` says. A via has none, and a through pad is
    /// on the front.
    pub layer: Option<&'a str>,
    pub part: Option<&'a str>,
    pub pad: Option<&'a str>,
    pub form: Option<PadForm>,
    pub width: Option<f64>,
    /// Whether pcbcraft proposes it, so that all is known about it.
    pub is_new: bool,
}

/// What the rules say about one thing, as far as it alone decides that.
#[derive(Debug, Clone, Default)]
pub struct Demands {
    /// In the order of the rules.
    clauses: Vec<Clause>,
}

/// One rule that may hold for the thing.
#[derive(Debug, Clone, PartialEq)]
struct Clause {
    /// Among the rules of the board.
    place: usize,
    rule: Arc<str>,
    limit: ClauseLimit,
    layers: Layers,
    is_ignored: bool,
    /// About the other thing, and about places.
    when: Expr,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ClauseLimit {
    Ban,
    Length(Quantity, Lengths),
}

/// A length that a rule asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub mm: f64,
    pub rule: Arc<str>,
}

/// The lengths for one quantity, each with its rule.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AskedLengths {
    pub least: Option<Asked>,
    pub best: Option<Asked>,
    pub most: Option<Asked>,
}

/// A rule that may ask for something that pcbcraft does not see.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Unread {
    pub rule: String,
    /// What it limits, as KiCad names it.
    pub constraint: String,
    pub why: String,
}

/// The lengths of a class that KiCad fills from the class `Default`. A net
/// whose classes set all of them is not in `Default` any more.
pub const FILLED_LENGTHS: [&str; 10] = [
    "clearance",
    "track_width",
    "via_diameter",
    "via_drill",
    "microvia_diameter",
    "microvia_drill",
    "diff_pair_width",
    "diff_pair_gap",
    "wire_width",
    "bus_width",
];

#[derive(Debug, Clone, Default)]
pub struct CustomRules {
    /// In the order of the file. A rule with several constraints is here once
    /// for each.
    pub rules: Vec<CustomRule>,
    /// For each net class the [`FILLED_LENGTHS`] that it sets itself.
    pub filled: Vec<(String, BTreeSet<String>)>,
    known: Known,
}

/// What was worked out already. It follows from the rules, so it is no part of
/// what they are.
#[derive(Default)]
struct Known {
    classes: RwLock<HashMap<Option<String>, Arc<[String]>>>,
    /// By the hash of the item. Items with the same hash are in one list.
    demands: RwLock<HashMap<u64, Vec<KnownDemands>>>,
}

type KnownDemands = (OwnItem, Arc<Demands>);

/// An [`Item`] to keep.
#[derive(Debug, PartialEq)]
struct OwnItem {
    kind: ItemKind,
    texts: [Option<String>; 4],
    form: Option<PadForm>,
    width: Option<f64>,
    is_new: bool,
}

impl Clone for Known {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl fmt::Debug for Known {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("..")
    }
}

impl ItemKind {
    /// What the property `Type` says.
    pub fn name(self) -> &'static str {
        match self {
            Self::Track => "Track",
            Self::Via => "Via",
            Self::Pad => "Pad",
            Self::Zone => "Zone",
            Self::Graphic => "Graphic",
            Self::Text => "Text",
        }
    }
}

impl<'a> Item<'a> {
    fn new(kind: ItemKind, net: Option<&'a str>, layer: Option<&'a str>) -> Self {
        Self {
            kind,
            net,
            layer,
            part: None,
            pad: None,
            form: None,
            width: None,
            is_new: true,
        }
    }

    pub fn track(net: &'a str, layer: &'a str, width: Option<f64>) -> Self {
        Self {
            width,
            ..Self::new(ItemKind::Track, Some(net), Some(layer))
        }
    }

    pub fn via(net: &'a str) -> Self {
        Self::new(ItemKind::Via, Some(net), None)
    }

    pub fn zone(net: Option<&'a str>, layer: &'a str) -> Self {
        Self::new(ItemKind::Zone, net, Some(layer))
    }

    /// A shape of the board. For a hole that is the pad or via it is in.
    pub fn of(shape: &'a Shape) -> Self {
        let is_pad = shape.pad_form.is_some() || shape.source == Source::Pad;
        let kind = match shape.source {
            Source::Track => ItemKind::Track,
            Source::Zone => ItemKind::Zone,
            Source::Pad => ItemKind::Pad,
            Source::Hole if is_pad => ItemKind::Pad,
            Source::Via | Source::Hole => ItemKind::Via,
            _ if shape.text_height_mm.is_some() => ItemKind::Text,
            _ => ItemKind::Graphic,
        };
        let layer = match (kind, shape.pad_form) {
            (ItemKind::Via, _) => None,
            (ItemKind::Pad, Some(PadForm::Through | PadForm::NonPlated)) => Some("F.Cu"),
            _ => Some(shape.layer.as_str()),
        };
        Self {
            part: shape.reference.as_deref(),
            pad: shape.pad.as_deref(),
            form: shape.pad_form,
            width: shape.width,
            is_new: false,
            ..Self::new(kind, shape.net.as_deref(), layer)
        }
    }

    fn texts(&self) -> [Option<&'a str>; 4] {
        [self.net, self.layer, self.part, self.pad]
    }

    fn hash(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.kind.hash(&mut hasher);
        self.texts().hash(&mut hasher);
        self.width.map(f64::to_bits).hash(&mut hasher);
        self.is_new.hash(&mut hasher);
        hasher.finish()
    }

    fn is(&self, own: &OwnItem) -> bool {
        let texts = own.texts.iter().map(Option::as_deref);
        self.kind == own.kind
            && self.form == own.form
            && self.width == own.width
            && self.is_new == own.is_new
            && texts.eq(self.texts())
    }

    fn kept(&self) -> OwnItem {
        OwnItem {
            kind: self.kind,
            texts: self.texts().map(|text| text.map(str::to_string)),
            form: self.form,
            width: self.width,
            is_new: self.is_new,
        }
    }

    /// Whether a `disallow` is about things like this one.
    fn is_banned_by(&self, bans: Bans) -> bool {
        match self.kind {
            ItemKind::Track => bans.tracks,
            ItemKind::Via => bans.vias || bans.holes,
            ItemKind::Pad => bans.pads || (bans.holes && !self.form.is_some_and(PadForm::is_flat)),
            _ => false,
        }
    }

    /// The only layer it is on.
    pub fn only_layer(&self) -> Option<&'a str> {
        let is_through = matches!(self.form, Some(PadForm::Through | PadForm::NonPlated));
        self.layer.filter(|_| !is_through)
    }

    /// Whether a constraint that pcbcraft does not measure can be about it.
    fn is_under(&self, constraint: &str) -> bool {
        match constraint {
            "physical_clearance" | "physical_hole_clearance" | "creepage" => true,
            "length" | "skew" | "diff_pair_gap" | "diff_pair_uncoupled" | "via_count" => {
                matches!(self.kind, ItemKind::Track | ItemKind::Via)
            }
            "track_angle" | "track_segment_length" => self.kind == ItemKind::Track,
            "zone_connection"
            | "thermal_relief_gap"
            | "thermal_spoke_width"
            | "min_resolved_spokes" => matches!(self.kind, ItemKind::Pad | ItemKind::Zone),
            "disallow zone" => self.kind == ItemKind::Zone,
            "courtyard_clearance" | "disallow footprint" => self.kind == ItemKind::Pad,
            "assertion" => self.kind != ItemKind::Zone,
            _ => false,
        }
    }
}

impl Limit {
    /// The constraint as KiCad names it.
    pub fn name(&self) -> &str {
        match self {
            Self::Disallow(_) => "disallow",
            Self::Length(what, _) => what.name(),
            Self::Other(name) => name,
        }
    }
}

impl Quantity {
    pub const ALL: [Self; 9] = [
        Self::Clearance,
        Self::HoleClearance,
        Self::HoleToHole,
        Self::EdgeClearance,
        Self::TrackWidth,
        Self::ViaDiameter,
        Self::HoleSize,
        Self::AnnularWidth,
        Self::ConnectionWidth,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Clearance => "clearance",
            Self::HoleClearance => "hole_clearance",
            Self::HoleToHole => "hole_to_hole",
            Self::EdgeClearance => "edge_clearance",
            Self::TrackWidth => "track_width",
            Self::ViaDiameter => "via_diameter",
            Self::HoleSize => "hole_size",
            Self::AnnularWidth => "annular_width",
            Self::ConnectionWidth => "connection_width",
        }
    }

    /// Whether it is a distance between two things.
    fn is_gap(self) -> bool {
        matches!(
            self,
            Self::Clearance | Self::HoleClearance | Self::HoleToHole | Self::EdgeClearance
        )
    }

    /// Whether it is about two things.
    fn is_of_two(self) -> bool {
        self.is_gap() || self == Self::ConnectionWidth
    }

    /// Whether KiCad checks it layer by layer.
    fn has_layer(self) -> bool {
        matches!(
            self,
            Self::Clearance | Self::HoleClearance | Self::TrackWidth | Self::ConnectionWidth
        )
    }

    fn is_of(self, kind: ItemKind) -> bool {
        match self {
            Self::TrackWidth => kind == ItemKind::Track,
            Self::ViaDiameter | Self::HoleSize | Self::AnnularWidth => kind == ItemKind::Via,
            Self::ConnectionWidth => !matches!(kind, ItemKind::Graphic | ItemKind::Text),
            _ => true,
        }
    }
}

impl ClearanceRules {
    /// The classes that a condition sees a net in, the one that wins first.
    pub fn classes_of(&self, net: Option<&str>) -> Arc<[String]> {
        let known = &self.custom.known.classes;
        let key = net.map(str::to_string);
        if let Some(classes) = read(known).get(&key) {
            return Arc::clone(classes);
        }
        let mut classes = self.net_rule(net).classes;
        let mut filled = BTreeSet::new();
        for class in &classes {
            let own = self.custom.filled.iter().find(|(name, _)| name == class);
            if let Some((_, lengths)) = own.filter(|_| class != DEFAULT_CLASS) {
                filled.extend(lengths);
            }
        }
        if filled.len() == FILLED_LENGTHS.len() {
            classes.retain(|class| class != DEFAULT_CLASS);
        }
        let classes: Arc<[String]> = classes.into();
        write(known).insert(key, Arc::clone(&classes));
        classes
    }

    /// What the custom rules say about one thing.
    pub fn demands(&self, item: &Item) -> Arc<Demands> {
        if self.custom.rules.is_empty() {
            return Demands::none();
        }
        let known = &self.custom.known.demands;
        let hash = item.hash();
        let own = |list: &Vec<(OwnItem, Arc<Demands>)>| {
            let found = list.iter().find(|(own, _)| item.is(own));
            found.map(|(_, demands)| Arc::clone(demands))
        };
        if let Some(demands) = read(known).get(&hash).and_then(own) {
            return demands;
        }
        let rules = self.custom.rules.iter().enumerate();
        let clauses = rules.filter_map(|rule| self.clause(rule, item)).collect();
        let demands = Arc::new(Demands { clauses });
        let mut known = write(known);
        let list = known.entry(hash).or_default();
        list.push((item.kept(), Arc::clone(&demands)));
        demands
    }

    /// `None` when the rule is not about such a thing.
    fn clause(&self, (place, rule): (usize, &CustomRule), item: &Item) -> Option<Clause> {
        if rule.problem.is_some() {
            return None;
        }
        let limit = match rule.limit {
            Limit::Disallow(bans) if item.is_banned_by(bans) => ClauseLimit::Ban,
            Limit::Length(what, lengths) if what.is_of(item.kind) => {
                ClauseLimit::Length(what, lengths)
            }
            _ => return None,
        };
        let when = self.left_of(rule, item);
        if when == Expr::Fixed(false) {
            return None;
        }
        let is_by_layer = match limit {
            ClauseLimit::Ban => true,
            ClauseLimit::Length(what, _) => what.has_layer(),
        };
        let mut layers = match is_by_layer {
            true => rule.layers.clone(),
            false => Layers::All,
        };
        if !layers.are_copper() {
            return None;
        }
        if let Some(layer) = item.only_layer() {
            if !layers.has(layer) {
                return None;
            }
            layers = Layers::All;
        }
        Some(Clause {
            place,
            rule: rule.name.as_str().into(),
            limit,
            layers,
            is_ignored: rule.is_ignored,
            when,
        })
    }

    /// What is left of a condition for one thing.
    fn left_of(&self, rule: &CustomRule, item: &Item) -> Expr {
        let (is_pair, has_layer) = match &rule.limit {
            Limit::Length(what, _) => (what.is_of_two(), what.has_layer()),
            Limit::Disallow(_) => (false, false),
            Limit::Other(_) => (true, true),
        };
        let classes = |net: Option<&str>| self.classes_of(net);
        let sight = Sight {
            a: Some(item),
            b: None,
            here: match has_layer {
                true => item.only_layer(),
                false => Some(""),
            },
            places: &Nowhere,
            classes: &classes,
        };
        match is_pair {
            true => rule.condition.for_either(&sight),
            false => rule.condition.for_one(&sight),
        }
    }

    /// The rules that may ask for more, or for less, of these things than
    /// pcbcraft sees.
    pub fn unread<'a>(&self, items: impl IntoIterator<Item = Item<'a>>) -> Vec<Unread> {
        let mut found = BTreeSet::new();
        if self.custom.has_unread() {
            for item in items {
                let rules = self.custom.rules.iter();
                found.extend(rules.filter_map(|rule| self.unread_for(rule, &item)));
            }
        }
        found.into_iter().collect()
    }

    fn unread_for(&self, rule: &CustomRule, item: &Item) -> Option<Unread> {
        let is_about = match &rule.limit {
            Limit::Disallow(bans) => item.is_banned_by(*bans),
            Limit::Length(what, _) => what.is_of(item.kind),
            Limit::Other(name) => rule.problem.is_some() || item.is_under(name),
        };
        let layer = item.only_layer();
        if !is_about || layer.is_some_and(|layer| !rule.layers.has(layer)) {
            return None;
        }
        let left = self.left_of(rule, item);
        if left == Expr::Fixed(false) {
            return None;
        }
        let unknown = || Some(format!("pcbcraft cannot tell {}", left.unknown()?));
        let unmeasured = || match &rule.limit {
            Limit::Other(name) => Some(format!("only KiCad's DRC checks {name}")),
            _ => None,
        };
        let why = rule.problem.clone().or_else(unmeasured).or_else(unknown)?;
        Some(Unread {
            rule: rule.name.clone(),
            constraint: rule.limit.name().to_string(),
            why,
        })
    }

    /// Whether anything says how wide copper has to be where two things meet.
    pub fn has_least_connection(&self) -> bool {
        let is_one = |rule: &CustomRule| {
            matches!(rule.limit, Limit::Length(Quantity::ConnectionWidth, _))
                && rule.problem.is_none()
        };
        self.min_connection > 0.0 || self.custom.rules.iter().any(is_one)
    }

    /// The largest gap that a custom rule asks for.
    pub fn custom_reach(&self) -> f64 {
        let rules = self.custom.rules.iter().filter(|rule| !rule.is_ignored);
        let gaps = rules.filter_map(|rule| match rule.limit {
            Limit::Length(what, lengths) if what.is_gap() => lengths.least,
            _ => None,
        });
        gaps.fold(0.0, f64::max)
    }
}

impl CustomRules {
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Whether some rule can be one that [`ClearanceRules::unread`] names.
    fn has_unread(&self) -> bool {
        let is_whole = |rule: &CustomRule| {
            rule.problem.is_none()
                && !matches!(rule.limit, Limit::Other(_))
                && rule.condition.unknown().is_none()
        };
        !self.rules.iter().all(is_whole)
    }
}

impl AskedLengths {
    /// The length to take when nobody says one: what a rule prefers, or that of
    /// the net class, as far as the rules allow it.
    pub fn usual(&self, class: Option<f64>) -> Option<f64> {
        let mm = |asked: &Option<Asked>| asked.as_ref().map(|asked| asked.mm);
        let usual = mm(&self.best).or(class)?;
        let least = usual.max(mm(&self.least).unwrap_or(usual));
        Some(least.min(mm(&self.most).unwrap_or(least)))
    }
}

impl Demands {
    fn none() -> Arc<Self> {
        static NONE: std::sync::OnceLock<Arc<Demands>> = std::sync::OnceLock::new();
        Arc::clone(NONE.get_or_init(Arc::default))
    }

    pub fn is_empty(&self) -> bool {
        self.clauses.is_empty()
    }

    /// The last rule that fits and that `pick` finds something in.
    fn last<T>(&self, sight: &Sight, pick: impl Fn(&Clause) -> Option<T>) -> Option<(&Clause, T)> {
        self.clauses.iter().rev().find_map(|clause| {
            let found = pick(clause)?;
            let layer = sight.here.filter(|layer| !layer.is_empty());
            let is_here = layer.is_none_or(|layer| clause.layers.has(layer));
            (is_here && clause.when.holds(sight) == Some(true)).then_some((clause, found))
        })
    }

    /// The gap to something else, or how wide the copper between the two has to
    /// be. `here` is the layer on which both are, or `None` when the layer does
    /// not count. Rules that cannot be told are passed over;
    /// [`ClearanceRules::unread`] names them.
    pub fn gap(
        &self,
        what: Quantity,
        rules: &ClearanceRules,
        (other, here): (&Item, Option<&str>),
        places: &dyn Places,
    ) -> Option<Asked> {
        if self.clauses.is_empty() {
            return None;
        }
        let classes = |net: Option<&str>| rules.classes_of(net);
        let sight = Sight {
            a: None,
            b: Some(other),
            here: Some(here.unwrap_or_default()),
            places,
            classes: &classes,
        };
        let (clause, mm) = self.last(&sight, |clause| match clause.limit {
            ClauseLimit::Length(own, lengths) if own == what => lengths.least,
            _ => None,
        })?;
        Some(clause.asks(mm))
    }

    /// The lengths of something that is measured on the thing alone.
    pub fn range(&self, what: Quantity, places: &dyn Places) -> AskedLengths {
        if self.clauses.is_empty() {
            return AskedLengths::default();
        }
        let bound = |which: fn(&Lengths) -> Option<f64>| {
            let (clause, mm) = self.last(&alone(places), |clause| match &clause.limit {
                ClauseLimit::Length(own, lengths) if *own == what => which(lengths),
                _ => None,
            })?;
            (!clause.is_ignored).then(|| Asked {
                mm,
                rule: Arc::clone(&clause.rule),
            })
        };
        AskedLengths {
            least: bound(|lengths| lengths.least),
            best: bound(|lengths| lengths.best),
            most: bound(|lengths| lengths.most),
        }
    }

    /// The rule that forbids the thing.
    pub fn ban(&self, places: &dyn Places) -> Option<Arc<str>> {
        let (clause, ()) = self.last(&alone(places), |clause| {
            matches!(clause.limit, ClauseLimit::Ban).then_some(())
        })?;
        (!clause.is_ignored).then(|| Arc::clone(&clause.rule))
    }

    /// Whether a rule forbids the thing at some places and not at others.
    pub fn has_local_bans(&self) -> bool {
        self.clauses.iter().any(Clause::is_local_ban)
    }

    /// Whether both keep the same gaps, wherever they are and whatever they
    /// are measured against, and are forbidden at the same places.
    pub fn goes_as(&self, other: &Self) -> bool {
        fn gaps(demands: &Demands) -> impl Iterator<Item = (&ClauseLimit, bool, &Layers, &Expr)> {
            let clauses = demands.clauses.iter().filter(|clause| match clause.limit {
                ClauseLimit::Length(what, _) => what.is_gap(),
                ClauseLimit::Ban => clause.is_local_ban(),
            });
            clauses.map(|own| (&own.limit, own.is_ignored, &own.layers, &own.when))
        }
        gaps(self).eq(gaps(other))
    }

    /// The rules that hold for the thing, in the order of the file, each with
    /// its constraint, the layers when not all, and what else has to be true.
    pub fn listed(&self) -> impl Iterator<Item = Listed<'_>> {
        self.clauses.iter().map(|clause| Listed {
            place: clause.place,
            rule: &clause.rule,
            limit: match clause.limit {
                ClauseLimit::Ban => None,
                ClauseLimit::Length(what, lengths) => Some((what, lengths)),
            },
            layers: &clause.layers,
            is_ignored: clause.is_ignored,
            when: (clause.when != Expr::Fixed(true)).then(|| clause.when.shown()),
        })
    }
}

/// A rule in [`Demands::listed`].
#[derive(Debug, Clone, PartialEq)]
pub struct Listed<'a> {
    /// Among the rules of the board.
    pub place: usize,
    pub rule: &'a str,
    /// `None` when it forbids the thing.
    pub limit: Option<(Quantity, Lengths)>,
    pub layers: &'a Layers,
    pub is_ignored: bool,
    pub when: Option<String>,
}

/// For what is asked of one thing, without another one.
fn alone(places: &dyn Places) -> Sight<'_> {
    Sight {
        a: None,
        b: None,
        here: Some(""),
        places,
        classes: &no_classes,
    }
}

fn no_classes(_: Option<&str>) -> Arc<[String]> {
    Arc::new([])
}

impl Clause {
    fn is_local_ban(&self) -> bool {
        self.limit == ClauseLimit::Ban && self.when != Expr::Fixed(true)
    }

    /// A rule whose severity is `ignore` asks for nothing.
    fn asks(&self, mm: f64) -> Asked {
        Asked {
            mm: if self.is_ignored { 0.0 } else { mm },
            rule: Arc::clone(&self.rule),
        }
    }
}

// A panic elsewhere leaves only a cache behind, which is still right.

fn read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether a hole is one that a rule about holes is for, not a slot without
/// plating, whose rim KiCad takes for an edge of the board.
pub fn is_drilled(shape: &Shape) -> bool {
    shape.clearance_class == ClearanceClass::Hole && !super::clearance::is_milled(shape)
}

#[cfg(test)]
mod tests;
