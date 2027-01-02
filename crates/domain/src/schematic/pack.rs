//! Room for groups on the paper, and the frame around a group.

use std::collections::{BTreeSet, HashMap};

use super::drawn::{drawn, Owner};
use super::font::{Align, Style};
use super::paper::{paper_size, USUAL};
use super::place::{units, Area, Spot, GRID};
use super::{Note, NoteKind, Sheet};

/// Groups stand on steps of 2.54 mm, so that everything in them stays on the
/// grid it was drawn on.
const STEP: i64 = 2 * GRID;

/// Between two groups, and between a group and what is on the sheet already.
const GAP: i64 = 100_000;
/// Between a group and the border of the drawing.
const EDGE: i64 = 6 * GRID;
/// The same two for a sheet that is nearly full.
const NARROW: [i64; 2] = [50_000, 0];

/// Between a frame and the things in it.
const MARGIN: i64 = 2 * GRID;

/// The height of the row with the title of a group.
const TITLE_ROW: i64 = 4 * GRID;

/// Something that goes onto a sheet as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub area: Area,
    /// Where its upper left corner has to be, when that is given.
    pub at: Option<Spot>,
}

/// A group that is on a sheet already and may need more room now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    /// Its frame as it was.
    pub was: Area,
    /// Its frame around what is in it now.
    pub area: Area,
    /// Where its upper left corner has to be, when that is given.
    pub at: Option<Spot>,
}

impl Sheet {
    /// How far each block has to move to where nothing else is: the first free
    /// place from the top, and there from the left. None for a block that finds
    /// no room. `path` is the page that the sheet is looked at on.
    pub fn pack(&self, path: &str, blocks: &[Block]) -> Vec<Option<Spot>> {
        let old = drawn(self, path);
        let mut taken: Vec<Area> = old.iter().filter_map(|thing| thing.area()).collect();
        let moves = blocks.iter().map(|block| {
            let by = (block.at? - block.area.min).on_grid();
            taken.push(block.area.moved(by));
            Some(by)
        });
        let mut moves: Vec<Option<Spot>> = moves.collect();
        for (block, by) in blocks.iter().zip(&mut moves) {
            if by.is_none() {
                let gaps = [[GAP, EDGE], NARROW].into_iter();
                let mut free = gaps.filter_map(|gaps| self.first_free(block.area, &taken, gaps));
                *by = free.next();
                taken.extend(by.map(|by| block.area.moved(by)));
            }
        }
        moves
    }

    /// The smallest paper that has room for all blocks beside what is there, the
    /// largest when none has.
    pub fn choose_paper(&mut self, path: &str, blocks: &[Block]) {
        for size in USUAL.iter().filter_map(|name| paper_size(name, false)) {
            self.paper = size;
            if self.pack(path, blocks).iter().all(Option::is_some) {
                return;
            }
        }
    }

    fn first_free(&self, block: Area, taken: &[Area], [gap, edge]: [i64; 2]) -> Option<Spot> {
        let mut taken: Vec<Area> = taken.iter().map(|area| area.grown(gap)).collect();
        taken.push(self.title_block().grown(STEP));
        let room = self.room().grown(-edge);
        let first = rounded_up(room.min - block.min);
        let last = room.max - block.max;
        let mut by = first;
        while by.y <= last.y {
            by.x = first.x;
            while by.x <= last.x {
                let here = block.moved(by);
                let in_the_way = taken.iter().filter(|area| area.overlaps(here));
                match in_the_way.map(|area| area.max.x).max() {
                    None => return Some(by),
                    Some(edge) => {
                        by.x = rounded_up(Spot::new(edge - block.min.x, 0)).x;
                    }
                }
            }
            by.y += STEP;
        }
        None
    }
}

impl Sheet {
    /// How far the groups of the sheet have to move when some of them have grown.
    /// The others give way to the right and down, as little as possible. One that
    /// would leave the paper goes to a free place, and None is for one that finds
    /// no room. On the sheet itself is only what is in no group. That stays, and
    /// what has grown since the sheet was as `before` pushes the groups too.
    pub fn settle(&self, before: &Self, path: &str, groups: &[Standing]) -> Vec<Option<Spot>> {
        let areas = |sheet: &Self| {
            let things = drawn(sheet, path).into_iter();
            let areas = things.filter_map(|thing| Some((thing.owner, thing.area()?)));
            areas.collect::<HashMap<Owner, Area>>()
        };
        let before = areas(before);
        let mut fixed: Vec<[Area; 2]> = areas(self)
            .into_iter()
            .map(|(owner, now)| [before.get(&owner).copied().unwrap_or(now), now])
            .collect();
        // Always in the same order.
        fixed.sort_unstable_by_key(|areas| areas.map(|area| (area.min, area.max)));
        let put = groups.iter().filter(|group| group.at.is_some());
        let put = put.map(|group| group.area.moved(group.start()));
        fixed.extend(put.map(|area| [area, area]));
        let settling = Settling {
            sheet: self,
            fixed,
            groups,
            limits: groups
                .iter()
                .fold(self.room(), |room, group| room.with(group.was)),
        };
        for gap in [GAP, NARROW[0]] {
            if let Ok(moves) = settling.pushed(&BTreeSet::new(), gap) {
                return moves.into_iter().map(Some).collect();
            }
        }
        let first = settling.with(BTreeSet::new());
        if first.contains(&None) {
            // The others can stay when the ones that have grown leave.
            let grown = 0..groups.len();
            let grown = grown.filter(|index| groups[*index].has_grown());
            let second = settling.with(grown.collect());
            if !second.contains(&None) {
                return second;
            }
        }
        first
    }
}

impl Standing {
    fn has_grown(&self) -> bool {
        self.at.is_none() && self.area != self.was
    }

    /// How far it is from where it was before anything gives way.
    fn start(&self) -> Spot {
        let to = self.at.map(|at| (at - self.area.min).on_grid());
        to.unwrap_or_default()
    }
}

/// Groups that look for their places.
struct Settling<'a> {
    sheet: &'a Sheet,
    /// What does not give way, before and now.
    fixed: Vec<[Area; 2]>,
    groups: &'a [Standing],
    /// Where they can stand. They may stay beyond the border if they were there.
    limits: Area,
}

impl Settling<'_> {
    /// Some of the groups go to a free place, and with them those that cannot
    /// stay beside the others.
    fn with(&self, mut homeless: BTreeSet<usize>) -> Vec<Option<Spot>> {
        let moves = loop {
            match self.pushed(&homeless, GAP) {
                Ok(moves) => break moves,
                Err(group) => homeless.insert(group),
            };
        };
        let groups = self.groups.iter().zip(moves).enumerate();
        let mut found: Vec<Option<Spot>> = groups
            .clone()
            .map(|(index, (_, by))| (!homeless.contains(&index)).then_some(by))
            .collect();
        let settled = groups.filter(|(index, _)| !homeless.contains(index));
        let mut taken: Vec<Area> = self.fixed.iter().map(|[_, now]| *now).collect();
        taken.extend(settled.map(|(_, (group, by))| group.area.moved(by)));
        for index in homeless {
            let area = self.groups[index].area;
            let gaps = [[GAP, EDGE], NARROW].into_iter();
            let mut free = gaps.filter_map(|gaps| self.sheet.first_free(area, &taken, gaps));
            found[index] = free.next();
            taken.extend(found[index].map(|by| area.moved(by)));
        }
        found
    }

    /// How far each group is pushed by the ones that have grown, so that `most` is
    /// between them unless it was less before. An error is the one that has no
    /// room where it is.
    fn pushed(&self, homeless: &BTreeSet<usize>, most: i64) -> Result<Vec<Spot>, usize> {
        let title = self.sheet.title_block();
        let mut moves: Vec<Spot> = self.groups.iter().map(Standing::start).collect();
        let is_here = |index: &usize| !homeless.contains(index) && self.groups[*index].at.is_none();
        let here: Vec<usize> = (0..self.groups.len()).filter(is_here).collect();
        let mut waiting = here.clone();
        waiting.retain(|index| self.groups[*index].has_grown());
        for [was, now] in self.fixed.iter().filter(|[was, now]| was != now) {
            for index in here.iter().copied() {
                let group = &self.groups[index];
                let there = group.area.moved(moves[index]);
                match way_between([*was, *now], [group.was, there], most) {
                    None => {}
                    Some((true, by)) => {
                        moves[index] += by;
                        waiting.push(index);
                    }
                    Some((false, _)) => return Err(index),
                }
            }
        }
        while let Some(index) = waiting.pop() {
            let own = &self.groups[index];
            let over = self.limits.min - own.area.moved(moves[index]).min;
            moves[index] += rounded_up(Spot::new(over.x.max(0), over.y.max(0)));
            let area = own.area.moved(moves[index]);
            let is_outside = self.limits.shared(area) != area
                || (title.overlaps(area) && !title.overlaps(own.was));
            let mut fixed = self.fixed.iter();
            let is_near =
                |[before, now]: &[Area; 2]| now.gap(area) < before.gap(own.was).min(NARROW[0]);
            if is_outside || fixed.any(is_near) {
                return Err(index);
            }
            for other in here.iter().copied().filter(|other| *other != index) {
                let group = &self.groups[other];
                let there = group.area.moved(moves[other]);
                let way = way_between([own.was, area], [group.was, there], most);
                let Some((is_other, by)) = way else {
                    continue;
                };
                let pushed = if is_other { other } else { index };
                moves[pushed] += by;
                waiting.push(pushed);
                if !is_other {
                    break;
                }
            }
        }
        Ok(moves)
    }
}

/// Which of two groups gives way so that they stand to each other as before, and
/// how far. Each is its frame before and now. True is for the other one.
fn way_between(own: [Area; 2], other: [Area; 2], most: i64) -> Option<(bool, Spot)> {
    let ([was, now], [other_was, other_now]) = (own, other);
    // The free space from left to right, and from top to bottom. It is less than
    // zero where they are not apart.
    let gaps = |one: Area, other: Area| {
        [
            (other.min.x - one.max.x).max(one.min.x - other.max.x),
            (other.min.y - one.max.y).max(one.min.y - other.max.y),
        ]
    };
    let (before, after) = (gaps(was, other_was), gaps(now, other_now));
    let wanted = before.map(|gap| if gap < 0 { most } else { gap.min(most) });
    if after[0] >= wanted[0] || after[1] >= wanted[1] {
        return None;
    }
    let right = (before[0] >= 0).then(|| {
        let is_other = other_was.min.x >= was.max.x;
        let (first, second) = in_order(is_other, now, other_now);
        let by = first.max.x + wanted[0] - second.min.x;
        (is_other, Spot::new(by, 0))
    });
    let down = (before[1] >= 0).then(|| {
        let is_other = other_was.min.y >= was.max.y;
        let (first, second) = in_order(is_other, now, other_now);
        let by = first.max.y + wanted[1] - second.min.y;
        (is_other, Spot::new(0, by))
    });
    let ways = [right, down].into_iter().flatten();
    let least = ways.min_by_key(|(_, by)| by.x + by.y);
    least.map(|(is_other, by)| (is_other, rounded_up(by)))
}

fn in_order(is_other_last: bool, own: Area, other: Area) -> (Area, Area) {
    if is_other_last {
        (own, other)
    } else {
        (other, own)
    }
}

fn rounded_up(spot: Spot) -> Spot {
    let up = |value: i64| (value + STEP - 1).div_euclid(STEP) * STEP;
    Spot::new(up(spot.x), up(spot.y))
}

impl Sheet {
    /// The frames on it that have a title in their upper left corner, with its
    /// first line.
    pub fn titled_frames(&self) -> Vec<(Area, &str)> {
        let titled = self.titled().into_iter();
        titled
            .map(|(frame, title)| (self.notes[frame].area, self.notes[title].first_line()))
            .collect()
    }

    /// Frames and their titles, as places in the notes.
    pub(super) fn titled(&self) -> Vec<(usize, usize)> {
        let notes = || self.notes.iter().enumerate();
        let frames = notes().filter(|(_, note)| note.kind == NoteKind::Frame);
        let titled = frames.filter_map(|(frame, note)| {
            let corner = note.area.min;
            let row = Area {
                max: Spot::new(note.area.max.x, corner.y + TITLE_ROW),
                ..note.area
            };
            let texts = notes().filter(|(_, note)| {
                matches!(note.kind, NoteKind::Text { .. }) && row.shared(note.area) == note.area
            });
            let first = texts.min_by_key(|(_, note)| note.area.min.along(corner))?;
            Some((frame, first.0))
        });
        titled.collect()
    }
}

/// The frame around the things of a group, and its title.
pub fn frame(things: Area, title: &str, prefix: &str) -> [Note; 2] {
    let style = Style {
        size: units(2.0),
        bold: true,
        ..Style::aligned(Align::Start, Align::Centre)
    };
    let around = things.grown(MARGIN);
    let mut area = Area {
        min: -rounded_up(-around.min) - Spot::new(0, TITLE_ROW),
        max: rounded_up(around.max),
    };
    let width = style.ink(title).max.x + 2 * MARGIN;
    if area.width() < width {
        area.max.x = rounded_up(area.min + Spot::new(width, 0)).x;
    }
    let at = area.min + Spot::new(MARGIN, TITLE_ROW / 2);
    [
        Note {
            id: format!("{prefix}frame"),
            area,
            kind: NoteKind::Frame,
        },
        Note::text(format!("{prefix}title"), title, at, style),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::test_sheet::*;
    use super::super::*;
    use super::*;

    fn block(width: i64, height: i64) -> Block {
        Block {
            area: Area::between(at(-2, -3), at(width - 2, height - 3)),
            at: None,
        }
    }

    fn sheet() -> Sheet {
        Sheet {
            paper: Spot::from_mm(297.0, 210.0),
            ..Sheet::default()
        }
    }

    #[test]
    fn blocks_fill_the_paper_like_a_text() {
        let blocks = [block(40, 20), block(50, 30), block(40, 20), block(60, 20)];
        let moves = sheet().pack("", &blocks);
        let corners = blocks.iter().zip(&moves).map(|(block, by)| {
            let corner = block.area.moved((*by)?).min;
            Some((corner.x / (2 * GRID), corner.y / (2 * GRID)))
        });
        let corners: Vec<_> = corners.collect();
        // The third stands under the first, and the fourth under the second.
        assert_eq!(
            corners,
            [Some((8, 8)), Some((52, 8)), Some((8, 32)), Some((50, 40))]
        );
        let two = [block(60, 60), block(60, 60)];
        assert_eq!(sheet().pack("", &two)[1], None);
    }

    #[test]
    fn a_block_keeps_away_from_what_is_there() {
        let mut old = sheet();
        old.wires.push(wire(at(20, 10), at(20, 20)));
        let moves = old.pack("", &[block(20, 10)]);
        let corner = block(20, 10).area.moved(moves[0].unwrap()).min;
        assert!(corner.x - at(20, 0).x >= 100_000, "{corner:?}");
        // One that has a fixed place gets it first, and off the grid it is moved
        // onto it.
        let fixed = Block {
            at: Some(at(30, 5) + Spot::new(100, 0)),
            ..block(20, 10)
        };
        let moves = old.pack("", &[block(20, 10), fixed]);
        assert_eq!(fixed.area.moved(moves[1].unwrap()).min, at(30, 5));
        assert_eq!(block(20, 10).area.moved(moves[0].unwrap()).min, at(54, 8));
    }

    /// A group with a frame from one corner to another that grows by so much.
    fn standing(from: [i64; 2], to: [i64; 2], grows: [i64; 2]) -> Standing {
        let was = Area::between(at(from[0], from[1]), at(to[0], to[1]));
        let area = was.with(was.moved(at(grows[0], grows[1])));
        Standing {
            was,
            area,
            at: None,
        }
    }

    #[test]
    fn groups_give_way_when_one_of_them_grows() {
        // Two in a row, and one below them.
        let row = |grows: [i64; 2]| {
            [
                standing([8, 8], [30, 20], grows),
                standing([34, 8], [50, 20], [0, 0]),
                standing([8, 24], [50, 40], [0, 0]),
            ]
        };
        let moves = |groups: &[Standing]| {
            let moves = sheet().settle(&sheet(), "", groups).into_iter();
            let moves = moves.map(|by| by.map(|by| (by.x / (2 * GRID), by.y / (2 * GRID))));
            moves.collect::<Vec<_>>()
        };
        let stay = Some((0, 0));
        assert_eq!(moves(&row([0, 0])), [stay, stay, stay]);
        assert_eq!(moves(&row([5, 0])), [stay, Some((5, 0)), stay]);
        assert_eq!(moves(&row([0, 5])), [stay, stay, Some((0, 5))]);
        // The border is at 4.7 steps, so this one has to move itself.
        assert_eq!(moves(&row([-6, 0])), [Some((3, 0)), Some((3, 0)), stay]);
        // One that would leave the paper goes to the first free place.
        assert_eq!(moves(&row([70, 0])), [stay, Some((20, 16)), stay]);
        // When there is none, the one that has grown looks for one.
        let large = standing([8, 32], [110, 64], [0, 0]);
        let mut groups = row([0, 12]);
        groups[2] = large;
        assert_eq!(moves(&groups), [Some((-3, -3)), stay, stay]);
        // On a full sheet they may stand nearer to each other.
        let mut groups = row([0, 10]);
        groups[2] = large;
        assert_eq!(moves(&groups), [stay, stay, stay]);
        let mut groups = row([70, 0]);
        groups[2] = standing([8, 24], [110, 64], [0, 0]);
        assert_eq!(moves(&groups), [stay, None, stay]);
    }

    #[test]
    fn a_group_goes_where_it_is_put() {
        let mut groups = [
            standing([8, 8], [30, 20], [0, 0]),
            standing([34, 8], [50, 20], [0, 0]),
        ];
        groups[1].at = Some(at(8, 30));
        let moves = sheet().settle(&sheet(), "", &groups);
        assert_eq!(moves, [Some(at(0, 0)), Some(at(-26, 22))]);
        // Its old place is free now.
        groups[0].area.max.x += at(10, 0).x;
        assert_eq!(sheet().settle(&sheet(), "", &groups)[0], Some(at(0, 0)));
    }

    #[test]
    fn a_box_that_grows_pushes_the_groups_and_stays() {
        let mut before = sheet();
        before.boxes.push(sheet_box("Sub", &[]));
        before.boxes[0].shift(at(10, 10));
        let own = before.boxes[0].area;
        let mut after = before.clone();
        after.boxes[0].area.max.y += at(0, 8).y;
        let below = |gap: i64| {
            let top = own.max.y / GRID + gap;
            standing([10, top], [30, top + 10], [0, 0])
        };
        let moves = |group: Standing| after.settle(&before, "", &[group])[0].unwrap();
        // It keeps 10 mm, and a smaller gap as it was.
        let far = moves(below(9));
        assert_eq!((far.x, far.y % (2 * GRID)), (0, 0));
        let gap = |group: Standing, by: Spot| {
            let own = drawn(&after, "")[0].area().unwrap();
            own.gap(group.area.moved(by))
        };
        assert!(gap(below(9), far) >= 100_000);
        assert_eq!(moves(below(30)), at(0, 0));
        // One above it has nothing to fear.
        let above = standing([10, 7], [30, 8], [0, 0]);
        assert_eq!(moves(above), at(0, 0));
    }

    #[test]
    fn a_new_sheet_gets_the_smallest_paper() {
        let paper = |blocks: &[Block]| {
            let mut new = Sheet::default();
            new.choose_paper("", blocks);
            new.paper.mm()
        };
        assert_eq!(paper(&[]), [297.0, 210.0]);
        assert_eq!(paper(&[block(60, 60)]), [297.0, 210.0]);
        assert_eq!(paper(&[block(60, 60), block(60, 60)]), [420.0, 297.0]);
        assert_eq!(paper(&[block(900, 900)]), [1189.0, 841.0]);
    }

    #[test]
    fn a_frame_has_room_for_its_title() {
        let things = Area::between(at(0, 0), at(3, 3)).grown(100);
        let [frame, title] = frame(things, "USB-C and its protection", "usb-");
        assert_eq!(frame.area.min, at(-2, -4));
        assert_eq!(frame.area.max.y, at(0, 5).y);
        assert_eq!(frame.area.shared(title.area), title.area);
        assert_eq!((&*frame.id, &*title.id), ("usb-frame", "usb-title"));
        let area = frame.area;
        // Nothing in the frame breaks a rule.
        let sheet = Sheet {
            paper: Spot::from_mm(297.0, 210.0),
            notes: vec![frame, title],
            ..Sheet::default()
        };
        let flaws = flaws(&sheet, "").into_iter();
        let mut flaws = flaws.filter(|flaw| flaw.kind != FlawKind::Outside);
        assert_eq!(flaws.next(), None);
        assert_eq!(sheet.titled_frames(), [(area, "USB-C and its protection")]);
    }
}
