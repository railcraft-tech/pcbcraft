//! A box cut into bricks by lines in three directions, and what is asked about
//! it: where something flows from high to low, be it a current, heat, or the
//! flux of an electric field.

/// The corners of a brick, in the order in which a finite element has them.
const CORNERS: [[usize; 3]; 8] = [
    [0, 0, 0],
    [1, 0, 0],
    [1, 1, 0],
    [0, 1, 0],
    [0, 0, 1],
    [1, 0, 1],
    [1, 1, 1],
    [0, 1, 1],
];

#[derive(Debug, Clone, Default)]
pub struct Bricks {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub z: Vec<f64>,
    /// The body of each brick, from 1. In 0 there is nothing.
    pub body: Vec<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    West,
    East,
    South,
    North,
    Down,
    Up,
}

impl Side {
    pub const ALL: [Self; 6] = [
        Self::West,
        Self::East,
        Self::South,
        Self::North,
        Self::Down,
        Self::Up,
    ];

    /// Which of [`CORNERS`] it has.
    fn corners(self) -> [usize; 4] {
        match self {
            Self::West => [0, 3, 7, 4],
            Self::East => [1, 2, 6, 5],
            Self::South => [0, 1, 5, 4],
            Self::North => [3, 2, 6, 7],
            Self::Down => [0, 1, 2, 3],
            Self::Up => [4, 5, 6, 7],
        }
    }

    /// The axis across it, and whether it is the upper end.
    fn axis(self) -> (usize, bool) {
        match self {
            Self::West => (0, false),
            Self::East => (0, true),
            Self::South => (1, false),
            Self::North => (1, true),
            Self::Down => (2, false),
            Self::Up => (2, true),
        }
    }
}

/// One side of a brick, on which `edge` holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Face {
    pub brick: usize,
    pub side: Side,
    pub edge: u16,
}

/// What a body is made of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    /// How well it conducts, in SI units.
    pub conductivity: f64,
    /// What comes from each cubic metre of it.
    pub source: f64,
}

/// What holds on some faces. On all others nothing flows out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Edge {
    Fixed(f64),
    /// What flows in through each square metre.
    Flux(f64),
    /// Air at 0, which takes so much for each square metre and unit.
    Air(f64),
}

/// The question: where is it how high, when it flows through the bodies.
#[derive(Debug, Clone)]
pub struct Diffusion {
    pub bricks: Bricks,
    /// The first belongs to body 1.
    pub bodies: Vec<Body>,
    pub faces: Vec<Face>,
    pub edges: Vec<Edge>,
}

/// The corners that some brick has, numbered from 0.
#[derive(Debug, Clone)]
pub struct Nodes {
    /// For each crossing of three lines its number, or `u32::MAX`.
    number: Vec<u32>,
    /// The crossing of each number.
    crossing: Vec<usize>,
}

impl Bricks {
    pub fn new(x: Vec<f64>, y: Vec<f64>, z: Vec<f64>) -> Self {
        let mut own = Self {
            x,
            y,
            z,
            body: Vec::new(),
        };
        let [nx, ny, nz] = own.counts();
        own.body = vec![0; nx * ny * nz];
        own
    }

    /// How many bricks there are along each axis.
    pub fn counts(&self) -> [usize; 3] {
        [&self.x, &self.y, &self.z].map(|own| own.len().saturating_sub(1))
    }

    pub fn index(&self, at: [usize; 3]) -> usize {
        let [nx, ny, _] = self.counts();
        (at[2] * ny + at[1]) * nx + at[0]
    }

    pub fn place(&self, brick: usize) -> [usize; 3] {
        let [nx, ny, _] = self.counts();
        [brick % nx, brick / nx % ny, brick / nx / ny]
    }

    /// The edges of a brick in millimetres.
    pub fn size(&self, brick: usize) -> [f64; 3] {
        let at = self.place(brick);
        let along = |own: &[f64], index: usize| own[index + 1] - own[index];
        [
            along(&self.x, at[0]),
            along(&self.y, at[1]),
            along(&self.z, at[2]),
        ]
    }

    pub fn middle(&self, brick: usize) -> [f64; 3] {
        let at = self.place(brick);
        let along = |own: &[f64], index: usize| (own[index + 1] + own[index]) / 2.0;
        [
            along(&self.x, at[0]),
            along(&self.y, at[1]),
            along(&self.z, at[2]),
        ]
    }

    /// In cubic metres.
    pub fn volume(&self, brick: usize) -> f64 {
        self.size(brick).iter().product::<f64>() * 1e-9
    }

    /// Of a side, in square metres.
    pub fn area(&self, brick: usize, side: Side) -> f64 {
        let size = self.size(brick);
        let (axis, _) = side.axis();
        size.iter().product::<f64>() / size[axis] * 1e-6
    }

    /// The bricks that are something.
    pub fn filled(&self) -> impl Iterator<Item = usize> + '_ {
        let all = self.body.iter().enumerate();
        all.filter(|(_, body)| **body > 0).map(|(brick, _)| brick)
    }

    /// The brick on the other side of a side.
    pub fn beyond(&self, brick: usize, side: Side) -> Option<usize> {
        let mut at = self.place(brick);
        let (axis, is_upper) = side.axis();
        if is_upper {
            at[axis] += 1;
            (at[axis] < self.counts()[axis]).then(|| self.index(at))
        } else {
            at[axis] = at[axis].checked_sub(1)?;
            Some(self.index(at))
        }
    }

    fn crossing(&self, at: [usize; 3]) -> usize {
        (at[2] * self.y.len() + at[1]) * self.x.len() + at[0]
    }

    fn corners(&self, brick: usize) -> [usize; 8] {
        let at = self.place(brick);
        CORNERS.map(|own| self.crossing([at[0] + own[0], at[1] + own[1], at[2] + own[2]]))
    }

    pub fn nodes(&self) -> Nodes {
        let count = self.x.len() * self.y.len() * self.z.len();
        let mut number = vec![u32::MAX; count];
        for brick in self.filled() {
            for corner in self.corners(brick) {
                number[corner] = 0;
            }
        }
        let mut crossing = Vec::new();
        for (index, number) in number.iter_mut().enumerate() {
            if *number == 0 {
                *number = crossing.len() as u32;
                crossing.push(index);
            }
        }
        Nodes { number, crossing }
    }

    /// The numbers of the corners of a brick.
    pub fn brick_nodes(&self, nodes: &Nodes, brick: usize) -> [u32; 8] {
        self.corners(brick).map(|corner| nodes.number[corner])
    }

    pub fn face_nodes(&self, nodes: &Nodes, brick: usize, side: Side) -> [u32; 4] {
        let all = self.brick_nodes(nodes, brick);
        side.corners().map(|corner| all[corner])
    }

    /// Where a node is, in millimetres.
    pub fn node_place(&self, nodes: &Nodes, node: usize) -> [f64; 3] {
        let crossing = nodes.crossing[node];
        let (nx, ny) = (self.x.len(), self.y.len());
        [
            self.x[crossing % nx],
            self.y[crossing / nx % ny],
            self.z[crossing / nx / ny],
        ]
    }

    /// The mean of the square of the slope in a brick, for each square metre:
    /// times the conductivity it is what the flow turns into heat.
    pub fn slope_squared(&self, corners: [f64; 8], brick: usize) -> f64 {
        let size = self.size(brick).map(|own| own * 1e-3);
        // Two places along each axis find the integral exactly.
        let places = [0.5 - 0.5 / 3.0_f64.sqrt(), 0.5 + 0.5 / 3.0_f64.sqrt()];
        let mut sum = 0.0;
        for index in 0..8 {
            let at = [
                places[index & 1],
                places[index >> 1 & 1],
                places[index >> 2 & 1],
            ];
            for axis in 0..3 {
                let slope = CORNERS.iter().zip(corners).map(|(corner, value)| {
                    let share = (0..3).map(|own| match (own == axis, corner[own]) {
                        (true, 1) => 1.0 / size[own],
                        (true, _) => -1.0 / size[own],
                        (false, 1) => at[own],
                        (false, _) => 1.0 - at[own],
                    });
                    share.product::<f64>() * value
                });
                sum += slope.sum::<f64>().powi(2) / 8.0;
            }
        }
        sum
    }

    /// Takes away what does not hang together with a brick of `from`. Bricks
    /// that share only an edge do, because their corners are the same.
    pub fn keep_joined(&mut self, from: impl IntoIterator<Item = usize>) {
        let counts = self.counts();
        let mut is_joined = vec![false; self.body.len()];
        let mut next: Vec<usize> = Vec::new();
        for brick in from {
            if self.body[brick] > 0 && !std::mem::replace(&mut is_joined[brick], true) {
                next.push(brick);
            }
        }
        while let Some(brick) = next.pop() {
            let at = self.place(brick);
            let around =
                |axis: usize| at[axis].saturating_sub(1)..=(at[axis] + 1).min(counts[axis] - 1);
            for z in around(2) {
                for y in around(1) {
                    for x in around(0) {
                        let other = self.index([x, y, z]);
                        if self.body[other] > 0 && !std::mem::replace(&mut is_joined[other], true) {
                            next.push(other);
                        }
                    }
                }
            }
        }
        for (body, is_joined) in self.body.iter_mut().zip(is_joined) {
            if !is_joined {
                *body = 0;
            }
        }
    }
}

impl Nodes {
    pub fn len(&self) -> usize {
        self.crossing.len()
    }

    pub fn is_empty(&self) -> bool {
        self.crossing.is_empty()
    }
}

impl Diffusion {
    /// What flows in the bodies, added up: the conductivity times the square of
    /// the slope. For an electric field it is twice its energy, for a current
    /// the power.
    pub fn power(&self, values: &[f64]) -> f64 {
        let nodes = self.bricks.nodes();
        let bricks = self.bricks.filled();
        bricks
            .map(|brick| self.power_in(&nodes, values, brick))
            .sum()
    }

    /// The same in one brick.
    pub fn power_in(&self, nodes: &Nodes, values: &[f64], brick: usize) -> f64 {
        let corners = self.bricks.brick_nodes(nodes, brick);
        let corners = corners.map(|node| values[node as usize]);
        let body = self.bodies[usize::from(self.bricks.body[brick]) - 1];
        let slope = self.bricks.slope_squared(corners, brick);
        body.conductivity * slope * self.bricks.volume(brick)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bricks() -> Bricks {
        let mut own = Bricks::new(vec![0.0, 1.0, 3.0], vec![0.0, 2.0], vec![0.0, 1.0, 2.0]);
        own.body = vec![1, 0, 0, 1];
        own
    }

    #[test]
    fn only_corners_of_something_are_nodes() {
        let own = bricks();
        let nodes = own.nodes();
        // Two bricks that share one edge: 16 corners, 2 of them the same.
        assert_eq!(nodes.len(), 14);
        let of = own.brick_nodes(&nodes, 3);
        let at = own.node_place(&nodes, of[6] as usize);
        assert_eq!(at, [3.0, 2.0, 2.0]);
        assert_eq!(own.volume(3), 4e-9);
        assert_eq!(own.area(3, Side::East), 2e-6);
        assert_eq!(own.beyond(0, Side::Up), Some(2));
        assert_eq!(own.beyond(0, Side::West), None);
    }

    #[test]
    fn a_straight_slope_gives_its_square() {
        let own = bricks();
        let nodes = own.nodes();
        // 3 for each millimetre of x and 4 for each of z: 5 in all.
        let values: Vec<f64> = (0..nodes.len())
            .map(|node| {
                let at = own.node_place(&nodes, node);
                3.0 * at[0] + 4.0 * at[2]
            })
            .collect();
        let corners = own.brick_nodes(&nodes, 3).map(|node| values[node as usize]);
        let slope = own.slope_squared(corners, 3);
        assert!((slope - 25e6).abs() < 1.0, "{slope}");
        let whole = Diffusion {
            bricks: own,
            bodies: vec![Body {
                conductivity: 2.0,
                source: 0.0,
            }],
            faces: Vec::new(),
            edges: Vec::new(),
        };
        let power = whole.power(&values);
        assert!((power - 2.0 * 25e6 * 6e-9).abs() < 1e-6, "{power}");
    }

    #[test]
    fn what_hangs_alone_goes_away() {
        let mut own = Bricks::new(
            vec![0.0, 1.0, 2.0, 3.0, 4.0],
            vec![0.0, 1.0],
            vec![0.0, 1.0],
        );
        own.body = vec![1, 2, 0, 1];
        own.keep_joined([1]);
        assert_eq!(own.body, [1, 2, 0, 0]);
    }
}
