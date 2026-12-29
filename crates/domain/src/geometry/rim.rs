//! An outline as a way around, which can be opened: where a line meets it, and
//! what is left of it when stretches are taken out. Lines stay lines, and arcs
//! stay arcs.

use super::*;

/// One line or arc of an outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub from: Point,
    pub to: Point,
    /// A point on it between the two. A line has none.
    pub mid: Option<Point>,
}

/// A place on a [`Rim`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub at: Point,
    /// The number of its piece, and how far along that piece it is, from 0 to 1.
    pub along: f64,
}

/// An outline as its pieces, one after the other and closed.
#[derive(Debug, Clone, PartialEq)]
pub struct Rim(Vec<Piece>);

/// Shorter pieces are only rounding.
const NOTHING_MM: f64 = 1e-6;

impl Piece {
    pub fn line(from: Point, to: Point) -> Self {
        let mid = None;
        Self { from, to, mid }
    }

    pub fn length(&self) -> f64 {
        match self.arc() {
            Some((_, radius, sweep)) => radius * sweep.abs(),
            None => distance(self.from, self.to),
        }
    }

    pub fn moved(&self, by: Point) -> Self {
        Self {
            from: add(self.from, by),
            to: add(self.to, by),
            mid: self.mid.map(|mid| add(mid, by)),
        }
    }

    /// The point at a share of the way.
    pub fn at(&self, share: f64) -> Point {
        match self.arc() {
            Some((center, radius, sweep)) => {
                let angle = angle_of(sub(self.from, center)) + sweep * share;
                let out = Point::new(radius * angle.cos(), radius * angle.sin());
                add(center, out)
            }
            None => add(self.from, scale(sub(self.to, self.from), share)),
        }
    }

    /// Centre, radius, and the angle that it turns through.
    fn arc(&self) -> Option<(Point, f64, f64)> {
        let mid = self.mid?;
        // Three points on a line are one.
        let (center, radius) = circle_through(self.from, mid, self.to)?;
        let sweep = signed_sweep(self.from, mid, self.to, center);
        Some((center, radius, sweep))
    }

    fn part(&self, from: f64, to: f64) -> Self {
        let end = |share: f64, own: Point| {
            let is_end = share <= 0.0 || share >= 1.0;
            if is_end {
                own
            } else {
                self.at(share)
            }
        };
        Self {
            from: end(from, self.from),
            to: end(to, self.to),
            mid: self.arc().map(|_| self.at((from + to) / 2.0)),
        }
    }

    pub fn window(&self) -> Window {
        let curve = match self.mid {
            Some(mid) => Curve::Arc { to: self.to, mid },
            None => Curve::Line { to: self.to },
        };
        outline_window(&Outline::Path(PathOutline {
            start: self.from,
            segments: vec![curve],
        }))
    }

    /// How far away a line from `origin` meets it, and at which share of it.
    fn hit(&self, origin: Point, toward: Point) -> Option<(f64, f64)> {
        let Some((center, radius, sweep)) = self.arc() else {
            let far = ray_segment(origin, toward, self.from, self.to)?;
            let at = add(origin, scale(toward, far));
            return Some((far, distance(self.from, at) / self.length()));
        };
        let start = angle_of(sub(self.from, center));
        let hits = ray_circle(origin, toward, center, radius).into_iter();
        let mut hits = hits.filter_map(|far| {
            let at = add(origin, scale(toward, far));
            let turned = signed_delta(angle_of(sub(at, center)) - start, sweep);
            let share = turned / sweep;
            (-1e-9..=1.0 + 1e-9)
                .contains(&share)
                .then(|| (far, share.clamp(0.0, 1.0)))
        });
        hits.next()
    }
}

impl Rim {
    pub fn of(outline: &Outline) -> Self {
        let path = match outline {
            Outline::Path(path) => path,
            Outline::Circle { center, radius } => {
                let [right, down, left, up] = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)]
                    .map(|(x, y)| add(*center, Point::new(x * radius, y * radius)));
                let half = |from, mid, to| Piece {
                    from,
                    to,
                    mid: Some(mid),
                };
                return Self(vec![half(right, down, left), half(left, up, right)]);
            }
        };
        let mut from = path.start;
        let mut pieces = Vec::with_capacity(path.segments.len());
        let closing = Curve::Line { to: path.start };
        for curve in path.segments.iter().chain([&closing]) {
            let (to, mid) = match *curve {
                Curve::Line { to } => (to, None),
                Curve::Arc { to, mid } => (to, Some(mid)),
            };
            let piece = Piece { from, to, mid };
            if piece.length() > NOTHING_MM {
                pieces.push(piece);
                from = to;
            }
        }
        // The hair that rounding left out before the first point.
        if let Some(last) = pieces.last_mut() {
            last.to = path.start;
        }
        Self(pieces)
    }

    pub fn pieces(&self) -> &[Piece] {
        &self.0
    }

    pub fn moved(&self, by: Point) -> Self {
        Self(self.0.iter().map(|piece| piece.moved(by)).collect())
    }

    /// Where a line from `origin` meets it first.
    pub fn hit(&self, origin: Point, toward: Point) -> Option<Spot> {
        let hits = self.0.iter().enumerate();
        let hits = hits.filter_map(|(index, piece)| {
            let (far, share) = piece.hit(origin, toward)?;
            let at = add(origin, scale(toward, far));
            let along = index as f64 + share;
            Some((far, Spot { at, along }))
        });
        let first = hits.min_by(|one, other| one.0.total_cmp(&other.0));
        first.map(|(_, spot)| spot)
    }

    /// The way from one place to another, in the direction of the outline.
    pub fn between(&self, from: f64, to: f64) -> Vec<Piece> {
        let count = self.0.len();
        let to = if to <= from { to + count as f64 } else { to };
        let mut found = Vec::new();
        let mut at = from;
        while at < to {
            let index = at.floor();
            let end = to.min(index + 1.0);
            let piece = self.0[index as usize % count].part(at - index, end - index);
            if piece.length() > NOTHING_MM {
                found.push(piece);
            }
            at = end;
        }
        found
    }

    /// What is left without these stretches, each given as from where to where in
    /// the direction of the outline. `None` when two of them lie on each other.
    pub fn without(&self, stretches: &[(f64, f64)]) -> Option<Vec<Piece>> {
        if stretches.is_empty() {
            return Some(self.0.clone());
        }
        let count = self.0.len() as f64;
        let mut stretches = stretches.to_vec();
        stretches.sort_by(|one, other| one.0.total_cmp(&other.0));
        let mut left = Vec::new();
        for (index, (from, to)) in stretches.iter().enumerate() {
            let next = stretches[(index + 1) % stretches.len()].0;
            let ahead = |place: f64| (place - from).rem_euclid(count);
            let is_alone = stretches.len() == 1;
            if !is_alone && ahead(*to) > ahead(next) {
                return None;
            }
            left.extend(self.between(*to, next));
        }
        Some(left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn length(pieces: &[Piece]) -> f64 {
        pieces.iter().map(Piece::length).sum()
    }

    fn near(one: f64, other: f64) -> bool {
        (one - other).abs() < 1e-6
    }

    #[test]
    fn a_line_meets_the_near_side_first() {
        let rim = Rim::of(&rectangle(point(10.0, 5.0), 20.0, 10.0));
        let below = rim.hit(point(4.0, 12.0), point(0.0, -1.0)).unwrap();
        assert_eq!(below.at, point(4.0, 10.0));
        assert!(rim.hit(point(-4.0, 12.0), point(0.0, -1.0)).is_none());
        // From the inside it is the frame of a hole.
        let inside = rim.hit(point(4.0, 5.0), point(1.0, 0.0)).unwrap();
        assert_eq!(inside.at, point(20.0, 5.0));
    }

    #[test]
    fn arcs_are_met_and_cut_as_arcs() {
        let circle = Outline::Circle {
            center: point(0.0, 0.0),
            radius: 10.0,
        };
        let rim = Rim::of(&circle);
        let up = point(0.0, -1.0);
        let [left, right] = [-3.0, 3.0].map(|x| rim.hit(point(x, 12.0), up).unwrap());
        let height = 91.0_f64.sqrt();
        assert!(near(left.at.y, height) && near(right.at.y, height));
        let ways = [(left, right), (right, left)].map(|(a, b)| rim.between(a.along, b.along));
        let mut lengths = ways.clone().map(|way| length(&way));
        lengths.sort_by(f64::total_cmp);
        let short = 2.0 * 0.3_f64.asin() * 10.0;
        assert!(near(lengths[0], short), "{lengths:?}");
        assert!(near(lengths[0] + lengths[1], std::f64::consts::TAU * 10.0));
        for piece in ways.iter().flatten() {
            let mid = piece.mid.expect("an arc");
            assert!(near(distance(mid, point(0.0, 0.0)), 10.0));
        }
    }

    #[test]
    fn what_is_left_joins_what_was_taken() {
        let rim = Rim::of(&round_rect(point(0.0, 0.0), 40.0, 20.0, 3.0, 0.0));
        let up = point(0.0, -1.0);
        let spots = [-8.0, -4.0, 5.0, 9.0].map(|x| rim.hit(point(x, 15.0), up).unwrap().along);
        let mut stretches = [(spots[1], spots[0]), (spots[3], spots[2])];
        let all = length(rim.pieces());
        for (from, to) in stretches {
            assert!(near(length(&rim.between(from, to)), 4.0));
        }
        let left = rim.without(&stretches).unwrap();
        assert!(near(length(&left), all - 8.0));
        // Two of the ends are free at each stretch, the others meet.
        let free = left.iter().filter(|piece| {
            let mut others = left.iter();
            !others.any(|other| distance(other.from, piece.to) < 1e-6)
        });
        assert_eq!(free.count(), 2);
        stretches[1] = (spots[1] - 0.01, spots[0]);
        assert_eq!(rim.without(&stretches), None);
        assert_eq!(rim.without(&[]).unwrap(), rim.pieces());
        let one = rim.without(&stretches[..1]).unwrap();
        assert!(near(length(&one), all - 4.0));
    }
}
