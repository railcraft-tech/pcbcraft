//! The ways of all nets together, on the grid only. Each net takes the way
//! that is best for it, also through places that another one has taken. Such a
//! place gets dearer from round to round, until all nets but one go elsewhere.
//! So none of them is first and takes the only way of another. PathFinder does
//! the same for the wires inside of an FPGA.
//!
//! Nothing is laid here. What comes of it is a proposal, and the engine lays of
//! it what keeps every rule.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};

use pcbcraft_domain::geometry::maze::{Leg, Way, CELL};
use pcbcraft_domain::geometry::{distance, Point, Shape};
use serde_json::{json, Value};

use super::super::draft::point_json;
use super::super::pours::Group;
use super::copper::Copper;
use super::engine::{InTime, BYTES};
use super::find::{beside, Finder, Mode, Part};
use super::site::{Site, Toll};
use super::traffic::Place;

/// What it costs to go where another net is, in free cells: in the first
/// round, how many times more in each one after it, and at most.
const BUSY: f64 = 0.5;
const DEARER: f64 = 1.15;
const MOST: f64 = 30.0;
/// What each quarrel about a place adds to its price from then on.
const QUARREL: f64 = 0.5;
/// When nets are still in conflict after some rounds, vias get cheaper: from
/// which round on, for how many rounds, and down to so many percent. They are
/// what makes room, and only a crowded board is to have more of them.
const CHEAPER_FROM: f64 = 10.0;
const CHEAPER_FOR: f64 = 30.0;
const CHEAPEST: f64 = 30.0;
/// So many nets look for their ways from the same state. The number does not
/// depend on that of the threads, so the result does not either.
const BATCH: usize = 16;
/// One net of so many looks for all of its ways anew, in conflict or not.
const ANEW: usize = 16;
/// Nets of a bundle look anew in each of the first rounds, so that each finds
/// where the others went.
const BUNDLED: usize = 8;
/// It ends after so many rounds that made nothing better.
const STALE: usize = 40;
const THREADS: usize = 12;
/// Conflicts this close to each other are one crowded place, and so many of
/// them are named.
const CROWD_MM: f64 = 1.0;
const NAMED: usize = 12;

/// What the plan came to.
pub(super) struct Plan {
    /// Of each net the ways in an order in which they can be laid. The nets
    /// with the fewest conflicts come first.
    pub ways: Vec<(String, Planned)>,
    pub crowded: Vec<Crowded>,
}

/// One connection of a net.
#[derive(Clone)]
pub(super) struct Planned {
    pub way: Way,
    pub legs: Vec<Leg>,
    shapes: Vec<Shape>,
    /// Its cells, for others to begin and to end at.
    part: Part,
    /// Where it begins and ends.
    joins: [Node; 2],
}

/// A place that several nets want in the end.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Crowded {
    /// None when it is about vias.
    pub layer: Option<String>,
    pub at: Point,
    pub nets: BTreeSet<String>,
}

impl Crowded {
    pub fn json(&self) -> Value {
        let mut place = json!({ "at": point_json(self.at), "nets": self.nets });
        match &self.layer {
            Some(layer) => place["layer"] = json!(layer),
            None => place["vias"] = json!(true),
        }
        place
    }
}

/// What a way can begin or end at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Node {
    /// A piece that the net had before, by its place in [`Course::parts`].
    Part(usize),
    /// Another way, by its number.
    Way(usize),
}

/// The ways of a net by their numbers. One that begins or ends at another has
/// the higher number.
type Ways = BTreeMap<usize, Planned>;
/// Those of them that want a place which another net has, and these places.
type Conflicts = Vec<(usize, Vec<Place>)>;

/// A net and how it is connected so far.
struct Course {
    net: String,
    /// The pieces that are to be connected, and how many pads each has.
    parts: Vec<(Part, usize)>,
    /// Those that nothing leads away from.
    walled: BTreeSet<usize>,
    beside: Vec<Range<usize>>,
    bundle: Option<usize>,
    ways: Ways,
    conflicts: Conflicts,
}

impl Course {
    /// How many connections are missing, but for those there is no way for.
    fn missing(&self) -> usize {
        (self.parts.len() - self.walled.len()).saturating_sub(1 + self.ways.len())
    }

    /// The ways that stay when those in conflict go, and with them those that
    /// begin or end at one that goes.
    fn kept(&self, conflicts: &Conflicts) -> Ways {
        let mut kept = Ways::new();
        for (number, own) in &self.ways {
            let is_there = |node: &Node| match node {
                Node::Way(way) => kept.contains_key(way),
                Node::Part(_) => true,
            };
            let conflict = conflicts.iter().any(|gone| gone.0 == *number);
            if !conflict && own.joins.iter().all(is_there) {
                kept.insert(*number, own.clone());
            }
        }
        kept
    }

    /// What some ways connect with each other.
    fn groups(&self, ways: &Ways, walled: &BTreeSet<usize>) -> Vec<Vec<Node>> {
        let parts = (0..self.parts.len()).filter(|part| !walled.contains(part));
        let mut groups: Vec<Vec<Node>> = parts.map(|part| vec![Node::Part(part)]).collect();
        for (number, own) in ways {
            let mut all = vec![Node::Way(*number)];
            for node in own.joins {
                let group = groups.iter().position(|group| group.contains(&node));
                all.extend(group.map(|at| groups.remove(at)).into_iter().flatten());
            }
            groups.push(all);
        }
        groups
    }
}

/// The best that was found so far.
struct Best {
    /// Ways in conflict and connections that are missing.
    open: usize,
    /// Of each net.
    ways: Vec<(Ways, Conflicts)>,
}

pub(super) struct Planner {
    site: Site,
    finders: Vec<Finder>,
    courses: Vec<Course>,
}

impl Planner {
    /// For nets with the groups that are to be connected.
    pub fn new(copper: Copper, wanted: &[(String, Vec<Group>)]) -> Self {
        let mut site = Site::new(copper);
        site.toll = Some(Toll::PUSHED);
        if let Some(traffic) = &mut site.traffic {
            traffic.own_holes = true;
        }
        let scene = &site.copper.scene;
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let threads = threads.min(THREADS).min(BYTES / Finder::bytes(scene));
        let finders = (0..threads.max(1)).map(|_| Finder::new(scene));
        let mut finders: Vec<Finder> = finders.collect();
        let courses = share(&mut finders, wanted, |finder, (net, groups)| {
            let beside = beside(&site.copper, net);
            finder.turn_to(beside.clone());
            let part = |group: &Group| {
                let part = finder.part(&site, net, group, Mode::Lay);
                (part, group.pads.len())
            };
            Course {
                net: net.clone(),
                parts: groups.iter().map(part).collect(),
                walled: BTreeSet::new(),
                beside,
                bundle: scene.kit.bundles.of_net(net),
                ways: Ways::new(),
                conflicts: Conflicts::new(),
            }
        });
        Self {
            site,
            finders,
            courses,
        }
    }

    pub fn run(mut self, in_time: InTime) -> Plan {
        let mut best: Option<Best> = None;
        let mut stale = 0;
        let nets = self.courses.len();
        // The nets that look for ways, and whether for all of them anew.
        let mut todo: Vec<(usize, bool)> = (0..nets).map(|net| (net, true)).collect();
        for round in 0.. {
            self.site.toll = Some(toll(round));
            self.look(&todo, in_time);
            self.compare();
            let open = self.courses.iter();
            let open = open.map(|own| own.conflicts.len() + own.missing()).sum();
            stale += 1;
            // While bundles form, a later round is the better one.
            let forms = self.courses.iter().any(|own| own.bundle.is_some()) && round < BUNDLED;
            let is_better = |best: &Best| open < best.open || (forms && open == best.open);
            if best.as_ref().is_none_or(is_better) {
                let ways = self.courses.iter();
                let ways = ways.map(|own| (own.ways.clone(), own.conflicts.clone()));
                best = Some(Best {
                    open,
                    ways: ways.collect(),
                });
                stale = 0;
            }
            if (open == 0 && !forms) || stale > STALE || !in_time() {
                break;
            }
            let again = |own: &Course| own.bundle.is_some() && round < BUNDLED;
            todo = (0..nets)
                .map(|net| (net, (net + round) % ANEW == 0 || again(&self.courses[net])))
                .filter(|(net, anew)| *anew || !self.courses[*net].conflicts.is_empty())
                .collect();
            // Another one is first each time.
            let first = round % todo.len().max(1);
            todo.rotate_left(first);
        }
        let best = best.into_iter().flat_map(|best| best.ways);
        for (own, best) in self.courses.iter_mut().zip(best) {
            (own.ways, own.conflicts) = best;
        }
        let crowded = self.crowded();
        self.courses.sort_by_key(|own| own.conflicts.len());
        let ways = self.courses.into_iter().flat_map(|own| {
            let ways = own.ways.into_values();
            ways.map(move |way| (own.net.clone(), way))
        });
        Plan {
            ways: ways.collect(),
            crowded,
        }
    }

    /// The nets in batches. Two of a bundle are never in the same one, so that
    /// each sees where the last one went.
    fn batches(&self, todo: &[(usize, bool)]) -> Vec<Vec<(usize, bool)>> {
        let mut batches: Vec<Vec<(usize, bool)>> = Vec::new();
        for &(net, anew) in todo {
            let bundle = |net: usize| self.courses[net].bundle;
            let own = bundle(net);
            let has_room = |batch: &&mut Vec<(usize, bool)>| {
                let mut nets = batch.iter();
                batch.len() < BATCH && (own.is_none() || nets.all(|other| bundle(other.0) != own))
            };
            match batches.iter_mut().find(has_room) {
                Some(batch) => batch.push((net, anew)),
                None => batches.push(vec![(net, anew)]),
            }
        }
        batches
    }

    /// Look for ways of these nets, batch by batch.
    fn look(&mut self, todo: &[(usize, bool)], in_time: InTime) {
        for batch in self.batches(todo) {
            let (site, courses) = (&self.site, &self.courses);
            let found = share(&mut self.finders, &batch, |finder, &(net, anew)| {
                ways(finder, site, &courses[net], anew, in_time)
            });
            for (&(net, _), found) in batch.iter().zip(found) {
                let Some((ways, walled)) = found else {
                    continue;
                };
                let own = &mut self.courses[net];
                own.walled = walled;
                for gone in std::mem::replace(&mut own.ways, ways).values() {
                    self.site.count(&gone.shapes, false);
                }
                for new in own.ways.values() {
                    self.site.count(&new.shapes, true);
                }
            }
        }
    }

    /// See which ways are in conflict, and remember where.
    fn compare(&mut self) {
        let site = &self.site;
        let found = share(&mut self.finders, &self.courses, |finder, own| {
            conflicts(finder, site, own)
        });
        for (own, found) in self.courses.iter_mut().zip(found) {
            for place in found.iter().flat_map(|way| &way.1) {
                self.site.quarrels.note(*place);
            }
            own.conflicts = found;
        }
    }

    /// Where most of the conflicts are.
    fn crowded(&self) -> Vec<Crowded> {
        let field = &self.site.copper.scene.field;
        let mut crowds: Vec<(Vec<Point>, Crowded)> = Vec::new();
        for own in &self.courses {
            for &(layer, cell) in own.conflicts.iter().flat_map(|way| &way.1) {
                let (layer, at) = (field.layers.get(layer), field.grid.point(cell));
                let mut known = crowds.iter_mut();
                let near = known.find(|(places, crowd)| {
                    crowd.layer.as_ref() == layer && distance(places[0], at) < CROWD_MM
                });
                if let Some((places, crowd)) = near {
                    places.push(at);
                    crowd.nets.insert(own.net.clone());
                    continue;
                }
                let crowd = Crowded {
                    layer: layer.cloned(),
                    at,
                    nets: BTreeSet::from([own.net.clone()]),
                };
                crowds.push((vec![at], crowd));
            }
        }
        crowds.retain(|(_, crowd)| crowd.nets.len() > 1);
        crowds.sort_by_key(|(places, _)| std::cmp::Reverse(places.len()));
        crowds.truncate(NAMED);
        let middle = |(places, crowd): (Vec<Point>, Crowded)| {
            let mean =
                |of: fn(&Point) -> f64| places.iter().map(of).sum::<f64>() / places.len() as f64;
            Crowded {
                at: Point::new(mean(|at| at.x), mean(|at| at.y)),
                ..crowd
            }
        };
        crowds.into_iter().map(middle).collect()
    }
}

/// The prices of a round.
fn toll(round: usize) -> Toll {
    let round = round as f64;
    let busy = (BUSY * DEARER.powf(round)).min(MOST);
    let cheaper = ((round - CHEAPER_FROM) / CHEAPER_FOR).clamp(0.0, 1.0);
    let price = |cells: f64| (cells * f64::from(CELL)) as u32;
    Toll {
        busy: price(busy),
        quarrel: price(QUARREL * (1.0 + busy)),
        known: price(QUARREL),
        via: price(busy),
        vias: (100.0 - (100.0 - CHEAPEST) * cheaper) as u32,
    }
}

/// Connect a net through whatever can make room: all of it, or only what it
/// lacks without the ways in conflict. Its ways, and the pieces that nothing
/// leads away from. None when nothing changes, or when the time is over.
fn ways(
    finder: &mut Finder,
    site: &Site,
    course: &Course,
    anew: bool,
    in_time: InTime,
) -> Option<(Ways, BTreeSet<usize>)> {
    let net = &course.net;
    // Others may have gone out of the way in this round.
    let conflicts = conflicts(finder, site, course);
    if conflicts.is_empty() && !anew {
        return None;
    }
    let mut walled = course.walled.clone();
    let mut ways = if anew {
        Ways::new()
    } else {
        course.kept(&conflicts)
    };
    let mut groups = course.groups(&ways, &walled);
    while groups.len() > 1 {
        let part = |node: &Node| match node {
            Node::Part(part) => &course.parts[*part].0,
            Node::Way(way) => &ways[way].part,
        };
        let pads = |node: &Node| match node {
            Node::Part(part) => course.parts[*part].1,
            Node::Way(_) => 0,
        };
        // As in the engine, a pour is better as an end.
        let first = (0..groups.len()).min_by_key(|&at| {
            let own = groups[at].iter();
            let poured = own.clone().any(|node| !part(node).islands.is_empty());
            (poured, own.map(pads).sum::<usize>())
        });
        let mut own = groups.swap_remove(first?);
        let from: Vec<&Part> = own.iter().map(part).collect();
        let others = groups.iter().enumerate();
        let others = others.flat_map(|(at, group)| group.iter().map(move |node| (at, *node)));
        let others: Vec<(usize, Node)> = others.collect();
        let to: Vec<&Part> = others.iter().map(|other| part(&other.1)).collect();
        let Some(way) = finder.find(site, net, (&from, &to), Mode::Lay, in_time) else {
            if !in_time() {
                return None;
            }
            walled.extend(own.iter().filter_map(|node| match node {
                Node::Part(part) => Some(*part),
                Node::Way(_) => None,
            }));
            continue;
        };
        let start = own[site.hit(&from, way.steps[0])];
        let (hit, end) = others[site.hit(&to, way.steps[way.steps.len() - 1])];
        let number = ways.keys().next_back().map_or(0, |last| last + 1);
        ways.insert(number, planned(finder, site, net, way, [start, end]));
        groups[hit].append(&mut own);
        groups[hit].push(Node::Way(number));
    }
    Some((ways, walled))
}

fn planned(finder: &Finder, site: &Site, net: &str, way: Way, joins: [Node; 2]) -> Planned {
    let (copper, grid) = (&site.copper, site.copper.scene.grid());
    let legs = finder.legs(site, net, &way, Mode::Lay);
    let tracks = legs.iter();
    let tracks = tracks.map(|leg| copper.track(net, leg, leg.points.clone()));
    let vias = way.vias().into_iter();
    let vias = vias.map(|cell| copper.via(net, grid.point(cell)));
    let (on, rules) = (&copper.board().copper_layers, &copper.draft.rules);
    let shapes = tracks.chain(vias).flat_map(|piece| piece.shapes(on, rules));
    // A via is there on every layer.
    let layers = copper.scene.layers().count();
    let vias = way.vias().into_iter();
    let vias = vias.flat_map(|cell| (0..layers).map(move |layer| (layer, cell)));
    let cells = way.steps.iter().copied().chain(vias);
    Planned {
        shapes: shapes.collect(),
        part: Part {
            cells: cells.map(|(layer, cell)| (layer, cell, 0)).collect(),
            islands: Vec::new(),
        },
        way,
        legs,
        joins,
    }
}

fn conflicts(finder: &mut Finder, site: &Site, course: &Course) -> Conflicts {
    finder.turn_to(course.beside.clone());
    let seen = finder.seen(site, &course.net, Mode::Lay);
    let ways = course.ways.iter();
    let ways = ways.map(|(number, own)| (*number, seen.busy(&own.way)));
    ways.filter(|own| !own.1.is_empty()).collect()
}

/// Give work to the threads. Each piece starts from the same state, so it does
/// not matter which of them does it.
fn share<T: Sync, R: Send>(
    finders: &mut [Finder],
    work: &[T],
    each: impl Fn(&mut Finder, &T) -> R + Sync,
) -> Vec<R> {
    let (next, each) = (&AtomicUsize::new(0), &each);
    let all = |finder: &mut Finder| {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(own) = work.get(index) else {
                return done;
            };
            done.push((index, each(finder, own)));
        }
    };
    let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
        let running = finders.iter_mut();
        let running = running.map(|finder| scope.spawn(|| all(finder)));
        let running: Vec<_> = running.collect();
        let done = running.into_iter();
        done.flat_map(|one| one.join().expect("a search ended"))
            .collect()
    });
    done.sort_by_key(|one| one.0);
    done.into_iter().map(|one| one.1).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::super::field::grids;
    use super::super::tests::{assert_sound, push, Table};
    use super::super::Wanted;
    use super::*;

    /// A wall from top to bottom on the only layer, with gaps at these
    /// heights, and two nets that both go through the middle by the shortest
    /// way.
    fn wall(gaps: &[f64]) -> Table {
        let mut table = Table::new(&["F.Cu"])
            .pad("A1", "A", -3.0, 0.5)
            .pad("A2", "A", 3.0, 0.5)
            .pad("B1", "B", -3.0, -0.5)
            .pad("B2", "B", 3.0, -0.5);
        let mut from = -4.8;
        for gap in gaps.iter().copied().chain([5.6]) {
            let to = gap - 0.8;
            table = table.track("GND", "F.Cu", (0.0, from), (0.0, to)).locked();
            from = gap + 0.8 - 0.4;
        }
        table
    }

    fn planned(table: Table) -> Plan {
        let draft = table.draft();
        let wanted = ["A", "B"].map(|net| Wanted::all_of(net, &draft.groups(net)));
        let job = draft.job(wanted.to_vec(), &push()).unwrap();
        let grid = grids(draft.board(), &job.kit.pens).remove(0);
        let copper = draft.copper(&job, grid);
        let open = ["A", "B"].map(|net| (net.to_string(), copper.groups(net)));
        Planner::new(copper, &open).run(&|| true)
    }

    #[test]
    fn nets_that_want_the_same_gap_agree_who_goes_elsewhere() {
        let plan = planned(wall(&[-3.0, 0.0]));
        assert_eq!(plan.crowded, []);
        let mut nets: Vec<&str> = plan.ways.iter().map(|own| own.0.as_str()).collect();
        nets.sort_unstable();
        assert_eq!(nets, ["A", "B"]);
        let lowest = plan.ways.iter().map(|own| {
            let points = own.1.legs.iter().flat_map(|leg| &leg.points);
            points.map(|at| at.y).fold(0.0, f64::min)
        });
        let mut lowest: Vec<f64> = lowest.collect();
        lowest.sort_by(f64::total_cmp);
        assert!(lowest[0] < -2.0 && lowest[1] > -1.0, "{lowest:?}");
        // The run that lays it keeps the rules.
        let mut draft = wall(&[-3.0, 0.0]).draft();
        let answer = draft.autoroute(&[], &push(), &|| 1.0).unwrap();
        assert_eq!(answer["ok"], true, "{answer}");
        assert_sound(&draft);
    }

    #[test]
    fn a_gap_that_is_too_narrow_for_all_is_named() {
        let plan = planned(wall(&[0.0]));
        assert_eq!(plan.ways.len(), 2);
        let crowd = &plan.crowded[0];
        assert_eq!(crowd.layer.as_deref(), Some("F.Cu"));
        assert_eq!(crowd.nets, BTreeSet::from(["A".into(), "B".into()]));
        assert!(distance(crowd.at, Point::new(0.0, 0.0)) < 1.0, "{crowd:?}");
        // There is no way for both, so each look at the clock costs some time.
        let looks = AtomicU32::new(0);
        let left = || 1.0 - 0.001 * f64::from(looks.fetch_add(1, Ordering::Relaxed));
        let mut draft = wall(&[0.0]).draft();
        let answer = draft.autoroute(&[], &push(), &left).unwrap();
        assert_eq!(answer["open"].as_array().unwrap().len(), 1, "{answer}");
        assert_eq!(answer["crowded"][0]["nets"], json!(["A", "B"]), "{answer}");
    }
}
