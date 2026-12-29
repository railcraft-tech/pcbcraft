//! A board with its pours as they would be filled now, for a picture.

use super::poured::Poured;
use super::*;

impl Draft {
    /// The board with the draft and its pours filled again.
    pub fn poured(&self) -> BoardGeometry {
        self.fills().drawn_on(&self.as_board(), &self.rules)
    }

    /// The same without the draft, so that both are the same estimate.
    pub fn poured_base(&self) -> BoardGeometry {
        self.base_fills().drawn_on(&self.base, &self.rules)
    }
}

impl Fills {
    /// The board with these fills in place of those of the file.
    fn drawn_on(&self, board: &BoardGeometry, rules: &ClearanceRules) -> BoardGeometry {
        let mut drawn = board.clone();
        let is_filled = |shape: &Shape| {
            let mut fills = self.fills.iter();
            shape.source == Source::Zone
                && fills.any(|fill| {
                    fill.layer == shape.layer && board.pours[fill.pour].net == shape.net
                })
        };
        let old = std::mem::take(&mut drawn.shapes);
        drawn.shapes = old.into_iter().filter(|own| !is_filled(own)).collect();
        for (index, fill) in self.fills.iter().enumerate() {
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
