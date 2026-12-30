//! Filled areas of other nets. A track through one cuts it, and what is left
//! may be in pieces.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::maze::{Owner, Walls};
use pcbcraft_domain::geometry::{contains, BoardGeometry, Grid, Point, Source};

use super::super::check::Measure;
use super::super::draft::Draft;
use super::super::pours::Fill;
use super::copper::Copper;
use super::field::Nets;

/// What tracks may do to the pours of other nets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Cuts {
    /// Cut them, but not without need where a net has most of its pour on an
    /// inner layer. A pour on an outer layer, or one of a net that has more on
    /// another layer, is made to be cut.
    #[default]
    Rarely,
    Freely,
    /// Never cut those of these nets, or of any net when none is named.
    Never(Vec<String>),
}

/// The filled areas that tracks of other nets keep out of, or pay for.
#[derive(Default)]
pub(super) struct Poured {
    /// For each layer for tracks. None where nothing is spared.
    layers: Vec<Option<Walls>>,
    never: bool,
}

impl Poured {
    pub fn of(draft: &Draft, nets: &Nets, grid: &Grid, layers: &[String], cuts: &Cuts) -> Self {
        let mut poured = Self {
            layers: layers.iter().map(|_| None).collect(),
            never: matches!(cuts, Cuts::Never(_)),
        };
        let board = draft.board();
        if *cuts == Cuts::Freely || !may_spare(board, layers, cuts) {
            return poured;
        }
        let fills = &draft.fills().fills;
        let homes = homes(board, fills);
        let net = |fill: &Fill| board.pours[fill.pour].net.clone();
        for fill in fills {
            let spared = match (cuts, net(fill)) {
                (Cuts::Freely, _) => false,
                (Cuts::Never(named), Some(net)) => named.is_empty() || named.contains(&net),
                (Cuts::Never(named), None) => named.is_empty(),
                (Cuts::Rarely, Some(net)) => {
                    is_inner(board, &fill.layer) && homes.get(&net) == Some(&fill.layer)
                }
                (Cuts::Rarely, None) => false,
            };
            let layer = layers.iter().position(|layer| *layer == fill.layer);
            if let Some(layer) = layer.filter(|_| spared) {
                let owner = nets.number(net(fill).as_deref());
                let walls = poured.layers[layer].get_or_insert_with(|| Walls::new(grid.len()));
                close(walls, grid, fill, owner);
            }
        }
        poured
    }

    /// Whether a track of a net goes through a pour here that it should not.
    pub fn is_cut(&self, layer: usize, cell: usize, net: Owner) -> bool {
        let walls = self.layers[layer].as_ref();
        walls.is_some_and(|walls| !walls.is_open(cell, net))
    }

    pub fn never(&self) -> bool {
        self.never
    }
}

/// Whether any pour can matter. To fill them all takes time.
fn may_spare(board: &BoardGeometry, layers: &[String], cuts: &Cuts) -> bool {
    let mut pours = board.pours.iter().flat_map(|pour| &pour.layers);
    pours.any(|layer| layers.contains(layer) && (*cuts != Cuts::Rarely || is_inner(board, layer)))
}

fn is_inner(board: &BoardGeometry, layer: &str) -> bool {
    let all = &board.copper_layers;
    let outer = [all.first(), all.last()].into_iter().flatten();
    !outer.into_iter().any(|own| own == layer)
}

/// The layer where each net has most of its pour. A net that has as much on
/// two of them has none.
fn homes(board: &BoardGeometry, fills: &[Fill]) -> BTreeMap<String, String> {
    let mut areas: BTreeMap<&String, BTreeMap<&String, f64>> = BTreeMap::new();
    for fill in fills {
        if let Some(net) = &board.pours[fill.pour].net {
            let area: f64 = fill.areas().iter().sum();
            *areas
                .entry(net)
                .or_default()
                .entry(&fill.layer)
                .or_default() += area;
        }
    }
    let home = |own: BTreeMap<&String, f64>| {
        let most = own.values().copied().fold(0.0, f64::max);
        // What is as large but for the holes in it counts as the same.
        let mut large = own.iter().filter(|(_, area)| **area > 0.8 * most);
        let first = large.next()?;
        large.next().is_none().then(|| first.0.to_string())
    };
    let homes = areas.into_iter();
    homes
        .filter_map(|(net, own)| Some((net.clone(), home(own)?)))
        .collect()
}

fn close(walls: &mut Walls, grid: &Grid, fill: &Fill, owner: Owner) {
    let poured = &fill.islands.grid;
    let window = poured.window();
    for row in 0..grid.rows {
        let first = row * grid.columns;
        let y = grid.point(first).y;
        if y < window.y_min || y > window.y_max {
            continue;
        }
        for cell in first..first + grid.columns {
            let at = poured.cell(grid.point(cell));
            if at.is_some_and(|at| fill.keeps(at)) {
                walls.close(cell..cell + 1, Some(owner));
            }
        }
    }
}

impl Copper {
    /// Where a line on a layer goes through a pour that it should not cut:
    /// how often, and the first place.
    pub fn cuts(&self, net: &str, layer: usize, line: &[Point]) -> (usize, Option<Point>) {
        let scene = &self.scene;
        let owner = scene.nets.number(Some(net));
        // The end counts too: a via there can be the only thing in the pour.
        let places = scene.places(line).chain(line.last().copied());
        let mut cut = places.filter(|at| {
            let cell = scene.grid().cell(*at);
            cell.is_some_and(|cell| scene.poured.is_cut(layer, cell, owner))
        });
        let first = cut.next();
        (usize::from(first.is_some()) + cut.count(), first)
    }

    /// The pour that a track must not go through and does.
    pub fn forbidden_cut(&self, net: &str, layer: &str, line: &[Point]) -> Option<Measure> {
        if !self.scene.poured.never() {
            return None;
        }
        let layers = &self.scene.field.layers;
        let index = layers.iter().position(|own| own == layer)?;
        let at = self.cuts(net, index, line).1?;
        let shapes = &self.board().shapes;
        // As KiCad filled it last, which may be a little different here.
        let zone = shapes.iter().position(|shape| {
            shape.source == Source::Zone
                && shape.layer == layer
                && shape.net.as_deref() != Some(net)
                && contains(&shape.occupied, at)
        });
        Some(Measure {
            rule: "pour",
            gap: 0.0,
            required: 0.0,
            at: Some(at),
            other: zone,
            custom: None,
        })
    }
}
