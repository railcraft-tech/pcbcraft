//! Groups that are on the sheets already: a frame with a title, and what is in it.

use std::cmp::Reverse;
use std::collections::HashSet;

use super::super::drawn::{drawn, Drawn, Look, Owner};
use super::super::pack::frame;
use super::super::place::{Area, GRID};
use super::super::rules::TEXT_GAP;
use super::super::{Note, Placed};
use super::*;

/// What is around a group that is on a sheet already.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Framed {
    pub frame: Note,
    pub title: Note,
    /// What was in it.
    before: Sheet,
}

/// A frame with a title that is no group.
#[derive(Debug, Clone, PartialEq)]
pub struct OtherFrame {
    /// Index into [`Schematic::sheets`].
    pub sheet: usize,
    pub area: Area,
    /// The first line of its title.
    pub title: String,
    pub why: String,
}

/// The groups of a sheet, and the frames that are none.
pub(super) type Split = (Vec<(Framed, Sheet)>, Vec<OtherFrame>);

impl Framed {
    /// The first line of the title, which is what the group is called.
    pub fn name(&self) -> &str {
        self.title.first_line()
    }

    /// The frame and the title around what is in the group now. The frame only
    /// grows, and the title stays in its corner. None when nothing is left.
    pub fn around(&self, now: &Sheet, path: &str) -> Option<[Note; 2]> {
        let areas = |sheet: &Sheet| {
            let things = drawn(sheet, path);
            let areas = things.iter().filter_map(Drawn::area);
            areas.collect::<HashSet<Area>>()
        };
        let (before, now) = (areas(&self.before), areas(now));
        if now.is_empty() && !before.is_empty() {
            return None;
        }
        let old = self.frame.area;
        let fits = |area: &Area| {
            old.grown(-GRID).shared(*area) == *area && area.gap(self.title.area) >= TEXT_GAP
        };
        let new = now.difference(&before).filter(|area| !fits(area));
        let mut notes = [self.frame.clone(), self.title.clone()];
        if let Some(new) = new.copied().reduce(Area::with) {
            let area = old.with(frame(new, "", "")[0].area);
            notes[0].area = area;
            notes[1].shift(area.min - old.min);
        }
        Some(notes)
    }
}

/// Where a thing is, seen from a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    In,
    Out,
    /// On both sides of its edge.
    Across,
}

impl Side {
    fn of(frame: Area, thing: &Drawn) -> Self {
        let Some(own) = middle(thing) else {
            return Self::Out;
        };
        let is_outline = thing
            .parts
            .iter()
            .all(|(look, _)| matches!(look, Look::Frame | Look::Outline));
        if frame.shared(own) == own {
            Self::In
        } else if !frame.overlaps(own) || (is_outline && own.shared(frame) == frame) {
            Self::Out
        } else {
            Self::Across
        }
    }
}

/// What decides where a thing is. Its texts may lie over the edge of a frame.
fn middle(thing: &Drawn) -> Option<Area> {
    let is_text = |look: &Look| matches!(look, Look::Text(_));
    match thing.owner {
        Owner::Label(_) | Owner::Junction(_) | Owner::NoConnect(_) => {
            Area::around(thing.joints.iter().copied())
        }
        _ => {
            let parts = thing.parts.iter().filter(|(look, _)| !is_text(look));
            let drawn = parts.map(|(_, area)| *area).reduce(Area::with);
            drawn.or_else(|| {
                let centre = thing.area()?.centre();
                Some(Area::between(centre, centre))
            })
        }
    }
}

/// Stands for the group of the frames and titles themselves.
const HEAD: usize = usize::MAX;

impl Sheet {
    /// Takes the groups off the sheet, which is the one with a number. A frame with
    /// something over its edge is none, and of frames in each other only the outer
    /// one is one.
    pub(super) fn split(&mut self, sheet: usize, path: &str) -> Split {
        let things = drawn(self, path);
        let mut frames = self.titled();
        frames.sort_by_key(|(frame, _)| {
            let area = self.notes[*frame].area;
            Reverse(i128::from(area.width()) * i128::from(area.height()))
        });
        // The group that each thing goes to.
        let mut taken: HashMap<Owner, usize> = HashMap::new();
        let mut heads: Vec<[Note; 2]> = Vec::new();
        let mut others = Vec::new();
        for (frame, title) in frames {
            let own = [frame, title].map(Owner::Note);
            let area = self.notes[frame].area;
            let other = |why: String| OtherFrame {
                sheet,
                area,
                title: self.notes[title].first_line().to_string(),
                why,
            };
            if let Some(outer) = own.iter().find_map(|owner| taken.get(owner)) {
                let outer = heads.get(*outer).map(|[_, title]| title.first_line());
                let outer = outer.unwrap_or("a larger one");
                others.push(other(format!("it is a part of {outer}")));
                continue;
            }
            let mut inside = Vec::new();
            let mut across = None;
            for thing in &things {
                // Fields go with their symbol.
                let is_field = matches!(thing.owner, Owner::Field(..));
                if is_field || own.contains(&thing.owner) || taken.contains_key(&thing.owner) {
                    continue;
                }
                match Side::of(area, thing) {
                    Side::In => inside.push(thing.owner),
                    Side::Out => {}
                    Side::Across => across = across.or(Some(thing.owner)),
                }
            }
            if let Some(across) = across {
                others.push(other(format!(
                    "{} is over its edge",
                    self.name_of(across, path)
                )));
                continue;
            }
            taken.extend(inside.into_iter().map(|owner| (owner, heads.len())));
            taken.extend(own.map(|owner| (owner, HEAD)));
            heads.push([frame, title].map(|note| self.notes[note].clone()));
        }
        let mut parted = Parted {
            taken: &taken,
            contents: vec![Self::default(); heads.len()],
        };
        parted.part(&mut self.symbols, Owner::Symbol, |own| &mut own.symbols);
        parted.part(&mut self.wires, Owner::Wire, |own| &mut own.wires);
        parted.part(&mut self.junctions, Owner::Junction, |own| {
            &mut own.junctions
        });
        parted.part(&mut self.no_connects, Owner::NoConnect, |own| {
            &mut own.no_connects
        });
        parted.part(&mut self.labels, Owner::Label, |own| &mut own.labels);
        parted.part(&mut self.boxes, Owner::Box, |own| &mut own.boxes);
        parted.part(&mut self.notes, Owner::Note, |own| &mut own.notes);
        let groups = heads.into_iter().zip(parted.contents);
        let groups = groups.map(|([frame, title], content)| {
            let framed = Framed {
                frame,
                title,
                before: content.clone(),
            };
            (framed, content)
        });
        let mut groups: Vec<(Framed, Self)> = groups.collect();
        // In the order of a text.
        groups.sort_by_key(|(own, _)| (own.frame.area.min.y, own.frame.area.min.x));
        (groups, others)
    }
}

/// The things of a sheet on their way to the groups.
struct Parted<'a> {
    taken: &'a HashMap<Owner, usize>,
    contents: Vec<Sheet>,
}

impl Parted<'_> {
    /// Leaves in a list what is in no group.
    fn part<T>(
        &mut self,
        things: &mut Vec<T>,
        owner: fn(usize) -> Owner,
        list: fn(&mut Sheet) -> &mut Vec<T>,
    ) {
        for (index, thing) in std::mem::take(things).into_iter().enumerate() {
            match self.taken.get(&owner(index)) {
                Some(group) => {
                    if let Some(content) = self.contents.get_mut(*group) {
                        list(content).push(thing);
                    }
                }
                None => things.push(thing),
            }
        }
    }
}
