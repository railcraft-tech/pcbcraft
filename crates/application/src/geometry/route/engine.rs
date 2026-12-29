//! Connects nets one after another. When copper of others may be moved, a new
//! connection counts only once all that it pushed away is connected again.
//!
//! Several connections are tried at the same time, each from the same state,
//! and those that go together are kept in the order they were asked for. So
//! the result does not depend on which thread is faster.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pcbcraft_domain::geometry::{contains, distance, outline_window, Change, Point, Shape};

use super::super::draft::Draft;
use super::super::pours::{Group, Pads};
use super::copper::{plane, Copper, Piece, Scene, Use};
use super::router::{Outcome, Router};
use super::traffic::Place;
use super::RouteEnd;

/// How many connections may be made anew for one, at first and at most.
const FIRST_BUDGET: usize = 8;
const LAST_BUDGET: usize = 80;
/// How many are tried at the same time, and the memory they may take.
const TRIES: usize = 6;
const BYTES: usize = 1_500_000_000;

/// After so many new connections the pours are filled anew, to see what the
/// tracks cut out of them: at first, and at most when they stay whole.
const TOGETHER: usize = 8;
const MOST_TOGETHER: usize = 16;
/// What was cut is connected again with this budget, in so many rounds at
/// most. This share of the time is kept for it.
const MEND_BUDGET: usize = 24;
const MENDS: usize = 4;
const MEND: f64 = 0.05;

/// The share of the time that is left.
pub(super) type Left<'a> = &'a (dyn Fn() -> f64 + Sync);
pub(super) type InTime<'a> = &'a (dyn Fn() -> bool + Sync);

/// A net to connect.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Wanted {
    pub net: String,
    /// Pads that have to be connected with each other, set by set.
    pub whole: Vec<Pads>,
    /// Two places to connect instead of the whole net.
    pub from: Option<RouteEnd>,
    pub to: Option<RouteEnd>,
}

pub(super) struct Engine {
    now: State,
    /// The last state in which nothing was cut out of a pour.
    whole: State,
    /// What was done since that, and for which nets and groups.
    since: Vec<(Vec<Shape>, bool)>,
    made: Vec<(String, Pads)>,
    /// So many connections are looked at in smaller groups of `together`: among
    /// the ones that were made together some cut a pour for good.
    careful: usize,
    together: usize,
    routers: Vec<Router>,
    /// What the routers do not know yet.
    counted: Vec<(Vec<Shape>, bool)>,
    notes: Vec<Place>,
    /// Groups that nothing leads away from, whatever is moved.
    walled: BTreeSet<(String, Pads)>,
    /// What was connected at the start of the nets that have pours.
    poured: BTreeMap<String, Vec<Pads>>,
    start: Copper,
}

#[derive(Clone)]
struct State {
    copper: Copper,
    /// The pads of each net that are connected with each other, group by group.
    held: BTreeMap<String, Vec<Pads>>,
}

/// A net in the queue, with the groups that were tried in vain.
struct Open {
    wanted: Wanted,
    stuck: Vec<Pads>,
}

impl Open {
    fn new(wanted: Wanted) -> Self {
        Self {
            wanted,
            stuck: Vec::new(),
        }
    }
}

/// Do not start from these pads any more.
fn stick(queue: &mut [Open], net: &str, pads: Pads) {
    let mut open = queue.iter_mut();
    if let Some(open) = open.find(|open| open.wanted.net == net) {
        open.stuck.push(pads);
    }
}

/// A connection to try: the first of the groups to any of the others.
struct Try {
    net: String,
    groups: Vec<Group>,
}

struct Found {
    outcome: Outcome,
    gone: Vec<Piece>,
    new: Vec<Change>,
    notes: Vec<Place>,
}

impl RouteEnd {
    pub(super) fn is_in(&self, draft: &Draft, group: &Group) -> bool {
        match self {
            Self::Pad(part, number) => {
                let mut pads = group.pads.iter();
                pads.any(|pad| pad.part == *part && pad.number == *number)
            }
            Self::At(at) => {
                let mut shapes = group.shapes.iter();
                shapes.any(|&index| contains(&draft.board().shapes[index].occupied, *at))
            }
        }
    }
}

impl Wanted {
    /// To connect all of a net that is in these groups.
    pub fn all_of(net: &str, groups: &[Group]) -> Self {
        let pads = groups.iter().flat_map(|group| group.pads.iter().cloned());
        Self {
            net: net.into(),
            whole: vec![pads.chain([plane()]).collect()],
            from: None,
            to: None,
        }
    }

    /// The groups that are still to be connected to each other, of two ends
    /// the first at the front. `None` when there is nothing left to do.
    pub fn open(&self, draft: &Draft, groups: Vec<Group>) -> Option<Vec<Group>> {
        let Some(from) = self.from.as_ref().or(self.to.as_ref()) else {
            return parts(&groups, &self.whole);
        };
        let (from, mut others): (Vec<Group>, Vec<Group>) = groups
            .into_iter()
            .partition(|group| from.is_in(draft, group));
        if let Some(to) = self.to.as_ref().filter(|_| self.from.is_some()) {
            others.retain(|group| to.is_in(draft, group));
        }
        let open = !from.is_empty() && !others.is_empty();
        open.then(|| from.into_iter().chain(others).collect())
    }

    pub fn has_ends(&self) -> bool {
        self.from.is_some() || self.to.is_some()
    }
}

impl Engine {
    /// `poured` is what has to stay connected of the nets with pours.
    pub fn new(copper: Copper, wanted: &[Wanted], poured: &BTreeMap<String, Vec<Pads>>) -> Self {
        let scene = &copper.scene;
        let held: BTreeMap<String, Vec<Pads>> = scene
            .tools
            .keys()
            .map(|net| (net.clone(), pads_of(&copper.groups(net))))
            .collect();
        let tries: usize = wanted
            .iter()
            .map(|own| held[&own.net].len().max(2) - 1)
            .sum();
        let tries = tries.min(TRIES).min(BYTES / bytes(scene)).max(1);
        let mut routers = vec![Router::new(copper.clone())];
        while routers.len() < tries {
            routers.push(routers[0].twin());
        }
        let start = copper.clone();
        let now = State { copper, held };
        Self {
            whole: now.clone(),
            now,
            since: Vec::new(),
            made: Vec::new(),
            careful: 0,
            together: TOGETHER,
            routers,
            counted: Vec::new(),
            notes: Vec::new(),
            walled: BTreeSet::new(),
            poured: poured.clone(),
            start,
        }
    }

    /// Connect what can be connected until only this share of the time is
    /// left. The result, and whether there was time for it all.
    pub fn run(mut self, wanted: &[Wanted], until: f64, left: Left) -> (Draft, bool) {
        let mend = if self.poured.is_empty() { 0.0 } else { MEND };
        let in_time = self.run_all(wanted, &|| left() > until + mend);
        self.keep_whole(&|| left() > until);
        self.prune();
        (self.now.copper.draft, in_time)
    }

    /// Whether there was time for it all.
    fn run_all(&mut self, wanted: &[Wanted], in_time: InTime) -> bool {
        // Short ones first: they have the least ways to go.
        let mut open: Vec<(f64, &Wanted)> =
            wanted.iter().map(|own| (self.shortest(own), own)).collect();
        open.sort_by(|one, other| one.0.total_cmp(&other.0));
        let mut open: Vec<Wanted> = open.into_iter().map(|own| own.1.clone()).collect();
        let mut budget = FIRST_BUDGET;
        while !open.is_empty() {
            let mut stays = Vec::new();
            let Some(progress) = self.pass(open, &mut stays, budget, in_time) else {
                return false;
            };
            open = stays;
            if !progress {
                if budget >= LAST_BUDGET {
                    break;
                }
                budget = (budget * 3).min(LAST_BUDGET);
            }
        }
        true
    }

    /// Fill the pours anew, and see which nets are cut now.
    fn cut(&mut self) -> Vec<Wanted> {
        self.now.copper.refill();
        let mut cut = Vec::new();
        for (net, whole) in &self.poured {
            let groups = self.now.copper.groups(net);
            self.now.held.insert(net.clone(), pads_of(&groups));
            if parts(&groups, whole).is_some() {
                cut.push(Wanted {
                    net: net.clone(),
                    whole: whole.clone(),
                    from: None,
                    to: None,
                });
            }
        }
        cut
    }

    /// Connect what the last tracks have cut out of pours, or take them back.
    /// Which connections were taken back. A single one is to blame.
    fn keep_whole(&mut self, in_time: InTime) -> Vec<(String, Pads)> {
        if self.made.is_empty() {
            return Vec::new();
        }
        let made = std::mem::take(&mut self.made);
        if !self.poured.is_empty() && !self.mend(in_time) {
            self.now = self.whole.clone();
            self.made.clear();
            let undone = std::mem::take(&mut self.since).into_iter().rev();
            self.counted
                .extend(undone.map(|(shapes, there)| (shapes, !there)));
            match made.len() {
                1 => self.trusts(1),
                many => {
                    self.careful = many;
                    self.together = (many / 4).max(1);
                }
            }
            return made;
        }
        self.trusts(made.len());
        self.whole = self.now.clone();
        self.since.clear();
        Vec::new()
    }

    /// So many connections were looked at.
    fn trusts(&mut self, made: usize) {
        if self.careful == 0 {
            self.together = (2 * self.together).min(MOST_TOGETHER);
            return;
        }
        self.careful = self.careful.saturating_sub(made);
        if self.careful == 0 {
            self.together = TOGETHER;
        }
    }

    /// Whether nothing is cut any more.
    fn mend(&mut self, in_time: InTime) -> bool {
        for _ in 0..MENDS {
            let cut = self.cut();
            if cut.is_empty() {
                return !self.now.copper.starves();
            }
            let mut queue: Vec<Open> = cut.into_iter().map(Open::new).collect();
            loop {
                let tries = self.next_tries(&mut queue, &mut Vec::new());
                if tries.is_empty() {
                    break;
                }
                let done = self.attempt(tries, &mut queue, MEND_BUDGET, in_time);
                let some = !std::mem::take(&mut self.made).is_empty();
                if done.is_none() || !some {
                    return false;
                }
            }
        }
        self.cut().is_empty() && !self.now.copper.starves()
    }

    /// Take away what leads nowhere since tracks and vias were moved.
    fn prune(&mut self) {
        let first = self.start.draft.next;
        let mut nets: BTreeSet<String> = BTreeSet::new();
        for item in self
            .now
            .copper
            .draft
            .items
            .iter()
            .filter(|item| item.id >= first)
        {
            match &item.change {
                Change::Track { net, .. } | Change::Via { net, .. } => {
                    nets.insert(net.clone());
                }
                Change::Unroute { ids } => {
                    let own = self.start.draft.nets_of(ids).into_iter();
                    nets.extend(own.map(str::to_string));
                }
                Change::Move { .. } | Change::Keepout { .. } | Change::Zone(_) => {}
            }
        }
        for net in nets {
            let mut stays = BTreeSet::new();
            while self.prune_one(&net, &mut stays) {}
        }
    }

    /// One piece of a net that leads nowhere, or the tail of one, but for those
    /// that turned out to be needed. Whether there was any.
    fn prune_one(&mut self, net: &str, stays: &mut BTreeSet<Piece>) -> bool {
        let first = self.start.draft.next;
        let copper = &self.now.copper;
        let shapes = copper.board().shapes.iter().enumerate();
        let own = shapes.filter(|(_, shape)| shape.net.as_deref() == Some(net));
        let pieces: BTreeSet<Piece> = own
            .filter_map(|(index, _)| copper.piece_of(index))
            .collect();
        for piece in pieces.difference(&stays.clone()).copied() {
            let is_new = matches!(piece, Piece::Item(id) if id >= first);
            let shorter = match copper.use_of(piece, net) {
                Use::Full => continue,
                Use::None if is_new || !self.start.leads_nowhere(piece, net) => None,
                Use::UpTo(along) if is_new || self.start.use_of(piece, net) == Use::Full => {
                    let shorter = copper.without_tail(piece, &along, net);
                    match shorter.filter(|own| copper.broken_by(own).is_empty()) {
                        None => continue,
                        shorter => shorter,
                    }
                }
                _ => continue,
            };
            let before = self.now.copper.clone();
            self.now.copper.take(piece, &mut []);
            if let Some(shorter) = shorter {
                self.now.copper.draft.put(shorter);
            }
            let groups = self.now.copper.groups(net);
            let cuts = parts(&groups, &pads_of(&before.groups(net))).is_some();
            // It may be what a pad has beside too few bridges.
            if cuts || !self.now.copper.hungry(net).is_subset(&before.hungry(net)) {
                self.now.copper = before;
                stays.insert(piece);
            }
            return true;
        }
        false
    }

    /// The least distance between two groups that are to be connected.
    fn shortest(&self, own: &Wanted) -> f64 {
        let groups = self.now.copper.groups(&own.net);
        let Some(groups) = own.open(&self.now.copper.draft, groups) else {
            return 0.0;
        };
        let shapes = &self.now.copper.board().shapes;
        let middle = |index: &usize| outline_window(&shapes[*index].occupied).center();
        let middles = groups.iter().map(|group| group.shapes.iter().map(middle));
        let middles: Vec<Vec<Point>> = middles.map(Iterator::collect).collect();
        let mut least = f64::INFINITY;
        for (index, one) in middles.iter().enumerate() {
            for other in middles[index + 1..].iter().flatten() {
                for at in one {
                    least = least.min(distance(*at, *other));
                }
            }
        }
        least
    }

    /// Try every net until it is connected or stuck. What another pass may
    /// connect `stays`. Whether anything was connected, or `None` when the
    /// time is over.
    fn pass(
        &mut self,
        open: Vec<Wanted>,
        stays: &mut Vec<Wanted>,
        budget: usize,
        in_time: InTime,
    ) -> Option<bool> {
        let mut progress = false;
        let mut queue: Vec<Open> = open.iter().cloned().map(Open::new).collect();
        loop {
            let tries = self.next_tries(&mut queue, stays);
            let done = tries.is_empty();
            if !done {
                self.attempt(tries, &mut queue, budget, in_time)?;
            }
            if self.made.len() >= self.together || done {
                let some = !self.made.is_empty();
                let undone = self.keep_whole(in_time);
                progress |= some && undone.is_empty();
                let single = undone.len() == 1;
                for (net, pads) in undone {
                    let is_there = |own: &Wanted| own.net == net;
                    let queued = queue.iter().any(|open| is_there(&open.wanted));
                    if !queued && !stays.iter().any(is_there) {
                        let again = open.iter().find(|own| is_there(own));
                        queue.extend(again.cloned().map(Open::new));
                    }
                    if single {
                        stick(&mut queue, &net, pads);
                    }
                }
            }
            if done && queue.is_empty() {
                return Some(progress);
            }
        }
    }

    /// Try some connections and keep those that go together. `None` when the
    /// time is over.
    fn attempt(
        &mut self,
        tries: Vec<Try>,
        queue: &mut [Open],
        budget: usize,
        in_time: InTime,
    ) -> Option<()> {
        let found = self.search(&tries, budget, in_time);
        self.counted.clear();
        self.notes.clear();
        let mut done = Some(());
        let mut as_seen = true;
        for (own, found) in tries.into_iter().zip(found) {
            self.notes.extend(&found.notes);
            let pads = own.groups[0].pads.clone();
            match found.outcome {
                Outcome::Connected if self.careful > 0 && self.made.len() >= self.together => {}
                // When it does not go with the ones before, it is tried again.
                Outcome::Connected => {
                    if self.settle(&own.net, &found) {
                        self.made.push((own.net, pads));
                        as_seen = false;
                    } else if as_seen {
                        stick(queue, &own.net, pads);
                    }
                }
                Outcome::OutOfTime => done = None,
                Outcome::Crowded => stick(queue, &own.net, pads),
                Outcome::NoWay => {
                    self.walled.insert((own.net, pads));
                }
            }
        }
        done
    }

    /// The next connections, of each net one before any gets a second.
    fn next_tries(&self, queue: &mut Vec<Open>, stays: &mut Vec<Wanted>) -> Vec<Try> {
        let mut starts: Vec<Vec<Try>> = Vec::new();
        queue.retain(|open| {
            if starts.len() == self.routers.len() {
                return true;
            }
            let net = &open.wanted.net;
            let groups = self.now.copper.groups(net);
            let Some(groups) = open.wanted.open(&self.now.copper.draft, groups) else {
                return false;
            };
            let walled = |pads: &Pads| self.walled.contains(&(net.clone(), pads.clone()));
            let mut order: Vec<usize> = (0..groups.len()).collect();
            if open.wanted.has_ends() {
                order.truncate(1);
            } else {
                order.sort_by_key(|&index| size(&groups[index]));
            }
            order.retain(|&index| !walled(&groups[index].pads));
            let mut free = order.clone();
            free.retain(|&index| !open.stuck.contains(&groups[index].pads));
            // The last one is what the others are connected to.
            free.truncate((groups.len() - 1).min(self.routers.len()));
            if free.is_empty() {
                if !order.is_empty() {
                    stays.push(open.wanted.clone());
                }
                return false;
            }
            let own = free.into_iter().map(|start| {
                let mut groups = groups.clone();
                let from = groups.remove(start);
                groups.insert(0, from);
                Try {
                    net: net.clone(),
                    groups,
                }
            });
            starts.push(own.collect());
            true
        });
        let mut tries = Vec::new();
        let mut starts: Vec<_> = starts.into_iter().map(Vec::into_iter).collect();
        while tries.len() < self.routers.len() {
            let before = tries.len();
            tries.extend(starts.iter_mut().filter_map(Iterator::next));
            if tries.len() == before {
                break;
            }
        }
        tries.truncate(self.routers.len());
        tries
    }

    /// Try connections at the same time. Every router learns what is new.
    fn search(&mut self, tries: &[Try], budget: usize, in_time: InTime) -> Vec<Found> {
        let (copper, held) = (&self.now.copper, &self.now.held);
        let (counted, notes) = (&self.counted, &self.notes);
        std::thread::scope(|scope| {
            let running: Vec<_> = self
                .routers
                .iter_mut()
                .enumerate()
                .map(|(index, router)| {
                    let own = tries.get(index);
                    scope.spawn(move || {
                        router.back_to(copper, counted, notes);
                        own.map(|own| connect(router, held, own, budget, in_time))
                    })
                })
                .collect();
            let done = running.into_iter();
            done.filter_map(|router| router.join().expect("a router ended"))
                .collect()
        })
    }

    /// Take over a connection when it goes with what was settled since it was
    /// looked for.
    fn settle(&mut self, net: &str, found: &Found) -> bool {
        if !found.gone.iter().all(|piece| self.now.copper.has(*piece)) {
            return false;
        }
        let before = self.now.copper.draft.clone();
        let mark = before.next;
        let mut counted = Vec::new();
        let mut nets = BTreeSet::from([net.to_string()]);
        for piece in &found.gone {
            let shapes = self.now.copper.shapes_of(*piece);
            nets.extend(shapes.first().and_then(|shape| shape.net.clone()));
            self.now.copper.take(*piece, &mut []);
            counted.push((shapes, false));
        }
        let mut fits = true;
        for change in &found.new {
            fits = fits && self.now.copper.broken_by(change).is_empty();
            let first = self.now.copper.board().shapes.len();
            self.now.copper.draft.put(change.clone());
            counted.push((self.now.copper.board().shapes[first..].to_vec(), true));
        }
        fits = fits && self.now.copper.neck_since(mark).is_none();
        let mut held = Vec::new();
        for own in nets {
            let groups = self.now.copper.groups(&own);
            let before = &self.now.held[&own];
            fits = fits && parts(&groups, before).is_none();
            // One connection more than there was.
            fits = fits && (own != net || groups.len() < before.len());
            held.push((own, pads_of(&groups)));
        }
        if fits {
            self.now.held.extend(held);
            self.counted.extend(counted.iter().cloned());
            self.since.extend(counted);
        } else {
            self.now.copper.draft = before;
        }
        fits
    }
}

/// The memory a router takes.
fn bytes(scene: &Scene) -> usize {
    let layers = scene.field.layers.len();
    let sizes = layers * scene.kit.pens.len() + scene.kit.drills.len();
    scene.grid().len() * (4 * sizes + 2 * layers + 18 * scene.layers().count())
}

/// Make one connection, and make those again that it breaks.
fn connect(
    router: &mut Router,
    held: &BTreeMap<String, Vec<Pads>>,
    own: &Try,
    mut budget: usize,
    in_time: InTime,
) -> Found {
    let mark = router.copper.draft.next;
    let mut pushed = BTreeSet::new();
    let mut outcome = router.connect(&own.net, own.groups.clone(), &mut pushed, in_time);
    if outcome == Outcome::Connected {
        let own_held = pads_of(&router.copper.groups(&own.net));
        let mut open: VecDeque<String> = pushed.into_iter().collect();
        while let Some(net) = open.pop_front() {
            let held = if net == own.net {
                &own_held
            } else {
                &held[&net]
            };
            let Some(groups) = parts(&router.copper.groups(&net), held) else {
                continue;
            };
            if budget == 0 {
                outcome = Outcome::Crowded;
                break;
            }
            budget -= 1;
            let mut pushed = BTreeSet::new();
            match rejoin(router, &net, groups, &mut pushed, in_time) {
                Outcome::Connected => {}
                Outcome::OutOfTime => {
                    outcome = Outcome::OutOfTime;
                    break;
                }
                Outcome::NoWay | Outcome::Crowded => {
                    outcome = Outcome::Crowded;
                    break;
                }
            }
            open.push_front(net);
            for other in pushed {
                if !open.contains(&other) {
                    open.push_back(other);
                }
            }
        }
    }
    let new = router.copper.draft.items.iter();
    let new = new.filter(|item| item.id >= mark && !matches!(item.change, Change::Unroute { .. }));
    let old = |piece: &Piece| !matches!(piece, Piece::Item(id) if *id >= mark);
    Found {
        outcome,
        gone: router.gone.iter().copied().filter(old).collect(),
        new: new.map(|item| item.change.clone()).collect(),
        notes: router.notes.clone(),
    }
}

/// Connect any two groups of a net.
fn rejoin(
    router: &mut Router,
    net: &str,
    groups: Vec<Group>,
    pushed: &mut BTreeSet<String>,
    in_time: InTime,
) -> Outcome {
    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by_key(|&index| size(&groups[index]));
    for start in order {
        let mut groups = groups.clone();
        let from = groups.remove(start);
        groups.insert(0, from);
        let outcome = router.connect(net, groups, pushed, in_time);
        if outcome != Outcome::NoWay {
            return outcome;
        }
    }
    Outcome::NoWay
}

fn pads_of(groups: &[Group]) -> Vec<Pads> {
    groups.iter().map(|group| group.pads.clone()).collect()
}

/// The groups that the first of these sets of pads is divided into, or `None`
/// when each is in one group.
fn parts(groups: &[Group], whole: &[Pads]) -> Option<Vec<Group>> {
    whole.iter().find_map(|pads| {
        let own = groups.iter();
        let own = own.filter(|group| !group.pads.is_disjoint(pads));
        let own: Vec<Group> = own.cloned().collect();
        (own.len() > 1).then_some(own)
    })
}

/// The smallest is where to start: one that is not a pour, with the fewest
/// pads. The search ends at the first thing it finds, so a pour is better as
/// an end.
fn size(group: &Group) -> (bool, usize) {
    (!group.islands.is_empty(), group.pads.len())
}
