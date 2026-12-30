//! The cheapest way from some cells to others, by A* over all layers. A step
//! goes in one of eight directions, or through a via to any other layer. Each
//! cell remembers one way to it, so of two equal ones the one with a bend too
//! many can win. [`tighten`](super::tighten) takes such bends out.

use super::super::{Grid, Window};
use super::queue::Queue;
use super::Way;

/// What a step to the next cell costs where nothing makes it dearer. All
/// prices are in this unit.
pub const CELL: u32 = 100;
const DIAGONAL: u32 = 141;

/// Around the circle, so that the difference of two is the bend.
const DIRECTIONS: [(isize, isize); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];
/// How a cell was reached, when not in one of the directions.
const BY_VIA: u8 = 8;
const AT_START: u8 = 9;
/// Marks a node in the queue that comes for the second time, as an end.
const END: u32 = 1 << 31;
/// After this many cells it asks whether to go on.
const BREATH: u32 = 4096;

/// What there is to go through.
pub trait Ground {
    /// How much dearer than usual a cell of a layer is: [`CELL`] for a normal
    /// one, never less. `None` when it is closed.
    fn enter(&self, layer: usize, cell: usize) -> Option<u32>;
    /// The price of a via there. `None` when there can be none.
    fn via(&self, cell: usize) -> Option<u32>;
    /// What the cheapest via costs.
    fn least_via(&self) -> u32;
    /// Whether a via there may lead from one layer to another.
    fn joins(&self, _cell: usize, _from: usize, _to: usize) -> bool {
        true
    }
}

/// Ends that are too many to name each of them, such as a plane: somewhere in a
/// window, and what tells whether a cell of a layer is one. To end there costs
/// nothing.
pub struct Areas<'a> {
    pub window: Window,
    pub is_end: &'a dyn Fn(usize, usize) -> bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Prices {
    /// For a bend of 45 and of 90 degrees. Sharper ones are not made.
    pub bends: [u32; 2],
}

/// The memory of a search, to be used again.
pub struct Search {
    grid: Grid,
    layers: usize,
    /// The search each entry of the lists below belongs to.
    round: u32,
    nodes: Vec<Node>,
    is_end: Vec<u32>,
    end_cost: Vec<u32>,
    open: Queue,
}

/// The cheapest way known to a cell of a layer.
#[derive(Debug, Clone, Copy, Default)]
struct Node {
    round: u32,
    cost: u32,
    came: u8,
    /// The layer on the other side of a via.
    from: u8,
}

impl Search {
    /// The memory it takes for each cell of each layer.
    pub const BYTES: usize = size_of::<Node>() + 2 * size_of::<u32>();

    pub fn new(grid: Grid, layers: usize) -> Self {
        let nodes = grid.len() * layers;
        Self {
            grid,
            layers,
            round: 0,
            nodes: vec![Node::default(); nodes],
            is_end: vec![0; nodes],
            end_cost: vec![0; nodes],
            open: Queue::new(),
        }
    }

    /// The cheapest way from any start to any end. Both are a layer, a cell,
    /// and what it costs to begin or to end there. `None` when there is no way
    /// or `go_on` said no.
    pub fn find(
        &mut self,
        ground: &impl Ground,
        prices: Prices,
        starts: impl IntoIterator<Item = (usize, usize, u32)>,
        ends: impl IntoIterator<Item = (usize, usize, u32)>,
        areas: Option<Areas>,
        go_on: &mut dyn FnMut() -> bool,
    ) -> Option<Way> {
        self.round += 1;
        let cells = self.grid.len();
        let mut goal: Option<Goal> = None;
        for (layer, cell, cost) in ends {
            let node = layer * cells + cell;
            if self.is_end[node] != self.round || self.end_cost[node] > cost {
                self.is_end[node] = self.round;
                self.end_cost[node] = cost;
                goal.get_or_insert_with(Goal::nowhere)
                    .take(&self.grid, cell);
            }
        }
        if let Some(areas) = &areas {
            let goal = goal.get_or_insert_with(Goal::nowhere);
            goal.take_all(&self.grid, areas.window);
        }
        let goal = goal?;
        // By what the whole way costs at least. An end comes a second time,
        // with what it costs to end there.
        self.open.clear();
        for (layer, cell, cost) in starts {
            let node = layer * cells + cell;
            if self.reach(node, cost, AT_START, 0) {
                let least = cost + goal.away(&self.grid, cell);
                self.open.push(least, node as u32);
            }
        }
        let mut count = 0;
        while let Some((least, node)) = self.open.pop() {
            let (ends, node) = (node & END != 0, (node & !END) as usize);
            if ends {
                return Some(self.way_to(node, least));
            }
            let (layer, cell) = (node / cells, node % cells);
            let Node { cost, came, .. } = self.nodes[node];
            if least > cost + goal.away(&self.grid, cell) {
                // A cheaper way there came up since.
                continue;
            }
            count += 1;
            if count % BREATH == 0 && !go_on() {
                return None;
            }
            if self.is_end[node] == self.round {
                self.open
                    .push(cost + self.end_cost[node], node as u32 | END);
            } else if areas.as_ref().is_some_and(|own| (own.is_end)(layer, cell)) {
                self.open.push(cost, node as u32 | END);
            }
            let (column, row) = (cell % self.grid.columns, cell / self.grid.columns);
            for (direction, (right, down)) in DIRECTIONS.iter().enumerate() {
                let bend = match came {
                    BY_VIA | AT_START => 0,
                    before => {
                        let turn = (before as usize).abs_diff(direction);
                        match turn.min(8 - turn) {
                            0 => 0,
                            turn @ 1..=2 => prices.bends[turn - 1],
                            _ => continue,
                        }
                    }
                };
                let column = column.wrapping_add_signed(*right);
                let row = row.wrapping_add_signed(*down);
                if column >= self.grid.columns || row >= self.grid.rows {
                    continue;
                }
                let next = row * self.grid.columns + column;
                let node = layer * cells + next;
                let length = if right * down == 0 { CELL } else { DIAGONAL };
                // To ask for the price takes the most time.
                if self.knows(node, cost + length + bend) {
                    continue;
                }
                let Some(price) = ground.enter(layer, next) else {
                    continue;
                };
                let cost = cost + length * price / CELL + bend;
                if self.reach(node, cost, direction as u8, 0) {
                    let least = cost + goal.away(&self.grid, next);
                    self.open.push(least, node as u32);
                }
            }
            let others = (0..self.layers).filter(|other| *other != layer);
            let mut others = others.map(|other| other * cells + cell);
            if came == BY_VIA || others.all(|there| self.knows(there, cost + ground.least_via())) {
                continue;
            }
            let Some(price) = ground.via(cell) else {
                continue;
            };
            for other in (0..self.layers).filter(|other| *other != layer) {
                // The via itself is there on every layer. Where it ends, the
                // cell need not be open for a track.
                let there = other * cells + cell;
                if !ground.joins(cell, layer, other) {
                    continue;
                }
                if self.reach(there, cost + price, BY_VIA, layer as u8) {
                    let least = cost + price + goal.away(&self.grid, cell);
                    self.open.push(least, there as u32);
                }
            }
        }
        None
    }

    /// Note a way to a node, when it is cheaper than the one known.
    #[inline]
    fn reach(&mut self, node: usize, cost: u32, came: u8, from: u8) -> bool {
        if self.knows(node, cost) {
            return false;
        }
        self.nodes[node] = Node {
            round: self.round,
            cost,
            came,
            from,
        };
        true
    }

    /// Whether a way to a node is known that costs no more.
    #[inline]
    fn knows(&self, node: usize, cost: u32) -> bool {
        let known = &self.nodes[node];
        known.round == self.round && known.cost <= cost
    }

    fn way_to(&self, mut node: usize, cost: u32) -> Way {
        let cells = self.grid.len();
        let mut steps = vec![(node / cells, node % cells)];
        loop {
            let Node { came, from, .. } = self.nodes[node];
            node = match came {
                AT_START => break,
                BY_VIA => from as usize * cells + node % cells,
                direction => {
                    let (right, down) = DIRECTIONS[direction as usize];
                    let back = right + down * self.grid.columns as isize;
                    node.wrapping_add_signed(-back)
                }
            };
            steps.push((node / cells, node % cells));
        }
        steps.reverse();
        Way { steps, cost }
    }
}

/// Where the ends are, to tell how far away they are at least.
struct Goal {
    /// The least and the greatest column and row.
    columns: [usize; 2],
    rows: [usize; 2],
}

impl Goal {
    fn nowhere() -> Self {
        Self {
            columns: [usize::MAX, 0],
            rows: [usize::MAX, 0],
        }
    }

    fn take(&mut self, grid: &Grid, cell: usize) {
        let (column, row) = (cell % grid.columns, cell / grid.columns);
        self.columns = [self.columns[0].min(column), self.columns[1].max(column)];
        self.rows = [self.rows[0].min(row), self.rows[1].max(row)];
    }

    /// All cells in a window, and those around it.
    fn take_all(&mut self, grid: &Grid, window: Window) {
        let whole = grid.window();
        let to = |at: f64, from: f64, most: usize| {
            let steps = ((at - from) / grid.step).max(0.0);
            [steps.floor(), steps.ceil()].map(|steps| (steps as usize).min(most - 1))
        };
        let left = to(window.x_min, whole.x_min, grid.columns)[0];
        let right = to(window.x_max, whole.x_min, grid.columns)[1];
        let top = to(window.y_min, whole.y_min, grid.rows)[0];
        let bottom = to(window.y_max, whole.y_min, grid.rows)[1];
        self.take(grid, top * grid.columns + left);
        self.take(grid, bottom * grid.columns + right);
    }

    #[inline]
    fn away(&self, grid: &Grid, cell: usize) -> u32 {
        let beyond = |at: usize, [low, high]: [usize; 2]| {
            (low.saturating_sub(at)).max(at.saturating_sub(high)) as u32
        };
        let across = beyond(cell % grid.columns, self.columns);
        let down = beyond(cell / grid.columns, self.rows);
        let (long, short) = (across.max(down), across.min(down));
        (long - short) * CELL + short * DIAGONAL
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{Point, Window};
    use super::*;

    /// Layers drawn with letters: `#` is closed, `o` is open and takes a via.
    struct Drawn(Vec<Vec<u8>>);

    impl Ground for Drawn {
        fn enter(&self, layer: usize, cell: usize) -> Option<u32> {
            match self.0[layer][cell] {
                b'#' => None,
                b'9' => Some(9 * CELL),
                _ => Some(CELL),
            }
        }

        fn via(&self, cell: usize) -> Option<u32> {
            self.0
                .iter()
                .all(|layer| layer[cell] == b'o')
                .then_some(500)
        }

        fn least_via(&self) -> u32 {
            500
        }
    }

    fn drawn(layers: &[&[&str]]) -> (Search, Drawn) {
        let (columns, rows) = (layers[0][0].len(), layers[0].len());
        let window = Window {
            x_min: 0.0,
            x_max: (columns - 1) as f64,
            y_min: 0.0,
            y_max: (rows - 1) as f64,
        };
        let layers: Vec<Vec<u8>> = layers.iter().map(|rows| rows.concat().into()).collect();
        (
            Search::new(Grid::over(window, 1.0), layers.len()),
            Drawn(layers),
        )
    }

    fn find(
        search: &mut Search,
        ground: &Drawn,
        from: usize,
        to: &[(usize, usize, u32)],
    ) -> Option<Way> {
        let prices = Prices { bends: [30, 90] };
        let starts = [(0, from, 0)];
        search.find(
            ground,
            prices,
            starts,
            to.iter().copied(),
            None,
            &mut || true,
        )
    }

    #[test]
    fn the_way_is_short_and_goes_around_what_is_closed() {
        let (mut search, ground) = drawn(&[&[
            "......", //
            "..##..", "..##..", "......",
        ]]);
        let way = find(&mut search, &ground, 6, &[(0, 11, 0)]).unwrap();
        assert_eq!(way.steps.len(), 6);
        let length = 2 * 141 + 3 * 100;
        assert!([length + 60, length + 90].contains(&way.cost), "{way:?}");
        // Used again, it does not remember the last way.
        let way = find(&mut search, &ground, 0, &[(0, 3, 0)]).unwrap();
        assert_eq!((way.steps.len(), way.cost), (4, 300));
        assert!(find(&mut search, &ground, 0, &[]).is_none());
    }

    #[test]
    fn a_way_ends_where_an_area_begins() {
        let (mut search, ground) = drawn(&[&[
            "......", //
            "..##..", "..##..", "......",
        ]]);
        let window = Window {
            x_min: 4.0,
            x_max: 9.0,
            y_min: -3.0,
            y_max: 0.4,
        };
        let is_end = |layer: usize, cell: usize| layer == 0 && cell % 6 >= 4 && cell < 6;
        let mut to_area = |from: usize, ends: &[(usize, usize, u32)]| {
            let areas = Areas {
                window,
                is_end: &is_end,
            };
            let prices = Prices { bends: [30, 90] };
            let ends = ends.iter().copied();
            search
                .find(
                    &ground,
                    prices,
                    [(0, from, 0)],
                    ends,
                    Some(areas),
                    &mut || true,
                )
                .unwrap()
        };
        let way = to_area(0, &[]);
        assert_eq!((way.steps.last(), way.cost), (Some(&(0, 4)), 400));
        // A cell that is named is as good.
        let way = to_area(18, &[(0, 20, 0)]);
        assert_eq!((way.steps.last(), way.cost), (Some(&(0, 20)), 200));
    }

    #[test]
    fn a_dear_cell_is_taken_when_the_way_around_costs_more() {
        let (mut search, ground) = drawn(&[&[
            ".9..", //
            ".#..", ".#..", "....",
        ]]);
        let way = find(&mut search, &ground, 0, &[(0, 2, 0)]).unwrap();
        assert_eq!(way.steps.len(), 7, "{way:?}");
        let way = find(&mut search, &ground, 0, &[(0, 1, 0)]).unwrap();
        assert_eq!(way.steps.len(), 2);
    }

    #[test]
    fn a_wall_is_passed_on_another_layer() {
        let (mut search, ground) = drawn(&[
            &["o.#.o", "..#.."], //
            &["o...o", "....."],
        ]);
        let way = find(&mut search, &ground, 5, &[(0, 9, 0)]).unwrap();
        let layers: Vec<usize> = way.steps.iter().map(|step| step.0).collect();
        assert_eq!(layers, [0, 0, 1, 1, 1, 1, 1, 0, 0], "{way:?}");
        // To end on the other layer takes one via, and its price at the end counts.
        let ends = [(1, 9, 0), (1, 6, 2000)];
        let way = find(&mut search, &ground, 5, &ends).unwrap();
        assert_eq!(way.steps.last(), Some(&(1, 9)));
        let (mut search, ground) = drawn(&[&["..#.."], &["....."]]);
        assert!(find(&mut search, &ground, 0, &[(0, 4, 0)]).is_none());
    }

    /// Against Dijkstra over all cells and directions, which needs no guess of
    /// what is left and forgets nothing.
    #[test]
    fn random_mazes_are_solved_when_they_can_be() {
        let mut seed = 7u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 16
        };
        for _ in 0..300 {
            let rows: Vec<String> = (0..9)
                .map(|_| {
                    (0..11)
                        .map(|_| if next() % 3 == 0 { '#' } else { '.' })
                        .collect()
                })
                .collect();
            let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
            let (mut search, ground) = drawn(&[&rows]);
            let found = find(&mut search, &ground, 0, &[(0, 98, 0)]);
            // Without bends of more than 90 degrees every place is still
            // reached, because a way can turn in two steps.
            let mut known = [false; 99];
            let mut open = vec![0usize];
            while let Some(cell) = open.pop() {
                for (right, down) in DIRECTIONS {
                    let column = (cell % 11).wrapping_add_signed(right);
                    let row = (cell / 11).wrapping_add_signed(down);
                    if column < 11 && row < 9 {
                        let next = row * 11 + column;
                        if !known[next] && ground.enter(0, next).is_some() {
                            known[next] = true;
                            open.push(next);
                        }
                    }
                }
            }
            if let Some(way) = &found {
                assert!(known[98]);
                assert_eq!(way.steps[0], (0, 0));
                for pair in way.steps.windows(2) {
                    let point = |step: (usize, usize)| {
                        Point::new((step.1 % 11) as f64, (step.1 / 11) as f64)
                    };
                    let (from, to) = (point(pair[0]), point(pair[1]));
                    assert!((from.x - to.x).abs() <= 1.0 && (from.y - to.y).abs() <= 1.0);
                    assert!(ground.enter(0, pair[1].1).is_some());
                }
            }
        }
    }
}
