//! Where the copper of a pour is narrower than the rules allow. KiCad calls
//! that the connection width, and names only the pour. The fills are the
//! estimate, but around each place that could be narrow they are drawn again
//! on a fine grid.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{boundary_gap, distances, necks, Neck};

use super::super::draft::point_json;
use super::super::dump::round_mm;
use super::*;

/// KiCad draws arcs as short lines, and lets copper be a little narrower than
/// the rule for that. By so much its findings begin below the rule.
const TOLERANCE: f64 = 0.008;
/// And a pour goes through a gap so much narrower than its least width.
const SQUEEZE: f64 = 0.012;

/// A narrow place of a pour, or of what joins it to other copper of its net.
#[derive(Debug, Clone)]
pub(in super::super) struct PourNeck {
    pub net: String,
    pub layer: String,
    pub neck: Neck,
    /// How wide it has to be.
    pub limit: f64,
}

/// The copper of one net on one layer.
struct Copper<'a> {
    pours: Vec<Poured<'a>>,
    /// Tracks, vias, and pads.
    others: Vec<(&'a Outline, Window)>,
}

/// A pour, with all that is needed to fill a part of it again.
struct Poured<'a> {
    fill: &'a Fill,
    pour: &'a Pour,
    obstacles: Vec<Obstacle<'a>>,
    bridges: Vec<Bridge>,
}

impl Fills {
    /// Every place of the pours that is narrower than the rules allow, one net
    /// and layer after the other, the narrowest first. They are looked for once.
    pub(super) fn necks(&self, board: &BoardGeometry, rules: &ClearanceRules) -> &[PourNeck] {
        self.necks.get_or_init(|| self.find_necks(board, rules))
    }

    fn find_necks(&self, board: &BoardGeometry, rules: &ClearanceRules) -> Vec<PourNeck> {
        if !rules.has_least_connection() {
            return Vec::new();
        }
        let mut places: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
        for (index, fill) in self.fills.iter().enumerate() {
            if let Some(net) = board.pours[fill.pour].net.as_deref() {
                places.entry((net, &fill.layer)).or_default().push(index);
            }
        }
        std::thread::scope(|scope| {
            let running: Vec<_> = places
                .into_iter()
                .map(|((net, layer), own)| {
                    scope.spawn(move || {
                        let limits = own.iter().map(|&own| self.fills[own].limit(board, rules));
                        let limit = limits.fold(0.0, f64::max);
                        if limit <= TOLERANCE {
                            return Vec::new();
                        }
                        let copper = Copper::of(board, rules, &self.fills, &own);
                        let found = copper.necks(limit - TOLERANCE).into_iter();
                        let found = found.map(|neck| PourNeck {
                            net: net.into(),
                            layer: layer.into(),
                            neck,
                            limit,
                        });
                        found.collect()
                    })
                })
                .collect();
            let done = running.into_iter();
            done.flat_map(|own| own.join().expect("the necks were looked for"))
                .collect()
        })
    }
}

impl Fill {
    /// How wide the pour has to be, by a custom rule for it or else by the
    /// board.
    fn limit(&self, board: &BoardGeometry, rules: &ClearanceRules) -> f64 {
        let custom = Custom::of_pour(board, rules, (&board.pours[self.pour], &self.layer));
        let asked = custom.gap_inside(Quantity::ConnectionWidth);
        asked.map_or(rules.min_connection, |asked| asked.mm)
    }
}

impl<'a> Copper<'a> {
    /// `own` are the fills of one net on one layer.
    fn of(
        board: &'a BoardGeometry,
        rules: &'a ClearanceRules,
        fills: &'a [Fill],
        own: &[usize],
    ) -> Self {
        let layer = &fills[own[0]].layer;
        let first = fills.iter().position(|fill| fill.layer == *layer);
        let first = first.expect("the fill is one of them");
        let pours = own.iter().map(|&index| {
            let fill = &fills[index];
            let pour = &board.pours[fill.pour];
            let bridges = bridged_pads(board, pour, layer);
            let bridges = bridges.filter_map(|pad| fill.bridges(pour, pad)).flatten();
            let mut obstacles = obstacles(board, rules, pour, layer, &fills[first..index]);
            for obstacle in obstacles.iter_mut().filter(|own| own.stops != Stops::Pour) {
                obstacle.reach -= SQUEEZE / 2.0;
            }
            Poured {
                fill,
                pour,
                obstacles,
                bridges: bridges.filter(|bridge| bridge.island.is_some()).collect(),
            }
        });
        let net = &board.pours[fills[own[0]].pour].net;
        let others = board.shapes.iter().filter(|shape| {
            shape.source != Source::Zone
                && matches!(shape.clearance_class, ClearanceClass::Copper { .. })
                && shape.layer == *layer
                && shape.net == *net
        });
        Self {
            pours: pours.collect(),
            others: others
                .map(|shape| (&shape.occupied, outline_window(&shape.occupied)))
                .collect(),
        }
    }

    fn necks(&self, least: f64) -> Vec<Neck> {
        let copper = |grid: &Grid, each: Each<'_>| self.name(grid, each);
        let mut found = necks(&self.suspects(least), least, &copper);
        found.retain(|neck| self.is_poured(neck.at, least));
        found
    }

    /// Points no farther from each other than the grid can tell, so that every
    /// neck is near one: where other copper leaves a pour, where two pours
    /// meet, and what is thinner than `least` by itself.
    fn suspects(&self, least: f64) -> Vec<Point> {
        let mut squares: BTreeMap<(i64, i64), Point> = BTreeMap::new();
        let mut add = |at: Point| {
            let square = |mm: f64| (mm / (0.75 * least)).floor() as i64;
            squares.entry((square(at.x), square(at.y))).or_insert(at);
        };
        for (index, poured) in self.pours.iter().enumerate() {
            let border = poured.border();
            for (other, _) in &self.others {
                poured.crossings(&border, other, &mut add);
            }
            for other in &self.pours[index + 1..] {
                poured.meetings(&border, other, &mut add);
            }
            if poured.pour.min_width_mm < least {
                poured.tight(least, &mut add);
            }
            for bridge in poured.bridges.iter().filter(|own| own.width < least) {
                let (from, to) = (bridge.from, bridge.to);
                add(Point::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0));
            }
        }
        squares.into_values().collect()
    }

    fn name(&self, grid: &Grid, each: Each<'_>) {
        for poured in &self.pours {
            poured.name(grid, each);
        }
        let window = grid.window();
        let near = |own: &&(&Outline, Window)| window_gap(own.1, window) <= 0.0;
        for (other, _) in self.others.iter().filter(near) {
            grid.near(other, 0.0, &mut |span| each(span));
        }
    }

    fn is_poured(&self, at: Point, least: f64) -> bool {
        let step = least / 24.0;
        let grid = Grid::over(Window::square(at.x, at.y, 4.0 * step), step);
        let mut found = false;
        for poured in &self.pours {
            poured.name(&grid, &mut |span| found |= !span.is_empty());
        }
        found
    }
}

impl Poured<'_> {
    fn pen(&self) -> f64 {
        self.pour.min_width_mm / 2.0
    }

    /// Which cells are on the border of an island that stays.
    fn border(&self) -> Vec<bool> {
        let mut border = vec![false; self.fill.islands.grid.len()];
        for cell in self.fill.islands.border() {
            border[cell] = self.fill.keeps(cell);
        }
        border
    }

    /// Where the pour ends on the line of an outline.
    fn crossings(&self, border: &[bool], outline: &Outline, add: &mut impl FnMut(Point)) {
        let grid = &self.fill.islands.grid;
        grid.near(outline, self.pen() + grid.step, &mut |span| {
            for cell in span.filter(|&cell| border[cell]) {
                let dot = Outline::Circle {
                    center: grid.point(cell),
                    radius: 0.0,
                };
                let gap = boundary_gap(&dot, outline);
                if (gap.distance - self.pen()).abs() <= grid.step {
                    add(gap.at);
                }
            }
        });
    }

    /// Where the pour touches another of its net.
    fn meetings(&self, border: &[bool], other: &Self, add: &mut impl FnMut(Point)) {
        let [outline, beside] = [self, other].map(|own| &own.pour.outline);
        if filled_separation(outline, beside).distance > TOUCH {
            return;
        }
        let (grid, there) = (&self.fill.islands.grid, &other.fill.islands.grid);
        let reach = self.pen() + other.pen() + grid.step + there.step;
        for at in (0..grid.len()).filter(|&cell| border[cell]) {
            let at = grid.point(at);
            let mut is_near = false;
            there.around_line(at, at, reach, &mut |mut span| {
                is_near = is_near || span.any(|cell| other.fill.keeps(cell));
            });
            if is_near {
                add(at);
            }
        }
    }

    /// Where something is on both sides of the pour, closer than `least`.
    fn tight(&self, least: f64, add: &mut impl FnMut(Point)) {
        let grid = &self.fill.islands.grid;
        let reach = (least / 2.0 - self.pen()) / grid.step + 1.5;
        let far = reach.floor() as isize;
        let ways = (0..=far).flat_map(|down| (-far..=far).map(move |right| (right, down)));
        let ways = ways.filter(|&(right, down)| {
            (down > 0 || right > 0) && ((right * right + down * down) as f64) <= reach * reach
        });
        let ways: Vec<isize> = ways
            .map(|(right, down)| down * grid.columns as isize + right)
            .collect();
        let keeps = |cell: usize, way: isize| {
            let there = cell.checked_add_signed(way);
            there.is_some_and(|there| there < grid.len() && self.fill.keeps(there))
        };
        // KiCad gets through where the grid just does not.
        let down = grid.columns as isize;
        let through = [1, down, down + 1, down - 1].map(|way| [way, 2 * way]);
        let is_open = |cell: usize| {
            let mut through = through.iter().flatten();
            keeps(cell, 0) || through.any(|&way| keeps(cell, way) && keeps(cell, -way))
        };
        let is_tight = |cell: usize| {
            let mut ways = ways.iter();
            ways.any(|&way| !keeps(cell, way) && !keeps(cell, -way)) && is_open(cell)
        };
        for cell in (0..grid.len()).filter(|&cell| is_tight(cell)) {
            add(grid.point(cell));
        }
    }

    /// The cells of a grid that the pour fills.
    fn name(&self, grid: &Grid, each: Each<'_>) {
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

impl Draft {
    /// The narrow places of the pours with the draft, and whether the board has
    /// each of them already.
    pub(super) fn necks_json(&self) -> Vec<Value> {
        let now = self.fills().necks(&self.board, &self.rules);
        if now.is_empty() {
            return Vec::new();
        }
        let before = self.base_fills().necks(&self.base, &self.rules);
        let is_old = |one: &PourNeck| {
            before.iter().any(|old| {
                let (x, y) = (old.neck.at.x - one.neck.at.x, old.neck.at.y - one.neck.at.y);
                (&old.net, &old.layer) == (&one.net, &one.layer) && x.hypot(y) < one.limit
            })
        };
        let entries = now.iter().map(|own| {
            json!({
                "net": own.net,
                "layer": own.layer,
                "at": point_json(own.neck.at),
                "width": round_mm(own.neck.width),
                "limit": round_mm(own.limit),
                "before": is_old(own),
            })
        });
        entries.collect()
    }
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::rectangle;

    use super::super::super::check::tests::rules;
    use super::super::super::custom::tests::{least, with};
    use super::super::tests::{board, pour, track};
    use super::*;

    fn at_least(min_connection: f64) -> ClearanceRules {
        ClearanceRules {
            min_connection,
            ..rules()
        }
    }

    fn draft(board: BoardGeometry, rules: ClearanceRules) -> Draft {
        Draft::new(Arc::new(board), Arc::new(rules))
    }

    /// Where each neck is, a tenth of a millimetre exactly, and how wide.
    fn found(draft: &Draft) -> Vec<(f64, f64, f64)> {
        let necks = draft.fills().necks(&draft.board, &draft.rules);
        let near = |mm: f64| (mm * 10.0).round() / 10.0;
        let necks = necks.iter().map(|own| own.neck);
        necks
            .map(|own| {
                let width = (own.width * 100.0).round() / 100.0;
                (near(own.at.x), near(own.at.y), width)
            })
            .collect()
    }

    #[test]
    fn a_track_that_only_just_reaches_a_pour_is_a_narrow_place() {
        let mut draft = draft(board(), at_least(0.2));
        // The pour ends at x = 8, and the round end of the track at 7.985.
        track(&mut draft, "GND", &[(8.11, 4.0), (9.0, 4.0)]);
        let refill = draft.refill();
        let necks = refill["necks"].as_array().unwrap();
        assert_eq!(necks.len(), 1, "{refill}");
        let neck = &necks[0];
        assert_eq!(
            (&neck["net"], &neck["layer"]),
            (&json!("GND"), &json!("B.Cu"))
        );
        assert_eq!(
            (&neck["limit"], &neck["before"]),
            (&json!(0.2), &json!(false))
        );
        // 2 * sqrt(0.125² - 0.11²)
        let (x, y, width) = found(&draft)[0];
        assert_eq!((x, y), (8.0, 4.0));
        assert!((width - 0.12).abs() < 0.02, "{width}");
        // Farther in, it is as wide as the track.
        track(&mut draft, "GND", &[(7.7, 4.0), (9.0, 4.0)]);
        assert_eq!(draft.refill()["necks"], json!([]));
    }

    #[test]
    fn a_pour_is_narrow_where_two_tracks_leave_little_of_it() {
        // Two tracks with a gap of 0.3 to the pour, which is 0.25 wide there.
        let mut squeezed = draft(board(), at_least(0.3));
        track(&mut squeezed, "SDA", &[(0.0, -9.0), (0.0, -0.55)]);
        track(&mut squeezed, "SDA", &[(0.0, 9.0), (0.0, 0.55)]);
        assert_eq!(found(&squeezed), [(0.0, 0.0, 0.25)]);
        let wider = draft(squeezed.board.as_ref().clone(), at_least(0.24));
        assert_eq!(found(&wider), []);
    }

    #[test]
    fn a_narrow_place_that_was_there_says_so() {
        let mut old = draft(board(), at_least(0.2));
        track(&mut old, "GND", &[(8.11, 4.0), (9.0, 4.0)]);
        let mut draft = draft(old.board.as_ref().clone(), at_least(0.2));
        track(&mut draft, "GND", &[(8.11, -4.0), (9.0, -4.0)]);
        let refill = draft.refill();
        let necks = refill["necks"].as_array().unwrap();
        let mut said: Vec<(bool, bool)> = necks
            .iter()
            .map(|own| {
                let is_old = own["before"].as_bool().unwrap();
                (own["at"][1].as_f64().unwrap() > 0.0, is_old)
            })
            .collect();
        said.sort_unstable();
        assert_eq!(said, [(false, false), (true, true)]);
    }

    #[test]
    fn a_custom_rule_says_how_wide_a_pour_has_to_be() {
        let mut board = board();
        let mut second = pour("SCL", rectangle(Point::new(0.0, 0.0), 1.0, 1.0));
        second.priority = 1;
        board.pours.push(second);
        let limits = |rules: ClearanceRules| {
            let fills = refill(&board, &rules).fills;
            let mut limits: Vec<f64> = fills.iter().map(|own| own.limit(&board, &rules)).collect();
            limits.sort_by(f64::total_cmp);
            limits
        };
        assert_eq!(limits(at_least(0.2)), [0.2, 0.2]);
        let asks = least(Quantity::ConnectionWidth, 0.4, "A.NetName == 'GND'");
        assert_eq!(limits(with(at_least(0.2), vec![asks])), [0.2, 0.4]);
    }
}
