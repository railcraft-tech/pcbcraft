//! Which cells are closed, and for whom they are not.

use std::ops::Range;

/// The number of one who closes cells, from 1. There is one for each cell of each
/// size of a track on each layer, so it is small.
pub type Owner = u16;

/// The owner of what closes each cell. A cell that one owner closes is open to
/// that owner: copper does not keep away from copper of its own net.
#[derive(Debug, Clone)]
pub struct Walls(Vec<Owner>);

impl Walls {
    const FREE: Owner = 0;
    /// Several owners. Each could make room.
    const SHARED: Owner = Owner::MAX - 1;
    /// For everybody, such as beyond the board edge.
    const SOLID: Owner = Owner::MAX;
    /// The largest number that an owner can have.
    pub const LAST_OWNER: Owner = Self::SHARED - 1;

    pub fn new(cells: usize) -> Self {
        Self(vec![Self::FREE; cells])
    }

    /// Close cells for all but `owner`, or for everybody.
    pub fn close(&mut self, cells: Range<usize>, owner: Option<Owner>) {
        for own in &mut self.0[cells] {
            *own = match (*own, owner) {
                (Self::SOLID, _) | (_, None) => Self::SOLID,
                (Self::FREE, Some(owner)) => owner,
                (own, Some(owner)) if own == owner => own,
                _ => Self::SHARED,
            };
        }
    }

    /// Open cells to `owner`, whoever closed them.
    pub fn open(&mut self, cells: Range<usize>, owner: Owner) {
        self.0[cells].fill(owner);
    }

    #[inline]
    pub fn is_open(&self, cell: usize, owner: Owner) -> bool {
        self.0[cell] == Self::FREE || self.0[cell] == owner
    }

    /// Whether no owner could make room here.
    pub fn is_solid(&self, cell: usize) -> bool {
        self.0[cell] == Self::SOLID
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_is_open_to_the_only_one_who_closes_it() {
        let mut walls = Walls::new(6);
        walls.close(1..4, Some(7));
        walls.close(3..5, Some(8));
        walls.close(5..6, None);
        walls.close(5..6, Some(7));
        let open =
            |owner| -> Vec<usize> { (0..6).filter(|&at| walls.is_open(at, owner)).collect() };
        assert_eq!(open(7), [0, 1, 2]);
        assert_eq!(open(8), [0, 4]);
        assert_eq!(open(9), [0]);
        let solid: Vec<usize> = (0..6).filter(|&at| walls.is_solid(at)).collect();
        assert_eq!(solid, [5]);
    }

    #[test]
    fn cells_that_everybody_keeps_away_from_can_be_opened_to_one_owner() {
        let mut walls = Walls::new(3);
        walls.close(0..3, None);
        walls.open(1..2, 7);
        let open = |owner| [0, 1, 2].map(|at| walls.is_open(at, owner));
        assert_eq!(open(7), [false, true, false]);
        assert_eq!(open(8), [false; 3]);
    }
}
