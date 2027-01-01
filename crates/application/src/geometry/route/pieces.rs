//! The tracks and vias of a draft as things that can be taken away: which of
//! them may be, where they end, and what hangs on them.

use std::collections::{BTreeMap, BTreeSet};

use pcbcraft_domain::geometry::{is_joined, Change, CopperItem, Point, Source};

use super::super::check::{close, near, reach, Placed};
use super::super::draft::Draft;
use super::sizes::Used;

/// Copper this close touches.
const TOUCH: f64 = 1e-6;

/// Which copper may be moved.
#[derive(Debug, Clone, Default)]
pub(super) enum Movable {
    #[default]
    Nothing,
    /// All that is not held, but for some.
    AllBut(Stay),
}

/// What stays where it is.
#[derive(Debug, Clone, Default)]
pub(super) struct Stay {
    nets: BTreeSet<String>,
    /// The vias of this net, because signals need them where they are.
    vias_of: Option<String>,
    pieces: BTreeSet<Piece>,
}

impl Stay {
    pub fn of(nets: BTreeSet<String>, vias_of: Option<String>) -> Self {
        Self {
            nets,
            vias_of,
            pieces: BTreeSet::new(),
        }
    }
}

/// A track or via that can be moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Piece {
    /// Of the board file, by its first shape.
    Base(usize),
    /// A change of the draft.
    Item(u32),
}

impl Movable {
    pub fn piece(&self, draft: &Draft, index: usize) -> Option<Piece> {
        let Self::AllBut(stay) = self else {
            return None;
        };
        let shape = &draft.board().shapes[index];
        let net = shape.net.as_ref()?;
        let is_track = shape.source == Source::Track;
        if stay.nets.contains(net) || (!is_track && stay.vias_of.as_ref() == Some(net)) {
            return None;
        }
        let base = draft.base();
        let piece = if index < base.shapes.len() {
            let item = base.copper_with(index)?;
            item.hold
                .is_none()
                .then_some(Piece::Base(item.shapes.start))
        } else {
            draft.owners(None).of(index).map(Piece::Item)
        };
        piece.filter(|piece| !stay.pieces.contains(piece))
    }

    /// All but these, and but copper that nothing would say how to make
    /// again: what no pad is connected to, and vias that no track goes to, such
    /// as those that stitch two pours.
    pub fn all_but(stay: Stay, draft: &Draft) -> Self {
        let all = Self::AllBut(stay.clone());
        let mut loose: BTreeMap<&str, BTreeSet<Piece>> = BTreeMap::new();
        for (index, shape) in draft.board().shapes.iter().enumerate() {
            if let Some((piece, net)) = all.piece(draft, index).zip(shape.net.as_deref()) {
                loose.entry(net).or_default().insert(piece);
            }
        }
        for (net, own) in &mut loose {
            for group in draft.groups(net) {
                for index in group.shapes {
                    if let Some(piece) = all.piece(draft, index) {
                        own.remove(&piece);
                    }
                }
            }
        }
        let mut pieces: BTreeSet<Piece> = loose.into_values().flatten().collect();
        pieces.extend(all.lone_vias(draft));
        Self::AllBut(Stay { pieces, ..stay })
    }

    fn lone_vias(&self, draft: &Draft) -> BTreeSet<Piece> {
        let board = draft.board();
        let mut tracks: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
        for (index, shape) in board.shapes.iter().enumerate() {
            if let Some(net) = shape.net.as_ref().filter(|_| shape.source == Source::Track) {
                tracks.entry((net, &shape.layer)).or_default().push(index);
            }
        }
        let (mut all, mut held) = (BTreeSet::new(), BTreeSet::new());
        for (index, via) in board.shapes.iter().enumerate() {
            if via.source != Source::Via {
                continue;
            }
            let Some((piece, net)) = self.piece(draft, index).zip(via.net.as_ref()) else {
                continue;
            };
            all.insert(piece);
            let window = board.shape_window(index).occupied;
            let mut own = tracks
                .get(&(net.as_str(), via.layer.as_str()))
                .into_iter()
                .flatten();
            if own.any(|&track| {
                close(board, track, window, TOUCH)
                    && is_joined(&via.occupied, &board.shapes[track].occupied)
            }) {
                held.insert(piece);
            }
        }
        &all - &held
    }
}

/// A track or via that was taken away.
#[derive(Debug, Clone)]
pub(super) struct Lifted {
    pub net: String,
    /// As [`Draft::ends_of`] has them.
    pub ends: Vec<(Point, Option<String>)>,
    /// None for one of the board file, with its first shape.
    change: Result<usize, Change>,
}

impl Lifted {
    /// How long a track is. None for a via.
    pub fn add_to(&self, used: &mut Used, draft: &Draft) {
        match &self.change {
            Ok(first) => used.add_copper(draft.base(), draft.copper_from(*first)),
            Err(change) => used.add_change(change),
        }
    }
}

impl Draft {
    /// Take a piece away in a way that [`Self::lay_back`] can undo. None when it
    /// is on no net.
    pub(super) fn lift_piece(&mut self, piece: Piece) -> Option<Lifted> {
        let first = self.shapes_of(piece).into_iter().next()?;
        let net = self.board().shapes[first].net.clone()?;
        let ends = self.ends_of(piece);
        let change = match piece {
            Piece::Base(first) => Ok(first),
            Piece::Item(id) => {
                let item = self.items.iter().find(|item| item.id == id);
                Err(item?.change.clone())
            }
        };
        self.take(piece);
        Some(Lifted { net, ends, change })
    }

    /// Put a piece back to its place, unless something new breaks a rule there.
    pub(super) fn lay_back(&mut self, own: &Lifted) -> bool {
        let piece = match &own.change {
            Ok(first) => {
                let id = &self.copper_from(*first).id;
                let is_it = |change: &Change| matches!(change, Change::Unroute { ids } if ids[..] == [id.clone()]);
                let item = self.items.iter().find(|item| is_it(&item.change));
                let Some(item) = item.map(|item| item.id) else {
                    return false;
                };
                self.remove(item).expect("it was found");
                Piece::Base(*first)
            }
            Err(change) => Piece::Item(self.put(change.clone())),
        };
        let fits = !self.is_in_the_way(piece);
        if !fits {
            self.take(piece);
        }
        fits
    }

    /// Whether a piece breaks a rule together with a change of the draft or a part
    /// that was moved. What the board had before does not count.
    fn is_in_the_way(&self, piece: Piece) -> bool {
        let (board, base) = (self.board(), self.base());
        let owners = self.owners(match piece {
            Piece::Base(_) => None,
            Piece::Item(id) => Some(id),
        });
        let is_new = |index: usize| base.shapes.get(index) != Some(&board.shapes[index]);
        let reach = reach(board, &self.rules);
        self.shapes_of(piece).into_iter().any(|index| {
            let Some(placed) = Placed::of_shape(&board.shapes[index]) else {
                return false;
            };
            let around = near(board, placed.window(), reach);
            let measures = placed.measures(board, &around, &self.rules, owners);
            let mut broken = measures.iter().filter(|own| own.broken());
            broken.any(|own| own.other.is_some_and(is_new))
        })
    }

    /// The track or via of the board file with this first shape.
    pub(super) fn copper_from(&self, first: usize) -> &CopperItem {
        let item = self.base().copper_with(first);
        item.expect("a piece is a track or via")
    }

    /// Where the shapes of a piece are on the board.
    pub(super) fn shapes_of(&self, piece: Piece) -> Vec<usize> {
        match piece {
            Piece::Base(first) => self.copper_from(first).shapes.clone().collect(),
            Piece::Item(id) => {
                let owners = self.owners(None);
                let shapes = self.base().shapes.len()..self.board().shapes.len();
                shapes
                    .filter(|&index| owners.of(index) == Some(id))
                    .collect()
            }
        }
    }

    /// Whether a piece is still there.
    pub(super) fn has(&self, piece: Piece) -> bool {
        match piece {
            Piece::Base(first) => !self.board().shapes[first].is_blank(),
            Piece::Item(id) => self.items.iter().any(|item| item.id == id),
        }
    }

    /// Take a piece away. The indexes of what comes later on the board move up.
    pub(super) fn take(&mut self, piece: Piece) {
        match piece {
            Piece::Base(first) => {
                let ids = vec![self.copper_from(first).id.clone()];
                self.put(Change::Unroute { ids });
            }
            Piece::Item(id) => self.remove(id).expect("it is on the draft"),
        }
    }

    /// The ends of a track with its layer, or the middle of a via on all.
    pub(super) fn ends_of(&self, piece: Piece) -> Vec<(Point, Option<String>)> {
        match piece {
            Piece::Base(first) => {
                let item = self.copper_from(first);
                if item.shapes.len() > 1 {
                    return vec![(item.ends[0], None)];
                }
                let layer = &self.base().shapes[first].layer;
                item.ends.map(|end| (end, Some(layer.clone()))).to_vec()
            }
            Piece::Item(id) => {
                let item = self.items.iter().find(|item| item.id == id);
                match item.map(|item| &item.change) {
                    Some(Change::Via { at, .. }) => vec![(*at, None)],
                    Some(Change::Track { points, layer, .. }) => {
                        let ends = [points.first(), points.last()].into_iter().flatten();
                        ends.map(|end| (*end, Some(layer.clone()))).collect()
                    }
                    _ => Vec::new(),
                }
            }
        }
    }
}
