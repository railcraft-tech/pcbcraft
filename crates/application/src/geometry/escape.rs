//! Whether a pad can be left by a track or a via of its net, by the rules of
//! [`super::check`], and what is in the way when it cannot. A grid over the
//! surroundings of the pad proposes ways. What the answer calls possible has
//! passed the check itself.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use pcbcraft_domain::geometry::ways::{
    straightened, Ends, Fits, Floor, Lead, Spread, Walk, Wall, Walls,
};
use pcbcraft_domain::geometry::{
    contains, distance, filled_separation, joined_copper, occupied_window, window_gap,
    BoardGeometry, ClearanceClass, ClearanceRules, GeometryError, Grid, Item, Outline, Point,
    Quantity, Shape, Source, Window,
};
use pcbcraft_domain::names::{natural, unknown};
use serde_json::{json, Value};

use super::check::{near, place, reach, violations_json, Candidate, Measure, Owners, Placed};
use super::custom::{beside_hole, forbidden_json, name_unread, Custom};
use super::draft::{pads_of, point_json};
use super::dump::round_mm;
use super::shapes::find_pad;

/// Between two points of the grid, on dense boards and on others.
const STEPS: [f64; 2] = [0.025, 0.05];
/// A track and its gap that are narrower than this make a board dense.
const DENSE: f64 = 0.25;
/// Points for one layer. A larger area gets a coarser grid.
const POINTS: f64 = 250_000.0;
/// Objects named at a narrow place, the worst ones.
const OBJECTS: usize = 6;
/// Places measured at most to find the narrowest one of the best way.
const LOOKS: usize = 64;
/// A way with less than this to spare can be taken for closed. In mm.
const SNUG: f64 = 1e-4;
/// What may not touch has to be this far away.
const APART: f64 = 2e-6;

#[derive(Debug, Clone, PartialEq)]
pub struct EscapeOptions {
    /// Of the track. Omitted sizes come from the net class.
    pub width: Option<f64>,
    pub diameter: Option<f64>,
    pub drill: Option<f64>,
    /// Whether the hole of a via may be in a pad.
    pub via_in_pad: bool,
    /// Where tracks may go. `None` is every copper layer.
    pub layers: Option<Vec<String>>,
    /// How far from the pad a way has to get.
    pub distance: f64,
}

impl Default for EscapeOptions {
    fn default() -> Self {
        Self {
            width: None,
            diameter: None,
            drill: None,
            via_in_pad: false,
            layers: None,
            distance: 1.0,
        }
    }
}

/// How one pad can be left, or what is in the way.
pub fn escape_pad(
    board: &BoardGeometry,
    rules: &ClearanceRules,
    (reference, number): (&str, &str),
    options: &EscapeOptions,
) -> Result<Value, GeometryError> {
    find_pad(board, reference, number)?;
    let pens = Pens::new(board, options)?;
    let name = format!("{reference}.{number}");
    let bad = |why: &str| GeometryError::Unknown(format!("{name} {why}"));
    let pads = Pad::of_part(board, reference);
    let mut pads = pads.into_iter().filter(|pad| pad.number == number);
    let pad = pads.next().ok_or_else(|| bad("has no copper"))?;
    let net = pad.net.ok_or_else(|| bad("has no net to leave it with"))?;
    let net = Net::new(board, rules, net, &pens, options)?;
    let mut answer = leave(&net, &pad).json(&net, &pad);
    name_unread(&mut answer, rules, net.items());
    answer["unit"] = json!("mm");
    answer["ref"] = json!(reference);
    Ok(answer)
}

/// The same for every pad of a part that has something to be connected to.
/// Those that cannot be left come first.
pub fn escape_part(
    board: &BoardGeometry,
    rules: &ClearanceRules,
    reference: &str,
    options: &EscapeOptions,
) -> Result<Value, GeometryError> {
    let pads = Pad::of_part(board, reference);
    if pads.is_empty()
        && !board
            .footprints
            .iter()
            .any(|own| own.reference == reference)
    {
        return Err(board.no_symbol(reference));
    }
    let pens = Pens::new(board, options)?;
    let mut nets: BTreeMap<&str, Net> = BTreeMap::new();
    let mut rows = Vec::new();
    let mut alone = 0;
    for pad in &pads {
        let Some(name) = pad.net.filter(|net| !is_alone(board, net)) else {
            alone += 1;
            continue;
        };
        if !nets.contains_key(name) {
            nets.insert(name, Net::new(board, rules, name, &pens, options)?);
        }
        let net = &nets[name];
        let mut row = leave(net, pad).json(net, pad);
        // The exact ways are in the answer about one pad.
        for key in ["track", "via", "viaTrack", "viaInPad"] {
            row.as_object_mut().and_then(|row| row.remove(key));
        }
        if row["ok"] == true {
            row.as_object_mut().and_then(|row| row.remove("forbidden"));
        }
        rows.push(row);
    }
    rows.sort_by_key(|row| row["ok"] == true);
    let closed = rows.iter().filter(|row| row["ok"] == false).count();
    let mut answer = json!({
        "unit": "mm",
        "ref": reference,
        "ok": closed == 0,
        "closed": closed,
        "alone": alone,
        "pads": rows,
    });
    name_unread(&mut answer, rules, nets.values().flat_map(Net::items));
    Ok(answer)
}

/// On a grid that is made finer as long as it cannot tell what is too narrow.
fn leave(net: &Net, pad: &Pad) -> Leaving {
    let finer = |parts: f64| Site::new(net, pad, parts).leave();
    let mut leaving = finer(1.0);
    for parts in [2.0, 4.0] {
        if leaving.is_ok() || !leaving.unsure {
            break;
        }
        leaving = finer(parts);
    }
    leaving
}

/// Whether a hole at a place touches a pad of the net, among some shapes.
pub(super) fn is_hole_in_pad(
    board: &BoardGeometry,
    among: &[usize],
    net: &str,
    at: Point,
    drill: f64,
) -> bool {
    let reach = drill / 2.0 + APART;
    pads_of_net(board, among, net).any(|pad| Wall::around(pad, reach).missing(at) > 0.0)
}

fn pads_of_net<'a>(
    board: &'a BoardGeometry,
    among: &'a [usize],
    net: &'a str,
) -> impl Iterator<Item = &'a Outline> {
    let shapes = among.iter().map(|&index| &board.shapes[index]);
    let pads = shapes
        .filter(move |shape| shape.source == Source::Pad && shape.net.as_deref() == Some(net));
    pads.map(|pad| &pad.occupied)
}

/// Whether a net has no more than one pad, so nothing to connect.
pub(super) fn is_alone(board: &BoardGeometry, net: &str) -> bool {
    let pads = board.shapes.iter().filter(|shape| {
        shape.source == Source::Pad && shape.net.as_deref() == Some(net) && shape.pad.is_some()
    });
    let pads: BTreeSet<_> = pads.map(|pad| (&pad.reference, &pad.pad)).collect();
    pads.len() < 2
}

/// A pad with its copper, as indexes into the shapes of the board.
struct Pad<'a> {
    number: &'a str,
    net: Option<&'a str>,
    shapes: Vec<usize>,
}

impl<'a> Pad<'a> {
    /// Pads with one number count as one.
    fn of_part(board: &'a BoardGeometry, reference: &str) -> Vec<Self> {
        let mut pads: BTreeMap<_, Self> = BTreeMap::new();
        for (index, shape) in board.shapes.iter().enumerate() {
            let is_copper = matches!(shape.clearance_class, ClearanceClass::Copper { .. });
            if shape.source != Source::Pad
                || !is_copper
                || shape.reference.as_deref() != Some(reference)
            {
                continue;
            }
            let number = shape.pad.as_deref().unwrap_or_default();
            let pad = pads.entry((natural(number), number)).or_insert(Self {
                number,
                net: shape.net.as_deref(),
                shapes: Vec::new(),
            });
            pad.shapes.push(index);
        }
        pads.into_values().collect()
    }
}

/// The track on each copper layer and the via as the options ask for them,
/// somewhere.
struct Pens {
    tracks: Vec<Candidate>,
    via: Candidate,
}

impl Pens {
    fn new(board: &BoardGeometry, options: &EscapeOptions) -> Result<Self, GeometryError> {
        if !options.distance.is_finite() || options.distance <= 0.0 {
            let given = format!("distance {}", options.distance);
            return Err(GeometryError::BadLength(given));
        }
        let known: Vec<&str> = board.copper_layers.iter().map(String::as_str).collect();
        let mut wanted = options.layers.iter().flatten();
        if let Some(layer) = wanted.find(|layer| !known.contains(&layer.as_str())) {
            let message = unknown("copper layer", layer, &known);
            return Err(GeometryError::Unknown(message));
        }
        let at = Point::new(0.0, 0.0);
        let tracks = board.copper_layers.iter().map(|layer| Candidate::Track {
            points: vec![at, at],
            layer: layer.clone(),
            width: options.width,
        });
        Ok(Self {
            tracks: tracks.collect(),
            via: Candidate::Via {
                at,
                diameter: options.diameter,
                drill: options.drill,
            },
        })
    }
}

/// A track of a net on one layer. Custom rules can ask for something else on
/// each.
struct OnLayer<'a> {
    name: &'a str,
    track: Placed<'a>,
    width: f64,
    custom: Custom<'a>,
    /// The custom rule that allows no tracks here, or not of this width.
    closed_by: Option<Arc<str>>,
}

/// What is the same for all pads of a net.
struct Net<'a> {
    board: &'a BoardGeometry,
    rules: &'a ClearanceRules,
    options: &'a EscapeOptions,
    name: &'a str,
    /// On every copper layer.
    tracks: Vec<OnLayer<'a>>,
    via: Placed<'a>,
    /// What custom rules say about its vias.
    for_vias: Custom<'a>,
    diameter: f64,
    drill: f64,
    clearance: f64,
    /// Nothing farther away matters to a rule.
    reach: f64,
    /// Its tracks, vias, and pads, in groups that are connected.
    groups: Vec<Vec<usize>>,
    /// As they were last filled.
    pours: Vec<usize>,
}

impl<'a> Net<'a> {
    fn new(
        board: &'a BoardGeometry,
        rules: &'a ClearanceRules,
        name: &'a str,
        pens: &'a Pens,
        options: &'a EscapeOptions,
    ) -> Result<Self, GeometryError> {
        let size = |sizes: &Value, key: &str| sizes[key].as_f64().unwrap_or_default();
        let small = |small: &Measure| {
            let size = if small.is_most() { "large" } else { "small" };
            let told = small.told();
            GeometryError::Unknown(format!("too {size} for this board: {told}"))
        };
        let (mut tracks, mut refused) = (Vec::new(), None);
        for (pen, layer) in pens.tracks.iter().zip(&board.copper_layers) {
            let (track, broken, sizes) = place(board, rules, name, pen)?;
            let custom = Custom::of(board, rules, &track.item);
            let broken = broken.first();
            refused = refused.or_else(|| broken.map(small));
            let by_width = broken.map(|own| own.custom.clone().unwrap_or("board minimum".into()));
            tracks.push(OnLayer {
                name: layer,
                width: size(&sizes, "width"),
                closed_by: custom.ban_everywhere().or(by_width),
                custom,
                track,
            });
        }
        if let Some(refused) = refused.filter(|_| tracks.iter().all(|own| own.closed_by.is_some()))
        {
            return Err(refused);
        }
        let (via, broken, via_sizes) = place(board, rules, name, &pens.via)?;
        if let Some(broken) = broken.first() {
            return Err(small(broken));
        }
        let is_pour = |&index: &usize| {
            let shape = &board.shapes[index];
            shape.source == Source::Zone && shape.net.as_deref() == Some(name)
        };
        Ok(Self {
            board,
            rules,
            options,
            name,
            tracks,
            for_vias: Custom::of(board, rules, &via.item),
            via,
            diameter: size(&via_sizes, "diameter"),
            drill: size(&via_sizes, "drill"),
            clearance: rules.for_net(Some(name)),
            reach: reach(board, rules),
            groups: joined_copper(board, name, false),
            pours: (0..board.shapes.len()).filter(is_pour).collect(),
        })
    }

    /// Its tracks and its via, for the custom rules.
    fn items(&self) -> impl Iterator<Item = Item<'a>> + '_ {
        let tracks = self.tracks.iter().map(|own| own.track.item);
        tracks.chain([self.via.item])
    }

    fn on(&self, layer: &str) -> &OnLayer<'a> {
        let mut tracks = self.tracks.iter();
        let own = tracks.find(|own| own.name == layer);
        own.expect("a track was placed on every copper layer")
    }

    /// The widest of its tracks where they may be.
    fn width(&self) -> f64 {
        let open = self.tracks.iter().filter(|own| own.closed_by.is_none());
        open.map(|own| own.width).fold(0.0, f64::max)
    }

    /// What custom rules forbid for this net everywhere on a layer or on the
    /// board.
    fn forbidden(&self) -> Vec<Value> {
        let tracks = self
            .tracks
            .iter()
            .filter_map(|own| Some((own.name, own.closed_by.clone()?)));
        forbidden_json(tracks, self.for_vias.ban_everywhere())
    }

    /// Whether the pad is connected to another one.
    fn is_connected(&self, pad: &Pad) -> bool {
        let is_pad = |&index: &usize| self.board.shapes[index].source == Source::Pad;
        let (mut found, mut left): (Vec<_>, Vec<_>) =
            self.groups.iter().partition(|group| holds(group, pad));
        if found
            .iter()
            .any(|group| pads_of(self.board, group).len() > 1)
        {
            return true;
        }
        // From pour to pour, over the copper that touches both.
        let mut pours = self.pours.clone();
        while let Some(group) = found.pop() {
            let (here, others): (Vec<_>, Vec<_>) = pours
                .into_iter()
                .partition(|&pour| group.iter().any(|&own| self.touch(own, pour)));
            pours = others;
            for pour in here {
                let touches = |group: &&Vec<usize>| group.iter().any(|&own| self.touch(own, pour));
                // The first pad is enough.
                let mut with_pads = left.iter().filter(|group| group.iter().any(is_pad));
                if with_pads.any(touches) {
                    return true;
                }
                let (more, others): (Vec<_>, Vec<_>) = left.into_iter().partition(touches);
                found.extend(more);
                left = others;
            }
        }
        false
    }

    fn touch(&self, own: usize, pour: usize) -> bool {
        let (one, other) = (&self.board.shapes[own], &self.board.shapes[pour]);
        let window = |index: usize| self.board.shape_window(index).occupied;
        one.layer == other.layer
            && window_gap(window(own), window(pour)) <= APART
            && filled_separation(&one.occupied, &other.occupied).distance <= APART
    }

    /// How far the middle of a pen has to stay away from a shape. The rules are
    /// those of `Placed::against`.
    fn wall(&self, shape: &'a Shape, pen: &Pen) -> Option<Wall<'a>> {
        let same = shape.net.as_deref() == Some(self.name);
        let on_layer = pen
            .layer
            .map_or(shape.layer.ends_with(".Cu"), |layer| layer == shape.layer);
        let is_copper = matches!(shape.clearance_class, ClearanceClass::Copper { .. });
        let copper = |gap: f64| Some(pen.copper + gap.max(APART));
        let hole = |gap: f64| pen.hole.map(|hole| hole + gap.max(APART));
        let (placed, custom) = match pen.layer.map(|layer| self.on(layer)) {
            Some(own) => (&own.track, &own.custom),
            None => (&self.via, &self.for_vias),
        };
        let gap = |what, here, usual| custom.gap_beside(what, (shape, here), usual);
        let here = Some(shape.layer.as_str());
        let reach = match (shape.source, &shape.clearance_class) {
            (Source::Track | Source::Pad | Source::Via | Source::Graphic, _)
                if is_copper && !same =>
            {
                let clearance = custom.clearance_beside(shape, placed.clearance_to(shape));
                let copper = on_layer.then(|| copper(clearance)).flatten();
                let usual = self.rules.min_hole_clearance;
                farther(copper, hole(gap(Quantity::HoleClearance, here, usual)))
            }
            (Source::Hole, _) => {
                let clearance = gap(beside_hole(shape), pen.layer, shape.clearance_mm);
                let copper = (!same).then(|| copper(clearance));
                let usual = self.rules.min_hole_to_hole;
                farther(
                    copper.flatten(),
                    hole(gap(Quantity::HoleToHole, None, usual)),
                )
            }
            (Source::Keepout, ClearanceClass::Keepout(forbids)) if on_layer => {
                let forbidden = match pen.hole {
                    Some(_) => forbids.vias,
                    None => forbids.tracks,
                };
                forbidden.then(|| copper(0.0)).flatten()
            }
            (Source::Edge, _) => copper(gap(Quantity::EdgeClearance, None, shape.clearance_mm)),
            _ => None,
        }?;
        Some(if shape.source == Source::Edge && shape.inset {
            Wall::border(&shape.occupied, reach)
        } else {
            Wall::around(&shape.occupied, reach)
        })
    }

    /// The places where custom rules allow nothing with this pen.
    fn closed(&self, pen: &Pen) -> impl Iterator<Item = Wall<'a>> + '_ {
        let custom = match pen.layer.map(|layer| self.on(layer)) {
            Some(own) => &own.custom,
            None => &self.for_vias,
        };
        let copper = pen.copper;
        custom.closed().into_iter().map(move |place| {
            let reach = place.reach(copper);
            match place.is_outside {
                true => Wall::border(place.outline, reach),
                false => Wall::around(place.outline, reach),
            }
        })
    }
}

fn farther(one: Option<f64>, other: Option<f64>) -> Option<f64> {
    one.into_iter().chain(other).reduce(f64::max)
}

fn holds(group: &[usize], pad: &Pad) -> bool {
    group.iter().any(|shape| pad.shapes.contains(shape))
}

/// Round copper by its radius, and that of its hole when it is a via.
struct Pen<'a> {
    /// `None` is every copper layer.
    layer: Option<&'a str>,
    copper: f64,
    hole: Option<f64>,
}

/// One layer around a pad.
struct Level<'a> {
    layer: &'a str,
    /// Whether tracks may go here.
    allowed: bool,
    walls: Walls<'a>,
    floor: Floor,
    /// The pad, and copper it is joined with.
    from: Ends<'a>,
    /// Open space, and copper of the net that is worth getting to.
    to: Ends<'a>,
    /// The cells from which a track gets there, as far as anybody asked.
    known: RefCell<Vec<Lead>>,
}

impl Level<'_> {
    fn leads(&self, cell: usize) -> bool {
        self.floor
            .leads(cell, &self.to, &mut self.known.borrow_mut())
    }

    /// Look again whether there is a way, also through tight places.
    fn squeeze(&mut self, from: Option<&Ends>, to: Option<&Ends>, fits: Fits) -> bool {
        self.known.get_mut().clear();
        let (from, to) = (from.unwrap_or(&self.from), to.unwrap_or(&self.to));
        self.floor.squeeze(&self.walls, from, to, fits)
    }
}

/// The surroundings of a pad.
struct Site<'a> {
    net: &'a Net<'a>,
    grid: Grid,
    middle: Point,
    /// The part that the pad belongs to.
    part: Option<&'a str>,
    pad: Vec<&'a Outline>,
    /// The shapes near enough for a rule.
    among: Vec<usize>,
    /// The cells that are as far from the pad as a way has to get.
    far: Vec<bool>,
    levels: Vec<Level<'a>>,
    connected: bool,
    /// Whether the hole of a via may be in a pad.
    via_in_pad: bool,
}

/// How a pad can be left.
#[derive(Default)]
struct Leaving {
    connected: bool,
    /// Those on which a track leaves it.
    layers: Vec<String>,
    /// The shortest of these tracks, unless copper of the net is there.
    track: Option<Value>,
    via: Option<Point>,
    via_in_pad: bool,
    /// Those on which a track leaves the via.
    via_layers: Vec<String>,
    /// From the pad to the via.
    via_track: Option<Value>,
    /// It is closed, but not for a via in a pad.
    via_in_pad_helps: bool,
    blocked: Vec<Value>,
    /// There is a way on which every place that was looked at is wide enough.
    unsure: bool,
}

impl Leaving {
    fn is_ok(&self) -> bool {
        self.connected || !self.layers.is_empty() || self.via.is_some()
    }

    fn json(self, net: &Net, pad: &Pad) -> Value {
        let own: Vec<&Shape> = pad
            .shapes
            .iter()
            .map(|&own| &net.board.shapes[own])
            .collect();
        let via = self.via.map(|at| {
            json!({
                "net": net.name,
                "at": point_json(at),
                "diameter": net.diameter,
                "drill": net.drill,
            })
        });
        let mut answer = json!({
            "pad": pad.number,
            "net": net.name,
            "at": occupied_window(&own).map(|window| point_json(window.center())),
            "ok": self.is_ok(),
            "connected": self.connected,
            "width": net.width(),
            "layers": self.layers,
            "track": self.track,
            "via": via,
            "viaInPad": self.via_in_pad,
            "viaLayers": self.via_layers,
            "viaTrack": self.via_track,
            "viaInPadHelps": self.via_in_pad_helps,
            "blocked": self.blocked,
        });
        let forbidden = net.forbidden();
        if !forbidden.is_empty() {
            answer["forbidden"] = json!(forbidden);
        }
        answer
    }
}

impl<'a> Site<'a> {
    /// `parts` is how many times finer than usual the grid is.
    fn new(net: &'a Net<'a>, pad: &Pad, parts: f64) -> Self {
        let board = net.board;
        let shape = |index: &usize| &board.shapes[*index];
        let own: Vec<&Shape> = pad.shapes.iter().map(shape).collect();
        let window = occupied_window(&own).expect("a pad has copper");
        let near_pad = window.grown(net.options.distance);
        let dense = net.width() + net.clearance < DENSE;
        let step = if dense { STEPS[0] } else { STEPS[1] };
        let area = near_pad.width() * near_pad.height();
        let step = step.max((area / POINTS).sqrt()) / parts;
        let grid = Grid::over(near_pad.grown(3.0 * step), step);
        let around = grid.window().grown(net.width().max(net.diameter) / 2.0);
        let mut among = near(board, around, net.reach);
        among.retain(|index| {
            let shape = shape(index);
            shape.clearance_class != ClearanceClass::None && shape.source != Source::Zone
        });
        let mut site = Self {
            net,
            grid,
            middle: rounded(window.center()),
            part: own[0].reference.as_deref(),
            pad: own.iter().map(|shape| &shape.occupied).collect(),
            among,
            far: vec![true; grid.len()],
            levels: Vec::new(),
            connected: net.is_connected(pad),
            via_in_pad: net.options.via_in_pad,
        };
        for pad in &site.pad {
            let far = &mut site.far;
            grid.near(pad, net.options.distance, &mut |span| far[span].fill(false));
        }
        let is_outside = |index: &usize| !inside(board.shape_window(*index).occupied, near_pad);
        let (start, others): (Vec<_>, Vec<_>) =
            net.groups.iter().partition(|group| holds(group, pad));
        let count = |group: &Vec<usize>| pads_of(board, group).len();
        let left: usize = others.iter().map(|group| count(group)).sum();
        // Copper of the net that goes on somewhere else, or that has all the
        // pads that are left.
        let (leading, undecided): (Vec<_>, Vec<_>) = others
            .into_iter()
            .partition(|group| group.iter().any(is_outside) || (left > 0 && count(group) == left));
        let pours = net.pours.iter().filter(|pour| is_outside(pour));
        let goals = leading.into_iter().flatten().chain(pours).map(shape);
        let start: Vec<&Shape> = start.into_iter().flatten().map(shape).collect();
        site.levels = site.levels(&start, goals.collect());
        site.lead_on(undecided);
        site
    }

    fn levels(&self, start: &[&'a Shape], goals: Vec<&'a Shape>) -> Vec<Level<'a>> {
        let (net, grid) = (self.net, &self.grid);
        let on = |shapes: &[&'a Shape], layer: &str| {
            let own = shapes.iter().filter(|shape| shape.layer == layer);
            Ends::on(grid, own.map(|shape| &shape.occupied))
        };
        let levels = net.board.copper_layers.iter().map(|layer| {
            let walls = self.walls(&self.track_pen(layer), |_| true);
            let floor = Floor::new(*grid, &walls);
            let open = (0..grid.len()).filter(|&cell| self.far[cell] && floor.is_open(cell));
            let layers = net.options.layers.as_ref();
            Level {
                layer,
                allowed: layers.is_none_or(|layers| layers.contains(layer))
                    && net.on(layer).closed_by.is_none(),
                from: on(start, layer),
                to: on(&goals, layer).and(open),
                walls,
                floor,
                known: RefCell::default(),
            }
        });
        levels.collect()
    }

    fn track_pen<'p>(&self, layer: &'p str) -> Pen<'p> {
        Pen {
            layer: Some(layer),
            copper: self.net.on(layer).width / 2.0,
            hole: None,
        }
    }

    fn via_pen(&self) -> Pen<'static> {
        Pen {
            layer: None,
            copper: self.net.diameter / 2.0,
            hole: Some(self.net.drill / 2.0),
        }
    }

    /// What a pen keeps away from, of the shapes that are `wanted`.
    fn walls(&self, pen: &Pen, wanted: impl Fn(&Shape) -> bool) -> Walls<'a> {
        let shapes = self
            .among
            .iter()
            .map(|&index| &self.net.board.shapes[index]);
        let shapes = shapes.filter(|shape| wanted(shape));
        let shapes = shapes.filter_map(|shape| self.net.wall(shape, pen));
        shapes.chain(self.net.closed(pen)).collect()
    }

    /// Copper of the net near the pad is worth getting to only when it can be
    /// left itself.
    fn lead_on(&mut self, mut groups: Vec<&'a Vec<usize>>) {
        let shapes = &self.net.board.shapes;
        groups.retain(|group| group.iter().any(|index| self.among.contains(index)));
        while !groups.is_empty() {
            let gets_out = |index: &usize| {
                let shape = &shapes[*index];
                let mut levels = self.levels.iter();
                let level = levels.find(|level| level.allowed && level.layer == shape.layer);
                level.is_some_and(|level| {
                    let mut out = false;
                    self.grid.near(&shape.occupied, 0.0, &mut |mut span| {
                        out = out || span.any(|cell| level.leads(cell));
                    });
                    out
                })
            };
            let (leading, left): (Vec<_>, Vec<_>) = groups
                .into_iter()
                .partition(|group| group.iter().any(gets_out));
            if leading.is_empty() {
                return;
            }
            for level in &mut self.levels {
                let own = leading
                    .iter()
                    .copied()
                    .flatten()
                    .map(|&index| &shapes[index]);
                let own = own.filter(|shape| shape.layer == level.layer);
                level
                    .to
                    .extend(&self.grid, own.map(|shape| &shape.occupied));
                level.known.get_mut().clear();
            }
            groups = left;
        }
    }

    /// Whether a track fits, by the check itself.
    fn fits_track(&self, layer: &'a str) -> impl Fn(Point, Point) -> bool + '_ {
        let net = self.net;
        let own = net.on(layer);
        move |from, to| {
            let track = own.track.straight(layer, (from, to), own.width);
            track.fits(net.board, &self.among, net.rules, net.reach)
        }
    }

    fn via_at(&self, at: Point) -> Placed<'a> {
        let mut via = self.net.via.clone();
        via.move_via(at);
        via
    }

    fn fits_via(&self, at: Point) -> bool {
        let net = self.net;
        (self.via_in_pad || !self.in_pad(at))
            && self
                .via_at(at)
                .fits(net.board, &self.among, net.rules, net.reach)
    }

    /// Whether the hole of a via here is in a pad of the net.
    fn in_pad(&self, at: Point) -> bool {
        let net = self.net;
        is_hole_in_pad(net.board, &self.among, net.name, at, net.drill)
    }

    /// The cells where the hole of a via would be in a pad, when it may not.
    fn cells_in_pads(&self, each: &mut impl FnMut(Range<usize>)) {
        if !self.via_in_pad {
            let reach = self.net.drill / 2.0 + APART;
            let pads = pads_of_net(self.net.board, &self.among, self.net.name);
            pads.for_each(|pad| self.grid.near(pad, reach, each));
        }
    }

    fn leave(mut self) -> Leaving {
        let mut leaving = Leaving {
            connected: self.connected,
            ..Leaving::default()
        };
        let mut allowed = self.levels.iter().filter(|level| level.allowed);
        let is_on_all = allowed.all(|level| !level.from.is_empty());
        let levels = self.levels.iter().enumerate();
        let starts = levels.filter(|(_, level)| !level.from.is_empty());
        let mut arrivals: Vec<Arrival> = starts
            .map(|(level, own)| Arrival {
                level,
                // Only a via needs to know everywhere that a track gets to.
                walk: own.floor.walk(&own.from, is_on_all.then_some(&own.to)),
            })
            .collect();
        self.leave_by_track(&mut arrivals, &mut leaving);
        let vias = Vias::new(&self, &leaving.layers);
        if is_on_all && vias.is_some() {
            for arrival in &mut arrivals {
                let own = &self.levels[arrival.level];
                arrival.walk = own.floor.walk(&own.from, None);
            }
        }
        let mut found = vias
            .as_ref()
            .and_then(|vias| self.nearest_via(vias, &arrivals));
        if found.is_none() && leaving.layers.is_empty() && !self.connected {
            let least = self.blocked(vias.as_ref(), &mut leaving);
            // So little is missing on the grid that it may be nothing at all.
            if let Some(vias) = vias.as_ref().filter(|_| least <= self.grid.step) {
                found = self.closer_via(vias, &mut arrivals);
            }
        }
        if let Some((at, way)) = found {
            let exits = vias.iter().flat_map(|vias| &vias.exits);
            let exits = exits.map(|&exit| &self.levels[exit]);
            let exits = exits.filter(|exit| self.leads_from(exit, at));
            leaving.via_layers = exits.map(|exit| exit.layer.into()).collect();
            leaving.via = Some(at);
            leaving.via_in_pad = self.in_pad(at);
            leaving.via_track = way.and_then(|(level, path)| self.track_json(level, path));
            leaving.blocked.clear();
        }
        if !leaving.is_ok() && !self.via_in_pad {
            self.via_in_pad = true;
            let vias = Vias::new(&self, &[]);
            let place = vias.and_then(|vias| self.nearest_via(&vias, &arrivals));
            leaving.via_in_pad_helps = place.is_some();
        }
        leaving
    }

    fn leave_by_track(&mut self, arrivals: &mut [Arrival], leaving: &mut Leaving) {
        let mut shortest: Option<(u32, usize, Vec<Point>)> = None;
        let mut levels = std::mem::take(&mut self.levels);
        for arrival in arrivals {
            let level = &mut levels[arrival.level];
            if !level.allowed {
                continue;
            }
            let mut end = level.floor.end(&arrival.walk, &level.to);
            if end.is_none() && level.squeeze(None, None, &self.fits_track(level.layer)) {
                arrival.walk = level.floor.walk(&level.from, None);
                end = level.floor.end(&arrival.walk, &level.to);
            }
            let Some((price, end)) = end else { continue };
            leaving.layers.push(level.layer.into());
            if shortest.as_ref().is_none_or(|best| price < best.0) {
                let path = level.floor.path(&arrival.walk, end);
                shortest = Some((price, arrival.level, path));
            }
        }
        self.levels = levels;
        leaving.track = shortest.and_then(|(_, level, path)| self.track_json(level, path));
    }

    /// A way as the arguments of a track, from the middle of the pad when it
    /// can be.
    fn track_json(&self, level: usize, mut path: Vec<Point>) -> Option<Value> {
        let layer = self.levels[level].layer;
        let fits = self.fits_track(layer);
        let on_pad = |at: Point| self.pad.iter().any(|pad| contains(pad, at));
        if on_pad(path[0]) && on_pad(self.middle) && fits(self.middle, path[0]) {
            path.insert(0, self.middle);
        }
        path.dedup_by(|one, other| distance(*one, *other) < 1e-6);
        if path.len() < 2 {
            return None;
        }
        let points = straightened(&path, &fits);
        Some(json!({
            "net": self.net.name,
            "layer": layer,
            "width": self.net.on(layer).width,
            "points": points.into_iter().map(point_json).collect::<Vec<_>>(),
            "angle": "free",
        }))
    }

    /// What the shortest way from the pad to a cell costs, and its layer.
    fn price(&self, arrivals: &[Arrival], cell: usize) -> Option<(u32, usize)> {
        let prices = arrivals.iter().filter_map(|arrival| {
            let own = &self.levels[arrival.level];
            // A via in the copper needs no track.
            if own.from.at(cell) {
                return Some((0, arrival.level));
            }
            let price = arrival.walk.price(cell).filter(|_| own.allowed);
            Some((price?, arrival.level))
        });
        prices.min()
    }

    /// Whether a track can leave a via on a layer.
    fn leads_from(&self, exit: &Level<'a>, at: Point) -> bool {
        let fits = self.fits_track(exit.layer);
        exit.to.holds(at)
            || exit
                .floor
                .open_near(at, &|cell| exit.leads(cell), &fits)
                .is_some()
    }

    fn leads_on(&self, vias: &Vias, at: Point) -> bool {
        let mut exits = vias.exits.iter();
        exits.any(|&exit| self.leads_from(&self.levels[exit], at))
    }

    /// The place for a via that is nearest to the pad and leads on, and the
    /// way to it.
    fn nearest_via(&self, vias: &Vias, arrivals: &[Arrival]) -> Option<(Point, Option<Path>)> {
        let on_pad = self.pad.iter().any(|pad| contains(pad, self.middle));
        if on_pad && self.fits_via(self.middle) && self.leads_on(vias, self.middle) {
            return Some((self.middle, None));
        }
        let cells = (0..self.grid.len()).filter(|&cell| vias.places[cell]);
        let mut cells: Vec<(u32, f64, usize, usize)> = cells
            .filter_map(|cell| {
                let (price, level) = self.price(arrivals, cell)?;
                let away = distance(self.grid.point(cell), self.middle);
                Some((price, away, level, cell))
            })
            .collect();
        cells.sort_by(|one, other| one.0.cmp(&other.0).then(one.1.total_cmp(&other.1)));
        let leads = |cell: usize| {
            let mut exits = vias.exits.iter();
            exits.any(|&exit| self.levels[exit].leads(cell))
        };
        let (price, _, level, cell) = cells.into_iter().find(|own| leads(own.3))?;
        let at = rounded(self.grid.point(cell));
        let way = || {
            let mut arrivals = arrivals.iter();
            let arrival = arrivals.find(|own| own.level == level)?;
            Some((level, self.levels[level].floor.path(&arrival.walk, cell)))
        };
        Some((at, (price > 0).then(way).flatten()))
    }

    /// Look for a via once more, at places that lie between the points of the
    /// grid, and with ways to them and on from them that hardly fit.
    fn closer_via(
        &mut self,
        vias: &Vias,
        arrivals: &mut [Arrival],
    ) -> Option<(Point, Option<Path>)> {
        // Where a via or a way may just fit.
        let mut close = vec![false; self.grid.len()];
        for arrival in arrivals.iter() {
            let level = &self.levels[arrival.level];
            let missing = level.walls.missing(&self.grid);
            let seeds: Vec<usize> = (0..close.len())
                .filter(|&cell| level.from.at(cell))
                .collect();
            seeds.iter().for_each(|&cell| close[cell] = true);
            if level.allowed {
                let spread = Spread::over(&self.grid, &missing, &seeds);
                for (close, worst) in close.iter_mut().zip(&spread.worst) {
                    *close |= f64::from(*worst) <= self.grid.step;
                }
            }
        }
        let mut spots = vias.walls.between(&self.grid, &|cell| close[cell]);
        spots.retain(|at| self.fits_via(*at));
        let open = (0..close.len()).filter(|&cell| close[cell] && vias.places[cell]);
        spots.extend(open.map(|cell| rounded(self.grid.point(cell))));
        if !spots.iter().any(|at| self.leads_on(vias, *at)) {
            let mut levels = std::mem::take(&mut self.levels);
            for &exit in &vias.exits {
                let level = &mut levels[exit];
                let fits = self.fits_track(level.layer);
                let from = self.beside(level, &spots, &fits);
                level.squeeze(Some(&from), None, &fits);
            }
            self.levels = levels;
        }
        spots.retain(|at| self.leads_on(vias, *at));
        let mut levels = std::mem::take(&mut self.levels);
        for arrival in arrivals.iter_mut() {
            let level = &mut levels[arrival.level];
            let fits = self.fits_track(level.layer);
            if level.allowed {
                let to = self.beside(level, &spots, &fits);
                level.squeeze(None, Some(&to), &fits);
                arrival.walk = level.floor.walk(&level.from, None);
            }
        }
        self.levels = levels;
        spots.sort_by(|one, other| {
            let away = |at: &Point| distance(*at, self.middle);
            away(one).total_cmp(&away(other))
        });
        spots.into_iter().find_map(|at| {
            let mut levels = arrivals.iter().map(|own| &self.levels[own.level]);
            if levels.any(|level| level.from.holds(at)) {
                return Some((at, None));
            }
            let mut ways = arrivals.iter().filter_map(|arrival| {
                let level = &self.levels[arrival.level];
                let wanted = |cell: usize| level.allowed && arrival.walk.price(cell).is_some();
                let fits = self.fits_track(level.layer);
                let cell = level.floor.open_near(at, &wanted, &fits)?;
                let mut path = level.floor.path(&arrival.walk, cell);
                path.push(at);
                Some((at, Some((arrival.level, path))))
            });
            ways.next()
        })
    }

    /// The open cells of a level that a track gets to straight from one of
    /// some places.
    fn beside(&self, level: &Level<'a>, places: &[Point], fits: Fits) -> Ends<'a> {
        let cells = places
            .iter()
            .filter_map(|at| level.floor.open_near(*at, &|_| true, fits));
        Ends::on(&self.grid, []).and(cells)
    }
}

/// A level and the points of a way on it.
type Path = (usize, Vec<Point>);

/// Where a track from the pad can get to on one of its layers.
struct Arrival {
    level: usize,
    walk: Walk,
}

/// What a via of the net keeps away from around the pad.
struct Vias<'a> {
    /// The levels that a track does not leave the pad on.
    exits: Vec<usize>,
    walls: Walls<'a>,
    /// The cells where one fits.
    places: Vec<bool>,
}

impl<'a> Vias<'a> {
    /// `None` when there is no other layer to go to, or a custom rule allows
    /// no vias of the net. `open` are those that a
    /// track leaves the pad on.
    fn new(site: &Site<'a>, open: &[String]) -> Option<Self> {
        let starts = site.levels.iter().filter(|level| !level.from.is_empty());
        // From one layer to another one.
        let is_only = starts.count() < 2;
        let levels = site.levels.iter().enumerate();
        let exits = levels.filter(|(_, level)| {
            let is_open = open.iter().any(|layer| layer == level.layer);
            level.allowed && !is_open && (level.from.is_empty() || !is_only)
        });
        let exits: Vec<usize> = exits.map(|(index, _)| index).collect();
        if exits.is_empty() || site.net.for_vias.ban_everywhere().is_some() {
            return None;
        }
        let walls = site.walls(&site.via_pen(), |_| true);
        let floor = Floor::new(site.grid, &walls);
        let mut places: Vec<bool> = (0..site.grid.len())
            .map(|cell| floor.is_open(cell))
            .collect();
        site.cells_in_pads(&mut |span| places[span].fill(false));
        Some(Self {
            exits,
            walls,
            places,
        })
    }
}

/// A place where a way out is too narrow.
struct Block {
    /// The layer of a track. `None` for a via.
    level: Option<usize>,
    at: Point,
    missing: f64,
    measures: Vec<Measure>,
    /// Making room among the things that can move does not help here.
    fixed: bool,
}

/// How much is missing at each cell for a track on each level, and for a via.
#[derive(Clone)]
struct Fields {
    tracks: Vec<Vec<f32>>,
    /// Where a track on each level only just gets to copper of the net.
    rims: Vec<Vec<Rim>>,
    via: Vec<f32>,
    around_fixed: bool,
}

/// A place on the edge of copper, the cell beside it, and what is missing there.
#[derive(Clone, Copy)]
struct Rim {
    cell: usize,
    at: Point,
    missing: f32,
}

impl<'a> Site<'a> {
    /// The ways out on which least is missing, by track and by via. When
    /// nothing at the narrowest place can move, also the best one on which
    /// something can. Returns how little is missing for a via on the grid.
    fn blocked(&self, vias: Option<&Vias>, leaving: &mut Leaving) -> f64 {
        let all = self.fields(vias, false);
        let mut movable = None;
        let mut least = f64::INFINITY;
        let mut found: Vec<(&str, Block)> = Vec::new();
        for way in std::iter::once(None).chain(vias.map(Some)) {
            let Some((worst, block)) = self.block(&all, way, &mut leaving.unsure) else {
                continue;
            };
            if way.is_some() {
                least = worst;
            }
            let name = if way.is_some() { "via" } else { "track" };
            let fixed = block.fixed;
            found.push((name, block));
            if fixed {
                let fields = movable.get_or_insert_with(|| self.fields(vias, true));
                let others = self.block(fields, way, &mut false).map(|(_, block)| block);
                let others = others.filter(|block| !block.fixed);
                found.extend(others.map(|block| (name, block)));
            }
        }
        found.sort_by(|one, other| one.1.missing.total_cmp(&other.1.missing));
        // The way to a via is often the way out.
        let mut seen: Vec<(Option<usize>, Point)> = Vec::new();
        found.retain(|(_, block)| {
            let place = (block.level, block.at);
            let is_new = !seen.contains(&place);
            seen.push(place);
            is_new
        });
        let blocked = found
            .into_iter()
            .map(|(way, block)| self.block_json(way, block));
        leaving.blocked = blocked.collect();
        least
    }

    /// Whether a shape stays where it is when things around the pad move.
    fn stays(&self, shape: &Shape) -> bool {
        match shape.reference.as_deref() {
            Some(part) => self.part == Some(part),
            None => matches!(shape.source, Source::Edge | Source::Keepout),
        }
    }

    /// With `around_fixed` there is no way through what stays.
    fn fields(&self, vias: Option<&Vias>, around_fixed: bool) -> Fields {
        let field = |walls: &Walls, pen: &Pen| {
            let mut missing = walls.missing(&self.grid);
            if around_fixed {
                let fixed = self.walls(pen, |shape| self.stays(shape));
                for (own, fixed) in missing.iter_mut().zip(fixed.missing(&self.grid)) {
                    if f64::from(fixed) > self.grid.step {
                        *own = f32::INFINITY;
                    }
                }
            }
            missing
        };
        let tracks = self.levels.iter();
        let tracks = tracks.map(|level| field(&level.walls, &self.track_pen(level.layer)));
        let mut via = vias.map_or_else(Vec::new, |vias| field(&vias.walls, &self.via_pen()));
        if !via.is_empty() {
            self.cells_in_pads(&mut |span| via[span].fill(f32::INFINITY));
        }
        let rims = self.levels.iter().map(|level| {
            let rims = level.to.beside(&self.grid).into_iter();
            let rims = rims.map(|(cell, at)| Rim {
                cell,
                at,
                missing: level.walls.worst(at).map_or(0.0, |worst| worst.0.max(0.0)) as f32,
            });
            rims.collect()
        });
        Fields {
            tracks: tracks.collect(),
            rims: rims.collect(),
            via,
            around_fixed,
        }
    }

    /// The narrowest place of the best way out, and how much is missing there
    /// by the grid alone.
    fn block(
        &self,
        fields: &Fields,
        vias: Option<&Vias>,
        unsure: &mut bool,
    ) -> Option<(f64, Block)> {
        let mut fields = fields.clone();
        let mut least = f64::INFINITY;
        let mut roughly = None;
        let mut snug = None;
        // So little can be missing because of the grid alone.
        let is_little = |block: &Block| block.missing < 0.1 * self.grid.step;
        // What was measured, with the value that the field has there now.
        let mut measured: Vec<(Option<usize>, f32, Block)> = Vec::new();
        for _ in 0..LOOKS {
            let tightest = match vias {
                Some(vias) => self.tightest_by_via(&fields, vias),
                None => self.tightest_by_track(&fields),
            };
            let (worst, spot) = tightest?;
            let level = spot.level;
            if worst <= 0.0 {
                break;
            }
            // Nothing on this way is narrower than what was measured.
            let same = |own: &(Option<usize>, f32, Block)| own.0 == level && own.1 == worst;
            if let Some(index) = measured.iter().position(same) {
                let block = measured.swap_remove(index).2;
                *unsure |= is_little(&block);
                return Some((least, block));
            }
            least = least.min(worst.into());
            let block = self.look_at(&spot, vias, true);
            let missing = match (block.measures.is_empty(), block.fixed) {
                // A way does fit here. The place that closes it is another.
                (true, _) => {
                    if roughly.is_none() {
                        let block = self.look_at(&spot, vias, false);
                        roughly = Some(block).filter(|block| !block.measures.is_empty());
                    }
                    snug = snug.or_else(|| self.snug(block));
                    0.0
                }
                // So little is missing that the grid did not see it.
                (_, true) if fields.around_fixed => f32::INFINITY,
                _ => {
                    // Not more than the grid said, or it would not end.
                    let missing = (block.missing as f32).min(worst);
                    measured.push((level, missing, block));
                    missing
                }
            };
            let field = match level {
                Some(level) => &mut fields.tracks[level],
                None => &mut fields.via,
            };
            if let (Some(level), Some((rim, _))) = (level, spot.rim) {
                fields.rims[level][rim].missing = missing;
                continue;
            }
            let at = self.grid.point(spot.cell);
            let near = 1.5 * self.grid.step;
            self.grid
                .around_line(at, at, near, &mut |span| field[span].fill(missing));
        }
        // The best that is known, if there was too much to look at.
        let known = measured.into_iter();
        let known = known.min_by(|one, other| one.1.total_cmp(&other.1));
        let known = known.map(|own| own.2);
        *unsure |= known.as_ref().is_none_or(is_little);
        let block = known.or(roughly).or(snug)?;
        Some((least, block))
    }

    fn spread(&self, fields: &Fields, level: usize, from: &dyn Fn(usize) -> bool) -> Spread {
        let seeds = (0..self.grid.len()).filter(|&cell| from(cell));
        Spread::over(
            &self.grid,
            &fields.tracks[level],
            &seeds.collect::<Vec<_>>(),
        )
    }

    /// From the pad, over the layers that it is on.
    fn starts(&self, fields: &Fields) -> Vec<(usize, Spread)> {
        let levels = self.levels.iter().enumerate();
        let levels = levels.filter(|(_, level)| level.allowed && !level.from.is_empty());
        let spreads = levels.map(|(index, level)| {
            let spread = self.spread(fields, index, &|cell| level.from.at(cell));
            (index, spread)
        });
        spreads.collect()
    }

    /// Whether a way may end here, if only there was room.
    fn is_goal(&self, level: usize, cell: usize) -> bool {
        self.far[cell] || self.levels[level].to.at(cell)
    }

    /// The worst place of the best way: what is missing, the level, the cell.
    fn tightest_by_track(&self, fields: &Fields) -> Option<Tight> {
        let starts = self.starts(fields);
        let ways = starts.iter().filter_map(|(index, spread)| {
            let goals = (0..self.grid.len()).filter(|&cell| self.is_goal(*index, cell));
            let goals = goals.map(|cell| (spread.worst[cell], cell, None));
            let rims = fields.rims[*index].iter().enumerate();
            let rims = rims.map(|(rim, own)| {
                let worst = spread.worst[own.cell];
                // The last step onto the copper can be the worst one.
                let is_last = own.missing > worst;
                (
                    worst.max(own.missing),
                    own.cell,
                    is_last.then_some((rim, own.at)),
                )
            });
            let ends = goals.chain(rims);
            let (worst, cell, rim) = ends.min_by(|one, other| one.0.total_cmp(&other.0))?;
            let spot = Spot {
                level: Some(*index),
                cell: rim.map_or_else(|| spread.tightest(cell), |_| cell),
                rim,
            };
            Some((worst, spot))
        });
        let best = ways.min_by(|one, other| one.0.total_cmp(&other.0));
        best.filter(|best| best.0.is_finite())
    }

    fn tightest_by_via(&self, fields: &Fields, vias: &Vias) -> Option<Tight> {
        let starts = self.starts(fields);
        let leads = |cell: usize| {
            let mut exits = vias.exits.iter();
            exits.any(|&exit| self.levels[exit].leads(cell))
        };
        // Mostly there is a layer on which the via can be left.
        let closed = !(0..self.grid.len()).any(leads);
        let exits = vias.exits.iter().filter(|_| closed);
        let ends: Vec<(usize, Spread)> = exits
            .map(|&exit| {
                let mut goals = vec![false; self.grid.len()];
                fields.rims[exit]
                    .iter()
                    .for_each(|rim| goals[rim.cell] = true);
                let goals = |cell: usize| goals[cell] || self.is_goal(exit, cell);
                (exit, self.spread(fields, exit, &goals))
            })
            .collect();
        let on_copper = |cell: usize| self.levels.iter().any(|level| level.from.at(cell));
        // The least of several ways to a cell, by the index of the way.
        let least = |ways: &[(usize, Spread)], cell: usize| {
            let ways = ways.iter().enumerate();
            let ways = ways.map(|(index, (_, spread))| (spread.worst[cell], index));
            ways.min_by(|one, other| one.0.total_cmp(&other.0))
        };
        // What is missing and how far away it is, the cell, and the way that is
        // too narrow there: whether it is one to the via, and its index.
        type Best = ((f32, f64), usize, Option<(bool, usize)>);
        let mut best: Option<Best> = None;
        for (cell, to_via) in fields.via.iter().enumerate() {
            let mut worst = (*to_via, None);
            if !on_copper(cell) {
                let to = least(&starts, cell).unwrap_or((f32::INFINITY, 0));
                if to.0 > worst.0 {
                    worst = (to.0, Some((true, to.1)));
                }
            }
            if closed {
                let on = least(&ends, cell).unwrap_or((f32::INFINITY, 0));
                if on.0 > worst.0 {
                    worst = (on.0, Some((false, on.1)));
                }
            }
            let order = (worst.0, distance(self.grid.point(cell), self.middle));
            if worst.0.is_finite()
                && best.is_none_or(|best| order < best.0)
                && (closed || leads(cell))
            {
                best = Some((order, cell, worst.1));
            }
        }
        let ((worst, _), cell, track) = best?;
        let (level, cell) = match track {
            None => (None, cell),
            Some((to, index)) => {
                let (level, spread) = if to { &starts[index] } else { &ends[index] };
                (Some(*level), spread.tightest(cell))
            }
        };
        let rim = None;
        Some((worst, Spot { level, cell, rim }))
    }

    /// Whether a way that is too narrow at a cell can be so here as well: one
    /// that begins or ends there cannot do that just anywhere.
    fn can_be(&self, level: usize, cell: usize, here: Point) -> bool {
        let own = &self.levels[level];
        if own.from.at(cell) {
            return own.from.holds(here);
        }
        if !self.is_goal(level, cell) {
            return true;
        }
        let mut pads = self.pad.iter();
        own.to.holds(here)
            || pads.all(|pad| Wall::around(pad, self.net.options.distance).missing(here) <= 0.0)
    }

    /// A place that fits with next to nothing to spare, as one that does not.
    fn snug(&self, mut block: Block) -> Option<Block> {
        let placed = self.placed(block.level, block.at);
        let net = self.net;
        block.measures = placed.measures(net.board, &self.among, net.rules, Owners::default());
        block.measures.retain(|own| own.margin() < SNUG);
        for own in &mut block.measures {
            own.gap = own.required - SNUG;
        }
        block.missing = SNUG;
        (!block.measures.is_empty()).then_some(block)
    }

    fn placed(&self, level: Option<usize>, at: Point) -> Placed<'a> {
        match level {
            Some(level) => {
                let layer = self.levels[level].layer;
                let own = self.net.on(layer);
                own.track.straight(layer, (at, at), own.width)
            }
            None => self.via_at(at),
        }
    }

    /// Measure a tight place by the check itself. `exact` looks for the
    /// narrowest one near the cell.
    fn look_at(&self, spot: &Spot, vias: Option<&Vias>, exact: bool) -> Block {
        let (net, step) = (self.net, self.grid.step);
        let (level, cell) = (spot.level, spot.cell);
        let rim = spot.rim.map(|(_, at)| at);
        let from = rounded(rim.unwrap_or(self.grid.point(cell)));
        let (walls, pen) = match (level, vias) {
            (Some(level), _) => {
                let level = &self.levels[level];
                (&level.walls, self.track_pen(level.layer))
            }
            (None, vias) => (&vias.expect("it is a via").walls, self.via_pen()),
        };
        let can_be = |here: Point| match level {
            Some(level) if rim.is_some() => self.levels[level].to.holds(here),
            Some(level) => self.can_be(level, cell, here),
            None => self.via_in_pad || !self.in_pad(here),
        };
        // Between two walls it would slide along the way to a wider place.
        let may_move = level.is_none_or(|level| {
            rim.is_some() || self.levels[level].from.at(cell) || self.is_goal(level, cell)
        });
        // Farther away it could be on another way.
        let near = |here: Point| distance(here, from) <= 2.0 * step && can_be(here);
        // The narrowest place of a way, or the best one for a via.
        let narrowest = |walls: &Walls| {
            let missing = |at: Point| walls.worst(at).map_or(0.0, |worst| worst.0.max(0.0));
            let pinch = walls.pinch(from, 4.0 * step).filter(|_| exact);
            let pinch = pinch.map(|pinch| pinch.at);
            let eased = (exact && may_move).then(|| walls.eased(from, step, &near));
            let places = pinch.into_iter().chain(eased).map(rounded);
            let places = places.filter(|at| can_be(*at));
            let places = places.chain([from]).map(|at| (missing(at), at));
            let least = places.min_by(|one, other| one.0.total_cmp(&other.0));
            least.expect("there is one")
        };
        let (missing, at) = narrowest(walls);
        let fixed = self.walls(&pen, |shape| self.stays(shape));
        let placed = self.placed(level, at);
        let mut measures = placed.measures(net.board, &self.among, net.rules, Owners::default());
        measures.retain(Measure::broken);
        Block {
            level,
            at,
            missing,
            measures,
            fixed: narrowest(&fixed).0 > APART,
        }
    }

    fn block_json(&self, way: &str, block: Block) -> Value {
        let mut violations = violations_json(self.net.board, block.measures, Owners::default());
        violations.truncate(OBJECTS);
        let mut value = json!({
            "way": way,
            "kind": if block.level.is_some() { "track" } else { "via" },
            "at": point_json(block.at),
            "missingMm": round_mm(block.missing),
            "fixed": block.fixed,
            "violations": violations,
        });
        if let Some(level) = block.level {
            let layer = self.levels[level].layer;
            value["layer"] = json!(layer);
            let fits = self.net.on(layer).width - 2.0 * block.missing;
            value["fitsWidth"] = json!((fits > 0.0).then(|| round_mm(fits)));
        }
        value
    }
}

/// What is missing at the worst place of a way, and that place.
type Tight = (f32, Spot);

#[derive(Clone, Copy)]
struct Spot {
    /// The one of a track. `None` for a via.
    level: Option<usize>,
    cell: usize,
    /// When it is on the edge of copper beside the cell: which of the rims,
    /// and where.
    rim: Option<(usize, Point)>,
}

/// KiCad keeps places in millionths of a millimetre.
fn rounded(at: Point) -> Point {
    Point::new(round_mm(at.x), round_mm(at.y))
}

fn inside(inner: Window, outer: Window) -> bool {
    inner.x_min >= outer.x_min
        && inner.x_max <= outer.x_max
        && inner.y_min >= outer.y_min
        && inner.y_max <= outer.y_max
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pcbcraft_domain::geometry::{apply_clearance, rectangle, FootprintName, Forbids};

    use super::super::check::check_json;
    use super::super::check::tests::{board as sample, rules, shape};
    use super::super::draft::Draft;
    use super::*;

    fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn pad(name: (&str, &str), net: Option<&str>, (x, y): (f64, f64), size: f64) -> Shape {
        let copper = rectangle(at(x, y), size, size);
        let mut pad = shape(Source::Pad, "F.Cu", net, copper);
        pad.reference = Some(name.0.into());
        pad.pad = Some(name.1.into());
        pad
    }

    /// An empty board of 20 x 20 with SIG from U1.1 in the middle to R1.1 in a
    /// corner, and more on it.
    fn board(more: Vec<Shape>) -> BoardGeometry {
        let mut board = sample();
        board.shapes.retain(|shape| shape.source == Source::Edge);
        board.shapes.extend([
            pad(("U1", "1"), Some("SIG"), (0.0, 0.0), 0.3),
            pad(("R1", "1"), Some("SIG"), (8.0, 8.0), 0.3),
            pad(("R1", "2"), Some("GND"), (6.0, 8.0), 0.3),
        ]);
        board.shapes.extend(more);
        board.footprints = vec![
            FootprintName::named("U1", "X"),
            FootprintName::named("R1", "R"),
        ];
        apply_clearance(&mut board, &rules());
        board
    }

    fn track(layer: &str, points: &[(f64, f64)]) -> Candidate {
        Candidate::Track {
            points: points.iter().map(|&(x, y)| at(x, y)).collect(),
            layer: layer.into(),
            width: None,
        }
    }

    fn via(x: f64, y: f64) -> Candidate {
        Candidate::Via {
            at: at(x, y),
            diameter: None,
            drill: None,
        }
    }

    /// The board with tracks and vias on it, whether they fit or not.
    fn with(board: BoardGeometry, copper: &[(&str, Candidate)]) -> BoardGeometry {
        let mut draft = Draft::new(Arc::new(board), Arc::new(rules()));
        for (net, candidate) in copper {
            draft.add(net, candidate, true).unwrap();
        }
        (*draft.as_board()).clone()
    }

    /// A square of track around the middle, with an opening on the right
    /// between the ends of the copper.
    fn ring(half: f64, opening: f64) -> Candidate {
        let end = (opening + 0.25) / 2.0;
        let corners = [
            (half, -end),
            (half, -half),
            (-half, -half),
            (-half, half),
            (half, half),
            (half, end),
        ];
        track("F.Cu", &corners)
    }

    const FRONT: &str = "F.Cu";

    fn on_front() -> EscapeOptions {
        EscapeOptions {
            layers: Some(vec![FRONT.into()]),
            ..EscapeOptions::default()
        }
    }

    fn with_via_in_pad() -> EscapeOptions {
        EscapeOptions {
            via_in_pad: true,
            ..EscapeOptions::default()
        }
    }

    fn escape(board: &BoardGeometry, options: &EscapeOptions) -> Value {
        let answer = escape_pad(board, &rules(), ("U1", "1"), options).unwrap();
        passes(board, &answer);
        answer
    }

    fn point(value: &Value) -> Point {
        at(value[0].as_f64().unwrap(), value[1].as_f64().unwrap())
    }

    fn as_track(value: &Value) -> Candidate {
        let points = value["points"].as_array().unwrap();
        Candidate::Track {
            points: points.iter().map(point).collect(),
            layer: value["layer"].as_str().unwrap().into(),
            width: value["width"].as_f64(),
        }
    }

    fn as_via(value: &Value) -> Candidate {
        Candidate::Via {
            at: point(&value["at"]),
            diameter: value["diameter"].as_f64(),
            drill: value["drill"].as_f64(),
        }
    }

    /// What an answer proposes goes through the check, and a closed pad says
    /// what is in the way.
    fn passes(board: &BoardGeometry, answer: &Value) {
        let mut proposed = Vec::new();
        for key in ["track", "viaTrack"] {
            if !answer[key].is_null() {
                proposed.push(as_track(&answer[key]));
            }
        }
        if !answer["via"].is_null() {
            proposed.push(as_via(&answer["via"]));
        }
        for candidate in &proposed {
            let checked = check_json(board, &rules(), "SIG", candidate).unwrap();
            assert_eq!(checked["ok"], true, "{answer:#}\n{checked:#}");
        }
        let blocked = answer["blocked"].as_array().unwrap();
        assert_eq!(answer["ok"] == true, blocked.is_empty(), "{answer:#}");
        for block in blocked {
            assert!(block["missingMm"].as_f64().unwrap() > 0.0, "{answer:#}");
            assert!(
                !block["violations"].as_array().unwrap().is_empty(),
                "{answer:#}"
            );
        }
        if !answer["track"].is_null() {
            let Candidate::Track { points, .. } = as_track(&answer["track"]) else {
                unreachable!()
            };
            let end = points[points.len() - 1];
            let own = board.shapes.iter().filter(|shape| {
                shape.net.as_deref() == Some("SIG") && shape.reference.as_deref() != Some("U1")
            });
            let mut own = own.map(|shape| contains(&shape.occupied, end));
            let away = away_from_pad(end);
            assert!(away >= 1.0 - 1e-6 || own.any(|holds| holds), "{answer:#}");
        }
    }

    fn dot(at: Point) -> Outline {
        Outline::Circle {
            center: at,
            radius: 1e-9,
        }
    }

    fn away_from_pad(from: Point) -> f64 {
        filled_separation(&dot(from), &rectangle(at(0.0, 0.0), 0.3, 0.3)).distance
    }

    #[test]
    fn a_free_pad_is_left_from_its_middle() {
        let answer = escape(&board(vec![]), &with_via_in_pad());
        assert_eq!(answer["ok"], true);
        assert_eq!(answer["connected"], false);
        assert_eq!(answer["layers"], json!(["F.Cu"]));
        assert_eq!(answer["track"]["points"][0], json!([0.0, 0.0]));
        assert_eq!(answer["track"]["width"], 0.25);
        assert_eq!(answer["via"]["at"], json!([0.0, 0.0]));
        assert_eq!(answer["viaInPad"], true);
        assert_eq!(answer["viaLayers"], json!(["B.Cu"]));
    }

    #[test]
    fn one_opening_is_enough_down_to_no_room_to_spare() {
        // The track is 0.25 wide and keeps 0.2 from both ends.
        for (opening, open) in [(0.8, true), (0.65, true), (0.64, false)] {
            let board = with(board(vec![]), &[("GND", ring(0.8, opening))]);
            let answer = escape(&board, &on_front());
            assert_eq!(answer["ok"], open, "{opening} {answer:#}");
            if open {
                assert_eq!(answer["layers"], json!([FRONT]));
                assert_eq!(answer["via"], Value::Null);
                continue;
            }
            let narrow = &answer["blocked"][0];
            assert_eq!(narrow["kind"], "track");
            assert_eq!(narrow["layer"], FRONT);
            assert_eq!(narrow["at"], json!([0.8, 0.0]));
            assert_eq!(narrow["missingMm"], 0.005);
            assert_eq!(narrow["fitsWidth"], 0.24);
            assert_eq!(narrow["fixed"], false);
            let violation = &narrow["violations"][0];
            assert_eq!(violation["net"], "GND");
            assert_eq!(violation["source"], "track");
            assert_eq!(violation["gapMm"], 0.195);
            assert_eq!(violation["requiredMm"], 0.2);
            let thinner = EscapeOptions {
                width: Some(0.24),
                ..on_front()
            };
            assert_eq!(escape(&board, &thinner)["ok"], true);
        }
    }

    #[test]
    fn a_closed_ring_leaves_only_a_via() {
        let board = with(board(vec![]), &[("GND", ring(1.0, -0.25))]);
        let answer = escape(&board, &with_via_in_pad());
        assert_eq!(answer["ok"], true);
        assert_eq!(answer["layers"], json!([]));
        assert_eq!(answer["track"], Value::Null);
        assert_eq!(answer["viaInPad"], true);
        assert_eq!(answer["viaTrack"], Value::Null);
        // Its hole beside the pad needs a track to it.
        let answer = escape(&board, &EscapeOptions::default());
        assert_eq!(answer["ok"], true, "{answer:#}");
        assert_eq!(answer["viaInPad"], false);
        let place = point(&answer["via"]["at"]);
        assert!(away_from_pad(place) >= 0.15, "{answer:#}");
        let points = answer["viaTrack"]["points"].as_array().unwrap();
        assert_eq!(point(&points[points.len() - 1]), place);
    }

    #[test]
    fn a_ring_too_tight_for_a_via_closes_the_pad() {
        // From the middle to the copper: 0.6 - 0.125. A via needs 0.3 + 0.2.
        let board = with(board(vec![]), &[("GND", ring(0.6, -0.25))]);
        let answer = escape(&board, &with_via_in_pad());
        assert_eq!(answer["ok"], false);
        let narrow = &answer["blocked"][0];
        assert_eq!(narrow["kind"], "via");
        assert_eq!(narrow["at"], json!([0.0, 0.0]));
        assert_eq!(narrow["missingMm"], 0.025);
        assert_eq!(narrow["violations"][0]["gapMm"], 0.175);
        // Over the copper of the ring no track is thin enough.
        let over = &answer["blocked"][1];
        assert_eq!(over["kind"], "track");
        assert_eq!(over["fitsWidth"], Value::Null);
        assert_eq!(answer["viaInPadHelps"], false);
        // Outside of the pad there is no room for it either.
        let answer = escape(&board, &EscapeOptions::default());
        assert_eq!(answer["viaInPadHelps"], false);
    }

    #[test]
    fn a_pad_that_only_a_via_in_it_opens_says_so() {
        // Room for a via in the middle, but not for one beside the pad.
        let board = with(board(vec![]), &[("GND", ring(0.7, -0.25))]);
        let answer = escape(&board, &EscapeOptions::default());
        assert_eq!(answer["ok"], false, "{answer:#}");
        assert_eq!(answer["via"], Value::Null);
        assert_eq!(answer["viaInPadHelps"], true);
        let answer = escape(&board, &with_via_in_pad());
        assert_eq!(answer["ok"], true, "{answer:#}");
        assert_eq!(answer["viaInPadHelps"], false);
        // It stays closed when no track may go on from the via.
        assert_eq!(escape(&board, &on_front())["viaInPadHelps"], false);
    }

    #[test]
    fn a_via_has_to_lead_somewhere() {
        // The same ring on both sides.
        let mut back = ring(1.0, -0.25);
        if let Candidate::Track { layer, .. } = &mut back {
            *layer = "B.Cu".into();
        }
        let copper = [("GND", ring(1.0, -0.25)), ("GND", back)];
        let board = with(board(vec![]), &copper);
        let answer = escape(&board, &EscapeOptions::default());
        assert_eq!(answer["ok"], false, "{answer:#}");
        assert_eq!(answer["via"], Value::Null);
    }

    #[test]
    fn a_rule_area_blocks_what_it_forbids() {
        let area = |tracks: bool, vias: bool, part: Option<&str>| {
            let mut area = shape(
                Source::Keepout,
                "F.Cu",
                None,
                rectangle(at(0.0, 0.0), 4.0, 4.0),
            );
            area.reference = part.map(str::to_string);
            area.clearance_class = ClearanceClass::Keepout(Forbids {
                tracks,
                vias,
                pads: false,
                pours: false,
                parts: false,
            });
            escape(&board(vec![area]), &with_via_in_pad())
        };
        let answer = area(true, false, None);
        assert_eq!(answer["layers"], json!([]));
        assert_eq!(answer["viaInPad"], true);
        assert_eq!(area(false, true, None)["layers"], json!(["F.Cu"]));
        let answer = area(true, true, None);
        assert_eq!(answer["ok"], false);
        assert_eq!(answer["blocked"][0]["fixed"], true);
        assert_eq!(answer["blocked"][0]["violations"][0]["source"], "keepout");
        // That of another part goes away with it.
        let answer = area(true, true, Some("U9"));
        assert_eq!(answer["blocked"][0]["fixed"], false);
        assert_eq!(answer["blocked"][0]["violations"][0]["ref"], "U9");
    }

    #[test]
    fn the_board_edge_closes_the_side_it_is_on() {
        // Two walls from below up to the edge, which is at y = 0.9.
        let walled = |top: f64| {
            let mut board = board(vec![]);
            board.shapes[0] = shape(
                Source::Edge,
                "Edge.Cuts",
                None,
                rectangle(at(0.0, -9.1), 20.0, 20.0),
            );
            apply_clearance(&mut board, &rules());
            let walls = [(0.7, top), (0.7, -0.7), (-0.7, -0.7), (-0.7, top)];
            with(board, &[("GND", track(FRONT, &walls))])
        };
        // 0.5 from the edge, and 0.2 from the end of a wall.
        assert_eq!(escape(&walled(-0.18), &on_front())["ok"], true);
        let answer = escape(&walled(-0.15), &on_front());
        assert_eq!(answer["ok"], false, "{answer:#}");
        let sources: Vec<&str> = answer["blocked"][0]["violations"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|violation| violation["source"].as_str())
            .collect();
        assert_eq!(sources.len(), 2, "{answer:#}");
        assert!(sources.contains(&"edge") && sources.contains(&"track"));
    }

    #[test]
    fn own_copper_does_not_block_and_leads_on_only_when_it_gets_out() {
        let board = board(vec![]);
        let inner = with(board.clone(), &[("SIG", ring(0.6, -0.25))]);
        assert_eq!(escape(&inner, &on_front())["ok"], true);
        // The same with something foreign around it.
        let copper = [("SIG", ring(0.5, -0.25)), ("GND", ring(0.9, -0.25))];
        let both = with(board, &copper);
        let answer = escape(&both, &on_front());
        assert_eq!(answer["ok"], false, "{answer:#}");
        assert_eq!(answer["blocked"][0]["violations"][0]["net"], "GND");
    }

    #[test]
    fn a_connected_pad_needs_no_way_out() {
        let link = track("B.Cu", &[(0.0, 0.0), (8.0, 8.0)]);
        let ring = ring(0.6, -0.25);
        let copper = [("SIG", via(0.0, 0.0)), ("GND", ring), ("SIG", link)];
        let open = with(board(vec![]), &copper);
        assert_eq!(escape(&open, &on_front())["connected"], false);
        let joined = with(open, &[("SIG", via(8.0, 8.0))]);
        let answer = escape(&joined, &on_front());
        assert_eq!(answer["connected"], true);
        assert_eq!(answer["ok"], true);
        assert_eq!(answer["layers"], json!([]));
    }

    #[test]
    fn a_pour_connects_its_own_net_and_blocks_no_other() {
        let pour = |net: &str| {
            let copper = rectangle(at(4.0, 4.0), 9.0, 9.0);
            board(vec![shape(Source::Zone, FRONT, Some(net), copper)])
        };
        assert_eq!(escape(&pour("SIG"), &on_front())["connected"], true);
        let answer = escape(&pour("GND"), &on_front());
        assert_eq!(answer["connected"], false);
        assert_eq!(answer["ok"], true);
    }

    #[test]
    fn a_part_lists_its_closed_pads_first() {
        let more = vec![
            pad(("U1", "2"), None, (3.0, 0.0), 0.3),
            pad(("U1", "3"), Some("ALONE"), (4.0, 0.0), 0.3),
            pad(("U1", "4"), Some("GND"), (5.0, -5.0), 0.3),
            pad(("U1", "10"), Some("SIG"), (-5.0, -5.0), 0.3),
        ];
        let wall = [
            (-5.6, -5.6),
            (-4.4, -5.6),
            (-4.4, -4.4),
            (-5.6, -4.4),
            (-5.6, -5.6),
        ];
        let board = with(board(more), &[("GND", track(FRONT, &wall))]);
        let answer = escape_part(&board, &rules(), "U1", &EscapeOptions::default()).unwrap();
        assert_eq!(answer["ok"], false);
        assert_eq!(answer["closed"], 1);
        assert_eq!(answer["alone"], 2);
        let pads = answer["pads"].as_array().unwrap();
        let names: Vec<&str> = pads.iter().filter_map(|pad| pad["pad"].as_str()).collect();
        assert_eq!(names, ["10", "1", "4"]);
        assert_eq!(pads[0]["blocked"][0]["violations"][0]["net"], "GND");
        assert!(pads[1].get("track").is_none());
    }

    #[test]
    fn a_wrong_question_says_what_is_wrong() {
        let board = board(vec![pad(("U1", "2"), None, (3.0, 0.0), 0.3)]);
        let ask = |rules: &ClearanceRules, pad: &str, options: &EscapeOptions| {
            let answer = escape_pad(&board, rules, ("U1", pad), options);
            answer.unwrap_err().to_string()
        };
        let usual = EscapeOptions::default();
        assert!(ask(&rules(), "9", &usual).contains('9'));
        assert!(ask(&rules(), "2", &usual).contains("U1.2 has no net"));
        let inner = EscapeOptions {
            layers: Some(vec!["In1.Cu".into()]),
            ..usual.clone()
        };
        assert!(ask(&rules(), "1", &inner).contains("In1.Cu"));
        let near = EscapeOptions {
            distance: 0.0,
            ..usual.clone()
        };
        assert!(ask(&rules(), "1", &near).contains("distance 0"));
        let mut strict = rules();
        strict.min_track_width = 0.3;
        let answer = ask(&strict, "1", &usual);
        assert!(
            answer.starts_with("too small for this board: track-width 0.25 (the board minimum"),
            "{answer}"
        );
        strict.classes.clear();
        assert!(ask(&strict, "1", &usual).contains("track width"));
        assert!(escape_part(&board, &rules(), "U9", &usual).is_err());
    }

    /// Repeatable numbers from 0 to 1.
    fn numbers(mut seed: u64) -> impl FnMut() -> f64 {
        move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 1_000_000) as f64 / 1e6
        }
    }

    /// Pads, tracks, vias, holes, and rule areas, tight around the pad.
    fn crowd(next: &mut impl FnMut() -> f64) -> BoardGeometry {
        let place = |next: &mut dyn FnMut() -> f64| {
            let angle = std::f64::consts::TAU * next();
            let away = 0.55 + 1.1 * next();
            (away * angle.cos(), away * angle.sin())
        };
        let mut shapes = Vec::new();
        for number in 0..4 {
            let (x, y) = place(next);
            let size = 0.3 + 0.4 * next();
            let number = number.to_string();
            let mut pad = pad(("U2", &number), Some("GND"), (x, y), size);
            if next() < 0.3 {
                pad.layer = "B.Cu".into();
            }
            shapes.push(pad);
        }
        if next() < 0.3 {
            let (x, y) = place(next);
            let area = rectangle(at(1.5 * x, 1.5 * y), 0.5, 1.5);
            shapes.push(shape(Source::Keepout, FRONT, None, area));
        }
        if next() < 0.5 {
            let (x, y) = place(next);
            let hole = Outline::Circle {
                center: at(x, y),
                radius: 0.2,
            };
            shapes.push(shape(Source::Hole, "", None, hole));
        }
        let mut copper = Vec::new();
        let is_ringed = next() < 0.4;
        if is_ringed {
            copper.push(("GND", ring(0.7 + 0.4 * next(), next() - 0.4)));
        }
        for _ in 0..if is_ringed { 2 } else { 7 } {
            let net = if next() < 0.12 { "SIG" } else { "GND" };
            let from = place(next);
            copper.push(match next() {
                kind if kind < 0.35 => (net, via(from.0, from.1)),
                kind => {
                    let layer = if kind < 0.8 { FRONT } else { "B.Cu" };
                    (net, track(layer, &[from, place(next)]))
                }
            });
        }
        with(board(shapes), &copper)
    }

    /// Whether steps of a track on a grid of their own get out, or to copper
    /// that leads out, and the points they get to.
    fn flood(site: &Site, layer: &'static str, from: Point) -> (bool, Vec<Point>) {
        const STEP: f64 = 0.037;
        let fits = site.fits_track(layer);
        let spot = |cell: (i32, i32)| {
            at(
                from.x + f64::from(cell.0) * STEP,
                from.y + f64::from(cell.1) * STEP,
            )
        };
        let mut seen = BTreeSet::from([(0, 0)]);
        let mut next = vec![(0, 0)];
        let mut found = Vec::new();
        if !fits(from, from) {
            return (false, found);
        }
        while let Some(cell) = next.pop() {
            found.push(spot(cell));
            let mut levels = site.levels.iter().filter(|level| level.layer == layer);
            let is_there = levels.any(|level| level.to.holds(spot(cell)));
            if is_there || away_from_pad(spot(cell)) > 1.05 {
                return (true, found);
            }
            for (x, y) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
                let to = (cell.0 + x, cell.1 + y);
                if !seen.contains(&to) && fits(spot(cell), spot(to)) {
                    seen.insert(to);
                    next.push(to);
                }
            }
        }
        (false, found)
    }

    #[test]
    fn on_crowded_boards_what_is_possible_passes_and_what_is_closed_is_closed() {
        let mut next = numbers(20_261_223);
        let (mut open, mut only_via, mut closed, mut thin) = (0, 0, 0, 0);
        let boards = 200;
        for number in 0..boards {
            let options = match number % 3 {
                0 => with_via_in_pad(),
                small => EscapeOptions {
                    width: Some(0.15),
                    diameter: Some(0.5),
                    drill: Some(0.25),
                    via_in_pad: small == 1,
                    ..EscapeOptions::default()
                },
            };
            let board = crowd(&mut next);
            let answer = escape(&board, &options);
            if answer["ok"] == true {
                open += 1;
                if answer["layers"] == json!([]) && answer["connected"] == false {
                    only_via += 1;
                    // With the via and its track there, a track leaves it.
                    let mut copper = vec![("SIG", as_via(&answer["via"]))];
                    if !answer["viaTrack"].is_null() {
                        copper.push(("SIG", as_track(&answer["viaTrack"])));
                    }
                    let onwards = EscapeOptions {
                        layers: Some(vec!["B.Cu".into()]),
                        ..options
                    };
                    let after = escape(&with(board, &copper), &onwards);
                    let is_out = after["layers"] == json!(["B.Cu"]);
                    assert!(
                        is_out || after["connected"] == true,
                        "{answer:#}\n{after:#}"
                    );
                }
                continue;
            }
            closed += 1;
            // A track that is as thin as the answer says gets out. Two narrow
            // places side by side are one for the grid, so not to the last bit.
            let blocked = answer["blocked"].as_array().unwrap();
            let narrow = blocked.iter().find(|block| block["way"] == "track");
            let width = narrow.and_then(|block| block["fitsWidth"].as_f64());
            if let Some(width) = width.filter(|width| *width > 0.05) {
                let thinner = EscapeOptions {
                    width: Some(width - 0.03),
                    ..options.clone()
                };
                let after = escape(&board, &thinner);
                thin += 1;
                assert_ne!(after["layers"], json!([]), "{number} {answer:#}\n{after:#}");
            }
            // Steps on another grid, with only the check to ask.
            let rules = rules();
            let pens = Pens::new(&board, &options).unwrap();
            let net = Net::new(&board, &rules, "SIG", &pens, &options).unwrap();
            let pads = Pad::of_part(&board, "U1");
            let site = Site::new(&net, &pads[0], 1.0);
            let (out, reached) = flood(&site, FRONT, at(0.0, 0.0));
            assert!(!out, "{answer:#}");
            for place in reached.into_iter().step_by(7) {
                let leaves = site.fits_via(place) && flood(&site, "B.Cu", place).0;
                assert!(!leaves, "a via at {place:?} {answer:#}");
            }
        }
        // The boards are of every kind.
        let kinds = [open, only_via, closed, thin];
        assert!(kinds.iter().all(|&count| count >= boards / 20), "{kinds:?}");
    }

    /// The distances that the grid is made of are those of the check.
    #[test]
    fn walls_and_the_check_agree_everywhere() {
        let mut next = numbers(7);
        let options = with_via_in_pad();
        let rules = rules();
        for number in 0..20 {
            let mut board = crowd(&mut next);
            // Some pads and holes with a clearance of their own.
            for (index, shape) in board.shapes.iter_mut().enumerate() {
                if matches!(shape.source, Source::Pad | Source::Hole) && index % 2 == number % 2 {
                    shape.own_clearance_mm = Some(if index % 3 == 0 { 0.4 } else { 0.12 });
                }
            }
            apply_clearance(&mut board, &rules);
            let pens = Pens::new(&board, &options).unwrap();
            let net = Net::new(&board, &rules, "SIG", &pens, &options).unwrap();
            let pads = Pad::of_part(&board, "U1");
            let site = Site::new(&net, &pads[0], 1.0);
            let tracks = site.walls(&site.track_pen(FRONT), |_| true);
            let vias = site.walls(&site.via_pen(), |_| true);
            for _ in 0..200 {
                let place = at(3.0 * next() - 1.5, 3.0 * next() - 1.5);
                let missing = |walls: &Walls| walls.worst(place).map_or(-1.0, |worst| worst.0);
                let fits = [site.fits_track(FRONT)(place, place), site.fits_via(place)];
                for (missing, fits) in [missing(&tracks), missing(&vias)].iter().zip(fits) {
                    if missing.abs() > 1e-5 {
                        assert_eq!(*missing < 0.0, fits, "{place:?} {missing}");
                    }
                }
            }
        }
    }
}
