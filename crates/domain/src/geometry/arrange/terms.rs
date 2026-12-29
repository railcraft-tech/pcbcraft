//! What a layout is judged by: how long its connections are, whether its
//! wishes are met, and how far its pieces went.

use super::{distance, Dice, Layout, Point, Term, Window};

/// A price that is a sum of parts, each of which only some pieces have to do
/// with.
pub trait Parts: Clone + Send + Sync + 'static {
    fn count(&self) -> usize;
    /// The parts that change when a piece moves.
    fn of(&self, piece: usize) -> &[usize];
    fn price(&self, layout: &Layout, part: usize) -> f64;
    fn hint(&self, _layout: &Layout, _piece: usize, _dice: &mut Dice) -> Option<Point> {
        None
    }
}

/// The books of such a price.
#[derive(Debug, Clone)]
pub struct Sum<P> {
    parts: P,
    prices: Vec<f64>,
    /// What the last change made of some of them.
    before: Vec<(usize, f64)>,
}

impl<P: Parts> Sum<P> {
    pub fn new(parts: P) -> Self {
        Self {
            parts,
            prices: Vec::new(),
            before: Vec::new(),
        }
    }
}

impl<P: Parts> Term for Sum<P> {
    fn price(&mut self, layout: &Layout) -> f64 {
        let parts = 0..self.parts.count();
        self.prices.clear();
        self.prices
            .extend(parts.map(|part| self.parts.price(layout, part)));
        self.before.clear();
        self.prices.iter().sum()
    }

    fn change(&mut self, layout: &Layout, moved: &[usize]) -> f64 {
        self.before.clear();
        let mut more = 0.0;
        for &piece in moved {
            // A part of two of them is the same the second time.
            for &part in self.parts.of(piece) {
                let price = self.parts.price(layout, part);
                let before = std::mem::replace(&mut self.prices[part], price);
                self.before.push((part, before));
                more += price - before;
            }
        }
        more
    }

    fn undo(&mut self) {
        while let Some((part, price)) = self.before.pop() {
            self.prices[part] = price;
        }
    }

    fn hint(&self, layout: &Layout, piece: usize, dice: &mut Dice) -> Option<Point> {
        self.parts.hint(layout, piece, dice)
    }

    fn twin(&self) -> Box<dyn Term> {
        Box::new(self.clone())
    }
}

/// Which parts each piece has to do with, once each.
fn by_piece(pieces: usize, parts: impl Iterator<Item = Vec<usize>>) -> Vec<Vec<usize>> {
    let mut of = vec![Vec::new(); pieces];
    for (part, own) in parts.enumerate() {
        for piece in own {
            if of[piece].last() != Some(&part) {
                of[piece].push(part);
            }
        }
    }
    of
}

/// One of them, when there are any.
fn any<T: Copy>(of: &[T], dice: &mut Dice) -> Option<T> {
    (!of.is_empty()).then(|| of[dice.of(of.len())])
}

/// Where a piece is when one of its pins is at a point.
fn with_pin_at(layout: &Layout, (piece, pin): (usize, usize), to: Point) -> Point {
    let (at, pin) = (layout.spots[piece].at, layout.pin(piece, pin));
    Point::new(to.x + at.x - pin.x, to.y + at.y - pin.y)
}

/// Pins to be connected with each other, those of the pieces and others that
/// stay where they are.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// The price of a millimetre.
    pub weight: f64,
    /// A piece and one of its pins, those of a piece one after another.
    pub pins: Vec<(usize, usize)>,
    pub still: Vec<Point>,
}

impl Link {
    /// Half of the way around all of its pins.
    pub fn length(&self, layout: &Layout) -> f64 {
        self.around(self.still_around(), layout)
    }

    fn still_around(&self) -> Window {
        let mut window = NOWHERE;
        self.still.iter().for_each(|&pin| take(&mut window, pin));
        window
    }

    fn around(&self, mut window: Window, layout: &Layout) -> f64 {
        for &(piece, pin) in &self.pins {
            take(&mut window, layout.pin(piece, pin));
        }
        window.width() + window.height()
    }
}

const NOWHERE: Window = Window {
    x_min: f64::INFINITY,
    x_max: f64::NEG_INFINITY,
    y_min: f64::INFINITY,
    y_max: f64::NEG_INFINITY,
};

fn take(window: &mut Window, point: Point) {
    window.x_min = window.x_min.min(point.x);
    window.x_max = window.x_max.max(point.x);
    window.y_min = window.y_min.min(point.y);
    window.y_max = window.y_max.max(point.y);
}

/// The estimated length of the links.
#[derive(Debug, Clone)]
pub struct Connections {
    links: Vec<Link>,
    /// Around the pins that stay.
    still: Vec<Window>,
    of: Vec<Vec<usize>>,
}

impl Connections {
    /// Every link has at least one pin.
    pub fn new(links: Vec<Link>, pieces: usize) -> Self {
        let own = |link: &Link| link.pins.iter().map(|pin| pin.0).collect();
        Self {
            of: by_piece(pieces, links.iter().map(own)),
            still: links.iter().map(Link::still_around).collect(),
            links,
        }
    }
}

impl Parts for Connections {
    fn count(&self) -> usize {
        self.links.len()
    }

    fn of(&self, piece: usize) -> &[usize] {
        &self.of[piece]
    }

    fn price(&self, layout: &Layout, part: usize) -> f64 {
        let link = &self.links[part];
        link.weight * link.around(self.still[part], layout)
    }

    /// Beside another pin of one of its links.
    fn hint(&self, layout: &Layout, piece: usize, dice: &mut Dice) -> Option<Point> {
        let link = &self.links[any(&self.of[piece], dice)?];
        let pins = link.pins.iter().copied();
        let (own, others): (Vec<_>, Vec<_>) = pins.partition(|pin| pin.0 == piece);
        let others = others.iter().map(|&(piece, pin)| layout.pin(piece, pin));
        let others: Vec<Point> = others.chain(link.still.iter().copied()).collect();
        let to = any(&others, dice)?;
        Some(with_pin_at(layout, any(&own, dice)?, to))
    }
}

/// One end of a wish.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End {
    Still(Point),
    /// A piece and one of its pins.
    Pin(usize, usize),
}

impl End {
    fn at(self, layout: &Layout) -> Point {
        match self {
            Self::Still(at) => at,
            Self::Pin(piece, pin) => layout.pin(piece, pin),
        }
    }

    fn piece(self) -> Option<usize> {
        match self {
            Self::Still(_) => None,
            Self::Pin(piece, _) => Some(piece),
        }
    }
}

/// Two places that should be at most so far apart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wish {
    pub ends: [End; 2],
    pub within: f64,
    /// The price of a millimetre too many.
    pub weight: f64,
}

impl Wish {
    pub fn distance(&self, layout: &Layout) -> f64 {
        distance(self.ends[0].at(layout), self.ends[1].at(layout))
    }

    /// How much is missing.
    pub fn missing(&self, layout: &Layout) -> f64 {
        (self.distance(layout) - self.within).max(0.0)
    }
}

/// What is missing of the wishes.
#[derive(Debug, Clone)]
pub struct Wishes {
    wishes: Vec<Wish>,
    of: Vec<Vec<usize>>,
}

impl Wishes {
    pub fn new(wishes: Vec<Wish>, pieces: usize) -> Self {
        let own = |wish: &Wish| wish.ends.iter().filter_map(|end| end.piece()).collect();
        Self {
            of: by_piece(pieces, wishes.iter().map(own)),
            wishes,
        }
    }
}

impl Parts for Wishes {
    fn count(&self) -> usize {
        self.wishes.len()
    }

    fn of(&self, piece: usize) -> &[usize] {
        &self.of[piece]
    }

    fn price(&self, layout: &Layout, part: usize) -> f64 {
        let wish = &self.wishes[part];
        wish.weight * wish.missing(layout)
    }

    fn hint(&self, layout: &Layout, piece: usize, dice: &mut Dice) -> Option<Point> {
        let [one, other] = self.wishes[any(&self.of[piece], dice)?].ends;
        let (own, other) = match one.piece() == Some(piece) {
            true => (one, other),
            false => (other, one),
        };
        match own {
            End::Pin(_, pin) => Some(with_pin_at(layout, (piece, pin), other.at(layout))),
            End::Still(_) => None,
        }
    }
}

/// How far the pieces are from where they were. It keeps those in place that
/// nothing else speaks for.
#[derive(Debug, Clone)]
pub struct Stay {
    /// The price of a millimetre for each piece.
    weights: Vec<f64>,
    /// Each piece is a part.
    all: Vec<usize>,
}

impl Stay {
    pub fn new(weights: Vec<f64>) -> Self {
        Self {
            all: (0..weights.len()).collect(),
            weights,
        }
    }
}

impl Parts for Stay {
    fn count(&self) -> usize {
        self.all.len()
    }

    fn of(&self, piece: usize) -> &[usize] {
        std::slice::from_ref(&self.all[piece])
    }

    fn price(&self, layout: &Layout, part: usize) -> f64 {
        let start = layout.pieces[part].start.at;
        self.weights[part] * distance(start, layout.spots[part].at)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::tile;
    use super::super::Spot;
    use super::*;

    fn link(pins: &[(usize, usize)], still: &[(f64, f64)]) -> Link {
        Link {
            weight: 2.0,
            pins: pins.to_vec(),
            still: still.iter().map(|at| Point::new(at.0, at.1)).collect(),
        }
    }

    fn terms() -> Vec<Box<dyn Term>> {
        let links = vec![link(&[(0, 0), (1, 0)], &[]), link(&[(1, 0)], &[(5.0, 5.0)])];
        let wish = Wish {
            ends: [End::Pin(0, 0), End::Pin(2, 0)],
            within: 1.0,
            weight: 3.0,
        };
        vec![
            Box::new(Sum::new(Connections::new(links, 3))),
            Box::new(Sum::new(Wishes::new(vec![wish], 3))),
            Box::new(Sum::new(Stay::new(vec![1.0; 3]))),
        ]
    }

    #[test]
    fn a_connection_costs_half_of_the_way_around_its_pins() {
        let pieces = [tile(0.0, 0.0), tile(3.0, 4.0), tile(0.0, 2.0)];
        let layout = Layout::start(&pieces);
        let prices = terms()
            .iter_mut()
            .map(|term| term.price(&layout))
            .collect::<Vec<_>>();
        // 7 and 3 mm for 2 each, 1 mm too many for 3, and nothing moved.
        assert_eq!(prices, [20.0, 3.0, 0.0]);
    }

    #[test]
    fn changes_add_up_to_what_is_measured_anew_and_can_be_taken_back() {
        let pieces = [tile(0.0, 0.0), tile(3.0, 4.0), tile(0.0, 2.0)];
        let mut dice = Dice::new(1);
        for mut term in terms() {
            let mut layout = Layout::start(&pieces);
            let mut price = term.price(&layout);
            for _ in 0..200 {
                let before = layout.spots.clone();
                let moved = [dice.of(3), dice.of(3)];
                for piece in moved {
                    let at = Point::new(9.0 * dice.around(), 9.0 * dice.around());
                    layout.spots[piece] = Spot { at, pose: 0 };
                }
                let more = term.change(&layout, &moved);
                match dice.of(2) {
                    0 => price += more,
                    _ => {
                        term.undo();
                        layout.spots = before;
                    }
                }
                let anew = term.twin().price(&layout);
                assert!((price - anew).abs() < 1e-9, "{price} {anew}");
            }
        }
    }

    #[test]
    fn a_hint_leads_to_the_other_end() {
        let pieces = [tile(0.0, 0.0), tile(3.0, 4.0), tile(0.0, 2.0)];
        let layout = Layout::start(&pieces);
        let mut dice = Dice::new(1);
        let terms = terms();
        let beside = terms[0].hint(&layout, 0, &mut dice);
        assert_eq!(beside, Some(Point::new(3.0, 4.0)));
        let wished = terms[1].hint(&layout, 2, &mut dice);
        assert_eq!(wished, Some(Point::new(0.0, 0.0)));
        assert_eq!(terms[0].hint(&layout, 2, &mut dice), None);
    }
}
