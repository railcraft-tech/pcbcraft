//! A cut across a track, and the impedance that its field has.

use crate::geometry::{
    middle_line, outline_area, outline_window, BoardGeometry, Point, Shape, Source, Window,
};

use super::copper::{is_copper, merged, spans};
use super::{
    lines, Body, Bricks, Diffusion, Edge, Face, Side, Sizes, Stack, AIR, MASK_BESIDE_MM, MASK_MM,
};
use crate::stackup::{Line, Track};

/// Copper further away than this from the middle of the cut does not count.
const FAR: f64 = 10.0;
/// Of the wave in a vacuum.
const VACUUM_OHMS: f64 = 376.730_313_668;
/// Acid takes more from the top of a track than from its foot: half a mil for
/// copper of 1 oz outside and 0.5 oz inside. A track with straight sides halfway
/// has the same field, so this is what each side loses.
const ETCHED_MM: f64 = 0.0127 / 4.0;
/// How deep the cut is. Nothing changes along the track, so any depth will do.
const DEPTH: f64 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// The track itself.
    Plus,
    /// The other track of a pair.
    Minus,
    /// All other copper. It stays at 0 V.
    Ground,
}

/// Copper on the cut, as distances from the middle of the track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
    pub layer: usize,
    pub from: f64,
    pub to: f64,
    pub owner: Owner,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    /// The layer of the track.
    pub layer: usize,
    pub strips: Vec<Strip>,
    /// How far it goes to each side of the middle.
    pub half: f64,
    /// From the track to the nearest other copper.
    pub gap: f64,
}

/// Where a track lies: a place on its middle line, and the direction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub at: Point,
    pub along: Point,
    pub layer: usize,
    /// Of the track.
    pub width: f64,
}

/// What the field of a cut says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impedance {
    /// Between the tracks of a pair, or else to the other copper.
    pub ohms: f64,
    /// What the wave sees of the insulation and the air together.
    pub epsilon: f64,
}

impl Cut {
    /// `None` when `plus` is not there, or when nothing else is near it, or when
    /// `minus` is not beside it.
    pub fn across(
        board: &BoardGeometry,
        stack: &Stack,
        place: Place,
        plus: &str,
        minus: Option<&str>,
    ) -> Option<Self> {
        let across = Point::new(-place.along.y, place.along.x);
        let start = Point::new(place.at.x - across.x * FAR, place.at.y - across.y * FAR);
        let end = Point::new(place.at.x + across.x * FAR, place.at.y + across.y * FAR);
        let window = Window {
            x_min: start.x.min(end.x) - 1e-3,
            x_max: start.x.max(end.x) + 1e-3,
            y_min: start.y.min(end.y) - 1e-3,
            y_max: start.y.max(end.y) + 1e-3,
        };
        // Its own copper, that of the partner, and all other for each layer.
        let mut found = vec![[Vec::new(), Vec::new(), Vec::new()]; stack.copper.len()];
        for (index, shape) in board.shapes.iter().enumerate() {
            if !is_copper(shape) || !board.shape_meets(index, window) {
                continue;
            }
            let Some(layer) = stack.layer(&shape.layer) else {
                continue;
            };
            let net = shape.net.as_deref();
            let owner = match net {
                Some(net) if net == plus => 0,
                Some(net) if Some(net) == minus => 1,
                _ => 2,
            };
            let own = spans(&shape.occupied, start, across, 2.0 * FAR);
            found[layer][owner].extend(own.into_iter().map(|(a, b)| (a - FAR, b - FAR)));
        }
        let mut strips = Vec::new();
        let mut signal = (0.0, 0.0);
        for (layer, own) in found.into_iter().enumerate() {
            let [own, partner, other] = own.map(merged);
            let mut add = |(from, to): (f64, f64), owner| {
                strips.push(Strip {
                    layer,
                    from,
                    to,
                    owner,
                });
            };
            // Other pieces of the same net are other places along the line, and
            // are not there.
            if layer == place.layer {
                let own = own
                    .into_iter()
                    .find(|(from, to)| *from < 0.0 && *to > 0.0)?;
                signal = own;
                add(own, Owner::Plus);
                if minus.is_some() {
                    let away = |own: &(f64, f64)| own.0.max(-own.1);
                    let near = partner.into_iter();
                    let near = near.min_by(|a, b| away(a).total_cmp(&away(b)))?;
                    signal = (signal.0.min(near.0), signal.1.max(near.1));
                    add(near, Owner::Minus);
                }
            }
            for own in other {
                add(own, Owner::Ground);
            }
        }
        Self::framed(stack, place.layer, strips, signal)
    }

    /// A line that is the same all along, with planes and ground that go on
    /// without an end. The stack has only the layers that it sees, and the
    /// track of an outer layer is on the front.
    pub fn of_line(line: &Line) -> Option<(Stack, Self)> {
        let (stack, layer) = Stack::of_line(line);
        let Track {
            width,
            gap,
            ground_gap,
        } = line.track;
        // The middle is that of the first track, as in a cut across a board.
        let (left, right) = (-width / 2.0, width / 2.0);
        let end = gap.map_or(right, |gap| right + gap + width);
        let strip = |layer, from, to, owner| Strip {
            layer,
            from,
            to,
            owner,
        };
        let mut strips = vec![strip(layer, left, right, Owner::Plus)];
        if gap.is_some() {
            strips.push(strip(layer, end - width, end, Owner::Minus));
        }
        if let Some(gap) = ground_gap {
            strips.push(strip(layer, -FAR, left - gap, Owner::Ground));
            strips.push(strip(layer, end + gap, FAR, Owner::Ground));
        }
        let planes = (0..stack.copper.len()).filter(|own| *own != layer);
        strips.extend(planes.map(|own| strip(own, -FAR, FAR, Owner::Ground)));
        let cut = Self::framed(&stack, layer, strips, (left, end))?;
        Some((stack, cut))
    }

    /// Cuts off what is too far from the signal, which goes from one end to the
    /// other, to have a say.
    fn framed(
        stack: &Stack,
        layer: usize,
        mut strips: Vec<Strip>,
        signal: (f64, f64),
    ) -> Option<Self> {
        let track = &stack.copper[layer];
        let signals = strips.iter().filter(|own| own.owner != Owner::Ground);
        let signals: Vec<Strip> = signals.copied().collect();
        let away = strips.iter().filter(|own| own.owner == Owner::Ground);
        let away = away.flat_map(|own| {
            let other = &stack.copper[own.layer];
            let up = (other.bottom - track.top)
                .max(track.bottom - other.top)
                .max(0.0);
            signals.iter().map(move |signal| {
                let beside = (own.from - signal.to).max(signal.from - own.to).max(0.0);
                up.hypot(beside)
            })
        });
        let gap = away.fold(f64::INFINITY, f64::min);
        if !gap.is_finite() {
            return None;
        }
        let half = signal.1.max(-signal.0) + (8.0 * gap).clamp(1.0, FAR);
        let half = half.min(FAR);
        strips.retain_mut(|own| {
            own.from = own.from.max(-half);
            own.to = own.to.min(half);
            own.to - own.from > 1e-6
        });
        Some(Self {
            layer,
            strips,
            half,
            gap,
        })
    }

    /// The layers with other copper above and below the middle of the track,
    /// nearest first.
    pub fn references(&self, stack: &Stack) -> Vec<usize> {
        let over = self.strips.iter().filter(|own| {
            own.owner == Owner::Ground && own.layer != self.layer && own.from < 0.0 && own.to > 0.0
        });
        let over: Vec<usize> = over.map(|own| own.layer).collect();
        let above = over.iter().copied().filter(|own| *own < self.layer).max();
        let below = over.iter().copied().filter(|own| *own > self.layer).min();
        let mut own: Vec<usize> = above.into_iter().chain(below).collect();
        let at = |layer: usize| stack.copper[layer].bottom;
        let away = |layer: &usize| (at(*layer) - at(self.layer)).abs();
        own.sort_by(|a, b| away(a).total_cmp(&away(b)));
        own
    }

    pub fn width(&self) -> f64 {
        self.strip(Owner::Plus).map_or(0.0, |own| own.to - own.from)
    }

    /// Between the tracks of a pair.
    pub fn between(&self) -> Option<f64> {
        let (plus, minus) = (self.strip(Owner::Plus)?, self.strip(Owner::Minus)?);
        Some((minus.from - plus.to).max(plus.from - minus.to))
    }

    fn strip(&self, owner: Owner) -> Option<&Strip> {
        self.strips.iter().find(|own| own.owner == owner)
    }

    /// Two cuts with the same key have the same field, but for a percent. A
    /// mirrored one does too. What is far away or behind a plane does not count.
    pub fn key(&self) -> String {
        let signals = self.strips.iter().filter(|own| own.owner != Owner::Ground);
        let (from, to) = signals.fold((0.0_f64, 0.0_f64), |ends, own| {
            (ends.0.min(own.from), ends.1.max(own.to))
        });
        let reach = 3.0 * self.gap.max(0.1);
        let window = (from - reach, to + reach);
        let covers =
            |own: &&Strip| own.owner == Owner::Ground && own.from <= window.0 && own.to >= window.1;
        let planes = self.strips.iter().filter(covers).map(|own| own.layer);
        let above = planes.clone().filter(|own| *own < self.layer).max();
        let below = planes.filter(|own| *own > self.layer).min();
        let step = (self.gap / 5.0).max(0.02);
        let near = self.strips.iter().filter_map(|own| {
            let is_behind = above.is_some_and(|plane| own.layer < plane)
                || below.is_some_and(|plane| own.layer > plane);
            let ends = (own.from.max(window.0), own.to.min(window.1));
            (!is_behind && ends.1 - ends.0 > step / 2.0).then_some((own, ends))
        });
        let near: Vec<(&Strip, (f64, f64))> = near.collect();
        let text = |sign: f64| {
            let own = near.iter().map(|(own, ends)| {
                let ends = (ends.0 * sign, ends.1 * sign);
                let step = if own.owner == Owner::Ground {
                    step
                } else {
                    0.01
                };
                let round = |x: f64| (x / step).round() as i64;
                let (from, to) = (round(ends.0.min(ends.1)), round(ends.0.max(ends.1)));
                format!("{} {:?} {from} {to}", own.layer, own.owner)
            });
            let mut own: Vec<String> = own.collect();
            own.sort();
            own.join("; ")
        };
        text(1.0).min(text(-1.0))
    }

    /// The track is part of something wider here: a pad, or another track.
    pub fn is_wider(&self, place: Place) -> bool {
        self.width() > place.width * 1.2
    }

    /// The copper that is left of what was drawn.
    fn etched(&self) -> Self {
        let mut own = self.clone();
        for strip in &mut own.strips {
            if strip.to - strip.from < 8.0 * ETCHED_MM {
                continue;
            }
            // At the end of the cut the copper goes on.
            if strip.from > -self.half {
                strip.from += ETCHED_MM;
            }
            if strip.to < self.half {
                strip.to -= ETCHED_MM;
            }
        }
        own
    }

    /// The field with the insulation of the board, and in a vacuum.
    pub fn questions(&self, stack: &Stack) -> [Diffusion; 2] {
        self.etched().fields(stack)
    }

    fn fields(&self, stack: &Stack) -> [Diffusion; 2] {
        let track = &stack.copper[self.layer];
        let width = self.width().min(self.between().unwrap_or(f64::INFINITY));
        let fine = (width.min(self.gap) / 20.0).clamp(0.002, 0.006);
        let sizes = |features: Vec<(f64, f64)>| Sizes {
            fine,
            coarse: 1.0,
            growth: 0.15,
            features,
        };
        let mut fixed = vec![-self.half, self.half];
        let mut near = Vec::new();
        for own in &self.strips {
            let ends = [own.from, own.to];
            fixed.extend(ends.iter().filter(|at| at.abs() < self.half));
            if own.owner != Owner::Ground {
                near.extend(ends.map(|at| (at, at)));
                // The solder mask on its sides.
                fixed.extend([own.from - MASK_MM, own.to + MASK_MM]);
            }
        }
        let x = lines(&fixed, &sizes(near), 1e-4);
        let air = (8.0 * self.gap).clamp(1.0, FAR);
        let (front, back) = (stack.top(), stack.copper[stack.copper.len() - 1].bottom);
        let mut fixed = vec![front + air, front + MASK_MM, back - MASK_MM, back - air];
        fixed.extend(stack.copper.iter().flat_map(|own| [own.bottom, own.top]));
        fixed.push(stack.copper[0].bottom + MASK_BESIDE_MM);
        fixed.push(stack.copper[stack.copper.len() - 1].top - MASK_BESIDE_MM);
        let z = lines(
            &fixed,
            &sizes(vec![(track.bottom, track.bottom), (track.top, track.top)]),
            1e-4,
        );
        let mut bricks = Bricks::new(x, vec![0.0, DEPTH], z);
        let mut kinds: Vec<f64> = Vec::new();
        let mut owners = vec![None; bricks.body.len()];
        for (brick, owner) in owners.iter_mut().enumerate() {
            let [x, _, z] = bricks.middle(brick);
            match self.what(stack, x, z) {
                Ok(epsilon) => {
                    let known = kinds.iter().position(|own| *own == epsilon);
                    let index = known.unwrap_or_else(|| {
                        kinds.push(epsilon);
                        kinds.len() - 1
                    });
                    bricks.body[brick] = index as u16 + 1;
                }
                Err(own) => *owner = Some(own),
            }
        }
        let mut faces = Vec::new();
        for brick in bricks.filled() {
            for side in [Side::West, Side::East, Side::Down, Side::Up] {
                let owner = bricks.beyond(brick, side).and_then(|own| owners[own]);
                if let Some(owner) = owner {
                    faces.push(Face {
                        brick,
                        side,
                        edge: owner as u16,
                    });
                }
            }
        }
        let own = |epsilon: &dyn Fn(f64) -> f64| Diffusion {
            bricks: bricks.clone(),
            bodies: kinds
                .iter()
                .map(|own| Body {
                    conductivity: epsilon(*own),
                    source: 0.0,
                })
                .collect(),
            faces: faces.clone(),
            // In the order of `Owner`.
            edges: vec![Edge::Fixed(1.0), Edge::Fixed(-1.0), Edge::Fixed(0.0)],
        };
        [own(&|epsilon| epsilon), own(&|_| 1.0)]
    }

    /// The permittivity at a place, or whose copper is there.
    fn what(&self, stack: &Stack, x: f64, z: f64) -> Result<f64, Owner> {
        let slab = stack.slabs.iter().find(|own| own.bottom < z && z < own.top);
        if let Some(slab) = slab {
            return Ok(slab.epsilon);
        }
        let layer = stack
            .copper
            .iter()
            .position(|own| own.bottom < z && z < own.top);
        let on = |layer: usize| self.strips.iter().filter(move |own| own.layer == layer);
        if let Some(layer) = layer {
            if let Some(own) = on(layer).find(|own| own.from < x && x < own.to) {
                return Err(own.owner);
            }
        }
        // Outside of the insulation: mask lies on it and around the copper.
        let last = stack.copper.len() - 1;
        let (outer, up) = match layer {
            Some(layer) if layer > 0 && layer < last => return Ok(stack.beside(layer)),
            Some(layer) => (layer, layer == 0),
            None => (if z > 0.0 { 0 } else { last }, z > 0.0),
        };
        let own = &stack.copper[outer];
        let (foot, head) = match up {
            true => (z - own.bottom, z - own.top),
            false => (own.top - z, own.bottom - z),
        };
        let is_near = |own: &Strip| own.from - MASK_MM < x && x < own.to + MASK_MM;
        let is_mask = foot < MASK_BESIDE_MM || head < MASK_MM && on(outer).any(is_near);
        Ok(if is_mask { stack.mask() } else { AIR })
    }

    /// The impedance from the values that the solver found for [`Cut::questions`].
    pub fn impedance(&self, questions: &[Diffusion; 2], values: [&[f64]; 2]) -> Impedance {
        let [filled, empty] = [0, 1].map(|index| questions[index].power(values[index]));
        let volts: f64 = if self.between().is_some() { 2.0 } else { 1.0 };
        Impedance {
            ohms: VACUUM_OHMS * volts * volts * DEPTH * 1e-3 / (filled * empty).sqrt(),
            epsilon: filled / empty,
        }
    }
}

/// The straight tracks of a net, as the middle, the direction, and the length of
/// pieces of about `step`. Also how long its arcs are.
pub fn places(
    board: &BoardGeometry,
    stack: &Stack,
    net: &str,
    step: f64,
) -> (Vec<(Place, f64)>, f64) {
    let mut own = Vec::new();
    let mut arcs = 0.0;
    for shape in tracks(board, net) {
        let Some(layer) = stack.layer(&shape.layer) else {
            continue;
        };
        let Some((from, to)) = middle_line(&shape.occupied) else {
            arcs += track_length(shape);
            continue;
        };
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let length = dx.hypot(dy);
        if length < 1e-6 {
            continue;
        }
        let count = (length / step).ceil().max(1.0);
        let width = width_of(shape);
        for index in 0..count as usize {
            let share = (index as f64 + 0.5) / count;
            let place = Place {
                at: Point::new(from.x + dx * share, from.y + dy * share),
                along: Point::new(dx / length, dy / length),
                layer,
                width,
            };
            own.push((place, length / count));
        }
    }
    (own, arcs)
}

fn tracks<'a>(board: &'a BoardGeometry, net: &'a str) -> impl Iterator<Item = &'a Shape> {
    let own = board.shapes.iter();
    own.filter(move |shape| shape.source == Source::Track && shape.net.as_deref() == Some(net))
}

/// Along the middle of a track or an arc.
fn track_length(shape: &Shape) -> f64 {
    if let Some((from, to)) = middle_line(&shape.occupied) {
        return (to.x - from.x).hypot(to.y - from.y);
    }
    // The area without the round ends.
    let width = width_of(shape);
    let round = std::f64::consts::PI * width * width / 4.0;
    ((outline_area(&shape.occupied).abs() - round) / width).max(0.0)
}

/// Of all tracks of a net.
pub fn length_of(board: &BoardGeometry, net: &str) -> f64 {
    tracks(board, net).map(track_length).sum()
}

fn width_of(shape: &Shape) -> f64 {
    let window = outline_window(&shape.occupied);
    let usual = || window.width().min(window.height());
    shape.width.unwrap_or_else(usual)
}

/// The narrowest and the widest track of a net.
pub fn widths(board: &BoardGeometry, net: &str) -> Option<(f64, f64)> {
    let widths = tracks(board, net).map(width_of);
    widths.fold(None, |own, width| match own {
        None => Some((width, width)),
        Some((least, most)) => Some((least.min(width), most.max(width))),
    })
}

#[cfg(test)]
mod tests {
    use super::super::copper::tests::{board, shape};
    use super::*;
    use crate::geometry::{
        rectangle, stadium, BoardFacts, Curve, Dielectric, Outline, PathOutline,
    };

    fn stack(own: &BoardGeometry, mm: f64) -> Stack {
        let facts = BoardFacts {
            dielectrics: vec![Dielectric {
                thickness_mm: mm,
                epsilon_r: Some(4.0),
            }],
            ..BoardFacts::default()
        };
        Stack::of(own, &facts).unwrap()
    }

    fn track(net: &str, y: f64) -> crate::geometry::Shape {
        let own = stadium(Point::new(0.0, y), Point::new(20.0, y), 0.3);
        shape(Source::Track, "F.Cu", net, own)
    }

    const HERE: Place = Place {
        at: Point { x: 10.0, y: 0.0 },
        along: Point { x: 1.0, y: 0.0 },
        layer: 0,
        width: 0.3,
    };

    #[test]
    fn a_cut_knows_the_track_the_partner_and_the_plane() {
        let plane = rectangle(Point::new(10.0, 0.0), 40.0, 40.0);
        let own = board(
            &["F.Cu", "B.Cu"],
            vec![
                track("P", 0.0),
                track("N", 0.5),
                track("P", 3.0),
                shape(Source::Zone, "B.Cu", "GND", plane),
            ],
        );
        let stack = stack(&own, 0.2);
        let cut = Cut::across(&own, &stack, HERE, "P", Some("N")).unwrap();
        // The other piece of P at 3 mm is not there.
        assert_eq!(cut.strips.len(), 3, "{cut:?}");
        assert!((cut.width() - 0.3).abs() < 1e-9);
        assert!((cut.between().unwrap() - 0.2).abs() < 1e-9);
        assert!((cut.gap - 0.2).abs() < 1e-9);
        assert_eq!(cut.references(&stack), [1]);
        let single = Cut::across(&own, &stack, HERE, "P", None).unwrap();
        assert_eq!(single.between(), None);
        assert!((single.gap - 0.2).abs() < 1e-9);
        let none = board(&["F.Cu", "B.Cu"], vec![track("P", 0.0)]);
        assert!(Cut::across(&none, &stack, HERE, "P", None).is_none());
    }

    #[test]
    fn a_mirrored_cut_has_the_same_key() {
        let plane = rectangle(Point::new(10.0, 0.0), 40.0, 40.0);
        let at = |y| {
            let plane = shape(Source::Zone, "B.Cu", "GND", plane.clone());
            let own = board(
                &["F.Cu", "B.Cu"],
                vec![track("P", 0.0), track("N", y), plane],
            );
            let stack = stack(&own, 0.2);
            Cut::across(&own, &stack, HERE, "P", Some("N"))
                .unwrap()
                .key()
        };
        assert_eq!(at(0.5), at(-0.5));
        assert_ne!(at(0.5), at(0.6));
    }

    #[test]
    fn far_copper_does_not_make_another_cut() {
        let with = |x: f64, layer: &str| {
            let plane = rectangle(Point::new(10.0, 0.0), 40.0, 40.0);
            let far = rectangle(Point::new(10.0, x + 1.0), 40.0, 2.0);
            let own = board(
                &["F.Cu", "In1.Cu", "B.Cu"],
                vec![
                    track("P", 0.0),
                    shape(Source::Zone, "In1.Cu", "GND", plane),
                    shape(Source::Zone, layer, "VCC", far),
                ],
            );
            let facts = BoardFacts {
                dielectrics: vec![
                    Dielectric {
                        thickness_mm: 0.2,
                        epsilon_r: Some(4.0)
                    };
                    2
                ],
                ..BoardFacts::default()
            };
            let stack = Stack::of(&own, &facts).unwrap();
            let cut = Cut::across(&own, &stack, HERE, "P", None).unwrap();
            assert!(!cut.is_wider(HERE));
            cut.key()
        };
        assert_eq!(with(3.0, "F.Cu"), with(4.0, "F.Cu"));
        assert_eq!(with(3.0, "F.Cu"), with(0.0, "B.Cu"));
        assert_ne!(with(3.0, "F.Cu"), with(0.3, "F.Cu"));
    }

    #[test]
    fn the_copper_is_left_out_of_the_field_and_holds_its_edges() {
        let plane = rectangle(Point::new(10.0, 0.0), 40.0, 40.0);
        let plane = shape(Source::Zone, "B.Cu", "GND", plane);
        let own = board(&["F.Cu", "B.Cu"], vec![track("P", 0.0), plane]);
        let stack = stack(&own, 0.2);
        let cut = Cut::across(&own, &stack, HERE, "P", None).unwrap();
        let [filled, empty] = cut.questions(&stack);
        let mut kinds: Vec<f64> = filled.bodies.iter().map(|own| own.conductivity).collect();
        kinds.sort_by(f64::total_cmp);
        assert_eq!(kinds, [1.0, 3.8, 4.0]);
        assert!(empty.bodies.iter().all(|own| own.conductivity == 1.0));
        let holds = |edge| {
            let own = filled.faces.iter().filter(move |face| face.edge == edge);
            own.map(|face| filled.bricks.area(face.brick, face.side))
                .sum::<f64>()
        };
        // The track all around: 0.3 mm without what the acid takes, and 0.035 mm,
        // twice, 0.1 mm deep.
        let around = 2.0 * (0.3 - 2.0 * ETCHED_MM + 0.035);
        assert!((holds(0) - around * 0.1e-6).abs() < 1e-12, "{}", holds(0));
        assert_eq!(holds(1), 0.0);
        assert!(holds(2) > 0.2e-6);
        let count = filled.bricks.filled().count();
        assert!((2_000..20_000).contains(&count), "{count}");
    }

    #[test]
    fn tracks_come_in_pieces_and_arcs_only_have_a_length() {
        // A quarter of a ring, 0.2 mm wide, 5 mm around the origin.
        let turn = |radius: f64, degrees: f64| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            Point::new(radius * cos, radius * sin)
        };
        let arc = Outline::Path(PathOutline {
            start: turn(4.9, 0.0),
            segments: vec![
                Curve::Line { to: turn(5.1, 0.0) },
                Curve::Arc {
                    to: turn(5.1, 90.0),
                    mid: turn(5.1, 45.0),
                },
                Curve::Line {
                    to: turn(4.9, 90.0),
                },
                Curve::Arc {
                    to: turn(4.9, 0.0),
                    mid: turn(4.9, 45.0),
                },
            ],
        });
        let mut arc = shape(Source::Track, "F.Cu", "P", arc);
        arc.width = Some(0.2);
        let own = board(&["F.Cu", "B.Cu"], vec![track("P", 0.0), arc]);
        let (pieces, arcs) = places(&own, &stack(&own, 0.2), "P", 5.0);
        assert_eq!(pieces.len(), 4);
        assert_eq!(pieces[0].0.at, Point::new(2.5, 0.0));
        assert!((arcs - 7.85).abs() < 0.3, "{arcs}");
        assert!((length_of(&own, "P") - 20.0 - arcs).abs() < 1e-9);
        assert_eq!(widths(&own, "P").map(|own| own.0), Some(0.2));
    }

    /// With the plates of a capacitor the answer is known.
    #[test]
    fn a_flat_field_gives_the_impedance_of_plates() {
        let cut = Cut {
            layer: 0,
            strips: vec![Strip {
                layer: 0,
                from: -0.5,
                to: 0.5,
                owner: Owner::Plus,
            }],
            half: 1.0,
            gap: 0.2,
        };
        let plates = |epsilon| {
            let mut bricks = Bricks::new(vec![0.0, 1.0], vec![0.0, DEPTH], vec![0.0, 0.2]);
            bricks.body = vec![1];
            Diffusion {
                bricks,
                bodies: vec![Body {
                    conductivity: epsilon,
                    source: 0.0,
                }],
                faces: Vec::new(),
                edges: Vec::new(),
            }
        };
        let values = [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
        let own = cut.impedance(&[plates(4.0), plates(1.0)], [&values, &values]);
        assert!((own.epsilon - 4.0).abs() < 1e-9);
        assert!((own.ohms - 376.73 * 0.2 / 2.0).abs() < 1e-2, "{own:?}");
    }
}
