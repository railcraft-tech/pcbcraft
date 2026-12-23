//! Places on a sheet.

use std::ops::{Add, AddAssign, Neg, Sub};

/// KiCad's unit on a sheet is 0.1 µm.
pub const UNITS_PER_MM: f64 = 10_000.0;

/// Pins, wires, and labels sit on multiples of 1.27 mm.
pub const GRID: i64 = 12_700;

/// A length in millimetres as KiCad rounds it.
pub fn units(mm: f64) -> i64 {
    (mm * UNITS_PER_MM).round() as i64
}

pub fn mm(units: i64) -> f64 {
    units as f64 / UNITS_PER_MM
}

/// A point, or the way from one to another. y grows downward.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Spot {
    pub x: i64,
    pub y: i64,
}

impl Spot {
    pub const fn new(x: i64, y: i64) -> Self {
        Self { x, y }
    }

    pub fn from_mm(x: f64, y: f64) -> Self {
        Self::new(units(x), units(y))
    }

    pub fn mm(self) -> [f64; 2] {
        [mm(self.x), mm(self.y)]
    }

    pub fn times(self, factor: i64) -> Self {
        Self::new(self.x * factor, self.y * factor)
    }

    /// The nearest point of the grid.
    pub fn on_grid(self) -> Self {
        let near = |value: i64| (value + GRID / 2).div_euclid(GRID) * GRID;
        Self::new(near(self.x), near(self.y))
    }

    /// How long a wire with one bend is.
    pub fn along(self, other: Self) -> i64 {
        (self.x - other.x).abs() + (self.y - other.y).abs()
    }
}

impl Add for Spot {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl AddAssign for Spot {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl Sub for Spot {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        self + -other
    }
}

impl Neg for Spot {
    type Output = Self;

    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

/// One of the four directions on a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Way {
    Right,
    Up,
    Left,
    Down,
}

impl Way {
    pub const ALL: [Self; 4] = [Self::Right, Self::Up, Self::Left, Self::Down];

    /// The direction at a multiple of 90 degrees, counterclockwise from the right.
    pub fn at_angle(degrees: f64) -> Self {
        Self::ALL[(degrees / 90.0).round().rem_euclid(4.0) as usize]
    }

    pub fn degrees(self) -> i64 {
        self as i64 * 90
    }

    pub fn step(self) -> Spot {
        match self {
            Self::Right => Spot::new(1, 0),
            Self::Up => Spot::new(0, -1),
            Self::Left => Spot::new(-1, 0),
            Self::Down => Spot::new(0, 1),
        }
    }

    /// The direction of a step along one axis.
    pub fn of(step: Spot) -> Self {
        if step.x.abs() >= step.y.abs() {
            [Self::Left, Self::Right][usize::from(step.x >= 0)]
        } else {
            [Self::Up, Self::Down][usize::from(step.y >= 0)]
        }
    }

    pub fn back(self) -> Self {
        Self::ALL[(self as usize + 2) % 4]
    }

    pub fn is_horizontal(self) -> bool {
        matches!(self, Self::Right | Self::Left)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Up => "up",
            Self::Left => "left",
            Self::Down => "down",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mirror {
    /// Upside down.
    X,
    /// Left to right.
    Y,
}

/// How a symbol is turned: counterclockwise first, then mirrored. Two that look
/// the same are the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Turn {
    /// How many times by 90 degrees.
    quarters: u8,
    mirror: Option<Mirror>,
}

impl Turn {
    pub fn new(degrees: f64, mirror: Option<Mirror>) -> Self {
        let quarters = Way::at_angle(degrees) as u8;
        // Half a turn makes one mirror the other. KiCad writes the first of the
        // two ways here.
        let (quarters, mirror) = match (quarters, mirror) {
            (2, Some(Mirror::X)) => (0, Some(Mirror::Y)),
            (1..=3, Some(Mirror::Y)) => ((quarters + 2) % 4, Some(Mirror::X)),
            as_it_is => as_it_is,
        };
        Self { quarters, mirror }
    }

    pub fn degrees(self) -> i64 {
        i64::from(self.quarters) * 90
    }

    pub fn mirror(self) -> Option<Mirror> {
        self.mirror
    }

    /// The texts of the symbol are turned with it by 90 degrees.
    pub fn is_sideways(self) -> bool {
        self.quarters % 2 == 1
    }

    pub fn apply(self, spot: Spot) -> Spot {
        let turned = match self.quarters {
            0 => spot,
            1 => Spot::new(spot.y, -spot.x),
            2 => -spot,
            _ => Spot::new(-spot.y, spot.x),
        };
        match self.mirror {
            None => turned,
            Some(Mirror::X) => Spot::new(turned.x, -turned.y),
            Some(Mirror::Y) => Spot::new(-turned.x, turned.y),
        }
    }

    pub fn way(self, way: Way) -> Way {
        Way::of(self.apply(way.step()))
    }

    pub fn area(self, area: Area) -> Area {
        Area::between(self.apply(area.min), self.apply(area.max))
    }
}

/// A rectangle along the axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Area {
    pub min: Spot,
    pub max: Spot,
}

impl Area {
    pub fn between(one: Spot, other: Spot) -> Self {
        Self {
            min: Spot::new(one.x.min(other.x), one.y.min(other.y)),
            max: Spot::new(one.x.max(other.x), one.y.max(other.y)),
        }
    }

    pub fn around(spots: impl IntoIterator<Item = Spot>) -> Option<Self> {
        let areas = spots.into_iter().map(|spot| Self::between(spot, spot));
        areas.reduce(Self::with)
    }

    /// The smallest area that holds both.
    pub fn with(self, other: Self) -> Self {
        Self {
            min: Self::between(self.min, other.min).min,
            max: Self::between(self.max, other.max).max,
        }
    }

    pub fn grown(self, by: i64) -> Self {
        let by = Spot::new(by, by);
        Self {
            min: self.min - by,
            max: self.max + by,
        }
    }

    /// Turned by 90 degrees counterclockwise around zero.
    pub fn turned(self) -> Self {
        Turn::new(90.0, None).area(self)
    }

    pub fn moved(self, by: Spot) -> Self {
        Self {
            min: self.min + by,
            max: self.max + by,
        }
    }

    pub fn width(self) -> i64 {
        self.max.x - self.min.x
    }

    pub fn height(self) -> i64 {
        self.max.y - self.min.y
    }

    pub fn centre(self) -> Spot {
        Spot::new((self.min.x + self.max.x) / 2, (self.min.y + self.max.y) / 2)
    }

    /// What both have in common. The size is negative where they are apart.
    pub fn shared(self, other: Self) -> Self {
        Self {
            min: Spot::new(self.min.x.max(other.min.x), self.min.y.max(other.min.y)),
            max: Spot::new(self.max.x.min(other.max.x), self.max.y.min(other.max.y)),
        }
    }

    /// Whether a point is inside or on an edge.
    pub fn touches(self, spot: Spot) -> bool {
        let shared = self.shared(Self::between(spot, spot));
        shared.width() == 0 && shared.height() == 0
    }

    /// Whether they share more than an edge.
    pub fn overlaps(self, other: Self) -> bool {
        self.min.x < other.max.x
            && other.min.x < self.max.x
            && self.min.y < other.max.y
            && other.min.y < self.max.y
    }

    /// Whether a point is inside, not on an edge.
    pub fn holds(self, spot: Spot) -> bool {
        self.min.x < spot.x && spot.x < self.max.x && self.min.y < spot.y && spot.y < self.max.y
    }

    /// The free space between two areas. 0 when they touch or overlap.
    pub fn gap(self, other: Self) -> i64 {
        let apart = |min: i64, max: i64, other_min: i64, other_max: i64| {
            (other_min - max).max(min - other_max).max(0)
        };
        let x = apart(self.min.x, self.max.x, other.min.x, other.max.x);
        let y = apart(self.min.y, self.max.y, other.min.y, other.max.y);
        ((x as f64).hypot(y as f64)) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_symbol_turns_counterclockwise_before_it_is_mirrored() {
        let up = Spot::new(0, -3);
        let right = Spot::new(5, 0);
        let quarter = Turn::new(90.0, None);
        assert_eq!(quarter.apply(up), Spot::new(-3, 0));
        assert_eq!(quarter.apply(right), Spot::new(0, -5));
        assert_eq!(quarter.way(Way::Down), Way::Right);
        assert!(quarter.is_sideways());
        let mirrored = Turn::new(270.0, Some(Mirror::Y));
        assert_eq!(mirrored.apply(up), Spot::new(-3, 0));
        assert_eq!(mirrored.apply(right), Spot::new(0, 5));
        assert_eq!(Turn::new(0.0, Some(Mirror::X)).way(Way::Up), Way::Down);
        assert_eq!(Turn::new(-90.0, None).degrees(), 270);
    }

    #[test]
    fn a_turn_that_looks_like_another_is_the_same() {
        let turns = [None, Some(Mirror::X), Some(Mirror::Y)].map(|mirror| {
            [0, 90, 180, 270].map(|degrees| {
                let turn = Turn::new(f64::from(degrees), mirror);
                // As the words say it, without a look at what is the same.
                let plain = Turn {
                    quarters: (degrees / 90) as u8,
                    mirror,
                };
                let spot = Spot::new(1, 5);
                assert_eq!(turn.apply(spot), plain.apply(spot));
                turn
            })
        });
        let different: std::collections::HashSet<Turn> = turns.concat().into_iter().collect();
        assert_eq!(different.len(), 8);
        assert_eq!(turns[2][1], Turn::new(270.0, Some(Mirror::X)));
        assert_eq!(turns[1][2], Turn::new(0.0, Some(Mirror::Y)));
    }

    #[test]
    fn places_are_rounded_like_kicad_and_snap_to_the_grid() {
        assert_eq!(Spot::from_mm(1.27, -2.54), Spot::new(12_700, -25_400));
        assert_eq!(Spot::from_mm(100.3, -1.0).on_grid().mm(), [100.33, -1.27]);
        assert_eq!(Way::at_angle(270.0), Way::Down);
        assert_eq!(Way::Down.degrees(), 270);
        assert_eq!(Way::Up.back(), Way::Down);
    }

    #[test]
    fn areas_that_share_an_edge_do_not_overlap() {
        let area = |x, y| Area::between(Spot::new(x, y), Spot::new(x + 10, y + 10));
        assert!(area(0, 0).overlaps(area(9, 9)));
        assert!(!area(0, 0).overlaps(area(10, 0)));
        assert_eq!(area(0, 0).gap(area(13, 14)), 5);
        assert_eq!(area(0, 0).gap(area(5, 5)), 0);
        assert!(!area(0, 0).holds(Spot::new(0, 5)));
    }
}
