//! Tracks and vias that a search finds: the copper of nets that are still to
//! be connected, as changes of a [`Draft`]. The search goes over a grid
//! ([`field`], [`traffic`]), what it finds becomes lines that keep every rule
//! ([`lay`]), and [`engine`] decides what is connected next.

mod copper;
mod cuts;
mod engine;
mod field;
mod find;
mod improve;
mod lay;
mod pieces;
mod plan;
mod returns;
mod router;
mod site;
mod sizes;
mod spacing;
mod traffic;
mod wishes;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pcbcraft_domain::geometry::{
    joined_copper, outline_area, Change, GeometryError, Grid, Item, Point, Source,
};
use pcbcraft_domain::names::unknown;
use serde_json::{json, Value};

pub use self::cuts::Cuts;
pub use self::improve::ImproveOptions;
pub use self::wishes::{Avoid, Costs, Pitch};

use self::copper::{Copper, Scene, Tools};
use self::engine::{Engine, Left, Wanted};
use self::field::{grids, Kit};
use self::lay::Broken;
use self::pieces::{Movable, Stay};
use self::plan::Crowded;
use self::router::Router;
use self::site::Site;
use self::spacing::Spacing;
use self::wishes::Bundles;
use super::check::violations_json;
use super::custom::{forbidden, name_unread};
use super::draft::{length, pads_of, point_json, Draft};
use super::dump::round_mm;
use super::pours::{Group, Pads};

/// An inner layer that is covered this much by a pour is a plane.
const PLANE: f64 = 0.5;
/// The share of the time that is for the finer of two grids.
const FINE: f64 = 0.35;
/// The share that is kept to say what is in the way of one net.
const WHY: f64 = 0.1;
/// Pads that a group in an answer names.
const NAMED: usize = 12;

/// What to route with. What is left out comes from the net class.
#[derive(Debug, Clone, Default)]
pub struct RouteOptions {
    /// Two places to connect instead of the whole net.
    pub from: Option<RouteEnd>,
    pub to: Option<RouteEnd>,
    /// The layers for tracks. Empty means all but the planes.
    pub layers: Vec<String>,
    pub width: Option<f64>,
    /// How narrow a track may get beside a pad where it does not fit.
    pub neck: Option<f64>,
    pub diameter: Option<f64>,
    pub drill: Option<f64>,
    pub no_vias: bool,
    pub via_in_pad: bool,
    /// Move tracks and vias of other nets out of the way.
    pub push: bool,
    /// But not those of these nets.
    pub keep: Vec<String>,
    /// Patterns of net names as in net classes, and the distance in millimetres
    /// that other nets keep from those that match. The rules of the board hold
    /// besides, and are enough beside the pads of a net.
    pub spacing: Vec<(String, f64)>,
    pub cuts: Cuts,
    pub costs: Costs,
    /// Nets that run side by side, bundle by bundle, as names or patterns.
    pub bundles: Vec<Vec<String>>,
    pub pitch: Pitch,
    /// How near a via of ground has to be to each via of a signal that changes
    /// its plane. None when that does not matter.
    pub return_vias: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RouteEnd {
    /// A part and the number of a pad.
    Pad(String, String),
    At(Point),
}

/// All that a run needs to know but the grid.
struct Job {
    wanted: Vec<Wanted>,
    layers: Vec<String>,
    kit: Kit,
    tools: BTreeMap<String, Tools>,
    movable: Movable,
}

/// Why a net is still open: the cheapest way through copper of others.
struct Reason {
    /// The rules that it would break.
    broken: Broken,
    /// Its corners, or more points of it.
    way: Vec<Point>,
}

impl Draft {
    /// Connect what is not connected of a net, piece by piece. Each piece is
    /// legal and stays, also when another one finds no way. `left` says which
    /// share of the time is left.
    pub fn route(
        &mut self,
        net: &str,
        options: &RouteOptions,
        left: &(dyn Fn() -> f64 + Sync),
    ) -> Result<Value, GeometryError> {
        self.base().known_net(net)?;
        let wanted = Wanted {
            from: options.from.clone(),
            to: options.to.clone(),
            ..Wanted::all_of(net, &self.groups(net))
        };
        self.known_ends(&wanted)?;
        let pieces = |draft: &Self| {
            let open = wanted.open(draft, draft.groups(net));
            open.map_or(1, |groups| groups.len())
        };
        let before = (self.clone(), pieces(self));
        let first = self.next;
        let but_for_why = || ((left() - WHY) / (1.0 - WHY)).max(0.0);
        let (in_time, _) = self.connect_all(vec![wanted.clone()], options, &but_for_why)?;
        let returns = self.finish_returns(&[net.to_string()], options, first)?;
        let now = pieces(self);
        let mut answer = self.finished(before.0, first, now > 1);
        let mut told = false;
        let missing = self.still_open(&wanted, options, &mut || {
            !std::mem::replace(&mut told, true) || left() > 0.0
        })?;
        answer["net"] = json!(net);
        self.name_rules(&mut answer, net);
        answer["ok"] = json!(now < 2);
        answer["connected"] = json!(before.1.saturating_sub(now));
        answer["missing"] = json!(missing.0);
        answer["outOfTime"] = json!(!in_time);
        if let Some(returns) = returns {
            answer["returnVias"] = returns;
        }
        self.refuse_first(missing.1);
        Ok(answer)
    }

    /// Connect several nets, or all that are open when none is named.
    pub fn autoroute(
        &mut self,
        nets: &[String],
        options: &RouteOptions,
        left: &(dyn Fn() -> f64 + Sync),
    ) -> Result<Value, GeometryError> {
        for net in nets {
            self.base().known_net(net)?;
        }
        let nets = if nets.is_empty() {
            self.open_nets()
        } else {
            nets.iter().cloned().collect()
        };
        let pieces = |draft: &Self| -> BTreeMap<String, usize> {
            let nets = nets.iter();
            nets.map(|net| (net.clone(), draft.groups(net).len()))
                .collect()
        };
        let before = (self.clone(), pieces(self));
        let first = self.next;
        let wanted = nets.iter();
        let wanted: Vec<Wanted> = wanted
            .map(|net| Wanted::all_of(net, &self.groups(net)))
            .collect();
        let (in_time, crowded) = self.connect_all(wanted.clone(), options, left)?;
        let named: Vec<String> = nets.iter().cloned().collect();
        let returns = self.finish_returns(&named, options, first)?;
        let now = pieces(self);
        let open = |net: &str| now[net] > 1;
        let mut answer = self.finished(before.0, first, nets.iter().any(|net| open(net)));
        let mut refused = None;
        let mut missing = Vec::new();
        for own in wanted.iter().filter(|own| open(&own.net)) {
            // What is in the way takes time to find. An attempt needs one.
            let mut needed = refused.is_none() && self.in_attempt();
            let (own_missing, broken) = self.still_open(own, options, &mut || {
                std::mem::take(&mut needed) || (in_time && left() > 0.0)
            })?;
            refused = refused.or(broken);
            let mut entry = json!({
                "net": own.net,
                "connected": before.1[&own.net].saturating_sub(now[&own.net]),
                "missing": own_missing,
            });
            self.name_rules(&mut entry, &own.net);
            missing.push(entry);
        }
        let done = nets.iter().filter(|net| !open(net));
        answer["ok"] = json!(missing.is_empty());
        if !missing.is_empty() && !crowded.is_empty() {
            answer["crowded"] = crowded.iter().map(Crowded::json).collect();
        }
        answer["connected"] = done.map(String::as_str).collect();
        answer["open"] = json!(missing);
        answer["outOfTime"] = json!(!in_time);
        if let Some(returns) = returns {
            answer["returnVias"] = returns;
        }
        self.refuse_first(refused);
        Ok(answer)
    }

    /// Add what custom rules forbid for a net, and which of them pcbcraft
    /// cannot read, to an answer about it.
    fn name_rules(&self, answer: &mut Value, net: &str) {
        let layers = &self.base.copper_layers;
        let forbidden = forbidden(&self.rules, layers, net);
        if !forbidden.is_empty() {
            answer["forbidden"] = json!(forbidden);
        }
        let tracks = layers.iter().map(|layer| Item::track(net, layer, None));
        name_unread(answer, &self.rules, tracks.chain([Item::via(net)]));
    }

    /// The nets that are in several pieces now.
    fn open_nets(&self) -> BTreeSet<String> {
        let nets = self.board().shapes.iter();
        let nets: BTreeSet<&String> = nets.filter_map(|shape| shape.net.as_ref()).collect();
        let open = nets.into_iter().filter(|net| self.groups(net).len() > 1);
        open.cloned().collect()
    }

    /// Whether there was time for it all, and the places that too many nets
    /// want.
    fn connect_all(
        &mut self,
        wanted: Vec<Wanted>,
        options: &RouteOptions,
        left: Left,
    ) -> Result<(bool, Vec<Crowded>), GeometryError> {
        let first = self.next;
        let job = self.job(wanted, options)?;
        // What pours connect now has to stay connected.
        let poured = self.board().pours.iter();
        let poured = poured.filter_map(|pour| pour.net.as_ref());
        let poured = poured.filter(|net| options.push && job.tools.contains_key(*net));
        let poured: BTreeMap<String, Vec<Pads>> = poured
            .map(|net| {
                let groups = self.groups(net).into_iter();
                (net.clone(), groups.map(|group| group.pads).collect())
            })
            .collect();
        let mut rounds: Vec<(Grid, f64)> = Vec::new();
        for grid in grids(self.board(), &job.kit.pens) {
            rounds.push((grid, 0.0));
        }
        if let [(_, until), _] = &mut rounds[..] {
            *until = FINE;
        }
        let (mut in_time, mut crowded) = (true, Vec::new());
        // On the finer grid only a few are left, and a plan takes long there.
        let mut plans = true;
        for (grid, until) in rounds {
            let mut open = job.wanted.clone();
            open.retain(|own| own.open(self, self.groups(&own.net)).is_some());
            if open.is_empty() {
                in_time = true;
                break;
            }
            let engine = Engine::new(self.copper(&job, grid), &open, &poured);
            let done = engine.run(&open, std::mem::take(&mut plans), until, left);
            (*self, in_time) = (done.draft, done.in_time);
            crowded.extend(done.crowded);
        }
        if options.push {
            self.tidy(first);
        }
        Ok((in_time, crowded))
    }

    fn copper(&self, job: &Job, grid: Grid) -> Copper {
        let with = (job.kit.clone(), job.tools.clone());
        let scene = Scene::new(self, with, &job.layers, grid, job.movable.clone());
        Copper::new(scene, self.clone())
    }

    fn job(&self, wanted: Vec<Wanted>, options: &RouteOptions) -> Result<Job, GeometryError> {
        let spared = match &options.cuts {
            Cuts::Never(nets) => nets.as_slice(),
            _ => &[],
        };
        for net in options.keep.iter().chain(spared) {
            self.base().known_net(net)?;
        }
        options.costs.check(self.board())?;
        let layers = self.track_layers(&options.layers)?;
        let mut kit = Kit {
            costs: options.costs.clone(),
            spacing: Spacing::of(self.board(), &options.spacing)?,
            cuts: options.cuts.clone(),
            ..Kit::default()
        };
        let mut tools = BTreeMap::new();
        for own in &wanted {
            tools.insert(own.net.clone(), self.tools(&own.net, options, &mut kit)?);
        }
        kit.returns = self.returns(options, &mut kit)?;
        let vias_of = kit.returns.as_ref().map(|own| own.net.clone());
        let mut movable = Movable::Nothing;
        if options.push {
            for (net, used) in self.used_tools(options, &mut kit) {
                tools.entry(net).or_insert(used);
            }
            let mut stay: BTreeSet<String> = options.keep.iter().cloned().collect();
            // Nothing says how wide a track of such a net would be.
            let nets = self.board().shapes.iter();
            let nets = nets.filter_map(|shape| shape.net.as_ref());
            stay.extend(nets.filter(|net| !tools.contains_key(*net)).cloned());
            movable = Movable::all_but(Stay::of(stay, vias_of), self);
        }
        let least = |net: &str| {
            let pen = tools.get(net).and_then(|own| own.pens.first());
            pen.map_or(0.0, |pen| kit.pens[*pen].width + kit.pens[*pen].clearance)
        };
        let bundled = (&options.bundles[..], &options.pitch);
        kit.bundles = Bundles::of(self.board(), bundled, &layers, least)?;
        Ok(Job {
            layers,
            wanted,
            kit,
            tools,
            movable,
        })
    }

    /// Put what was taken away and what was added since a change in order:
    /// first the tracks and vias that go, net by net, then the new ones.
    fn tidy(&mut self, first: u32) {
        let mut gone: BTreeMap<Option<String>, Vec<String>> = BTreeMap::new();
        let mut new = Vec::new();
        for item in self.items.iter().filter(|item| item.id >= first) {
            match &item.change {
                Change::Unroute { ids } => {
                    for id in ids {
                        let net = self.nets_of(std::slice::from_ref(id)).into_iter().next();
                        let net = net.map(str::to_string);
                        gone.entry(net).or_default().push(id.clone());
                    }
                }
                change => new.push(change.clone()),
            }
        }
        self.take_back(first);
        for ids in gone.into_values() {
            self.put(Change::Unroute { ids });
        }
        for change in new {
            self.put(change);
        }
    }

    /// Take back every change from this one on.
    fn take_back(&mut self, first: u32) {
        while let Some(last) = self.items.last().filter(|item| item.id >= first) {
            let id = last.id;
            self.remove(id).expect("it is there");
        }
        self.next = first;
    }

    /// One step to take back, and what it is. In an attempt, only when nothing
    /// is open.
    fn finished(&mut self, before: Self, first: u32, open: bool) -> Value {
        if open && self.in_attempt() {
            *self = before;
            return self.routed_json(&[], first);
        }
        self.as_one_step(first);
        self.routed_json(&before.items, first)
    }

    fn refuse_first(&mut self, reason: Option<Reason>) {
        let first = reason.and_then(|own| own.broken.into_iter().next());
        if let Some((piece, measures)) = first.filter(|_| self.in_attempt()) {
            self.refuse(&piece, &measures);
        }
    }

    /// The layers for tracks: those that are named, or all but the planes.
    fn track_layers(&self, named: &[String]) -> Result<Vec<String>, GeometryError> {
        let all = &self.base.copper_layers;
        if let Some(wrong) = named.iter().find(|layer| !all.contains(layer)) {
            let known: Vec<&str> = all.iter().map(String::as_str).collect();
            return Err(GeometryError::Unknown(unknown(
                "copper layer",
                wrong,
                &known,
            )));
        }
        if !named.is_empty() {
            return Ok(named.to_vec());
        }
        let outer = [all.first(), all.last()];
        let layers = all.iter();
        let layers = layers.filter(|layer| outer.contains(&Some(layer)) || !self.is_plane(layer));
        Ok(layers.cloned().collect())
    }

    /// Whether pours cover most of a layer and nobody has put tracks there.
    fn is_plane(&self, layer: &str) -> bool {
        let mut tracks = self.base.shapes.iter();
        if tracks.any(|shape| shape.source == Source::Track && shape.layer == layer) {
            return false;
        }
        let edges = self.base.shapes.iter().filter(|shape| shape.inset);
        let board: f64 = edges.map(|edge| outline_area(&edge.occupied)).sum();
        let pours = self.board().pours.iter();
        let pours = pours.filter(|pour| pour.layers.iter().any(|own| own == layer));
        let poured: f64 = pours.map(|pour| outline_area(&pour.outline)).sum();
        board > 0.0 && poured / board > PLANE
    }

    /// The copper of a net in connected groups, the pours filled as they would
    /// be now. Copper that no pad is connected to is left out.
    fn groups(&self, net: &str) -> Vec<Group> {
        let mut pours = self.board().pours.iter();
        if pours.any(|pour| pour.net.as_deref() == Some(net)) {
            let fills = Arc::clone(self.shared_fills());
            return fills.nets.get(net).cloned().unwrap_or_default();
        }
        let groups = joined_copper(self.board(), net, false).into_iter();
        let groups = groups.map(|shapes| Group {
            pads: pads_of(self.board(), &shapes),
            shapes,
            islands: Vec::new(),
        });
        groups.filter(|group| !group.pads.is_empty()).collect()
    }

    fn known_ends(&self, own: &Wanted) -> Result<(), GeometryError> {
        let groups = self.groups(&own.net);
        for end in [&own.from, &own.to].into_iter().flatten() {
            if !groups.iter().any(|group| end.is_in(self, group)) {
                let net = &own.net;
                return Err(GeometryError::Unknown(match end {
                    RouteEnd::Pad(part, pad) => format!("{part}.{pad} is not a pad of {net}"),
                    RouteEnd::At(at) => {
                        format!("no copper of {net} with a pad is at {},{}", at.x, at.y)
                    }
                }));
            }
        }
        Ok(())
    }

    /// What is still to be connected of a net, and why it is not: the rules
    /// that the cheapest way through copper of others would break. That goes
    /// rather through tracks and vias than through what cannot be moved. `why`
    /// is asked before each of these ways, until it says no.
    fn still_open(
        &self,
        own: &Wanted,
        options: &RouteOptions,
        why: &mut dyn FnMut() -> bool,
    ) -> Result<(Vec<Value>, Option<Reason>), GeometryError> {
        let groups = self.groups(&own.net);
        let Some(mut groups) = own.open(self, groups) else {
            return Ok((Vec::new(), None));
        };
        let ends = own.has_ends();
        if !ends {
            groups.sort_by_key(|group| std::cmp::Reverse(group.pads.len()));
        }
        let named = |group: &Group| -> Vec<String> {
            let pads = group.pads.iter().take(NAMED);
            pads.map(ToString::to_string).collect()
        };
        let starts = if ends { 0..1 } else { 1..groups.len() };
        let mut answers: Vec<Value> = starts
            .clone()
            .map(|index| json!({"pads": named(&groups[index])}))
            .collect();
        let mut job = self.job(
            vec![own.clone()],
            &RouteOptions {
                push: false,
                ..options.clone()
            },
        )?;
        let stay = Stay::of(options.keep.iter().cloned().collect(), None);
        job.movable = Movable::all_but(stay, self);
        let grid = grids(self.board(), &job.kit.pens).into_iter().next();
        let Some(grid) = grid else {
            return Ok((answers, None));
        };
        let mut router = None;
        let mut first = None;
        for (index, answer) in starts.zip(&mut answers) {
            if !why() {
                break;
            }
            let router =
                router.get_or_insert_with(|| Router::new(Site::new(self.copper(&job, grid))));
            let mut groups = groups.clone();
            groups.swap(0, index);
            let Some((way, broken)) = router.in_the_way(&own.net, &groups) else {
                continue;
            };
            let measures = router.worst(&broken);
            let movable = |other: Option<usize>| {
                other.is_some_and(|index| router.site.copper.piece_of(index).is_some())
            };
            // Without anything in the way nothing is there to be moved.
            let movable =
                !measures.is_empty() && measures.iter().all(|measure| movable(measure.other));
            answer["movable"] = json!(movable);
            let owners = self.owners(None);
            let violations = violations_json(self.board(), measures, owners);
            answer["violations"] = json!(violations);
            let scene = &router.site.copper.scene;
            let points = way.steps.iter().map(|(_, cell)| scene.grid().point(*cell));
            let points: Vec<Point> = points.collect();
            let ends = [way.steps.first(), way.steps.last()].into_iter().flatten();
            let ends = ends.map(|(layer, cell)| {
                let layer = scene.layers().nth(*layer).map(|layer| layer.1);
                json!({"at": point_json(scene.grid().point(*cell)), "layer": layer})
            });
            answer["ends"] = ends.collect();
            first.get_or_insert(Reason {
                broken,
                way: points,
            });
        }
        Ok((answers, first))
    }

    /// What was added since a change, and what is no longer there.
    fn routed_json(&self, before: &[super::draft::DraftItem], first: u32) -> Value {
        let own = || self.items.iter().filter(|item| item.id >= first);
        let (mut total, mut vias) = (0.0, 0);
        let mut widths: BTreeMap<String, f64> = BTreeMap::new();
        let mut moved: BTreeSet<&str> = BTreeSet::new();
        for item in own() {
            match &item.change {
                Change::Track { points, width, .. } => {
                    total += length(points);
                    *widths.entry(width.to_string()).or_default() += length(points);
                }
                Change::Via { .. } => vias += 1,
                Change::Unroute { ids } => moved.extend(self.nets_of(ids)),
                Change::Move { .. }
                | Change::Keepout { .. }
                | Change::Zone(_)
                | Change::Print(_) => {}
            }
        }
        let widths = widths.into_iter();
        let widths: BTreeMap<_, _> = widths
            .map(|(width, length)| (width, round_mm(length)))
            .collect();
        let still = |id: u32| self.items.iter().any(|item| item.id == id);
        let dropped = before.iter().filter(|item| !still(item.id));
        let dropped: Vec<u32> = dropped.map(|item| item.id).collect();
        for item in before.iter().filter(|item| dropped.contains(&item.id)) {
            if let Change::Track { net, .. } | Change::Via { net, .. } = &item.change {
                moved.insert(net);
            }
        }
        json!({
            "unit": "mm",
            "lengthMm": round_mm(total),
            "vias": vias,
            "widthsMm": widths,
            "added": own().next().is_some(),
            "ids": own().map(|item| item.id).collect::<Vec<_>>(),
            "moved": moved,
            "dropped": dropped,
        })
    }
}

#[cfg(test)]
mod improve_tests;
#[cfg(test)]
mod return_tests;
#[cfg(test)]
mod rule_tests;
#[cfg(test)]
pub(super) mod tests;
#[cfg(test)]
mod wish_tests;
