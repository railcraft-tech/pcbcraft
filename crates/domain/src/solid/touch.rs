//! Whether two solids go through each other, and how close they come.

use super::{Tree, Vector};

/// Solids that go into each other by less than this only touch. KiCad's
/// triangles are up to 0.014 mm off a round face, on each of the two.
pub const ROUGH_MM: f64 = 0.03;
/// Corners that are looked at when two surfaces do not meet. One solid is then
/// inside the other with every body that it has, or beside it.
const LOOKED_AT: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Meeting {
    /// 0 when they touch or go through each other.
    pub distance_mm: f64,
    /// How far the first one is in the other, or the other in it, at the deepest
    /// place that is known. 0 when they only touch.
    pub depth_mm: f64,
    /// The places on the first and on the second solid: the closest ones, or
    /// from the deepest place inside to where it is closest to the outside.
    pub at: [Vector; 2],
    /// The triangles these places are on.
    pub triangles: [usize; 2],
}

/// How close two solids come. None when they are farther apart than `within`.
pub fn meet(one: &Tree, two: &Tree, within: f64) -> Option<Meeting> {
    let near = one.nearest(two, within);
    let meets = near.is_some_and(|near| near.distance <= 0.0);
    let deepest = [
        sunk(one, two, meets),
        sunk(two, one, meets).map(Meeting::turned_round),
    ];
    let deepest = deepest.into_iter().flatten();
    let deepest = deepest.max_by(|a, b| a.depth_mm.total_cmp(&b.depth_mm));
    deepest
        .filter(|own| own.depth_mm > ROUGH_MM)
        .or(near.map(|near| Meeting {
            distance_mm: near.distance,
            depth_mm: 0.0,
            at: near.at,
            triangles: near.triangles,
        }))
}

impl Meeting {
    pub fn is_through(&self) -> bool {
        self.depth_mm > 0.0
    }

    fn turned_round(mut self) -> Self {
        self.at.reverse();
        self.triangles.reverse();
        self
    }
}

/// The deepest place of `own` that is inside of `other`: a corner, or the middle
/// of an edge between two faces that it goes through.
fn sunk(own: &Tree, other: &Tree, meets: bool) -> Option<Meeting> {
    let around = other.extent()?;
    if own.extent()?.gap(&around) > 0.0 {
        return None;
    }
    let solid = &own.solid;
    let mut best: Option<Meeting> = None;
    let mut look = |place: Vector, triangle: usize| {
        if !around.contains(place) {
            return;
        }
        // Asked first, because it is cheaper than whether the place is inside.
        let Some(near) = other.closest(place) else {
            return;
        };
        let is_deeper = best.is_none_or(|best| near.distance > best.depth_mm);
        if is_deeper && other.holds(place) {
            best = Some(Meeting {
                distance_mm: 0.0,
                depth_mm: near.distance,
                at: near.at,
                triangles: [triangle, near.triangles[1]],
            });
        }
    };
    let step = match meets {
        true => 1,
        false => solid.triangles.len().div_ceil(LOOKED_AT),
    };
    for triangle in (0..solid.triangles.len()).step_by(step.max(1)) {
        let corners = solid.corners(triangle);
        look(corners[0], triangle);
        if !meets {
            continue;
        }
        look(corners[1], triangle);
        look(corners[2], triangle);
        for (from, to) in [(0, 1), (1, 2), (2, 0)] {
            let (from, to) = (corners[from], corners[to]);
            let mut places = other.crossings(from, to);
            if places.is_empty() {
                continue;
            }
            places.extend([0.0, 1.0]);
            places.sort_by(f64::total_cmp);
            for pair in places.windows(2) {
                look(from + (to - from) * ((pair[0] + pair[1]) / 2.0), triangle);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::super::tests::block;
    use super::super::Solid;
    use super::*;

    fn met(one: Solid, two: Solid) -> Meeting {
        meet(&Tree::new(one), &Tree::new(two), 5.0).expect("they are close")
    }

    fn is(own: f64, wanted: f64) -> bool {
        (own - wanted).abs() < 1e-9
    }

    #[test]
    fn a_board_on_a_ledge_touches_it_and_goes_not_through() {
        let board = || block([0.0, 0.0, -1.6], [30.0, 20.0, 1.6]);
        let ledge = |top: f64| block([-2.0, -2.0, top - 5.0], [4.0, 40.0, 5.0]);
        let lying = met(board(), ledge(-1.6));
        assert!(is(lying.distance_mm, 0.0) && !lying.is_through());
        let above = met(board(), ledge(-1.9));
        assert!(is(above.distance_mm, 0.3) && !above.is_through());
        let sunk = met(board(), ledge(-1.4));
        assert!(is(sunk.depth_mm, 0.2) && is(sunk.distance_mm, 0.0));
        // What the roundness of a drawing can do is not called a collision.
        assert!(!met(board(), ledge(-1.58)).is_through());
    }

    #[test]
    fn a_pin_through_a_wall_is_found_though_no_corner_is_in_it() {
        let pin = block([5.0, 5.0, -6.0], [0.6, 0.6, 12.0]);
        let wall = block([0.0, 0.0, -3.0], [20.0, 20.0, 2.0]);
        let through = met(pin.clone(), wall.clone());
        assert!(through.is_through(), "{through:?}");
        // It is told from both sides, with the places in the same order.
        let other = met(wall, pin);
        assert!(is(other.depth_mm, through.depth_mm));
        assert!((-3.0..=-1.0).contains(&through.at[0].z));
    }

    #[test]
    fn a_part_inside_a_solid_block_is_through_and_one_in_a_hollow_is_not() {
        let part = || block([4.0, 4.0, 4.0], [2.0, 2.0, 2.0]);
        let inside = met(part(), block([0.0; 3], [10.0; 3]));
        assert!(is(inside.depth_mm, 4.0), "{inside:?}");
        let mut case = block([0.0; 3], [10.0; 3]);
        let mut hollow = block([1.0; 3], [8.0; 3]);
        hollow.triangles.iter_mut().for_each(|own| own.swap(0, 1));
        case.add(&hollow);
        let beside = met(part(), case);
        assert!(!beside.is_through() && is(beside.distance_mm, 3.0));
    }

    #[test]
    fn what_is_too_far_away_is_not_told() {
        let one = Tree::new(block([0.0; 3], [1.0; 3]));
        let two = Tree::new(block([9.0, 0.0, 0.0], [1.0; 3]));
        assert_eq!(meet(&one, &two, 5.0), None);
        assert!(meet(&one, &Tree::new(Solid::default()), 5.0).is_none());
        assert!(is(meet(&one, &two, 9.0).unwrap().distance_mm, 8.0));
    }
}
