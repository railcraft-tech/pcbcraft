//! The board while nets are routed on it: its copper, and what is known about
//! places that several nets want.

use pcbcraft_domain::geometry::maze::CELL;
use pcbcraft_domain::geometry::Shape;

use super::copper::Copper;
use super::traffic::{Place, Quarrels, Traffic};

/// Copper that came or went, in the order it did.
pub(super) type Counted = Vec<(Vec<Shape>, bool)>;

/// What a place costs more that another net has, or that nets had a quarrel
/// about. The unit is that of [`CELL`], for one free cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Toll {
    /// Where there is something of another net, and for each quarrel there.
    pub busy: u32,
    pub quarrel: u32,
    /// For each quarrel about a place that is free.
    pub known: u32,
    /// For a via that is in the way of another net, for each cell that a via
    /// costs.
    pub via: u32,
    /// The price of any via, in percent of the usual one.
    pub vias: u32,
}

impl Toll {
    /// What is in the way has to be connected again somewhere else, so it is
    /// dear from the start.
    pub const PUSHED: Self = Self {
        busy: 10 * CELL,
        quarrel: 20 * CELL,
        known: CELL / 2,
        via: 2 * CELL,
        vias: 100,
    };

    /// For a cell of a track.
    pub fn at(&self, busy: bool, quarrels: u32) -> u32 {
        if busy {
            self.busy + quarrels * self.quarrel
        } else {
            quarrels * self.known
        }
    }

    /// For a via, for each cell that it costs.
    pub fn at_via(&self, busy: bool, quarrels: u32) -> u32 {
        quarrels * self.known + if busy { self.via } else { 0 }
    }
}

#[derive(Clone)]
pub(super) struct Site {
    pub copper: Copper,
    /// Copper that can make room, and what was laid since the start. None when
    /// one net is routed and nothing moves, because its own is not in its way.
    pub traffic: Option<Traffic>,
    pub quarrels: Quarrels,
    /// None when nothing makes room.
    pub toll: Option<Toll>,
}

impl Site {
    pub fn new(copper: Copper) -> Self {
        let scene = &copper.scene;
        let counts = scene.moves() || scene.tools.len() > 1 || !scene.kit.bundles.is_empty();
        let traffic = counts.then(|| {
            let mut traffic = Traffic::new(scene);
            let shapes = copper.board().shapes.iter().enumerate();
            let (moved, stays): (Vec<_>, Vec<_>) =
                shapes.partition(|(index, _)| copper.piece_of(*index).is_some());
            let all = |some: Vec<(usize, &Shape)>| -> Vec<Shape> {
                some.into_iter().map(|own| own.1.clone()).collect()
            };
            traffic.count(scene, &copper.draft, &all(moved), true);
            // What stays is among the walls, but others can run beside it.
            traffic.count_lanes(scene, &all(stays), true);
            traffic
        });
        Self {
            traffic,
            quarrels: Quarrels::new(scene),
            toll: scene.moves().then_some(Toll::PUSHED),
            copper,
        }
    }

    pub fn count(&mut self, shapes: &[Shape], there: bool) {
        if let Some(traffic) = &mut self.traffic {
            traffic.count(&self.copper.scene, &self.copper.draft, shapes, there);
        }
    }

    /// Take over what others have done.
    pub fn learn(&mut self, counted: &[(Vec<Shape>, bool)], notes: &[Place]) {
        for (shapes, there) in counted {
            self.count(shapes, *there);
        }
        for place in notes {
            self.quarrels.note(*place);
        }
    }
}
