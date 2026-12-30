//! A board with its pours as they would be filled now, for a picture and for
//! the calculations in the copper.

use super::poured::Poured;
use super::*;

/// The board with a draft, and its pours as the draft leaves them.
pub struct Refilled {
    pub board: Arc<BoardGeometry>,
    /// The pours that are not as KiCad filled them, such as `GND on In1.Cu`.
    pub pours: Vec<String>,
}

impl Draft {
    /// The board with the draft and its pours filled again.
    pub fn poured(&self) -> BoardGeometry {
        self.fills()
            .drawn_on(&self.as_board(), &self.rules, &|_| true)
    }

    /// The same without the draft, so that both are the same estimate.
    pub fn poured_base(&self) -> BoardGeometry {
        self.base_fills()
            .drawn_on(&self.base, &self.rules, &|_| true)
    }

    /// The board with the draft, on which only the pours that the draft
    /// changes are filled again. The others stay as KiCad filled them, which is
    /// finer.
    pub fn refilled(&self) -> Refilled {
        let board = self.as_board();
        let (now, before) = (self.fills().by_name(&board), self.base_fills());
        let before = before.by_name(&self.base);
        let is_new = |(name, own): &(Pool, Vec<&Fill>)| before.get(name) != Some(own);
        let changed: BTreeMap<Pool, Vec<&Fill>> = now.into_iter().filter(is_new).collect();
        if changed.is_empty() {
            return Refilled {
                board,
                pours: Vec::new(),
            };
        }
        let pours = changed.keys().map(|(net, layer)| match *net {
            "" => format!("a zone without a net on {layer}"),
            net => format!("{net} on {layer}"),
        });
        let pours = pours.collect();
        let wanted = |fill: &Fill| changed.contains_key(&fill.name(&board));
        let drawn = self.fills().drawn_on(&board, &self.rules, &wanted);
        Refilled {
            board: Arc::new(drawn),
            pours,
        }
    }
}

/// The net and the layer of some pours. In the copper of the file they cannot
/// be told from each other.
type Pool<'a> = (&'a str, &'a str);

impl Fill {
    fn name<'a>(&'a self, board: &'a BoardGeometry) -> Pool<'a> {
        let net = board.pours[self.pour].net.as_deref();
        (net.unwrap_or_default(), &self.layer)
    }
}

impl Fills {
    fn by_name<'a>(&'a self, board: &'a BoardGeometry) -> BTreeMap<Pool<'a>, Vec<&'a Fill>> {
        let mut pools: BTreeMap<Pool, Vec<&Fill>> = BTreeMap::new();
        for fill in &self.fills {
            pools.entry(fill.name(board)).or_default().push(fill);
        }
        pools
    }

    /// The board with the wanted ones of these fills in place of those of the
    /// file.
    fn drawn_on(
        &self,
        board: &BoardGeometry,
        rules: &ClearanceRules,
        wanted: &dyn Fn(&Fill) -> bool,
    ) -> BoardGeometry {
        let fills = self.fills.iter().enumerate();
        let fills: Vec<(usize, &Fill)> = fills.filter(|(_, fill)| wanted(fill)).collect();
        let pools: BTreeSet<Pool> = fills.iter().map(|(_, fill)| fill.name(board)).collect();
        let mut drawn = board.clone();
        drawn.shapes.retain(|shape| {
            let net = shape.net.as_deref().unwrap_or_default();
            shape.source != Source::Zone || !pools.contains(&(net, shape.layer.as_str()))
        });
        for (index, fill) in fills {
            let pour = &board.pours[fill.pour];
            let grid = &fill.islands.grid;
            let mut copper = vec![false; grid.len()];
            let mut each = |span: Range<usize>| copper[span].fill(true);
            Poured::of(board, rules, &self.fills, index).name(grid, &mut each);
            let net = pour.net.as_deref().unwrap_or_default();
            let outline = grid.outline_of(&copper);
            drawn.shapes.extend(outline.map(|outline| {
                Shape::copper(Source::Zone, &fill.layer, net, pour.min_width_mm, outline)
            }));
        }
        drawn.windows = Default::default();
        drawn
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{board, track};
    use super::*;

    #[test]
    fn only_a_pour_that_the_draft_changes_is_filled_again() {
        let zone = |board: &BoardGeometry| {
            let zones = board.shapes.iter();
            let zones = zones.filter(|own| own.source == Source::Zone);
            zones.cloned().collect::<Vec<_>>()
        };
        // As KiCad filled it, only that nobody would fill it like this.
        let mut board = board();
        let layer = board.pours[0].layers[0].clone();
        let net = board.pours[0].net.clone().unwrap();
        let odd = Outline::Circle {
            center: Point::new(0.0, 0.0),
            radius: 0.5,
        };
        board.push_shape(Shape::copper(Source::Zone, &layer, &net, 0.25, odd));
        let mut draft = Draft::new(Arc::new(board), Arc::default());
        let same = draft.refilled();
        assert!(same.pours.is_empty());
        assert_eq!(zone(&same.board), zone(draft.base()));

        track(&mut draft, "SDA", &[(-1.0, 0.0), (1.0, 0.0)]);
        let new = draft.refilled();
        assert_eq!(new.pours, [format!("{net} on {layer}")]);
        assert_ne!(zone(&new.board), zone(draft.base()));
        assert!(!zone(&new.board).is_empty());
    }
}
