//! A pour as its estimate says, on any grid: also on a finer one around a place
//! that is looked at closely.

use pcbcraft_domain::geometry::distances;

use super::*;

/// A pour goes through a gap so much narrower than its least width.
const SQUEEZE: f64 = 0.012;

/// A pour with all that is needed to fill a part of it again.
pub(super) struct Poured<'a> {
    pub fill: &'a Fill,
    pub pour: &'a Pour,
    obstacles: Vec<Obstacle<'a>>,
    pub bridges: Vec<Bridge>,
}

impl<'a> Poured<'a> {
    pub fn of(
        board: &'a BoardGeometry,
        rules: &'a ClearanceRules,
        fills: &'a [Fill],
        index: usize,
    ) -> Self {
        let fill = &fills[index];
        let layer = &fill.layer;
        let first = fills.iter().position(|fill| fill.layer == *layer);
        let first = first.expect("the fill is one of them");
        let pour = &board.pours[fill.pour];
        let bridges = bridged_pads(board, pour, layer);
        let bridges = bridges.filter_map(|pad| fill.bridges(pour, pad)).flatten();
        let mut obstacles = obstacles(board, rules, pour, layer, &fills[first..index]);
        for obstacle in obstacles.iter_mut().filter(|own| own.stops != Stops::Pour) {
            obstacle.reach -= SQUEEZE / 2.0;
        }
        Self {
            fill,
            pour,
            obstacles,
            bridges: bridges.filter(|bridge| bridge.island.is_some()).collect(),
        }
    }

    pub fn pen(&self) -> f64 {
        self.pour.min_width_mm / 2.0
    }

    /// The cells of a grid that the pour fills.
    pub fn name(&self, grid: &Grid, each: Each<'_>) {
        if grid.is_empty() {
            return;
        }
        let reach = self.pen() - SQUEEZE / 2.0 + grid.step / 2.0;
        // Of the same points and those around them.
        let around = Grid::over(grid.window().grown(reach), grid.step);
        let mut pens = self.pens(&around);
        if !pens.contains(&true) {
            return;
        }
        let near = distances(&around, &pens, reach);
        // The copper of the first pour begins where this one ends.
        pens.fill(true);
        self.close(&around, Stops::Pour, &mut pens);
        for row in (0..grid.len()).step_by(grid.columns) {
            let first = around.cell(grid.point(row)).expect("it is larger");
            for column in 0..grid.columns {
                let there = first + column;
                if near[there].is_finite() && pens[there] {
                    each(row + column..row + column + 1);
                }
            }
        }
    }

    /// Where the middle of the pen can be.
    fn pens(&self, grid: &Grid) -> Vec<bool> {
        let mut pens = vec![true; grid.len()];
        self.close(grid, Stops::AllButBridges, &mut pens);
        for bridge in &self.bridges {
            let aside = (bridge.width / 2.0 - self.pen()).max(0.71 * grid.step);
            grid.around_line(bridge.from, bridge.to, aside, &mut |span| {
                pens[span].fill(true);
            });
        }
        self.close(grid, Stops::Everything, &mut pens);
        let coarse = &self.fill.islands.grid;
        for (cell, pen) in pens.iter_mut().enumerate().filter(|own| *own.1) {
            *pen = match coarse.cell(grid.point(cell)) {
                None => false,
                Some(there) => {
                    // The grid does not see the narrowest ways.
                    let mut found = self.fill.islands.at(there).is_some();
                    let mut stays = self.fill.keeps(there);
                    if !found {
                        coarse.around(there, &mut |beside, _| {
                            found |= self.fill.islands.at(beside).is_some();
                            stays |= self.fill.keeps(beside);
                        });
                    }
                    stays || !found
                }
            };
        }
        pens
    }

    fn close(&self, grid: &Grid, stops: Stops, open: &mut [bool]) {
        for obstacle in self.obstacles.iter().filter(|own| own.stops == stops) {
            obstacle.close(grid, &mut |span| open[span].fill(false));
        }
    }
}
