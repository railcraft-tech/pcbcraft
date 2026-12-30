//! What makes a page hard to read. The same rules find the free places while a
//! page is drawn.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::drawn::{drawn, Drawn, Look, Owner};
use super::nets::{clusters, Item};
use super::place::{units, Area, Spot, GRID};
use super::Sheet;

/// Free room around a text or a mark.
pub(super) const TEXT_GAP: i64 = 5_000;
/// Between the number of a pin and a symbol that is connected to the pin.
const NUMBER_GAP: i64 = 2_500;
/// Between a line and a part that it does not belong to.
pub(super) const LINE_GAP: i64 = 7_500;
/// Between lines that run side by side, and between two parts.
pub(super) const WIDE_GAP: i64 = 2 * GRID;

/// Something that makes a page hard to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flaw {
    pub kind: FlawKind,
    pub owner: Owner,
    pub other: Option<Owner>,
    pub at: Spot,
    /// How much room there is between them, and how much there should be.
    pub gap: i64,
    pub needed: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlawKind {
    /// Drawn over each other.
    Overlap,
    /// Lines that cross or touch and are not connected there.
    Cross,
    /// Four lines meet in one point, which can be read as two that cross.
    Crossroads,
    /// Too little room between them.
    Near,
    /// Over the border or the title block of the paper.
    Outside,
}

/// Everything that is wrong on the page with a path.
pub fn flaws(sheet: &Sheet, path: &str) -> Vec<Flaw> {
    let things = drawn(sheet, path);
    let ties = Ties::of(sheet, path);
    let areas = things
        .iter()
        .filter_map(|thing| Some((thing.area()?, thing)));
    let mut areas: Vec<(Area, &Drawn)> = areas.collect();
    areas.sort_by_key(|(area, _)| area.min.x);
    let mut found = Vec::new();
    for (index, (area, thing)) in areas.iter().enumerate() {
        let near = area.grown(WIDE_GAP);
        let others = areas[index + 1..].iter();
        let others = others.take_while(|(other, _)| other.min.x < near.max.x);
        for (_, other) in others.filter(|(other, _)| near.overlaps(*other)) {
            found.extend(clash(thing, other, ties.between(thing, other)));
        }
    }
    found.extend(crossroads(&things));
    found.extend(outside(sheet, &things));
    found.sort_by_key(|flaw| (flaw.kind, flaw.owner, flaw.other));
    found
}

/// The flaws that a change to a sheet is the reason for, and how many others it
/// has. They are about something that was added or changed. What was moved
/// together is to each other as before, and so are two things that stayed
/// where they were and had the same flaw, whatever else changed about them.
pub fn new_flaws(before: &Sheet, after: &Sheet, path: &str) -> (Vec<Flaw>, usize) {
    let moves = after.moves_since(before);
    let move_of = |owner: Owner| moves.get(after.id_of(owner));
    let is_as_before = |flaw: &Flaw| match (move_of(flaw.owner), flaw.other) {
        (Some(by), Some(other)) => move_of(other) == Some(by),
        (Some(by), None) => *by == Spot::default(),
        (None, _) => false,
    };
    let known: OnceCell<HashSet<Known>> = OnceCell::new();
    let is_known = |flaw: &Flaw| {
        let known = known.get_or_init(|| {
            let flaws = flaws(before, path).into_iter();
            flaws.map(|flaw| before.known(&flaw)).collect()
        });
        known.contains(&after.known(flaw))
    };
    let is_old = |flaw: &Flaw| is_as_before(flaw) || is_known(flaw);
    let flaws = flaws(after, path).into_iter();
    let (old, new): (Vec<Flaw>, Vec<Flaw>) = flaws.partition(is_old);
    (new, old.len())
}

/// A flaw as it can be found again on the sheet of another time: what it is,
/// and between which things at which places.
type Known<'a> = (FlawKind, [Option<(&'a str, &'a str, Spot)>; 2]);

impl Sheet {
    fn known(&self, flaw: &Flaw) -> Known<'_> {
        let thing = |owner: Owner| {
            let field = match owner {
                Owner::Field(index, field) => self.symbols[index].fields[field].name.as_str(),
                _ => "",
            };
            (self.id_of(owner), field, self.spot_of(owner))
        };
        let mut things = [Some(thing(flaw.owner)), flaw.other.map(thing)];
        things.sort_unstable();
        (flaw.kind, things)
    }
}

/// How two things belong together. What is connected may touch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Tie {
    None,
    /// A symbol and its own field.
    Own,
    /// They are connected where they meet.
    Joined,
}

/// What is wrong between two things, and how much room there is and should be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Between {
    pub kind: FlawKind,
    pub gap: i64,
    pub needed: i64,
}

/// The worst that is wrong between two things.
pub(super) fn clash(one: &Drawn, other: &Drawn, tie: Tie) -> Option<Flaw> {
    // The slanted pieces at a bus lie close to each other and to their wires.
    let are_wires = matches!((one.owner, other.owner), (Owner::Wire(_), Owner::Wire(_)));
    if are_wires && (is_entry(one) || is_entry(other)) {
        return None;
    }
    let are_labels = matches!((one.owner, other.owner), (Owner::Label(_), Owner::Label(_)));
    let are_symbols = matches!(
        (one.owner, other.owner),
        (Owner::Symbol(_), Owner::Symbol(_))
    );
    let mut worst: Option<Flaw> = None;
    for (look, area) in &one.parts {
        for (other_look, other_area) in &other.parts {
            let is_outline = *look == Look::Sign || *other_look == Look::Sign;
            // The outlines of labels one below the other touch.
            let tie = if tie == Tie::None && are_labels && is_outline {
                Tie::Own
            } else {
                tie
            };
            let found = between(look, *area, other_look, *other_area, tie).or_else(|| {
                // The arrow of a supply symbol can end at the number of the pin.
                let has_text = [look, other_look].map(|look| matches!(look, Look::Text(_)));
                let gap = area.gap(*other_area);
                let is_near = are_symbols && tie == Tie::Joined && has_text.contains(&true);
                (is_near && gap < NUMBER_GAP).then_some(Between {
                    kind: FlawKind::Near,
                    gap,
                    needed: NUMBER_GAP,
                })
            });
            let Some(found) = found else {
                continue;
            };
            if worst.is_none_or(|worst| (found.kind, found.gap) < (worst.kind, worst.gap)) {
                worst = Some(Flaw {
                    kind: found.kind,
                    owner: one.owner,
                    other: Some(other.owner),
                    at: area.shared(*other_area).centre(),
                    gap: found.gap,
                    needed: found.needed,
                });
            }
        }
    }
    worst
}

/// What is wrong between two parts of a drawing.
pub(super) fn between(
    look: &Look,
    area: Area,
    other_look: &Look,
    other: Area,
    tie: Tie,
) -> Option<Between> {
    let (kind, needed) = match (look, other_look) {
        (Look::Line, Look::Line) => between_lines(area, other, tie)?,
        // Marks sit on what they mark, and a label is written along its wire.
        (Look::Mark, _) | (_, Look::Mark) if tie == Tie::Joined => return None,
        (Look::Line, Look::Text(_)) | (Look::Text(_), Look::Line) if tie == Tie::Joined => {
            return None;
        }
        (Look::Frame, Look::Frame) => over_other_frame(area, other)?,
        (Look::Frame | Look::Outline, Look::Frame | Look::Outline | Look::Line)
        | (Look::Line, Look::Frame | Look::Outline) => return None,
        (Look::Frame | Look::Outline, _) => over_frame(area, other)?,
        (_, Look::Frame | Look::Outline) => over_frame(other, area)?,
        _ if area.overlaps(other) => (FlawKind::Overlap, 0),
        _ => {
            let needed = if tie == Tie::None {
                needed(look, other_look)
            } else {
                0
            };
            (area.gap(other) < needed).then_some((FlawKind::Near, needed))?
        }
    };
    Some(Between {
        kind,
        gap: area.gap(other),
        needed,
    })
}

fn needed(look: &Look, other: &Look) -> i64 {
    match (look, other) {
        (Look::Text(_) | Look::Mark, _) | (_, Look::Text(_) | Look::Mark) => TEXT_GAP,
        (Look::Body, Look::Body) => WIDE_GAP,
        (Look::Sign, Look::Sign) => 0,
        (Look::Sign, _) | (_, Look::Sign) => TEXT_GAP,
        _ => LINE_GAP,
    }
}

/// Lines may meet where they are connected. Otherwise they keep their distance.
fn between_lines(one: Area, other: Area, tie: Tie) -> Option<(FlawKind, i64)> {
    let shared = one.shared(other);
    if shared.width() >= 0 && shared.height() >= 0 {
        let is_point = shared.width() == 0 && shared.height() == 0;
        let is_fine = is_point && tie == Tie::Joined;
        return (!is_fine).then_some((FlawKind::Cross, 0));
    }
    let is_beside = (shared.width() > 0 && one.height() == 0 && other.height() == 0)
        || (shared.height() > 0 && one.width() == 0 && other.width() == 0);
    let needed = if is_beside { WIDE_GAP } else { LINE_GAP };
    (tie == Tie::None && one.gap(other) < needed).then_some((FlawKind::Near, needed))
}

/// Something is either inside a frame or outside of it.
fn over_frame(frame: Area, area: Area) -> Option<(FlawKind, i64)> {
    let is_inside = frame.grown(-TEXT_GAP).shared(area) == area;
    if is_inside || frame.gap(area) >= TEXT_GAP {
        None
    } else if frame.overlaps(area) && frame.shared(area) != area {
        Some((FlawKind::Overlap, 0))
    } else {
        Some((FlawKind::Near, TEXT_GAP))
    }
}

/// Two frames are side by side, or one is in the other.
fn over_other_frame(frame: Area, other: Area) -> Option<(FlawKind, i64)> {
    let shared = frame.shared(other);
    let is_crossed = frame.overlaps(other) && shared != frame && shared != other;
    is_crossed.then_some((FlawKind::Overlap, 0))
}

/// What is connected on a page.
struct Ties {
    /// The first thing of the cluster that a wire or a label is in.
    clusters: HashMap<Owner, Item>,
    junctions: HashSet<Spot>,
}

impl Ties {
    fn of(sheet: &Sheet, path: &str) -> Self {
        let mut found = HashMap::new();
        for cluster in clusters(sheet, path) {
            for item in &cluster {
                let owner = match item {
                    Item::Wire(index) => Owner::Wire(*index),
                    Item::Label(index) => Owner::Label(*index),
                    _ => continue,
                };
                found.insert(owner, cluster[0]);
            }
        }
        Self {
            clusters: found,
            junctions: sheet.junctions.iter().map(|mark| mark.at).collect(),
        }
    }

    fn between(&self, one: &Drawn, other: &Drawn) -> Tie {
        let own = |symbol: &Drawn, field: &Drawn| match (symbol.owner, field.owner) {
            (Owner::Symbol(symbol), Owner::Field(owner, _)) => symbol == owner,
            _ => false,
        };
        if own(one, other) || own(other, one) {
            Tie::Own
        } else if one.joints.iter().any(|spot| other.joints.contains(spot))
            || self.is_on(one, other)
            || self.is_on(other, one)
        {
            Tie::Joined
        } else {
            Tie::None
        }
    }

    /// Whether something is connected to the middle of a wire.
    fn is_on(&self, wire: &Drawn, thing: &Drawn) -> bool {
        let (Owner::Wire(_), Some((_, line))) = (wire.owner, wire.parts.first()) else {
            return false;
        };
        let mut joints = thing.joints.iter();
        match thing.owner {
            // Pins and wires that end on a wire need a junction there.
            Owner::Symbol(_) | Owner::Box(_) | Owner::Wire(_) if !is_entry(thing) => {
                joints.any(|spot| line.touches(*spot) && self.junctions.contains(spot))
            }
            // The text of a label can be longer than the piece it is on.
            Owner::Label(_)
                if self.clusters.get(&wire.owner) == self.clusters.get(&thing.owner) =>
            {
                joints.any(|spot| line.touches(*spot) || is_in_line(*line, *spot))
            }
            _ => joints.any(|spot| line.touches(*spot)),
        }
    }
}

fn is_entry(thing: &Drawn) -> bool {
    matches!(thing.owner, Owner::Wire(_)) && thing.parts.iter().any(|(look, _)| *look == Look::Sign)
}

/// Whether a line would pass a point if it went on.
fn is_in_line(line: Area, spot: Spot) -> bool {
    (line.height() == 0 && line.min.y == spot.y) || (line.width() == 0 && line.min.x == spot.x)
}

/// Points with four lines or more.
fn crossroads(things: &[Drawn]) -> Vec<Flaw> {
    let mut ways: BTreeMap<Spot, Vec<Owner>> = BTreeMap::new();
    let has_lines = |thing: &&Drawn| {
        matches!(
            thing.owner,
            Owner::Wire(_) | Owner::Symbol(_) | Owner::Box(_)
        )
    };
    for thing in things.iter().filter(has_lines) {
        for spot in thing.joints.iter().collect::<BTreeSet<_>>() {
            ways.entry(*spot).or_default().push(thing.owner);
        }
    }
    let wires = things
        .iter()
        .filter(|thing| matches!(thing.owner, Owner::Wire(_)));
    let wires: Vec<&Drawn> = wires.collect();
    let is_junction = |thing: &&Drawn| matches!(thing.owner, Owner::Junction(_));
    for spot in things
        .iter()
        .filter(is_junction)
        .flat_map(|thing| &thing.joints)
    {
        for wire in &wires {
            if !wire.joints.contains(spot) && wire.parts.iter().any(|(_, line)| line.touches(*spot))
            {
                let own = ways.entry(*spot).or_default();
                own.extend([wire.owner, wire.owner]);
            }
        }
    }
    let many = ways.into_iter().filter(|(_, owners)| owners.len() > 3);
    many.map(|(at, owners)| Flaw {
        kind: FlawKind::Crossroads,
        owner: owners[0],
        other: owners.get(1).copied(),
        at,
        gap: 0,
        needed: 0,
    })
    .collect()
}

fn outside(sheet: &Sheet, things: &[Drawn]) -> Vec<Flaw> {
    let (room, title) = (sheet.room(), sheet.title_block());
    let is_out = |area: &Area| room.shared(*area) != *area || title.overlaps(*area);
    let areas = things
        .iter()
        .filter_map(|thing| Some((thing.owner, thing.area()?)));
    let out = areas.filter(|(_, area)| is_out(area));
    out.map(|(owner, area)| Flaw {
        kind: FlawKind::Outside,
        owner,
        other: None,
        at: area.centre(),
        gap: 0,
        needed: 0,
    })
    .collect()
}

impl Sheet {
    /// What is inside the border of KiCad's usual drawing sheet.
    pub fn room(&self) -> Area {
        let border = Spot::from_mm(12.0, 12.0);
        Area {
            min: border,
            max: self.paper - border,
        }
    }

    /// The table in the lower right corner with title, date, and revision.
    pub fn title_block(&self) -> Area {
        let corner = self.room().max;
        Area {
            min: corner - Spot::new(units(108.0), units(32.0)),
            max: corner,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::test_sheet::*;
    use super::super::*;
    use super::*;

    /// A sheet of A4 with these symbols.
    fn sheet(symbols: Vec<Symbol>) -> Sheet {
        Sheet {
            paper: Spot::from_mm(297.0, 210.0),
            symbols,
            ..Sheet::default()
        }
    }

    /// A part with a pin on both sides, without texts.
    fn plain(reference: &str, spot: Spot) -> Symbol {
        let lib = LibSymbol {
            shows_names: false,
            shows_numbers: false,
            ..part("Device:R", &["1"], &["2"])
        };
        Symbol {
            fields: Vec::new(),
            ..symbol(reference, "", &lib, spot)
        }
    }

    fn kinds(sheet: &Sheet) -> Vec<FlawKind> {
        flaws(sheet, "/main").iter().map(|flaw| flaw.kind).collect()
    }

    fn shifted(spot: Spot, x: f64, y: f64) -> Spot {
        spot + Spot::from_mm(x, y)
    }

    #[test]
    fn a_change_answers_for_what_it_touches() {
        let before = sheet(vec![
            plain("R1", at(20, 20)),
            plain("R2", at(20, 21)),
            plain("R3", at(40, 20)),
        ]);
        let mut after = before.clone();
        assert_eq!(new_flaws(&before, &after, "/main"), (Vec::new(), 1));
        let near = shifted(at(40, 20), 0.0, 3.81);
        after.symbols.insert(0, plain("R4", near));
        let (new, old) = new_flaws(&before, &after, "/main");
        assert_eq!((new.len(), old), (1, 1));
        let both = [Some(new[0].owner), new[0].other].map(|own| after.id_of(own.unwrap()));
        assert!(both
            .iter()
            .all(|id| id.starts_with("R3") || id.starts_with("R4")));
        // One that was moved is as new as one that was added.
        after.symbols.remove(0);
        after.symbols[0].at += Spot::new(GRID, 0);
        let (new, old) = new_flaws(&before, &after, "/main");
        assert_eq!((new.len(), old), (1, 0));
        // Unless both were moved the same way.
        after.symbols[1].at += Spot::new(GRID, 0);
        assert_eq!(new_flaws(&before, &after, "/main"), (Vec::new(), 1));
    }

    #[test]
    fn a_part_with_another_value_does_not_answer_for_what_was_there() {
        let lib = part("Device:R", &["1"], &["2"]);
        let mut old = symbol("R1", "10k", &lib, at(40, 40));
        // The value lies on the part.
        old.fields.retain(|own| own.name == "Value");
        old.fields[0].at = at(40, 40);
        let before = sheet(vec![old]);
        assert_eq!(kinds(&before), [FlawKind::Overlap]);
        let mut after = before.clone();
        after.symbols[0].set("Value", "8.2k");
        assert_eq!(new_flaws(&before, &after, "/main"), (Vec::new(), 1));
        // A value that is moved there is new.
        let mut free = before.clone();
        free.symbols[0].fields[0].at = at(40, 45);
        assert_eq!(new_flaws(&free, &after, "/main").0.len(), 1);
    }

    #[test]
    fn parts_keep_a_distance() {
        // The body is 7.62 mm wide and 2.54 mm high.
        let below = |y: f64| {
            sheet(vec![
                plain("R1", at(20, 20)),
                plain("R2", shifted(at(20, 20), 0.0, y)),
            ])
        };
        assert_eq!(kinds(&below(5.08)), []);
        assert_eq!(kinds(&below(3.81)), [FlawKind::Near]);
        assert_eq!(flaws(&below(3.81), "/main")[0].gap, units(1.27));
        assert_eq!(kinds(&below(1.27)), [FlawKind::Overlap]);
    }

    #[test]
    fn a_text_needs_room_on_all_sides() {
        let named = |x: f64, y: f64| {
            let mut one = plain("R1", at(20, 20));
            let mut name = field("Reference", "R1");
            name.at = shifted(at(20, 20), x, y);
            one.fields.push(name);
            sheet(vec![one, plain("R2", at(20, 24))])
        };
        assert_eq!(kinds(&named(0.0, -3.0)), []);
        assert_eq!(kinds(&named(0.0, 0.0)), [FlawKind::Overlap]);
        // Its own part may be nearer than another one.
        assert_eq!(kinds(&named(0.0, 2.2)), []);
        assert_eq!(kinds(&named(0.0, 7.9)), [FlawKind::Near]);
    }

    #[test]
    fn an_arrow_keeps_away_from_the_number_of_the_pin() {
        let regulator = part("Regulator", &[], &["5:VOUT"]);
        let mut arrow = supply(Power::Global);
        arrow.pins[0].length = 0;
        arrow.strokes[0].area =
            Area::between(Spot::from_mm(-0.762, -2.54), Spot::from_mm(0.762, 0.0));
        let with = |steps: i64| {
            let pin = at(22, 20);
            let end = pin + Spot::new(steps * GRID, 0);
            let mut symbols = vec![
                symbol("U1", "", &regulator, at(20, 20)),
                symbol("#PWR1", "", &arrow, end),
            ];
            symbols.iter_mut().for_each(|symbol| symbol.fields.clear());
            let wires = (steps > 0).then(|| wire(pin, end));
            Sheet {
                wires: wires.into_iter().collect(),
                ..sheet(symbols)
            }
        };
        let found = flaws(&with(0), "/main");
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].kind, found[0].needed), (FlawKind::Near, 2_500));
        assert_eq!(kinds(&with(1)), []);
    }

    #[test]
    fn wires_cross_nothing() {
        let with = |wires: Vec<Wire>, junctions: Vec<Mark>| Sheet {
            wires,
            junctions,
            ..sheet(vec![plain("R1", at(20, 20))])
        };
        let across = wire(at(22, 20), at(30, 20));
        assert_eq!(kinds(&with(vec![across.clone()], vec![])), []);
        let down = wire(at(25, 18), at(25, 24));
        let both = vec![across.clone(), down.clone()];
        assert_eq!(kinds(&with(both.clone(), vec![])), [FlawKind::Cross]);
        assert_eq!(
            kinds(&with(both, vec![junction(at(25, 20))])),
            [FlawKind::Cross, FlawKind::Crossroads]
        );
        let branch = vec![across.clone(), wire(at(25, 20), at(25, 24))];
        assert_eq!(kinds(&with(branch.clone(), vec![])), [FlawKind::Cross]);
        assert_eq!(kinds(&with(branch, vec![junction(at(25, 20))])), []);
        let corner = vec![across.clone(), wire(at(30, 20), at(30, 24))];
        assert_eq!(kinds(&with(corner, vec![])), []);
        let twice = vec![across.clone(), wire(at(24, 20), at(26, 20))];
        assert_eq!(kinds(&with(twice, vec![])), [FlawKind::Cross]);
        let near = vec![
            across,
            wire(
                shifted(at(22, 20), 0.0, 1.27),
                shifted(at(30, 20), 0.0, 1.27),
            ),
        ];
        assert_eq!(kinds(&with(near, vec![])), [FlawKind::Near]);
        // Through the part, and over the end of its pin.
        assert_eq!(
            kinds(&with(vec![wire(at(20, 18), at(20, 22))], vec![])),
            [FlawKind::Overlap]
        );
        assert_eq!(
            kinds(&with(vec![wire(at(22, 18), at(22, 22))], vec![])),
            [FlawKind::Cross]
        );
    }

    #[test]
    fn a_label_is_written_along_its_wire() {
        let with = |labels: Vec<Label>, wires: Vec<Wire>| Sheet {
            labels,
            wires,
            ..sheet(Vec::new())
        };
        let name = |text: &str, spot: Spot| label(LabelKind::Local, text, spot);
        let row = |y: i64| wire(at(20, y), at(30, y));
        let rows = vec![name("USB_DP", at(21, 20)), name("USB_DN", at(21, 21))];
        assert_eq!(kinds(&with(rows, vec![row(20), row(21)])), []);
        // The wire of another net under the text.
        let split = vec![wire(at(20, 20), at(21, 20)), wire(at(22, 20), at(30, 20))];
        assert_eq!(
            kinds(&with(vec![name("USB_DP", at(21, 20))], split)),
            [FlawKind::Near]
        );
        let split = vec![wire(at(20, 20), at(22, 20)), wire(at(22, 20), at(30, 20))];
        assert_eq!(kinds(&with(vec![name("USB_DP", at(21, 20))], split)), []);
        let outlines = |rows: f64| {
            let sheet_label = |spot| label(LabelKind::Global, "USB_DP", spot);
            with(
                vec![
                    sheet_label(at(20, 20)),
                    sheet_label(shifted(at(20, 20), 0.0, rows)),
                ],
                vec![],
            )
        };
        assert_eq!(kinds(&outlines(2.54)), []);
        assert_eq!(kinds(&outlines(1.27)), [FlawKind::Overlap]);
    }

    #[test]
    fn a_frame_goes_around_things_and_not_through_them() {
        let framed = |to: Spot| {
            let area = Area::between(at(16, 16), to);
            let note = Note {
                id: String::new(),
                area,
                kind: NoteKind::Frame,
            };
            Sheet {
                notes: vec![note],
                wires: vec![wire(at(22, 20), at(40, 20))],
                ..sheet(vec![plain("R1", at(20, 20))])
            }
        };
        assert_eq!(kinds(&framed(at(24, 24))), []);
        assert_eq!(kinds(&framed(at(20, 24))), [FlawKind::Overlap]);
        assert_eq!(
            kinds(&framed(shifted(at(20, 20), 4.0, 9.0))),
            [FlawKind::Near]
        );
    }

    #[test]
    fn frames_stand_beside_or_in_each_other() {
        let with = |to: Spot| {
            let frame = |from: Spot, to: Spot| Note {
                id: format!("{from:?}"),
                area: Area::between(from, to),
                kind: NoteKind::Frame,
            };
            Sheet {
                notes: vec![frame(at(16, 16), at(30, 30)), frame(at(20, 20), to)],
                ..sheet(Vec::new())
            }
        };
        assert_eq!(kinds(&with(at(28, 28))), []);
        assert_eq!(kinds(&with(at(40, 28))), [FlawKind::Overlap]);
        // Other outlines are drawings, whatever they look like.
        let mut sheet = with(at(40, 28));
        sheet.notes[1].kind = NoteKind::Shape;
        assert_eq!(kinds(&sheet), []);
    }

    #[test]
    fn everything_stays_inside_the_border() {
        let mut symbol = plain("R1", at(20, 20));
        symbol.lib = Arc::new(LibSymbol::clone(&symbol.lib));
        assert_eq!(kinds(&sheet(vec![symbol])), []);
        assert_eq!(
            kinds(&sheet(vec![plain("R1", at(4, 20))])),
            [FlawKind::Outside]
        );
        // The title block.
        assert_eq!(
            kinds(&sheet(vec![plain("R1", at(90, 74))])),
            [FlawKind::Outside]
        );
    }
}
