//! Vias of ground beside those of signals, while the router looks for ways: a
//! signal goes to a layer with other planes only where one is near or fits, and
//! that one is laid with it.

use std::cell::Cell;

use pcbcraft_domain::geometry::maze::{Owner, Walls};
use pcbcraft_domain::geometry::{
    distance, Change, ClearanceRules, GeometryError, Grid, Outline, Point, Source,
};
use serde_json::{json, Value};

use super::super::draft::Draft;
use super::super::returns::{ground_points, is_signal, lonely, BesideOptions, Planes, SignalVia};
use super::super::stitch::StitchOptions;
use super::copper::Scene;
use super::field::{Drill, Kit};
use super::lay::Spot;
use super::router::Router;
use super::site::Site;
use super::RouteOptions;

/// Between the places that a search tries for a via of ground.
const STEP_MM: f64 = 0.1;
/// A via of ground is this much nearer than it has to be, so that a place of
/// the grid is as good as the one beside it.
const SPARE_MM: f64 = 0.02;
/// How far around a via without a place for ground no other is tried.
const SHUT_MM: f64 = 0.2;

/// What a run wants beside the vias of its signals.
#[derive(Debug, Clone)]
pub(super) struct Returns {
    pub net: String,
    /// The place of its via in the [`Kit`].
    drill: usize,
    radius: f64,
}

/// The same on a grid.
pub(super) struct Grounds {
    pub net: String,
    drill: usize,
    radius: f64,
    planes: Planes,
    /// For each pair of layers for tracks whether a signal changes its plane
    /// between them.
    changed: Vec<Vec<bool>>,
    /// Steps to the places around a via, with their distance, nearest first.
    around: Vec<(f64, [i64; 2])>,
    /// Where a via of ground of the board is near enough.
    near: Vec<bool>,
    /// Changes of the draft from this one on are not among those.
    since: u32,
}

impl Draft {
    /// The via of ground for a run that wants some beside its signals.
    pub(super) fn returns(
        &self,
        options: &RouteOptions,
        kit: &mut Kit,
    ) -> Result<Option<Returns>, GeometryError> {
        let Some(radius) = options.return_vias else {
            return Ok(None);
        };
        if !radius.is_finite() || radius <= 0.0 {
            return Err(GeometryError::BadLength(format!("return vias {radius}")));
        }
        let net = self.ground()?;
        let drill = self.usual_via(&net, options, kit)?;
        Ok(Some(Returns { net, drill, radius }))
    }

    /// Give the vias of these nets the ground that they have not yet, and take
    /// away what is there for none since a change: the signal went elsewhere
    /// later. None when the run wants no vias of ground.
    pub(super) fn finish_returns(
        &mut self,
        nets: &[String],
        options: &RouteOptions,
        first: u32,
    ) -> Result<Option<Value>, GeometryError> {
        if options.return_vias.is_none() {
            return Ok(None);
        }
        let ground = self.ground()?;
        let beside = BesideOptions {
            radius: options.return_vias,
            via_in_pad: options.via_in_pad,
            ..BesideOptions::default()
        };
        self.drop_idle(&ground, beside.radius(), first);
        let done = self.stitch_all(&ground, Some(nets), &beside)?;
        Ok(Some(json!({
            "net": ground,
            "vias": self.vias_since(first, &ground).len(),
            "radiusMm": beside.radius(),
            "missing": done["missing"],
        })))
    }

    /// Take the vias of ground since a change away that nothing needs: no track
    /// goes to them, no signal has them alone, and ground is as connected
    /// without them.
    fn drop_idle(&mut self, ground: &str, radius: f64, first: u32) {
        let changes = Planes::of(self.board()).changes(self.board());
        let mut points = ground_points(self.board());
        let mut idle = Vec::new();
        for item in self.items.iter().filter(|item| item.id >= first) {
            let Change::Via { net, at, .. } = &item.change else {
                continue;
            };
            let mut layers = self.board().copper_layers.iter();
            let has_track = layers.any(|layer| self.is_on_track(*at, layer, ground));
            if net != ground || has_track {
                continue;
            }
            let rest = points.iter().filter(|own| distance(**own, *at) > 1e-6);
            let rest: Vec<Point> = rest.copied().collect();
            let beside = changes.iter().filter(|via| distance(via.at, *at) < radius);
            if lonely(beside.cloned().collect(), &rest, radius).is_empty() {
                points = rest;
                idle.push(item.id);
            }
        }
        if idle.is_empty() {
            return;
        }
        let (before, whole) = (self.clone(), self.groups(ground).len());
        for id in idle {
            self.remove(id).expect("it is there");
        }
        if self.groups(ground).len() > whole {
            *self = before;
        }
    }

    fn is_on_track(&self, at: Point, layer: &str, net: &str) -> bool {
        let mut there = self.copper_at(at, layer, net);
        there.any(|index| self.board().shapes[index].source == Source::Track)
    }
}

impl Grounds {
    pub fn of(draft: &Draft, kit: &Kit, grid: &Grid, layers: &[String]) -> Option<Self> {
        let Returns { net, drill, radius } = kit.returns.clone()?;
        let board = draft.board();
        let planes = Planes::of(board);
        let indexes = layers.iter().map(|layer| planes.index(layer));
        let indexes: Vec<usize> = indexes.map(Option::unwrap_or_default).collect();
        let to = |from: usize| {
            let part = |to: &usize| planes.part(&[from, *to].into());
            indexes.iter().map(part).collect()
        };
        let changed = indexes.iter().map(|from| to(*from)).collect();
        let mut near = vec![false; grid.len()];
        for center in ground_points(board) {
            let ring = Outline::Circle {
                center,
                radius: 0.0,
            };
            grid.near(&ring, radius - SPARE_MM, &mut |span| near[span].fill(true));
        }
        let stride = (STEP_MM / grid.step).ceil().max(1.0) as i64;
        let most = (radius / grid.step) as i64 / stride;
        let steps = || (-most..=most).map(|step| step * stride);
        let around = steps().flat_map(|row| steps().map(move |column| [column, row]));
        let around = around.map(|[column, row]| {
            let away = (column as f64).hypot(row as f64) * grid.step;
            (away, [column, row])
        });
        let mut around: Vec<(f64, [i64; 2])> =
            around.filter(|own| own.0 <= radius - SPARE_MM).collect();
        around.sort_by(|one, other| one.0.total_cmp(&other.0));
        Some(Self {
            net,
            drill,
            radius,
            planes,
            changed,
            around,
            near,
            since: draft.next,
        })
    }

    fn options(&self, kit: &Kit) -> StitchOptions {
        let drill = &kit.drills[self.drill];
        StitchOptions {
            radius: self.radius - SPARE_MM,
            diameter: Some(drill.diameter),
            drill: Some(drill.drill),
            width: None,
            via_in_pad: drill.in_pad,
        }
    }
}

/// How near the middle of one via may come to that of another net's.
fn least_apart(one: &Drill, other: &Drill, rules: &ClearanceRules) -> f64 {
    let copper = (one.diameter + other.diameter) / 2.0 + one.clearance.max(other.clearance);
    let holes = (one.drill + other.drill) / 2.0 + rules.min_hole_to_hole;
    let mixed = (one.drill + other.diameter).max(one.diameter + other.drill) / 2.0;
    copper.max(holes).max(mixed + rules.min_hole_clearance)
}

/// Where a net finds ground for its vias.
pub(super) struct Return<'a> {
    site: &'a Site,
    grounds: &'a Grounds,
    walls: &'a Walls,
    owner: Owner,
    /// Where the places around a via begin that are far enough away from it.
    first: usize,
    /// The vias of ground that came since the start.
    new: Vec<Point>,
    last: Cell<Option<(usize, bool)>>,
}

impl<'a> Return<'a> {
    /// None for a net that needs none.
    pub fn of(site: &'a Site, net: &str) -> Option<Self> {
        let scene: &Scene = &site.copper.scene;
        let grounds = scene.grounds.as_ref().filter(|_| is_signal(net))?;
        let own = scene.tools[net].drills.first()?;
        let (own, ground) = (&scene.kit.drills[*own], &scene.kit.drills[grounds.drill]);
        let least = least_apart(own, ground, &site.copper.draft.rules);
        Some(Self {
            site,
            grounds,
            walls: &scene.field.vias[grounds.drill],
            owner: scene.nets.number(Some(&grounds.net)),
            first: grounds.around.partition_point(|step| step.0 < least),
            new: site.copper.draft.vias_since(grounds.since, &grounds.net),
            last: Cell::new(None),
        })
    }

    /// Whether a via of the net may lead from one layer for tracks to another.
    pub fn allows(&self, cell: usize, from: usize, to: usize) -> bool {
        let changed = self.grounds.changed.get(from).and_then(|own| own.get(to));
        // On a plane, past the layers for tracks, no signal goes on.
        changed != Some(&true) || self.has_ground(cell)
    }

    fn has_ground(&self, cell: usize) -> bool {
        if let Some((_, known)) = self.last.get().filter(|last| last.0 == cell) {
            return known;
        }
        let grid = self.site.copper.scene.grid();
        let at = grid.point(cell);
        let is_near = |new: &Point| distance(*new, at) < self.grounds.radius - SPARE_MM;
        let has =
            self.grounds.near[cell] || self.new.iter().any(is_near) || self.fits_beside(grid, cell);
        self.last.set(Some((cell, has)));
        has
    }

    fn fits_beside(&self, grid: &Grid, cell: usize) -> bool {
        let (column, row) = ((cell % grid.columns) as i64, (cell / grid.columns) as i64);
        let mut around = self.grounds.around[self.first..].iter();
        let traffic = self.site.traffic.as_ref();
        around.any(|(_, step)| {
            let (column, row) = (column + step[0], row + step[1]);
            let is_in =
                (0..grid.columns as i64).contains(&column) && (0..grid.rows as i64).contains(&row);
            is_in && {
                let cell = row as usize * grid.columns + column as usize;
                self.walls.is_open(cell, self.owner)
                    && !traffic.is_some_and(|own| own.at_via(self.grounds.drill, cell, self.owner))
            }
        })
    }
}

impl Router {
    /// Lay a via of ground beside each via of a signal since `mark` that needs
    /// one, or say which one gets none.
    pub(super) fn lay_grounds(&mut self, net: &str, mark: u32) -> Result<(), Spot> {
        let scene = std::sync::Arc::clone(&self.site.copper.scene);
        let Some(grounds) = scene.grounds.as_ref().filter(|_| is_signal(net)) else {
            return Ok(());
        };
        let options = grounds.options(&scene.kit);
        for at in self.site.copper.draft.vias_since(mark, net) {
            let copper = &self.site.copper;
            let via = SignalVia::through(copper.board(), net, at, scene.drill(net).diameter);
            if !grounds
                .planes
                .is_lonely(copper.board(), via, grounds.radius)
            {
                continue;
            }
            let none = Spot {
                layer: scene.field.layers.len(),
                at,
                around: SHUT_MM,
            };
            let beside = copper.draft.beside(&grounds.net, at, &options);
            let beside = beside.ok().flatten().ok_or(none)?;
            for piece in beside {
                if !self.site.copper.broken_by(&piece).is_empty() {
                    return Err(none);
                }
                self.site.copper.draft.put(piece);
            }
        }
        Ok(())
    }
}
