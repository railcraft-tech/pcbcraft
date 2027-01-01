//! What a board needs to follow its schematic, as *Update PCB from Schematic*
//! does it in KiCad.

use std::collections::{BTreeMap, BTreeSet};

use crate::footprint::Setting;
use crate::geometry::{Point, Window};
use crate::schematic::TitleBlock;
use crate::variant::{Variant, Variation};

/// What a schematic wants on its board.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wanted {
    pub parts: Vec<WantedPart>,
    pub variants: Vec<Variant>,
    /// That of the main sheet.
    pub title: TitleBlock,
}

/// A part as the schematic wants it on the board.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WantedPart {
    /// Its symbol with the sheets that lead to it, `/sheet/symbol`. A part of
    /// several units has one for each.
    pub paths: Vec<String>,
    pub reference: String,
    pub value: String,
    /// `Library:Name`, or empty.
    pub footprint: String,
    /// All other fields in the order of the symbol.
    pub fields: Vec<(String, String)>,
    /// The sheet by its names, `/power/`, and its file.
    pub sheet: String,
    pub sheet_file: String,
    /// The footprints that the symbol is meant for.
    pub filters: Option<String>,
    /// The units with the numbers of their pins.
    pub units: Vec<(String, Vec<String>)>,
    pub marks: Marks,
    /// Whether its sheet can say that a part is not in the position files. One
    /// from before KiCad 10 cannot.
    pub says_positions: bool,
    /// Every variant that the schematic knows, by its name, and what it changes
    /// about this part. That can be nothing.
    pub variants: BTreeMap<String, Variation>,
    /// The footprints that variants name instead of the usual one, by the variant.
    /// No board can have them.
    pub other_footprints: BTreeMap<String, String>,
    /// By the number of the pad.
    pub pads: BTreeMap<String, PadNet>,
    /// The id of its footprint, for a part of the board that has no symbol and
    /// gets another footprint.
    pub placed_id: Option<String>,
}

/// What a pad is connected to, and what its pin is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PadNet {
    pub net: String,
    pub function: String,
    pub kind: String,
}

impl WantedPart {
    /// The marks that it gets on the board, where it has `own`. What the sheet
    /// cannot say stays.
    pub fn marks_on(&self, own: Marks) -> Marks {
        let is_kept = !self.says_positions && own.is_not_in_positions;
        Marks {
            is_not_in_positions: self.marks.is_not_in_positions || is_kept,
            ..self.marks
        }
    }

    /// What the variants change about it on the board, where `own` is what they
    /// do now. A variant that the schematic does not know stays as it is.
    pub fn variants_on(&self, own: &BTreeMap<String, Variation>) -> BTreeMap<String, Variation> {
        let mut all = own.clone();
        for (name, new) in &self.variants {
            let mut new = new.clone();
            if !self.says_positions {
                let old = own.get(name).and_then(|old| old.in_pos);
                new.in_pos = new.in_pos.or(old);
            }
            all.insert(name.clone(), new);
        }
        all
    }

    /// What the pads with these numbers are connected to, in the order of the
    /// footprint. Several pads of a pin that is marked as not connected stay
    /// apart: KiCad gives the second one the same name with `_1` behind it.
    pub fn nets_of<'a>(&self, numbers: impl Iterator<Item = &'a str>) -> Vec<Option<PadNet>> {
        let mut taken = BTreeSet::new();
        let nets = numbers.map(|number| {
            let mut own = self.pads.get(number)?.clone();
            if own.kind.contains("no_connect") {
                let mut name = own.net.clone();
                let mut count = 0;
                while !taken.insert(name.clone()) {
                    count += 1;
                    name = format!("{}_{count}", own.net);
                }
                own.net = name;
            }
            Some(own)
        });
        nets.collect()
    }
}

/// Every footprint has these fields in KiCad, also when its text does not say so.
pub const STANDARD_FIELDS: [&str; 2] = ["Datasheet", "Description"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Marks {
    pub is_unfitted: bool,
    pub is_not_in_bom: bool,
    pub is_not_in_positions: bool,
}

/// A footprint on the board.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlacedPart {
    pub id: String,
    /// The symbol that it came from.
    pub path: Option<String>,
    pub reference: String,
    pub value: String,
    pub footprint: String,
    pub fields: Vec<(String, String)>,
    pub marks: Marks,
    /// What variants change about it, by their names.
    pub variants: BTreeMap<String, Variation>,
    /// It is not meant to have a symbol.
    pub is_board_only: bool,
    pub is_locked: bool,
    /// Every pad with its number. Several can have the same one.
    pub pads: Vec<(String, PadNet)>,
}

impl PlacedPart {
    /// The value of a field. None when KiCad says that the footprint lacks it.
    fn field(&self, name: &str) -> Option<&str> {
        let mut fields = self.fields.iter();
        let own = fields.find(|(own, _)| own == name);
        let own = own.map(|(_, value)| value.as_str());
        own.or(STANDARD_FIELDS.contains(&name).then_some(""))
    }

    /// The same part with another footprint. KiCad gives a part without a symbol
    /// the name of its footprint as the value, so that one changes too.
    fn with_footprint(&self, footprint: &str) -> WantedPart {
        let name = |id: &str| id.rsplit(':').next().unwrap_or_default().to_string();
        let value = if self.value == name(&self.footprint) {
            name(footprint)
        } else {
            self.value.clone()
        };
        let is_own = |(name, _): &&(String, String)| !STANDARD_FIELDS.contains(&name.as_str());
        let pads = self.pads.iter().filter(|(number, _)| !number.is_empty());
        WantedPart {
            paths: self.path.iter().cloned().collect(),
            reference: self.reference.clone(),
            value,
            footprint: footprint.to_string(),
            fields: self.fields.iter().filter(is_own).cloned().collect(),
            marks: self.marks,
            says_positions: true,
            variants: self.variants.clone(),
            pads: pads.cloned().collect(),
            placed_id: Some(self.id.clone()),
            ..WantedPart::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlacedBoard {
    pub parts: Vec<PlacedPart>,
    pub variants: Vec<Variant>,
    /// By the net.
    pub copper: BTreeMap<String, Copper>,
    pub title: TitleBlock,
}

impl PlacedBoard {
    /// Those that the board does not list, or with another description. A
    /// schematic without a description says nothing about it.
    pub fn new_variants(&self, wanted: &[Variant]) -> Vec<Variant> {
        let is_there = |new: &&Variant| {
            let mut own = self.variants.iter().filter(|own| own.name == new.name);
            own.any(|own| new.description.is_empty() || own.description == new.description)
        };
        let new = wanted.iter().filter(|new| !is_there(new));
        new.cloned().collect()
    }

    /// Its title block with what that of the main sheet fills in. None when it says
    /// that already.
    pub fn new_title(&self, wanted: &TitleBlock) -> Option<TitleBlock> {
        let new = self.title.filled_from(wanted);
        (new != self.title).then_some(new)
    }
}

/// The tracks, vias, and zones of a net.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Copper {
    /// The ids of those that nothing holds.
    pub free: Vec<String>,
    /// How many others there are: locked, in a group, or in a tuning pattern.
    pub held: usize,
}

impl Copper {
    pub fn count(&self) -> usize {
        self.free.len() + self.held
    }
}

/// What the person asked for besides what always happens.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wishes {
    /// Parts without a common id are the same when their references are.
    pub by_reference: bool,
    /// Take away what the schematic does not have.
    pub delete_extra: bool,
    /// Take away the copper of nets that no pad has any more.
    pub delete_copper: bool,
    /// These get the footprint of the library anew, by reference.
    pub refresh: BTreeSet<String>,
    /// Parts that get a footprint have their pads as the library has them,
    /// whatever somebody set on them.
    pub reset_pads: bool,
    /// The board gets the title block of the main sheet.
    pub title: bool,
    /// Another footprint for parts without a symbol, by reference or id.
    pub footprints: BTreeMap<String, String>,
}

/// What to do so that the board is as the schematic says. The numbers are
/// places in the lists of the two.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BoardUpdate {
    /// Which placed part each wanted one is, for those that both have.
    pub pairs: BTreeMap<usize, usize>,
    /// Wanted parts that the board does not have.
    pub add: Vec<usize>,
    pub parts: Vec<PartUpdate>,
    /// What the list of variants gets.
    pub variants: Vec<Variant>,
    pub title: Option<TitleBlock>,
    /// Placed parts that the schematic does not have.
    pub extra: Vec<Extra>,
    pub nets: Vec<NetMove>,
    /// Nets with copper that no pad has any more.
    pub left: Vec<LeftCopper>,
    /// What cannot be done, each with the part that it is about.
    pub problems: Vec<(String, Problem)>,
}

/// A part that both have, and what is different.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartUpdate {
    pub placed: usize,
    pub wanted: usize,
    /// It gets another footprint, or the same one anew.
    pub is_exchanged: bool,
    /// What somebody set on its pads goes then.
    pub resets_pads: bool,
    pub differences: Vec<Difference>,
}

/// What a part lost or kept when it got a footprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPart {
    pub reference: String,
    /// What was set on its pads.
    pub settings: Vec<Setting>,
    /// Texts that somebody had moved, and that are where the new footprint has
    /// them, by the names of their fields.
    pub reset_texts: Vec<String>,
    /// How many drawings it had on each layer that its library does not have. They
    /// are gone.
    pub lost_drawings: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub what: Aspect,
    /// None for a field that the part does not have.
    pub from: Option<String>,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aspect {
    Symbol,
    Reference,
    Value,
    Footprint,
    Field(String),
    Unfitted,
    NotInBom,
    NotInPositions,
    /// What the variant with this name changes about the part.
    Variant(String),
    /// The net of the pads with this number.
    Pad(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extra {
    pub placed: usize,
    pub is_deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftCopper {
    pub net: String,
    /// What is held stays.
    pub is_deleted: bool,
}

/// The copper of a net whose pads are on another one now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetMove {
    pub from: String,
    pub to: String,
    /// Other nets that pads of it went to. Its copper joins them now, and
    /// somebody has to cut it.
    pub others: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The symbol names no footprint.
    NoFootprint,
    /// The board has a part with this reference and another symbol.
    SameReference,
    /// Nothing on the board has this reference.
    NotThere,
    /// The board has several parts of this symbol.
    Twice,
    /// Nothing on the board has this reference or id.
    NotOnBoard,
    /// The schematic says which footprint it has.
    HasSymbol,
    /// Several parts have this reference. These are their ids.
    Several(Vec<String>),
}

impl BoardUpdate {
    /// Whether the board is as the schematic says already.
    pub fn is_empty(&self) -> bool {
        self.add.is_empty()
            && self.parts.is_empty()
            && self.variants.is_empty()
            && self.title.is_none()
            && self.nets.is_empty()
            && !self.extra.iter().any(|extra| extra.is_deleted)
            && !self.left.iter().any(|left| left.is_deleted)
    }
}

/// The parts without a symbol that get another footprint, as a schematic would
/// want them.
pub fn parts_without_symbol(
    wanted: &[WantedPart],
    board: &PlacedBoard,
    wishes: &Wishes,
) -> (Vec<WantedPart>, Vec<(String, Problem)>) {
    let pairs = pairs(wanted, &board.parts, wishes.by_reference);
    let with_symbol: BTreeSet<usize> = pairs.into_values().collect();
    let (mut parts, mut problems) = (Vec::new(), Vec::new());
    for (name, footprint) in &wishes.footprints {
        let named = board.parts.iter().enumerate();
        let named = named.filter(|(_, part)| part.reference == *name || part.id == *name);
        let named: Vec<(usize, &PlacedPart)> = named.collect();
        let problem = match named[..] {
            [] => Problem::NotOnBoard,
            [(index, _)] if with_symbol.contains(&index) => Problem::HasSymbol,
            [(_, part)] => {
                parts.push(part.with_footprint(footprint));
                continue;
            }
            _ => Problem::Several(named.iter().map(|(_, part)| part.id.clone()).collect()),
        };
        problems.push((name.clone(), problem));
    }
    (parts, problems)
}

/// What the board needs, in the order of the schematic. Behind the parts of the
/// schematic can be [`parts_without_symbol`].
pub fn compare(wanted: &[WantedPart], board: &PlacedBoard, wishes: &Wishes) -> BoardUpdate {
    let mut update = BoardUpdate::default();
    let pairs = pairs(wanted, &board.parts, wishes.by_reference);
    let mut moves: Moves = BTreeMap::new();
    for (index, part) in wanted.iter().enumerate() {
        let Some(&place) = pairs.get(&index) else {
            if part.footprint.is_empty() {
                let problem = (part.reference.clone(), Problem::NoFootprint);
                update.problems.push(problem);
            } else {
                update.add.push(index);
            }
            continue;
        };
        let placed = &board.parts[place];
        let pads = pad_moves(placed, part);
        // Copper follows the schematic only.
        let has_symbol = part.placed_id.is_none();
        for own in pads.iter().filter(|own| own.has_pin && has_symbol) {
            let targets = moves.entry(own.from).or_default();
            *targets.entry(own.to.clone()).or_default() += 1;
        }
        let differences = differences(placed, part, &pads);
        let is_exchanged = !has_symbol
            || wishes.refresh.contains(&part.reference)
            || differences.iter().any(|one| one.what == Aspect::Footprint);
        if is_exchanged || !differences.is_empty() {
            update.parts.push(PartUpdate {
                placed: place,
                wanted: index,
                is_exchanged,
                resets_pads: wishes.reset_pads,
                differences,
            });
        }
    }
    let kept: BTreeSet<usize> = pairs.values().copied().collect();
    let drawn = wanted.iter().filter(|part| part.placed_id.is_none());
    let symbols = drawn.flat_map(|part| part.paths.iter().map(move |path| (path.as_str(), part)));
    let symbols: BTreeMap<&str, &WantedPart> = symbols.collect();
    for (index, part) in board.parts.iter().enumerate() {
        if kept.contains(&index) || part.is_board_only {
            continue;
        }
        // Which of two parts of a symbol is too many only a person knows.
        let path = part.path.as_deref();
        let twin = path.and_then(|path| symbols.get(path));
        if let Some(twin) = twin {
            let problem = (twin.reference.clone(), Problem::Twice);
            if !update.problems.contains(&problem) {
                update.problems.push(problem);
            }
        }
        let is_deleted = wishes.delete_extra && !part.is_locked && twin.is_none();
        let same = |new: &usize| wanted[*new].reference == part.reference;
        if !is_deleted && update.add.iter().any(same) {
            let problem = (part.reference.clone(), Problem::SameReference);
            update.problems.push(problem);
        }
        update.extra.push(Extra {
            placed: index,
            is_deleted,
        });
    }
    for reference in &wishes.refresh {
        let is_there = |part: &PartUpdate| wanted[part.wanted].reference == *reference;
        if !update.parts.iter().any(is_there) {
            let problem = (reference.clone(), Problem::NotThere);
            update.problems.push(problem);
        }
    }
    // Parts that stay without a symbol have nets too.
    let gone = update.extra.iter().filter(|extra| extra.is_deleted);
    let gone: BTreeSet<usize> = gone.map(|extra| extra.placed).collect();
    let parts = board.parts.iter().enumerate();
    let parts = parts.filter(|(index, _)| !kept.contains(index) && !gone.contains(index));
    let nets = parts.flat_map(|(_, part)| part.pads.iter().map(|(_, pad)| pad.net.as_str()));
    let nets: BTreeSet<&str> = nets.collect();
    let (moved, left) = net_moves(wanted, board, &moves);
    update.nets = moved;
    let left = left.into_iter().filter(|net| !nets.contains(net));
    let left = left.map(|net| LeftCopper {
        net: net.to_string(),
        is_deleted: wishes.delete_copper && !board.copper[net].free.is_empty(),
    });
    update.left = left.collect();
    update.pairs = pairs;
    update
}

/// The placed part for each wanted one. A part belongs to one symbol only.
fn pairs(
    wanted: &[WantedPart],
    placed: &[PlacedPart],
    by_reference: bool,
) -> BTreeMap<usize, usize> {
    let mut by_path: BTreeMap<&str, usize> = BTreeMap::new();
    for (index, part) in placed.iter().enumerate() {
        if let Some(path) = &part.path {
            by_path.entry(path).or_insert(index);
        }
    }
    let mut pairs = BTreeMap::new();
    for (index, part) in wanted.iter().enumerate() {
        if let Some(id) = &part.placed_id {
            let place = placed.iter().position(|own| own.id == *id);
            pairs.extend(place.map(|place| (index, place)));
            continue;
        }
        let mut paths = part.paths.iter();
        if let Some(place) = paths.find_map(|path| by_path.remove(path.as_str())) {
            pairs.insert(index, place);
        }
    }
    if by_reference {
        let taken: BTreeSet<usize> = pairs.values().copied().collect();
        let mut free: BTreeMap<&str, usize> = BTreeMap::new();
        for (index, part) in placed.iter().enumerate() {
            if !taken.contains(&index) && !part.is_board_only {
                free.entry(&part.reference).or_insert(index);
            }
        }
        for (index, part) in wanted.iter().enumerate() {
            if let std::collections::btree_map::Entry::Vacant(pair) = pairs.entry(index) {
                if let Some(place) = free.remove(part.reference.as_str()) {
                    pair.insert(place);
                }
            }
        }
    }
    pairs
}

/// How many pads went from each net to each other one.
type Moves<'a> = BTreeMap<&'a str, BTreeMap<String, usize>>;

/// The net that a pad has, and the one that it should have.
struct PadMove<'a> {
    number: &'a str,
    from: &'a str,
    to: String,
    /// Whether the symbol has a pin for it.
    has_pin: bool,
}

fn pad_moves<'a>(placed: &'a PlacedPart, wanted: &WantedPart) -> Vec<PadMove<'a>> {
    // A pad without a number has no pin to follow.
    let pads = placed.pads.iter().filter(|(number, _)| !number.is_empty());
    let new = wanted.nets_of(pads.clone().map(|(number, _)| number.as_str()));
    let moves = pads.zip(new).map(|((number, old), new)| PadMove {
        number,
        from: &old.net,
        has_pin: new.is_some(),
        to: new.map_or_else(String::new, |new| new.net),
    });
    let mut moves: Vec<PadMove> = moves.collect();
    let mut nets: BTreeMap<&str, [Vec<String>; 2]> = BTreeMap::new();
    for own in &moves {
        let [from, to] = nets.entry(own.number).or_default();
        from.push(own.from.to_string());
        to.push(own.to.clone());
    }
    // It does not matter which of the pads of a number has which net.
    nets.values_mut().flatten().for_each(|nets| nets.sort());
    for own in &mut moves {
        let [from, to] = &nets[own.number];
        if from == to {
            own.to = own.from.to_string();
        }
    }
    moves
}

fn differences(placed: &PlacedPart, wanted: &WantedPart, pads: &[PadMove]) -> Vec<Difference> {
    let mut found = Vec::new();
    let mut check = |what: Aspect, from: Option<&str>, to: &str| {
        if from != Some(to) {
            found.push(Difference {
                what,
                from: from.map(str::to_string),
                to: to.to_string(),
            });
        }
    };
    let path = placed.path.as_deref().unwrap_or_default();
    if !wanted.paths.iter().any(|own| own == path) {
        let new = wanted.paths.first().map_or("", String::as_str);
        check(Aspect::Symbol, Some(path), new);
    }
    let (reference, value) = (&placed.reference, &placed.value);
    check(Aspect::Reference, Some(reference), &wanted.reference);
    check(Aspect::Value, Some(value), &wanted.value);
    if !wanted.footprint.is_empty() {
        let own = Some(placed.footprint.as_str());
        check(Aspect::Footprint, own, &wanted.footprint);
    }
    for (name, value) in &wanted.fields {
        check(Aspect::Field(name.clone()), placed.field(name), value);
    }
    let word = |is: bool| if is { "yes" } else { "no" };
    let new = wanted.marks_on(placed.marks);
    let marks = [
        (Aspect::Unfitted, placed.marks.is_unfitted, new.is_unfitted),
        (
            Aspect::NotInBom,
            placed.marks.is_not_in_bom,
            new.is_not_in_bom,
        ),
        (
            Aspect::NotInPositions,
            placed.marks.is_not_in_positions,
            new.is_not_in_positions,
        ),
    ];
    for (what, from, to) in marks {
        check(what, Some(word(from)), word(to));
    }
    let usual = Variation::default();
    for (name, new) in wanted.variants_on(&placed.variants) {
        let own = placed.variants.get(&name).unwrap_or(&usual).in_words();
        check(Aspect::Variant(name), Some(&own), &new.in_words());
    }
    let mut seen = BTreeSet::new();
    for own in pads {
        if seen.insert((own.number, own.from, &own.to)) {
            let what = Aspect::Pad(own.number.to_string());
            check(what, Some(own.from), &own.to);
        }
    }
    found
}

/// Copper goes along when all pads of its net do. When the name is gone and the
/// pads went to several nets, it goes with most of them. When no pad says where,
/// it is left.
fn net_moves<'a>(
    wanted: &[WantedPart],
    board: &'a PlacedBoard,
    moves: &Moves,
) -> (Vec<NetMove>, Vec<&'a str>) {
    let pads = wanted.iter().flat_map(|part| part.pads.values());
    let known: BTreeSet<&str> = pads.map(|pad| pad.net.as_str()).collect();
    let (mut nets, mut left) = (Vec::new(), Vec::new());
    for net in board.copper.keys().filter(|net| !net.is_empty()) {
        let is_known = known.contains(net.as_str());
        let targets = moves.get(net.as_str());
        let targets = targets.filter(|targets| !targets.is_empty());
        let Some(targets) = targets else {
            if !is_known {
                left.push(net.as_str());
            }
            continue;
        };
        if targets.contains_key(net.as_str()) || (is_known && targets.len() > 1) {
            continue;
        }
        let mut sorted: Vec<(&str, usize)> = targets
            .iter()
            .map(|(to, pads)| (to.as_str(), *pads))
            .collect();
        sorted.sort_by_key(|(_, pads)| std::cmp::Reverse(*pads));
        let mut names = sorted.into_iter().map(|(to, _)| to.to_string());
        nets.extend(names.next().map(|to| NetMove {
            from: net.clone(),
            to,
            others: names.collect(),
        }));
    }
    (nets, left)
}

/// Between two new parts, in millimetres.
const GAP: f64 = 1.0;
/// Between the board and the new parts below it.
const BELOW: f64 = 5.0;
/// Rows are at least as wide as this.
const ROW: f64 = 60.0;
/// New parts stand on this grid.
const STEP: f64 = 0.5;

/// Where new parts wait for their place: in rows below everything that is there,
/// with a new row for each sheet. Each part has its sheet, and the space that it
/// takes around its own origin.
pub fn rows(board: Option<Window>, parts: &[(&str, Window)]) -> Vec<Point> {
    let up = |value: f64| (value / STEP).ceil() * STEP;
    let board = board.unwrap_or(Window {
        x_min: 50.0,
        x_max: 50.0,
        y_min: 50.0,
        y_max: 50.0,
    });
    let width = (board.x_max - board.x_min).max(ROW);
    let mut places = Vec::new();
    let mut top = board.y_max + BELOW;
    let mut rest = parts;
    while let Some((sheet, _)) = rest.first() {
        let (mut x, mut row) = (board.x_min, Vec::new());
        for (_, space) in rest.iter().take_while(|(own, _)| own == sheet) {
            let at = up(x - space.x_min);
            if !row.is_empty() && at + space.x_max > board.x_min + width {
                break;
            }
            x = at + space.x_max + GAP;
            row.push(at);
        }
        let spaces = &rest[..row.len()];
        let above = spaces.iter().map(|(_, space)| -space.y_min);
        let y = up(top + above.fold(0.0, f64::max));
        let below = spaces.iter().map(|(_, space)| space.y_max);
        top = y + below.fold(0.0, f64::max) + GAP;
        places.extend(row.into_iter().map(|x| Point::new(x, y)));
        rest = &rest[spaces.len()..];
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variant_follows_the_schematic_that_knows_it() {
        let unfitted = |name: &str| Variation {
            dnp: Some(true),
            in_pos: Some(false),
            ..Variation::new(name)
        };
        let of = |names: &[&str]| {
            let own = names.iter().map(|name| (name.to_string(), unfitted(name)));
            own.collect::<BTreeMap<String, Variation>>()
        };
        let mut wanted = WantedPart {
            says_positions: true,
            ..WantedPart::default()
        };
        wanted
            .variants
            .insert("Lite".into(), Variation::new("Lite"));
        let own = wanted.variants_on(&of(&["Lite", "Mine"]));
        assert_eq!(own["Lite"].in_words(), "as usual");
        assert_eq!(own["Mine"], unfitted("Mine"));
        wanted.says_positions = false;
        let own = wanted.variants_on(&of(&["Lite"]));
        assert_eq!(own["Lite"].in_words(), "in position files: no");
    }

    #[test]
    fn the_list_of_a_board_gets_what_it_lacks() {
        let variant = |name: &str, description: &str| Variant {
            name: name.into(),
            description: description.into(),
        };
        let board = PlacedBoard {
            variants: vec![variant("Full", "all"), variant("Lite", "cheap")],
            ..PlacedBoard::default()
        };
        let wanted = [
            variant("Full", ""),
            variant("Lite", "small"),
            variant("New", ""),
        ];
        assert_eq!(board.new_variants(&wanted), wanted[1..]);
    }

    fn pads(nets: &[(&str, &str)]) -> Vec<(String, PadNet)> {
        let pad = |(number, net): &(&str, &str)| {
            let net = PadNet {
                net: net.to_string(),
                ..PadNet::default()
            };
            (number.to_string(), net)
        };
        nets.iter().map(pad).collect()
    }

    /// `R1` has the symbol `/r1`.
    fn wanted(reference: &str, nets: &[(&str, &str)]) -> WantedPart {
        WantedPart {
            paths: vec![format!("/{}", reference.to_lowercase())],
            reference: reference.into(),
            value: "10k".into(),
            footprint: "R:0603".into(),
            fields: vec![("LCSC".into(), "C1".into())],
            pads: pads(nets).into_iter().collect(),
            ..WantedPart::default()
        }
    }

    fn placed(reference: &str, nets: &[(&str, &str)]) -> PlacedPart {
        PlacedPart {
            id: format!("id-{reference}"),
            path: Some(format!("/{}", reference.to_lowercase())),
            reference: reference.into(),
            value: "10k".into(),
            footprint: "R:0603".into(),
            fields: vec![("LCSC".into(), "C1".into()), ("Own".into(), "x".into())],
            pads: pads(nets),
            ..PlacedPart::default()
        }
    }

    fn board(parts: Vec<PlacedPart>, copper: &[&str]) -> PlacedBoard {
        PlacedBoard {
            parts,
            copper: copper.iter().map(|net| copper_of(net, 0)).collect(),
            ..PlacedBoard::default()
        }
    }

    /// One free track, and others that are held.
    fn copper_of(net: &str, held: usize) -> (String, Copper) {
        let free = vec![format!("track-{net}")];
        (net.to_string(), Copper { free, held })
    }

    fn plain(wanted: &[WantedPart], board: &PlacedBoard) -> BoardUpdate {
        compare(wanted, board, &Wishes::default())
    }

    #[test]
    fn a_board_that_follows_needs_nothing() {
        let nets = [("1", "A"), ("2", "GND")];
        let board = board(vec![placed("R1", &nets)], &["A", "GND"]);
        let update = plain(&[wanted("R1", &nets)], &board);
        assert!(update.is_empty(), "{update:?}");
        assert_eq!((update.extra.len(), update.left.len()), (0, 0));
    }

    #[test]
    fn what_changed_is_named() {
        let mut part = wanted("R2", &[("1", "B")]);
        part.paths = vec!["/other".into(), "/r1".into()];
        part.value = "12k".into();
        part.fields[0].1 = "C2".into();
        part.marks.is_unfitted = true;
        let old = placed("R1", &[("1", "A"), ("1", "A"), ("2", "GND"), ("", "GND")]);
        let update = plain(&[part], &board(vec![old], &[]));
        let differences: Vec<(Aspect, String, String)> = update.parts[0]
            .differences
            .iter()
            .map(|one| (one.what.clone(), one.from.clone().unwrap(), one.to.clone()))
            .collect();
        let expected = [
            (Aspect::Reference, "R1", "R2"),
            (Aspect::Value, "10k", "12k"),
            (Aspect::Field("LCSC".into()), "C1", "C2"),
            (Aspect::Unfitted, "no", "yes"),
            (Aspect::Pad("1".into()), "A", "B"),
            (Aspect::Pad("2".into()), "GND", ""),
        ];
        let expected = expected.map(|(what, from, to)| (what, from.to_string(), to.to_string()));
        assert_eq!(differences, expected);
        assert!(!update.parts[0].is_exchanged);
    }

    #[test]
    fn pads_of_a_pin_without_a_connection_stay_apart() {
        let mut part = wanted("J1", &[("MP", "unconnected-(J1-MP)"), ("1", "GND")]);
        let nets = |part: &WantedPart| -> Vec<String> {
            let nets = part.nets_of(["MP", "1", "MP", "1", "MP", "9"].into_iter());
            let name = |net: Option<PadNet>| net.map_or("-".into(), |net| net.net);
            nets.into_iter().map(name).collect()
        };
        let alone = "unconnected-(J1-MP)";
        // Without the cross on the sheet KiCad joins them.
        assert_eq!(nets(&part), [alone, "GND", alone, "GND", alone, "-"]);
        part.pads.get_mut("MP").unwrap().kind = "passive+no_connect".into();
        let (second, third) = (format!("{alone}_1"), format!("{alone}_2"));
        assert_eq!(nets(&part), [alone, "GND", &second, "GND", &third, "-"]);

        // Which pad has which of the names does not matter.
        let own = placed("J1", &[("MP", &second), ("1", "GND"), ("MP", alone)]);
        let same = plain(std::slice::from_ref(&part), &board(vec![own], &[]));
        assert!(same.is_empty(), "{same:?}");
        let own = placed("J1", &[("MP", alone), ("1", "GND"), ("MP", alone)]);
        let update = plain(&[part], &board(vec![own], &[]));
        let change = &update.parts[0].differences;
        assert_eq!((change.len(), &change[0].to), (1, &second), "{change:?}");
    }

    #[test]
    fn a_mark_that_the_sheet_cannot_say_stays() {
        let mut part = wanted("R1", &[]);
        let mut own = placed("R1", &[]);
        own.marks.is_not_in_positions = true;
        let board = board(vec![own], &[]);
        assert!(plain(std::slice::from_ref(&part), &board).is_empty());
        part.says_positions = true;
        let update = plain(&[part], &board);
        let change = &update.parts[0].differences[0];
        assert_eq!((&change.what, &*change.to), (&Aspect::NotInPositions, "no"));
    }

    #[test]
    fn new_and_extra_parts_are_told_apart() {
        let mut logo = placed("LOGO", &[]);
        logo.is_board_only = true;
        let mut locked = placed("J9", &[]);
        locked.is_locked = true;
        let board = board(
            vec![placed("R1", &[]), logo, locked, placed("R3", &[])],
            &[],
        );
        let mut unnamed = wanted("U1", &[]);
        unnamed.footprint.clear();
        let parts = [wanted("R1", &[]), wanted("R2", &[]), unnamed];
        let update = plain(&parts, &board);
        assert_eq!(update.add, [1]);
        let extra: Vec<(usize, bool)> = update
            .extra
            .iter()
            .map(|one| (one.placed, one.is_deleted))
            .collect();
        assert_eq!(extra, [(2, false), (3, false)]);
        assert_eq!(update.problems, [("U1".to_string(), Problem::NoFootprint)]);
        let wishes = Wishes {
            delete_extra: true,
            ..Wishes::default()
        };
        let deleted = compare(&parts, &board, &wishes).extra;
        assert_eq!(
            deleted[0],
            Extra {
                placed: 2,
                is_deleted: false
            },
            "it is locked"
        );
        assert!(deleted[1].is_deleted);
    }

    #[test]
    fn a_copy_of_a_part_is_named_and_stays() {
        let board = board(vec![placed("R1", &[]), placed("R1", &[])], &[]);
        let wishes = Wishes {
            delete_extra: true,
            ..Wishes::default()
        };
        let update = compare(&[wanted("R1", &[])], &board, &wishes);
        assert_eq!(update.problems, [("R1".to_string(), Problem::Twice)]);
        assert_eq!(
            update.extra,
            [Extra {
                placed: 1,
                is_deleted: false
            }]
        );
        assert!(update.is_empty());
    }

    #[test]
    fn a_part_drawn_again_is_the_same_only_by_its_reference() {
        let mut again = wanted("R1", &[("1", "A")]);
        again.paths = vec!["/new".into()];
        let board = board(vec![placed("R1", &[("1", "A")])], &[]);
        let parts = [again];
        let update = plain(&parts, &board);
        assert_eq!(update.add, [0]);
        assert_eq!(
            update.problems,
            [("R1".to_string(), Problem::SameReference)]
        );
        let wishes = Wishes {
            by_reference: true,
            ..Wishes::default()
        };
        let update = compare(&parts, &board, &wishes);
        assert!(update.add.is_empty() && update.extra.is_empty());
        let difference = &update.parts[0].differences[0];
        assert_eq!(
            (&difference.what, difference.to.as_str()),
            (&Aspect::Symbol, "/new")
        );
    }

    #[test]
    fn a_footprint_is_exchanged_or_made_anew() {
        let mut other = wanted("R1", &[]);
        other.footprint = "R:0402".into();
        let board = board(vec![placed("R1", &[]), placed("R2", &[])], &[]);
        let wishes = Wishes {
            refresh: ["R2", "R7"].map(String::from).into(),
            ..Wishes::default()
        };
        let update = compare(&[other, wanted("R2", &[])], &board, &wishes);
        assert!(update.parts.iter().all(|part| part.is_exchanged));
        assert_eq!(update.parts.len(), 2);
        assert!(update.parts[1].differences.is_empty());
        assert_eq!(update.problems, [("R7".to_string(), Problem::NotThere)]);
    }

    #[test]
    fn copper_goes_with_the_pads_of_its_net() {
        let old = [
            placed("R1", &[("1", "OLD"), ("2", "KEPT")]),
            placed("R2", &[("1", "OLD"), ("2", "KEPT")]),
            placed("R3", &[("1", "SPLIT"), ("2", "SPLIT"), ("3", "SPLIT")]),
        ];
        let new = [
            wanted("R1", &[("1", "NEW"), ("2", "KEPT")]),
            wanted("R2", &[("1", "NEW"), ("2", "X")]),
            wanted("R3", &[("1", "Y"), ("2", "Z"), ("3", "Z")]),
        ];
        let board = board(old.to_vec(), &["GONE", "KEPT", "OLD", "SPLIT"]);
        let update = plain(&new, &board);
        let moved = |from: &str, to: &str, others: &[&str]| NetMove {
            from: from.into(),
            to: to.into(),
            others: others.iter().map(|net| net.to_string()).collect(),
        };
        assert_eq!(
            update.nets,
            [moved("OLD", "NEW", &[]), moved("SPLIT", "Z", &["Y"])]
        );
        let left: Vec<&str> = update.left.iter().map(|left| &*left.net).collect();
        assert_eq!(left, ["GONE"]);
    }

    #[test]
    fn copper_without_a_pad_goes_only_when_it_is_asked_for() {
        let mut board = board(
            vec![placed("R1", &[("1", "A")]), placed("R9", &[("1", "OWN")])],
            &["A", "GONE", "OWN"],
        );
        let mut locked = copper_of("LOCKED", 2).1;
        locked.free.clear();
        board.copper.insert("LOCKED".into(), locked);
        let parts = [wanted("R1", &[("1", "A")])];
        let left = |wishes: Wishes| -> Vec<(String, bool)> {
            let update = compare(&parts, &board, &wishes);
            let is_empty = !update.left.iter().any(|left| left.is_deleted);
            assert_eq!(update.is_empty(), is_empty && !wishes.delete_extra);
            let left = update.left.into_iter();
            left.map(|left| (left.net, left.is_deleted)).collect()
        };
        let own = |net: &str, is_deleted| (net.to_string(), is_deleted);
        // R9 has no symbol any more and is still on its net.
        assert_eq!(
            left(Wishes::default()),
            [own("GONE", false), own("LOCKED", false)]
        );
        let wishes = Wishes {
            delete_copper: true,
            ..Wishes::default()
        };
        assert_eq!(
            left(wishes.clone()),
            [own("GONE", true), own("LOCKED", false)]
        );
        let wishes = Wishes {
            delete_extra: true,
            ..wishes
        };
        assert_eq!(left(wishes)[2], own("OWN", true));
    }

    #[test]
    fn an_empty_field_of_the_symbol_counts_too() {
        let mut part = wanted("R1", &[]);
        let fields = [("Description", ""), ("Datasheet", ""), ("Note", "")];
        part.fields = fields
            .map(|(name, value)| (name.into(), value.into()))
            .into();
        let mut own = placed("R1", &[]);
        own.fields = vec![("Description".into(), "of the library".into())];
        let update = plain(&[part], &board(vec![own], &[]));
        let expected = [("Description", Some("of the library")), ("Note", None)];
        let expected = expected.map(|(name, from)| Difference {
            what: Aspect::Field(name.into()),
            from: from.map(String::from),
            to: String::new(),
        });
        assert_eq!(update.parts[0].differences, expected);
    }

    #[test]
    fn new_parts_wait_in_rows_below_the_board() {
        let window = |x: f64, y: f64| Window {
            x_min: -x,
            x_max: x,
            y_min: -y,
            y_max: y,
        };
        let board = Window {
            x_min: 10.0,
            x_max: 80.0,
            y_min: 10.0,
            y_max: 40.0,
        };
        let parts = [
            ("/", window(20.0, 1.0)),
            ("/", window(1.0, 3.2)),
            ("/", window(20.0, 1.0)),
            ("/a/", window(1.0, 1.0)),
        ];
        let places = rows(Some(board), &parts);
        // The first two share a line, the third has no room beside them.
        let expected = [(30.0, 48.5), (52.0, 48.5), (30.0, 54.0), (11.0, 57.0)];
        let expected = expected.map(|(x, y)| Point::new(x, y));
        assert_eq!(places, expected);
        assert_eq!(rows(None, &parts[3..]), [Point::new(51.0, 56.0)]);
        assert!(rows(None, &[]).is_empty());
    }

    /// H1 is a hole that somebody placed on the board.
    fn hole(reference: &str, nets: &[(&str, &str)]) -> PlacedPart {
        PlacedPart {
            path: None,
            value: "0603".into(),
            is_board_only: true,
            ..placed(reference, nets)
        }
    }

    fn with_footprints(wanted: &[WantedPart], board: &PlacedBoard, names: &[&str]) -> BoardUpdate {
        let footprints = names.iter().map(|name| (name.to_string(), "H:Pad".into()));
        let wishes = Wishes {
            footprints: footprints.collect(),
            ..Wishes::default()
        };
        let (own, problems) = parts_without_symbol(wanted, board, &wishes);
        let mut update = compare(&[wanted, &own].concat(), board, &wishes);
        update.problems.extend(problems);
        update
    }

    #[test]
    fn a_part_without_a_symbol_gets_another_footprint_and_stays_what_it_is() {
        let mut own = hole("H1", &[("1", "GND"), ("", "")]);
        own.marks.is_not_in_positions = true;
        own.fields
            .push(("Description".into(), "of the old one".into()));
        let board = board(vec![placed("R1", &[]), own], &["GND"]);
        let update = with_footprints(&[wanted("R1", &[])], &board, &["H1"]);
        let [part] = &update.parts[..] else {
            panic!("{update:?}");
        };
        assert_eq!((part.placed, part.is_exchanged), (1, true));
        let changes = part.differences.iter();
        let changes: Vec<_> = changes.map(|one| (&one.what, &*one.to)).collect();
        // Its value was the name of the footprint.
        let expected = [(&Aspect::Value, "Pad"), (&Aspect::Footprint, "H:Pad")];
        assert_eq!(changes, expected);
        assert!(update.problems.is_empty() && update.left.is_empty());

        let mut named = board.clone();
        named.parts[1].value = "the hole of the switch".into();
        let update = with_footprints(&[wanted("R1", &[])], &named, &["id-H1"]);
        assert_eq!(update.parts[0].differences.len(), 1, "{update:?}");
    }

    #[test]
    fn copper_goes_with_the_parts_of_the_schematic_and_not_with_a_hole() {
        let own = hole("H1", &[("1", "OLD")]);
        let board = board(vec![placed("R1", &[("1", "OLD")]), own], &["OLD"]);
        let update = with_footprints(&[wanted("R1", &[("1", "NEW")])], &board, &["H1"]);
        assert_eq!(update.nets.len(), 1, "{update:?}");
        assert_eq!(update.nets[0].to, "NEW");
    }

    #[test]
    fn only_one_part_without_a_symbol_can_be_meant() {
        let mut other = hole("H1", &[]);
        other.id = "second".into();
        let board = board(vec![placed("R1", &[]), hole("H1", &[]), other], &[]);
        let update = with_footprints(&[wanted("R1", &[])], &board, &["H1", "H9", "R1"]);
        let ids = ["id-H1", "second"].map(String::from).into();
        let expected = [
            ("H1", Problem::Several(ids)),
            ("H9", Problem::NotOnBoard),
            ("R1", Problem::HasSymbol),
        ];
        assert_eq!(
            update.problems,
            expected.map(|(name, problem)| (name.to_string(), problem))
        );
        assert!(update.is_empty());
        let update = with_footprints(&[wanted("R1", &[])], &board, &["second"]);
        assert_eq!(update.parts[0].placed, 2);
    }
}
