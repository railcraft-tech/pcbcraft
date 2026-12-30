//! How wide the connection between two pieces of copper is.

use super::*;

/// Outlines this close to each other touch.
const TOUCH: f64 = 1e-6;
/// How fine the outlines are taken apart to see how far they reach, in
/// millimetres.
const FINE: f64 = 0.02;
/// Copper that reaches less than this into other copper only touches it.
const GRIP: f64 = 1e-4;

/// Where two pieces of copper are joined.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contact {
    /// The points where the outlines cross. All current from one piece to the
    /// other goes between them.
    pub ends: [Point; 2],
    /// The distance between them.
    pub width: f64,
}

impl Contact {
    fn between(from: Point, to: Point) -> Self {
        Self {
            ends: [from, to],
            width: distance(from, to),
        }
    }

    pub fn middle(&self) -> Point {
        scale(add(self.ends[0], self.ends[1]), 0.5)
    }
}

/// Whether two pieces of copper of one net are connected. Where a via or a track
/// only touches the side of the other one there is nothing to conduct, and KiCad
/// does not count that either.
pub fn is_joined(one: &Outline, other: &Outline) -> bool {
    let within = |one, other, reach| filled_separation(one, other).distance <= reach;
    match (slimmer(one), slimmer(other)) {
        (Some(slim), _) => within(&slim, other, GRIP),
        (None, Some(slim)) => within(one, &slim, GRIP),
        (None, None) => within(one, other, TOUCH),
    }
}

/// A via or a track without its edge. That is twice `GRIP`, because one that is
/// just inside other copper may be measured as up to `GRIP` away.
fn slimmer(outline: &Outline) -> Option<Outline> {
    let (from, to, radius) = match outline {
        Outline::Circle { center, radius } => (*center, *center, *radius),
        Outline::Path(path) => stadium_axis(path)?,
    };
    (radius > 2.0 * GRIP).then(|| stadium(from, to, 2.0 * radius - 4.0 * GRIP))
}

/// The connection of two outlines that overlap or touch, when it is narrower
/// than `least`. `None` too when one lies in the other, or sticks out of it by
/// no more than that: then there is nothing behind the narrow place. Copper
/// that is thinner than `least` itself is only asked for its own width.
pub fn contact(one: &Outline, other: &Outline, least: f64) -> Option<Contact> {
    let least = least.min(thickness(one)).min(thickness(other));
    if holds_disc(one, other, least) || holds_disc(other, one, least) {
        return None;
    }
    let crossings = crossings(one, other);
    let mut widest: Option<Contact> = None;
    for (index, from) in crossings.iter().enumerate() {
        for to in &crossings[index..] {
            let own = Contact::between(*from, *to);
            if widest.is_none_or(|widest| own.width > widest.width) {
                widest = Some(own);
            }
        }
    }
    let found = widest.or_else(|| {
        // They can touch without a crossing.
        let gap = boundary_gap(one, other);
        (gap.distance <= TOUCH).then(|| Contact::between(gap.at, gap.at))
    });
    let narrow = found.filter(|own| own.width < least)?;
    (sticks_out(one, other, least) && sticks_out(other, one, least)).then_some(narrow)
}

/// How wide a track is, or anything else at its middle.
pub fn thickness(outline: &Outline) -> f64 {
    let window = outline_window(outline);
    let middle = middle_line(outline).map_or(window.center(), |line| line.0);
    let dot = Outline::Circle {
        center: middle,
        radius: 0.0,
    };
    match contains(outline, middle) {
        true => 2.0 * boundary_gap(&dot, outline).distance,
        false => window.width().min(window.height()),
    }
}

/// Whether a disc as large as `least` is in both, at the middle of `one` or at
/// an end of its middle line. Tracks that share an end are joined like that,
/// and so are most tracks and pads.
fn holds_disc(one: &Outline, other: &Outline, least: f64) -> bool {
    // Rounding must not make a track too narrow for itself.
    let disc = |center: Point| Outline::Circle {
        center,
        radius: least / 2.0 - 1e-3,
    };
    let is_in = |outline: &Outline, center: Point| {
        contains(outline, center) && boundary_gap(&disc(center), outline).distance > 0.0
    };
    let (from, to) = middle_line(one).unwrap_or_else(|| {
        let middle = outline_window(one).center();
        (middle, middle)
    });
    [from, to]
        .into_iter()
        .any(|end| is_in(one, end) && is_in(other, end))
}

/// Whether some of an outline is farther than `least` from another.
fn sticks_out(one: &Outline, other: &Outline, least: f64) -> bool {
    let far = |center: Point| {
        let dot = Outline::Circle {
            center,
            radius: 0.0,
        };
        filled_separation(&dot, other).distance > least
    };
    sample_outline(one, FINE).into_iter().any(far)
}

/// A straight line or a part of a circle.
enum Side {
    Line(Point, Point),
    Arc((Point, f64), Option<[Point; 3]>),
}

fn sides(outline: &Outline) -> Vec<(Side, Window)> {
    let path = match outline {
        Outline::Circle { center, radius } => {
            let whole = Side::Arc((*center, *radius), None);
            return vec![(whole, outline_window(outline))];
        }
        Outline::Path(path) => path,
    };
    let sides = curves(path).map(|(start, curve)| {
        let side = match curve {
            Curve::Line { to } => Side::Line(start, *to),
            Curve::Arc { to, mid } => match circle_through(start, *mid, *to) {
                Some(circle) => Side::Arc(circle, Some([start, *mid, *to])),
                None => Side::Line(start, *to),
            },
        };
        (side, curve_box(start, curve))
    });
    sides.collect()
}

fn is_on(side: &Side, at: Point) -> bool {
    match side {
        Side::Line(from, to) => distance_to_segment(at, *from, *to) <= TOUCH,
        Side::Arc(_, None) => true,
        Side::Arc((center, _), Some([start, mid, end])) => on_arc(*start, *mid, *end, *center, at),
    }
}

/// The points where the lines around two outlines cross.
pub fn crossings(one: &Outline, other: &Outline) -> Vec<Point> {
    let others = sides(other);
    let mut found = Vec::new();
    for (side, window) in sides(one) {
        for (across, near) in &others {
            if window_gap(window, *near) > TOUCH {
                continue;
            }
            let points = match (&side, across) {
                (Side::Line(a, b), Side::Line(c, d)) => line_line((*a, *b), (*c, *d)),
                (Side::Line(a, b), Side::Arc(circle, _))
                | (Side::Arc(circle, _), Side::Line(a, b)) => {
                    line_circle(*a, *b, circle.0, circle.1)
                }
                (Side::Arc(circle, _), Side::Arc(round, _)) => circle_circle(*circle, *round),
            };
            let on_both = points.into_iter();
            found.extend(on_both.filter(|at| is_on(&side, *at) && is_on(across, *at)));
        }
    }
    found
}

/// Where two lines that are not parallel meet, however long they are.
fn line_line((a, b): (Point, Point), (c, d): (Point, Point)) -> Vec<Point> {
    let (way, across) = (sub(b, a), sub(d, c));
    let turn = way.x * across.y - way.y * across.x;
    if turn.abs() < 1e-12 {
        return Vec::new();
    }
    let from = sub(c, a);
    let share = (from.x * across.y - from.y * across.x) / turn;
    vec![add(a, scale(way, share))]
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAST: f64 = 0.15;

    fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn via(x: f64, y: f64) -> Outline {
        Outline::Circle {
            center: at(x, y),
            radius: 0.3,
        }
    }

    fn track(from: (f64, f64), to: (f64, f64)) -> Outline {
        stadium(at(from.0, from.1), at(to.0, to.1), 0.2)
    }

    fn width(one: &Outline, other: &Outline) -> Option<f64> {
        let found = contact(one, other, LEAST);
        let turned = contact(other, one, LEAST);
        assert_eq!(found.map(|own| own.width), turned.map(|own| own.width));
        found.map(|own| (own.width * 1000.0).round() / 1000.0)
    }

    #[test]
    fn a_shallow_contact_is_as_wide_as_the_outlines_are_apart_where_they_cross() {
        let pad = rectangle(at(0.0, 0.0), 1.0, 1.0);
        assert_eq!(width(&via(0.8, 0.0), &pad), Some(0.0));
        // 2 * sqrt(0.3² - 0.295²)
        assert_eq!(width(&via(0.795, 0.0), &pad), Some(0.109));
        assert_eq!(width(&via(0.75, 0.0), &pad), None);
        assert_eq!(width(&via(0.81, 0.0), &pad), None, "they do not touch");
        // A track that ends at the corner, coming from outside.
        assert_eq!(width(&track((0.4, 0.4), (2.0, 2.0)), &pad), None);
        assert_eq!(width(&track((0.5, 0.5), (2.0, 2.0)), &pad), Some(0.141));
        assert_eq!(width(&track((0.55, 0.55), (2.0, 2.0)), &pad), Some(0.052));
        // Past the side of a via.
        assert_eq!(
            width(&track((-1.0, 0.4), (1.0, 0.4)), &via(0.0, 0.0)),
            Some(0.0)
        );
        assert_eq!(width(&track((-1.0, 0.3), (1.0, 0.3)), &via(0.0, 0.0)), None);
    }

    #[test]
    fn what_only_touches_the_side_is_not_joined() {
        let pad = rectangle(at(0.0, 0.0), 1.0, 1.0);
        for (x, joined) in [(0.75, true), (0.799, true), (0.8, false), (0.81, false)] {
            assert_eq!(is_joined(&via(x, 0.0), &pad), joined, "via at {x}");
            assert_eq!(is_joined(&pad, &via(x, 0.0)), joined, "pad and via at {x}");
        }
        assert!(is_joined(&via(0.0, 0.0), &pad), "one lies in the other");
        assert!(is_joined(&via(0.0, 0.0), &via(0.0, 0.0)));
        for cut in [1e-4, 1.5e-4, 2e-4, 2.5e-4, 3e-4] {
            let inner = stadium(at(0.0, 0.0), at(0.0, 0.0), 0.6 - 2.0 * cut);
            assert!(is_joined(&via(0.0, 0.0), &inner), "{cut} smaller");
            assert!(is_joined(&inner, &via(0.0, 0.0)), "{cut} smaller");
        }
        // The end of a track, and its side.
        let ends = |x| track((x, 0.0), (3.0, 0.0));
        assert!(is_joined(&ends(0.59), &pad));
        assert!(!is_joined(&ends(0.6), &pad));
        assert!(!is_joined(&track((-2.0, 0.6), (2.0, 0.6)), &pad));
        // Two pads are measured as they are.
        assert!(is_joined(&pad, &rectangle(at(1.0, 0.0), 1.0, 1.0)));
    }

    #[test]
    fn tracks_that_share_an_end_or_cross_are_joined_well() {
        let one = track((0.0, 0.0), (1.0, 0.0));
        for (x, y) in [(2.0, 0.0), (1.0, 1.0), (0.1, 0.1), (0.0, 0.0), (0.2, 0.01)] {
            assert_eq!(width(&one, &track((1.0, 0.0), (x, y))), None, "{x} {y}");
        }
        assert_eq!(width(&one, &track((0.5, -1.0), (0.5, 1.0))), None);
        assert_eq!(width(&one, &track((0.5, 0.0), (0.5, 1.0))), None);
        assert_eq!(width(&one, &via(1.0, 0.0)), None);
        // Narrow tracks are not wider where they meet.
        let narrow = |x, y| stadium(at(1.0, 0.0), at(x, y), 0.1);
        assert_eq!(width(&narrow(0.0, 0.0), &narrow(2.0, 1.0)), None);
        // One that lies in the other, or sticks out of it by next to nothing.
        let pad = rectangle(at(0.5, 0.0), 1.18, 1.0);
        assert_eq!(width(&one, &pad), None);
    }
}
