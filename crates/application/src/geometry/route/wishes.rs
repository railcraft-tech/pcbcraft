//! What a run would rather do, besides what the rules ask: prices for bends,
//! vias, layers, and places, and nets that run side by side.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use pcbcraft_domain::geometry::maze::{Owner, CELL};
use pcbcraft_domain::geometry::{
    distance, stadium_axis, BoardGeometry, GeometryError, Grid, NetPattern, Outline, Point, Shape,
    Source,
};
use pcbcraft_domain::names::unknown;

use super::super::check::near;
use super::copper::{window, Copper};
use super::router::nearest;
use super::spacing::no_net;

/// A via costs as much as this many millimetres of track.
const VIA_MM: f64 = 1.5;
/// The same for a bend of 45 degrees. One of 90 is dearer than two of them.
const BEND_MM: f64 = 0.1;
const RIGHT_MM: f64 = 0.2;
/// Nothing is more than so many times dearer.
const MOST: f64 = 100.0;
/// How many times dearer a way is for a net of a bundle where it runs beside
/// none of the others, in percent.
pub(super) const ASTRAY: u32 = 220;

/// What a way costs. What is left out is as usual.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Costs {
    /// For a bend of 45 degrees and for a via, as millimetres of track.
    pub bend: Option<f64>,
    pub via: Option<f64>,
    /// How many times dearer a track is on some layers, 1 or more.
    pub layers: BTreeMap<String, f64>,
    pub avoid: Vec<Avoid>,
}

/// A place that a way only goes through when others are longer by a factor.
#[derive(Debug, Clone, PartialEq)]
pub struct Avoid {
    pub at: Point,
    pub radius: f64,
    pub factor: f64,
}

/// The distance between the middles of tracks that run side by side.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pitch {
    /// On every layer that is not among the others. Without it, as close as
    /// the rules allow.
    pub usual: Option<f64>,
    pub layers: BTreeMap<String, f64>,
}

fn positive(what: &str, mm: Option<f64>) -> Result<(), GeometryError> {
    match mm.filter(|mm| !(mm.is_finite() && *mm >= 0.0)) {
        Some(mm) => Err(GeometryError::BadLength(format!("{what} {mm}"))),
        None => Ok(()),
    }
}

fn factor(what: &str, factor: f64) -> Result<(), GeometryError> {
    if (1.0..=MOST).contains(&factor) {
        return Ok(());
    }
    let text = format!(
        "{what} costs {factor} times as much, but it has to be from 1 to {MOST}; to prefer one \
         place, make the others dearer"
    );
    Err(GeometryError::Unknown(text))
}

fn known_layer(board: &BoardGeometry, layer: &str) -> Result<(), GeometryError> {
    let layers: Vec<&str> = board.copper_layers.iter().map(String::as_str).collect();
    if layers.contains(&layer) {
        return Ok(());
    }
    Err(GeometryError::Unknown(unknown(
        "copper layer",
        layer,
        &layers,
    )))
}

impl Costs {
    /// Whether all of it makes sense on a board.
    pub(super) fn check(&self, board: &BoardGeometry) -> Result<(), GeometryError> {
        positive("bend", self.bend)?;
        positive("via", self.via)?;
        for (layer, own) in &self.layers {
            known_layer(board, layer)?;
            factor(&format!("layer '{layer}'"), *own)?;
        }
        for own in &self.avoid {
            positive("radius", Some(own.radius))?;
            factor("a place to avoid", own.factor)?;
        }
        Ok(())
    }

    /// For a bend of 45 and of 90 degrees, in millimetres.
    pub(super) fn bends(&self) -> [f64; 2] {
        let bend = self.bend.unwrap_or(BEND_MM);
        [bend, 2.0 * bend + RIGHT_MM]
    }

    pub(super) fn via(&self) -> f64 {
        self.via.unwrap_or(VIA_MM)
    }
}

/// What a cell costs because of its layer and place alone.
pub(super) struct Priced {
    /// For each layer for tracks, and then for vias. None where all is as
    /// usual.
    cells: Vec<Option<Vec<u16>>>,
}

impl Priced {
    pub fn of(costs: &Costs, grid: &Grid, layers: &[String]) -> Self {
        let layers = layers.iter().map(Some).chain([None]);
        let cells = layers.map(|layer| {
            let usual = layer.and_then(|layer| costs.layers.get(layer));
            if usual.is_none() && costs.avoid.is_empty() {
                return None;
            }
            let price = |factor: f64| (factor.min(MOST) * f64::from(CELL)) as u16;
            let usual = usual.copied().unwrap_or(1.0);
            let mut cells = vec![price(usual); grid.len()];
            for own in &costs.avoid {
                let dear = price(usual * own.factor);
                grid.around_line(own.at, own.at, own.radius, &mut |span| {
                    let cells = cells[span].iter_mut();
                    cells.for_each(|cell| *cell = dear.max(*cell));
                });
            }
            Some(cells)
        });
        Self {
            cells: cells.collect(),
        }
    }

    /// For a track, or for a via with the layer past the last.
    pub fn at(&self, layer: usize, cell: usize) -> u32 {
        let cells = self.cells[layer].as_ref();
        cells.map_or(CELL, |cells| u32::from(cells[cell]))
    }
}

/// Nets that run side by side.
#[derive(Debug, Clone, Default)]
pub(super) struct Bundles {
    /// The bundle of each net that is in one.
    nets: BTreeMap<String, usize>,
    /// For each bundle and layer for tracks.
    pitch: Vec<Vec<f64>>,
}

impl Bundles {
    /// Each bundle is a list of names, or of patterns as in net classes.
    /// `least` says how close the middles of two tracks of a net may be.
    pub fn of(
        board: &BoardGeometry,
        (bundles, pitch): (&[Vec<String>], &Pitch),
        layers: &[String],
        least: impl Fn(&str) -> f64,
    ) -> Result<Self, GeometryError> {
        positive("pitch", pitch.usual)?;
        for (layer, own) in &pitch.layers {
            known_layer(board, layer)?;
            positive("pitch", Some(*own))?;
        }
        let nets = board.shapes.iter().filter_map(|shape| shape.net.as_ref());
        let nets: BTreeSet<&String> = nets.collect();
        let mut all = Self::default();
        for (bundle, patterns) in bundles.iter().enumerate() {
            let before = all.nets.len();
            for pattern in patterns {
                let own = NetPattern::new("", pattern);
                let own: Vec<&&String> = nets.iter().filter(|net| own.matches(net)).collect();
                if own.is_empty() {
                    return Err(no_net(pattern, nets.iter().copied()));
                }
                for net in own {
                    let other = all.nets.insert(net.to_string(), bundle);
                    if other.is_some_and(|other| other != bundle) {
                        let text = format!("net '{net}' is in two bundles");
                        return Err(GeometryError::Unknown(text));
                    }
                }
            }
            if all.nets.len() < before + 2 {
                let text = format!("a bundle needs two nets, not only {}", patterns.join(", "));
                return Err(GeometryError::Unknown(text));
            }
            let own = all.nets.iter().filter(|own| *own.1 == bundle);
            let least = own.map(|own| least(own.0)).fold(0.0, f64::max);
            let pitch = layers.iter().map(|layer| {
                let wanted = pitch.layers.get(layer).copied().or(pitch.usual);
                wanted.unwrap_or(least).max(least)
            });
            all.pitch.push(pitch.collect());
        }
        Ok(all)
    }

    pub fn is_empty(&self) -> bool {
        self.pitch.is_empty()
    }

    pub fn len(&self) -> usize {
        self.pitch.len()
    }

    pub fn of_net(&self, net: &str) -> Option<usize> {
        self.nets.get(net).copied()
    }
}

/// How far the middle of a track is from that of the next one, at least and
/// less than. It is the first line of the grid that is not too close.
fn band(pitch: f64, step: f64) -> (f64, f64) {
    (pitch - 0.01 * step, pitch + 0.99 * step)
}

/// Where a net of a bundle would run beside another one that is there.
#[derive(Clone, Default)]
pub(super) struct Lanes {
    /// For each bundle the layer and cell of each such place, with how often
    /// each net asks for it.
    places: Vec<HashMap<(usize, usize), BTreeMap<Owner, u32>>>,
}

impl Lanes {
    pub fn new(bundles: &Bundles) -> Self {
        Self {
            places: vec![HashMap::new(); bundles.len()],
        }
    }

    /// Add the lanes beside a track, or take them away. `net` is its number.
    pub fn count(
        &mut self,
        (bundles, grid, layers): (&Bundles, &Grid, &[String]),
        shape: &Shape,
        net: Owner,
        there: bool,
    ) {
        let bundle = shape.net.as_ref().and_then(|net| bundles.of_net(net));
        let layer = layers.iter().position(|layer| *layer == shape.layer);
        let Some(((bundle, layer), (from, to))) = bundle.zip(layer).zip(line(shape)) else {
            return;
        };
        let (least, most) = band(bundles.pitch[bundle][layer], grid.step);
        let away = (least + most) / 2.0;
        let long = distance(from, to);
        if long < grid.step {
            return;
        }
        let aside = Point::new((from.y - to.y) / long * away, (to.x - from.x) / long * away);
        let places = &mut self.places[bundle];
        for side in [1.0, -1.0] {
            let beside = |at: Point| Point::new(at.x + side * aside.x, at.y + side * aside.y);
            grid.around_line(beside(from), beside(to), grid.step / 2.0, &mut |span| {
                for cell in span {
                    let nets = places.entry((layer, cell)).or_default();
                    let count = nets.entry(net).or_default();
                    // A cell comes as often when the track goes.
                    *count = if there { *count + 1 } else { *count - 1 };
                    if *count == 0 {
                        nets.remove(&net);
                    }
                    if nets.is_empty() {
                        places.remove(&(layer, cell));
                    }
                }
            });
        }
    }

    /// Whether another net of the bundle runs beside this place.
    fn has(&self, bundle: usize, place: (usize, usize), net: Owner) -> bool {
        let nets = self.places[bundle].get(&place);
        nets.is_some_and(|nets| nets.keys().any(|own| *own != net))
    }

    /// How much dearer a place is for a net of a bundle, in percent.
    pub fn price(&self, bundle: usize, place: (usize, usize), net: Owner) -> u32 {
        if self.has(bundle, place, net) {
            100
        } else {
            ASTRAY
        }
    }
}

/// How much dearer everything else is for a net of a bundle, so that it does
/// not leave the others for a via or a bend sooner than usual.
pub(super) fn astray(mm: f64, bundle: Option<usize>) -> f64 {
    bundle.map_or(mm, |_| mm * f64::from(ASTRAY) / 100.0)
}

/// The middle line of a straight track.
fn line(shape: &Shape) -> Option<(Point, Point)> {
    match &shape.occupied {
        Outline::Path(path) if shape.source == Source::Track => {
            stadium_axis(path).map(|axis| (axis.0, axis.1))
        }
        _ => None,
    }
}

impl Copper {
    /// In how many places a line of a net runs beside no other net of its
    /// bundle.
    pub fn astray(&self, net: &str, layer: usize, points: &[Point]) -> usize {
        let (scene, board) = (&self.scene, self.board());
        let bundles = &scene.kit.bundles;
        let Some(bundle) = bundles.of_net(net) else {
            return 0;
        };
        let (least, most) = band(bundles.pitch[bundle][layer], scene.grid().step);
        let name = &scene.field.layers[layer];
        let others = near(board, window(points, 0.0), most).into_iter();
        let others = others.map(|index| &board.shapes[index]).filter(|shape| {
            let other = shape.net.as_ref().filter(|other| *other != net);
            shape.layer == *name && other.and_then(|net| bundles.of_net(net)) == Some(bundle)
        });
        let lines: Vec<(Point, Point)> = others.filter_map(line).collect();
        let places = scene.places(points).filter(|at| {
            let mut away = lines.iter().map(|own| distance(nearest(*at, *own), *at));
            !away.any(|away| least <= away && away < most)
        });
        places.count()
    }
}
