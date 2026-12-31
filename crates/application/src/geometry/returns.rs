//! The way back of a signal. Where one goes to a layer with another plane beside
//! it, the current of its return has to get over too: through a via near by when
//! both planes are the same net, and through a capacitor when they are not. The
//! rule is here once, for the test of a board, for the router, and for the vias
//! that a draft adds. Router and draft lay vias of ground. A capacitor that is
//! missing only the test names, because it takes a part from the schematic.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pcbcraft_domain::geometry::{
    distance, filled_separation, outline_area, outline_window, BoardGeometry, Change,
    GeometryError, Outline, PadForm, Point, Shape, Source,
};
use pcbcraft_domain::net::roles::{is_ground, is_power};
use serde_json::{json, Value};

use super::check::{near, place, Candidate};
use super::draft::{change_of, point_json, Draft};
use super::dump::round_mm;
use super::outline_index::Segments;
use super::planes::covered;
use super::stitch::{StitchOptions, StitchTo};

/// A copper layer at least this full of ground or power pour is a plane.
pub(crate) const PLANE_FILL: f64 = 0.25;
/// Copper this near to a via touches it.
const TOUCH_MM: f64 = 0.01;
/// A plane is there for a via when it comes this near to its copper: the via
/// goes through a hole in it, and its track leads on above the plane.
const PLANE_NEAR_MM: f64 = 1.0;
/// A plane this many times as far away as the one on the other side carries less
/// than a third of the current of the return, and does not count.
const FARTHER: f64 = 2.0;
/// How near a via of ground has to be when nobody says it.
pub(crate) const NEAR_MM: f64 = 1.0;
/// A new via of ground is this much nearer than it has to be, so that rounding
/// does not count.
const SPARE_MM: f64 = 0.01;

/// The planes that the currents of signals return in.
#[derive(Clone)]
pub(crate) struct Planes {
    layers: Vec<String>,
    full: Vec<bool>,
    pours: Arc<Vec<Pour>>,
    /// The insulation between each layer and the next. Empty when nobody knows it:
    /// then the planes on both sides of a layer count the same.
    gaps: Vec<f64>,
}

/// Copper of ground or of a supply on a layer that is a plane.
struct Pour {
    layer: usize,
    net: String,
    copper: Segments,
}

/// What the current of the return needs at a via of a signal.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Need {
    /// The same plane lies beside both layers.
    Nothing,
    /// A via of ground. No plane is there, or several grounds are.
    Ground,
    /// A via of this net that goes to the planes on both layers.
    Via { net: String, layers: [usize; 2] },
    /// A capacitor between the planes of these two nets.
    Capacitor { nets: [String; 2] },
}

/// Copper that goes from one layer to another: a via, or a pad with a hole.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Barrel {
    pub net: String,
    pub at: Point,
    pub layers: BTreeSet<usize>,
}

/// A via of a signal.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SignalVia {
    pub net: String,
    pub at: Point,
    radius: f64,
    /// The copper layers it goes through, from front to back.
    span: BTreeSet<usize>,
}

/// A via that changes its plane without a via of ground that is near enough.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Lonely {
    pub via: SignalVia,
    /// How far the nearest ground is. None when the board has none.
    pub away: Option<f64>,
}

impl Planes {
    pub fn of(board: &BoardGeometry) -> Self {
        let is_supply = |net: &str| is_ground(net) || is_power(net);
        let full = covered(board, PLANE_FILL, is_supply);
        let layer_of = |shape: &Shape| {
            let mut layers = board.copper_layers.iter();
            let own = layers.position(|layer| *layer == shape.layer)?;
            full[own].then_some(own)
        };
        let pours = board.shapes.iter().filter(|shape| shape.is_area_of_net());
        let pours = pours.filter_map(|shape| {
            let net = shape.net.as_deref().filter(|net| is_supply(net))?;
            Some(Pour {
                layer: layer_of(shape)?,
                net: net.into(),
                copper: Segments::of(&shape.occupied),
            })
        });
        Self {
            layers: board.copper_layers.clone(),
            pours: Arc::new(pours.collect()),
            full,
            gaps: Vec::new(),
        }
    }

    /// With the insulation between each layer and the next, when it is known.
    pub fn with_gaps(mut self, gaps: Vec<f64>) -> Self {
        if gaps.len() + 1 == self.layers.len() {
            self.gaps = gaps;
        }
        self
    }

    pub fn name(&self, layer: usize) -> &str {
        &self.layers[layer]
    }

    /// The planes that the return of a signal on this layer flows in at a place,
    /// the nearer one first.
    fn beside(&self, layer: usize, at: Point, reach: f64) -> Vec<(usize, &str)> {
        let there = |index: usize| {
            let own = self.pours.iter().filter(|pour| pour.layer == index);
            let away = own.filter_map(|pour| {
                let away = match pour.copper.contains(at) {
                    true => 0.0,
                    false => pour.copper.distance_within(at, at, reach)?,
                };
                Some((away, pour))
            });
            let nearest = away.min_by(|one, other| one.0.total_cmp(&other.0))?;
            Some((index, nearest.1.net.as_str()))
        };
        let above = layer.checked_sub(1).and_then(there);
        let below = there(layer + 1);
        let (Some(above), Some(below)) = (above, below) else {
            return above.into_iter().chain(below).collect();
        };
        let gap = |index: usize| self.gaps.get(index).copied().unwrap_or(1.0);
        let (up, down) = (gap(layer - 1), gap(layer));
        let mut both = [(up, above), (down, below)];
        both.sort_by(|one, other| one.0.total_cmp(&other.0));
        let is_far = both[1].0 >= FARTHER * both[0].0 - 1e-9;
        let counts = both.into_iter().take(if is_far { 1 } else { 2 });
        counts.map(|own| own.1).collect()
    }

    pub fn index(&self, layer: &str) -> Option<usize> {
        self.layers.iter().position(|own| own == layer)
    }

    /// Whether the way back of a signal is on other planes when it goes from one
    /// of these layers to another. It is not when all of them lie beside the
    /// same plane.
    pub fn part(&self, joined: &BTreeSet<usize>) -> bool {
        let is_plane = |index: &usize| self.full.get(*index) == Some(&true);
        let beside = joined.iter().map(|index| -> BTreeSet<usize> {
            let beside = [index.wrapping_sub(1), index + 1].into_iter();
            beside.filter(is_plane).collect()
        });
        let beside: Vec<BTreeSet<usize>> = beside.collect();
        let Some(first) = beside.first().filter(|first| !first.is_empty()) else {
            return true;
        };
        beside.iter().any(|other| first.is_disjoint(other))
    }

    /// What a via of a signal needs for its return. It joins the layers where
    /// tracks and flat pads of its net touch it, or when that is not two of them,
    /// the ends of its span.
    /// One whose span is not known, with a single layer, always needs ground.
    pub fn need(&self, board: &BoardGeometry, via: &SignalVia) -> Need {
        let Some((first, last)) = via.span.first().zip(via.span.last()) else {
            return Need::Ground;
        };
        if first == last {
            return Need::Ground;
        }
        let ring = Outline::Circle {
            center: via.at,
            radius: via.radius,
        };
        let around = near(board, outline_window(&ring), TOUCH_MM).into_iter();
        let copper = around.map(|index| &board.shapes[index]).filter(|shape| {
            let is_flat = shape.pad_form != Some(PadForm::Through);
            (shape.source == Source::Track || (shape.source == Source::Pad && is_flat))
                && shape.net.as_ref() == Some(&via.net)
                && filled_separation(&ring, &shape.occupied).distance <= TOUCH_MM
        });
        let mut joined: BTreeSet<usize> = copper
            .filter_map(|own| self.index(&own.layer))
            .filter(|index| via.span.contains(index))
            .collect();
        if joined.len() < 2 {
            joined = BTreeSet::from([*first, *last]);
        }
        let reach = via.radius + PLANE_NEAR_MM;
        let beside = joined.iter().map(|own| self.beside(*own, via.at, reach));
        let beside: Vec<Vec<(usize, &str)>> = beside.collect();
        let between = beside.iter().enumerate().flat_map(|(place, one)| {
            let others = beside[place + 1..].iter();
            others.map(|other| need_between(one, other))
        });
        between.max().unwrap_or(Need::Ground)
    }

    fn is_changed_at(&self, board: &BoardGeometry, via: &SignalVia) -> bool {
        self.need(board, via) != Need::Nothing
    }

    /// Whether a via of a signal needs ground nearer than what there is.
    pub fn is_lonely(&self, board: &BoardGeometry, via: SignalVia, radius: f64) -> bool {
        self.is_changed_at(board, &via)
            && !lonely(vec![via], &ground_points(board), radius).is_empty()
    }

    /// The vias of signals that change their plane.
    pub fn changes(&self, board: &BoardGeometry) -> Vec<SignalVia> {
        let mut vias = self.signals(board);
        vias.retain(|via| self.is_changed_at(board, via));
        vias
    }

    pub fn signals(&self, board: &BoardGeometry) -> Vec<SignalVia> {
        let mut found: BTreeMap<(&str, [i64; 2]), SignalVia> = BTreeMap::new();
        for shape in board.shapes.iter().filter(|own| own.source == Source::Via) {
            let Some(net) = shape.net.as_deref().filter(|net| is_signal(net)) else {
                continue;
            };
            let at = middle(shape);
            let via = found.entry((net, spot(at)));
            let via = via.or_insert_with(|| SignalVia {
                net: net.into(),
                at,
                radius: outline_window(&shape.occupied).width() / 2.0,
                span: BTreeSet::new(),
            });
            via.span.extend(self.index(&shape.layer));
        }
        found.into_values().collect()
    }
}

/// What it takes from the planes beside one layer to those beside another.
fn need_between(one: &[(usize, &str)], other: &[(usize, &str)]) -> Need {
    let layer_of = |own: &(usize, &str)| other.iter().any(|plane| plane.0 == own.0);
    if one.iter().any(layer_of) {
        return Need::Nothing;
    }
    let (Some(first), Some(second)) = (one.first(), other.first()) else {
        return Need::Ground;
    };
    let pairs = one
        .iter()
        .flat_map(|own| other.iter().map(move |to| (own, to)));
    let mut same = pairs.filter(|(own, to)| own.1 == to.1);
    if let Some((own, to)) = same.next() {
        return Need::Via {
            net: own.1.into(),
            layers: [own.0, to.0],
        };
    }
    match is_ground(first.1) && is_ground(second.1) {
        true => Need::Ground,
        false => Need::Capacitor {
            nets: [first.1.into(), second.1.into()],
        },
    }
}

impl SignalVia {
    /// One that goes through the whole board.
    pub fn through(board: &BoardGeometry, net: &str, at: Point, diameter: f64) -> Self {
        Self {
            net: net.into(),
            at,
            radius: diameter / 2.0,
            span: (0..board.copper_layers.len()).collect(),
        }
    }
}

/// Which of the vias have no ground nearer than `radius`, the farthest first.
pub(crate) fn lonely(vias: Vec<SignalVia>, ground: &[Point], radius: f64) -> Vec<Lonely> {
    let away = |at: Point| {
        ground
            .iter()
            .map(|own| distance(*own, at))
            .min_by(f64::total_cmp)
    };
    let vias = vias.into_iter().map(|via| Lonely {
        away: away(via.at),
        via,
    });
    let far = |own: &Lonely| own.away.unwrap_or(f64::INFINITY);
    let mut lonely: Vec<Lonely> = vias.filter(|own| far(own) + 1e-6 >= radius).collect();
    lonely.sort_by(|one, other| far(other).total_cmp(&far(one)));
    lonely
}

/// Where ground goes from one copper layer to another: its vias, and its pads
/// with copper on several layers.
pub(crate) fn ground_points(board: &BoardGeometry) -> Vec<Point> {
    let barrels = Barrel::all(board, is_ground).into_iter();
    barrels.map(|own| own.at).collect()
}

impl Barrel {
    /// Those of the nets that are wanted. A via counts even when the board says
    /// only one of its layers.
    pub fn all(board: &BoardGeometry, is_wanted: impl Fn(&str) -> bool) -> Vec<Self> {
        type Key<'a> = (Option<&'a str>, Option<&'a str>, [i64; 2]);
        let mut found: BTreeMap<Key, (Self, bool)> = BTreeMap::new();
        for shape in &board.shapes {
            let is_via = shape.source == Source::Via;
            let is_pad = shape.source == Source::Pad && shape.layer.ends_with(".Cu");
            let Some(net) = shape.net.as_deref().filter(|net| is_wanted(net)) else {
                continue;
            };
            if !is_via && !is_pad {
                continue;
            }
            let at = middle(shape);
            let key = (shape.reference.as_deref(), shape.pad.as_deref(), spot(at));
            let own = found.entry(key).or_insert_with(|| {
                let own = Self {
                    net: net.into(),
                    at,
                    layers: BTreeSet::new(),
                };
                (own, is_via)
            });
            let mut layers = board.copper_layers.iter();
            own.0
                .layers
                .extend(layers.position(|layer| *layer == shape.layer));
        }
        let barrels = found.into_values();
        let barrels = barrels.filter(|(own, is_via)| *is_via || own.layers.len() > 1);
        barrels.map(|own| own.0).collect()
    }

    /// Whether it leads to both of these layers.
    pub fn joins(&self, layers: [usize; 2]) -> bool {
        layers.iter().all(|layer| self.layers.contains(layer))
    }
}

/// The net of ground with the most copper in pours and drawn shapes.
pub(crate) fn ground_net(board: &BoardGeometry) -> Option<&str> {
    let mut areas: BTreeMap<&str, f64> = BTreeMap::new();
    for shape in board.shapes.iter().filter(|own| own.is_area_of_net()) {
        if let Some(net) = shape.net.as_deref().filter(|net| is_ground(net)) {
            *areas.entry(net).or_default() += outline_area(&shape.occupied);
        }
    }
    let most = areas
        .into_iter()
        .max_by(|one, other| one.1.total_cmp(&other.1));
    most.map(|own| own.0)
}

pub(crate) fn is_signal(net: &str) -> bool {
    !is_ground(net) && !is_power(net)
}

fn middle(shape: &Shape) -> Point {
    match &shape.occupied {
        Outline::Circle { center, .. } => *center,
        outline => outline_window(outline).center(),
    }
}

/// The same for all shapes of one via.
fn spot(at: Point) -> [i64; 2] {
    [at.x, at.y].map(|mm| (mm * 1e6).round() as i64)
}

/// The size of the vias of ground that go beside signals. What is left out
/// comes from the net class.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BesideOptions {
    /// Without a net the one with the most copper.
    pub ground: Option<String>,
    /// How near a via of ground has to be, 1 mm when it is not said.
    pub radius: Option<f64>,
    pub diameter: Option<f64>,
    pub drill: Option<f64>,
    pub width: Option<f64>,
    pub via_in_pad: bool,
}

impl BesideOptions {
    fn stitch(&self) -> StitchOptions {
        StitchOptions {
            radius: self.radius() - SPARE_MM,
            diameter: self.diameter,
            drill: self.drill,
            width: self.width,
            via_in_pad: self.via_in_pad,
        }
    }

    pub(super) fn radius(&self) -> f64 {
        self.radius.unwrap_or(NEAR_MM)
    }
}

impl Draft {
    /// Put a via of ground beside every via of these nets, or of all signals,
    /// that changes its plane and has none. Those without a place are in
    /// `missing`. All of it is one step for undo.
    pub fn stitch_beside(
        &mut self,
        nets: Option<&[String]>,
        options: &BesideOptions,
    ) -> Result<Value, GeometryError> {
        for net in nets.into_iter().flatten() {
            self.base().known_net(net)?;
            if !is_signal(net) {
                return Err(GeometryError::Unknown(format!(
                    "{net} is ground or a supply; vias of ground go beside those of signals"
                )));
            }
        }
        let net = match &options.ground {
            Some(net) => {
                self.base().known_net(net)?;
                net.clone()
            }
            None => self.ground()?,
        };
        let batch = self.next;
        let mut done = self.stitch_all(&net, nets, options)?;
        self.as_one_step(batch);
        done["net"] = json!(net);
        done["unit"] = json!("mm");
        Ok(done)
    }

    /// The new vias of signals that change their plane without ground near by.
    /// That is no mistake for a slow signal, so it does not count against the
    /// draft.
    pub(super) fn without_ground(&self) -> Vec<Value> {
        let new: BTreeMap<[i64; 2], u32> = self
            .items
            .iter()
            .filter_map(|item| match &item.change {
                Change::Via { at, .. } => Some((spot(*at), item.id)),
                _ => None,
            })
            .collect();
        if new.is_empty() || ground_net(self.board()).is_none() {
            return Vec::new();
        }
        let mut vias = Planes::of(self.board()).changes(self.board());
        vias.retain(|via| new.contains_key(&spot(via.at)));
        let found = lonely(vias, &ground_points(self.board()), NEAR_MM).into_iter();
        let found = found.map(|own| {
            json!({
                "change": new[&spot(own.via.at)],
                "net": own.via.net,
                "at": point_json(own.via.at),
                "nearestMm": own.away.map(round_mm),
            })
        });
        found.collect()
    }

    /// The net of the vias that go beside signals.
    pub(super) fn ground(&self) -> Result<String, GeometryError> {
        let net = ground_net(self.board()).map(str::to_string);
        net.ok_or_else(|| {
            GeometryError::Unknown("no pour of the board is ground, so name its `net`".into())
        })
    }

    pub(super) fn stitch_all(
        &mut self,
        ground: &str,
        nets: Option<&[String]>,
        options: &BesideOptions,
    ) -> Result<Value, GeometryError> {
        let planes = Planes::of(self.board());
        let mut vias = planes.changes(self.board());
        vias.retain(|via| nets.is_none_or(|nets| nets.contains(&via.net)));
        let points = ground_points(self.board());
        let batch = self.next;
        let mut missing = Vec::new();
        for own in lonely(vias, &points, options.radius()) {
            // One that was just added can be near enough for this one too.
            let new = self.vias_since(batch, ground);
            if new
                .iter()
                .any(|at| distance(*at, own.via.at) + 1e-6 < options.radius())
            {
                continue;
            }
            if !self.put_beside(ground, own.via.at, &options.stitch())? {
                missing.push(json!({
                    "net": own.via.net,
                    "at": point_json(own.via.at),
                    "nearestMm": own.away.map(round_mm),
                }));
            }
        }
        Ok(json!({
            "ok": missing.is_empty(),
            "added": self.next > batch,
            "ids": (batch..self.next).collect::<Vec<u32>>(),
            "radiusMm": options.radius(),
            "missing": missing,
        }))
    }

    /// Where vias of a net came since a change.
    pub(super) fn vias_since(&self, mark: u32, net: &str) -> Vec<Point> {
        let new = self.items.iter().filter(|item| item.id >= mark);
        let vias = new.filter_map(|item| match &item.change {
            Change::Via { net: own, at, .. } if own == net => Some(*at),
            _ => None,
        });
        vias.collect()
    }

    /// Add a via of a net at the nearest place to a point, with a track when it
    /// needs one. Whether there was a place.
    fn put_beside(
        &mut self,
        net: &str,
        near: Point,
        options: &StitchOptions,
    ) -> Result<bool, GeometryError> {
        let pieces = self.beside(net, near, options)?;
        for piece in pieces.iter().flatten() {
            self.put(piece.clone());
        }
        Ok(pieces.is_some())
    }

    /// The nearest via of a net to a point that would be connected, and the
    /// track that it needs for that.
    pub(super) fn beside(
        &self,
        net: &str,
        near: Point,
        options: &StitchOptions,
    ) -> Result<Option<Vec<Change>>, GeometryError> {
        let to = StitchTo::Net {
            net: net.into(),
            near,
        };
        let Some((via, track)) = self.stitch_place(&to, options)? else {
            return Ok(None);
        };
        let change = |piece: Candidate| {
            let (_, _, sizes) = place(self.board(), self.rules(), net, &piece)?;
            Ok(change_of(net, &piece, &sizes))
        };
        let pieces = [via].into_iter().chain(track).map(change);
        pieces.collect::<Result<_, _>>().map(Some)
    }
}
