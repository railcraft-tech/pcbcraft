//! The board reduced to what the EMC checks measure: parts with pads, track
//! centrelines, zones, deduplicated vias, and the Edge.Cuts outline.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use pcbcraft_domain::circuit::{read_written, Unit};
use pcbcraft_domain::geometry::{
    boundary_segments, distance, outline_area, outline_window, BoardFacts, BoardGeometry,
    ClearanceRules, Curve, FootprintName, Outline, PathOutline, Point, Shape, Source, Window,
};
use pcbcraft_domain::net::pins::{ConverterPin, ConverterRole};
use pcbcraft_domain::spectrum::shown_hertz;

use super::nets::{
    has_volts, is_clock_name, is_ground, is_power, is_switch_node, pair_names, Link,
};
use super::{classify, NAMED};
use crate::geometry::{board_area, plane_layers, PLANE_FILL};
use crate::ports::{Finding, TestStatus};
use crate::product::Product;
use crate::validate::spatial::{PointGrid, Segments};
use crate::validate::validator::some;

/// The harmonics of a slower clock are weak from 30 MHz on, where what a board
/// radiates is measured: the thirtieth and above.
const SLOW_HERTZ: f64 = 1e6;

/// A smaller capacitor does nothing between a supply and ground: 10 nF have
/// 1.6 Ω at 10 MHz, and 22 pF have 720 Ω.
pub(super) const LEAST_FARADS: f64 = 10e-9;

pub(super) struct Model<'a> {
    pub board: &'a BoardGeometry,
    pub facts: &'a BoardFacts,
    /// What is on the finished board. Every check asks these, so none takes a part
    /// that nobody fits for a filter or a capacitor.
    pub parts: Vec<Part>,
    /// The places of parts that are not fitted.
    pub empty: Vec<Part>,
    /// Bounding box of every Edge.Cuts shape.
    pub outline: Option<Window>,
    /// Closed outer board outlines (not cutouts, not loose strokes).
    pub boards: Vec<&'a Outline>,
    /// Every Edge.Cuts boundary, cutouts and loose strokes included.
    pub edges: Segments,
    pub tracks: Vec<Track>,
    pub zones: Vec<Zone<'a>>,
    pub vias: Vec<Via>,
    /// Plated through-hole pads. They join layers as a via does.
    plated: Vec<Via>,
    pub design: &'a Design,
    roles: Roles,
    /// How far the plane is from the two outer layers.
    heights: OnceLock<[Option<f64>; 2]>,
}

/// What the pins at a net say about it, and the product. They know it better than
/// its name.
#[derive(Default)]
struct Roles {
    /// Between the switches of a converter and its inductor.
    switched: BTreeSet<String>,
    /// A chip takes its supply here.
    fed: BTreeSet<String>,
    /// Hertz of what the product says a frequency of, a crystal by its two nets.
    hertz: BTreeMap<String, f64>,
}

/// What is known about the project apart from its copper. What could not be
/// read is empty, and the rules that need it say nothing.
#[derive(Default)]
pub struct Design {
    /// Schematic Value by reference.
    pub values: HashMap<String, String>,
    /// Symbol in the library, such as `Device:D_TVS`, by reference.
    pub symbols: HashMap<String, String>,
    /// Electrical type of a pin in its symbol, such as `input`, by `U1.36`.
    pub pin_types: HashMap<String, String>,
    /// Name of a pin in its symbol, such as `VBUS`, by `U1.36`.
    pub pin_names: HashMap<String, String>,
    /// References of the parts that are marked "do not populate".
    pub unfitted: HashSet<String>,
    pub rules: Option<Arc<ClearanceRules>>,
    pub product: Product,
}

pub(super) struct Part {
    pub reference: String,
    pub footprint: String,
    /// Value field of the footprint on the board, or of the symbol when that is
    /// empty.
    pub value: String,
    /// Its symbol in the library, such as `Device:D_TVS`; empty when the
    /// schematic does not know the part.
    pub symbol: String,
    /// On the back of the board; `None` when the board does not say.
    pub back: Option<bool>,
    pub center: Point,
    pub pads: Vec<Pad>,
}

impl Part {
    /// `U1.36`, as [`Design`] names a pin.
    pub fn pin(&self, pad: &Pad) -> String {
        let number = pad.number.as_deref().unwrap_or_default();
        format!("{}.{number}", self.reference)
    }

    /// Pads with a net, those that share a number counted once.
    pub fn pins(&self) -> impl Iterator<Item = &Pad> {
        let mut numbers = HashSet::new();
        self.pads.iter().filter(move |pad| {
            !pad.net.is_empty()
                && pad
                    .number
                    .as_ref()
                    .is_none_or(|number| numbers.insert(number))
        })
    }
}

pub(super) struct Pad {
    /// Pad number from the footprint; `None` for unnumbered pads.
    pub number: Option<String>,
    pub net: String,
    pub at: Point,
}

pub(super) struct Track {
    pub net: String,
    pub layer: String,
    pub length: f64,
    pub width: f64,
    pub a: Point,
    pub b: Point,
}

pub(super) struct Zone<'a> {
    pub net: String,
    pub layer: String,
    pub window: Window,
    pub area: f64,
    pub outline: &'a Outline,
    segments: OnceLock<Segments>,
}

impl Zone<'_> {
    pub fn segments(&self) -> &Segments {
        self.segments.get_or_init(|| Segments::of(self.outline))
    }

    /// The copper of this zone touches a disk of `radius` around `point`.
    pub fn touches(&self, point: Point, radius: f64) -> bool {
        let segments = self.segments();
        segments.contains(point) || segments.distance_within(point, point, radius).is_some()
    }
}

pub(super) struct Via {
    pub net: String,
    pub at: Point,
    pub radius: f64,
    /// Copper layers the via appears on, in stackup order.
    pub layers: Vec<String>,
}

impl<'a> Model<'a> {
    pub fn new(board: &'a BoardGeometry, facts: &'a BoardFacts, design: &'a Design) -> Self {
        let names: HashMap<&str, &FootprintName> = board
            .footprints
            .iter()
            .map(|footprint| (footprint.reference.as_str(), footprint))
            .collect();
        let mut groups: BTreeMap<&str, Vec<&Shape>> = BTreeMap::new();
        let mut tracks = Vec::new();
        let mut zones = Vec::new();
        let mut vias: Vec<Via> = Vec::new();
        let mut via_index: HashMap<(String, i64, i64), usize> = HashMap::new();
        let mut outline: Option<Window> = None;
        let mut boards = Vec::new();
        let mut edges = Vec::new();
        for shape in &board.shapes {
            match shape.source {
                Source::Edge => {
                    outline = Some(union_window(outline, outline_window(&shape.occupied)));
                    if shape.inset {
                        boards.push(&shape.occupied);
                    }
                    edges.extend(boundary_segments(&shape.occupied));
                }
                Source::Pad => {
                    if let Some(reference) = shape.reference.as_deref() {
                        groups.entry(reference).or_default().push(shape);
                    }
                }
                Source::Track => {
                    tracks.extend(tracks_of(shape));
                }
                Source::Zone | Source::Graphic if shape.is_area_of_net() => {
                    if let Some(net) = shape.net.clone() {
                        zones.push(Zone {
                            net,
                            layer: shape.layer.clone(),
                            window: outline_window(&shape.occupied),
                            area: outline_area(&shape.occupied),
                            outline: &shape.occupied,
                            segments: OnceLock::new(),
                        });
                    }
                }
                Source::Via => {
                    if let Some(net) = shape.net.clone() {
                        let at = shape_center(shape);
                        let key = (net, nanometres(at.x), nanometres(at.y));
                        match via_index.get(&key) {
                            Some(index) => vias[*index].layers.push(shape.layer.clone()),
                            None => {
                                via_index.insert(key.clone(), vias.len());
                                vias.push(Via {
                                    net: key.0,
                                    at,
                                    radius: shape.width.map(|width| width / 2.0).unwrap_or(0.0),
                                    layers: vec![shape.layer.clone()],
                                });
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for via in &mut vias {
            via.layers
                .sort_by_key(|layer| board.copper_layers.iter().position(|name| name == layer));
            via.layers.dedup();
        }
        let plated = groups
            .values()
            .flat_map(|shapes| plated_pads(shapes))
            .collect();
        let all = groups
            .into_iter()
            .map(|(reference, shapes)| part_of(reference, &shapes, &names, design));
        let (parts, empty): (Vec<Part>, Vec<Part>) = all.partition(|part| is_there(part, design));
        let roles = Roles::of(&parts, design);
        Self {
            board,
            facts,
            parts,
            empty,
            outline,
            boards,
            edges: Segments::new(edges),
            tracks,
            zones,
            vias,
            plated,
            design,
            roles,
            heights: OnceLock::new(),
        }
    }

    /// The name of a pin in the symbol of its part.
    pub fn pin_name(&self, part: &Part, pad: &Pad) -> Option<&str> {
        self.design
            .pin_names
            .get(&part.pin(pad))
            .map(String::as_str)
    }

    /// What a cable goes into, and besides that everything that the product names
    /// as a port, such as a button.
    pub fn is_port(&self, part: &Part) -> bool {
        classify::is_connector(part) || self.named_port(part) == Some(true)
    }

    pub fn ports(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(|part| self.is_port(part))
    }

    /// Everything that a cable goes into: it is what radiates.
    pub fn connectors(&self) -> impl Iterator<Item = &Part> {
        let own = |part: &&Part| classify::is_connector(part) || self.has_cable(part);
        self.parts.iter().filter(own)
    }

    /// Whether a cable leads out of the product here. When the product does not
    /// say it, the name of the footprint has to.
    pub fn is_external(&self, part: &Part) -> bool {
        self.named_port(part) != Some(false)
            && (self.has_cable(part) || classify::is_external(part))
    }

    fn has_cable(&self, part: &Part) -> bool {
        let ports = self.design.product.ports.as_ref();
        let own = ports.and_then(|ports| ports.get(&part.reference));
        own.is_some_and(|port| port.cable.is_some())
    }

    /// A net that is called like a clock, or whose frequency the product names.
    pub fn is_clock(&self, net: &str, words: &[String]) -> bool {
        self.hertz(net).is_some() || is_clock_name(net, words) && !self.is_switched(net)
    }

    /// The frequency of a clock that is known to be too slow to leave the board
    /// with much of its harmonics.
    pub fn slow_hertz(&self, net: &str) -> Option<f64> {
        self.hertz(net).filter(|own| *own < SLOW_HERTZ)
    }

    /// The net, and how slow it is when that is why it is judged mildly.
    pub fn told_net(&self, net: &str) -> String {
        match self.slow_hertz(net) {
            Some(hertz) => format!("{net} ({})", shown_hertz(hertz)),
            None => net.to_string(),
        }
    }

    /// Which findings fail for a clock that is only called so, and where to say
    /// how slow it is.
    pub fn named_clocks(&self, findings: &[Finding]) -> Option<String> {
        let failed = findings
            .iter()
            .filter(|own| own.status == Some(TestStatus::Failed));
        let nets = failed.filter_map(|own| own.net.as_deref());
        let nets: BTreeSet<&str> = nets.filter(|net| self.hertz(net).is_none()).collect();
        if nets.is_empty() {
            return None;
        }
        let nets: Vec<String> = nets.into_iter().map(str::to_string).collect();
        Some(format!(
            "taken for fast clocks by their names: {}. One below {} only warns when product.frequencies names it",
            some(&nets, NAMED),
            shown_hertz(SLOW_HERTZ)
        ))
    }

    /// The frequency that the product says for a net, or for the crystal at it.
    pub fn hertz(&self, net: &str) -> Option<f64> {
        self.roles.hertz.get(net).copied()
    }

    /// A supply by its name, or by the pins at it when the name leaves it open.
    pub fn is_power(&self, net: &str) -> bool {
        !self.is_switched(net) && (is_power(net) || self.roles.fed.contains(net))
    }

    /// Whether a converter switches this net: by its pin and its inductor.
    pub fn is_switched(&self, net: &str) -> bool {
        self.roles.switched.contains(net)
    }

    /// A net that a converter switches, or that is called so.
    pub fn is_switch_node(&self, net: &str, words: &[String]) -> bool {
        self.is_switched(net) || is_switch_node(net, words)
    }

    /// `None` when the product names no ports.
    pub fn named_port(&self, part: &Part) -> Option<bool> {
        let ports = self.design.product.ports.as_ref()?;
        Some(ports.contains_key(&part.reference))
    }

    /// Parts and the places for one.
    pub fn places(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().chain(&self.empty)
    }

    /// Differential pairs by their names, the positive net first. Both halves
    /// have tracks.
    pub fn pairs(&self) -> Vec<[&str; 2]> {
        let nets: BTreeSet<&str> = self.tracks.iter().map(|own| own.net.as_str()).collect();
        let pairs = nets.iter().filter_map(|net| {
            let (_, is_positive, partner) = pair_names(net)?;
            let partner = nets.get(partner.as_str())?;
            (!is_positive).then_some([*partner, *net])
        });
        pairs.collect()
    }

    /// Those of them that are USB, HDMI, PCIe, or Ethernet.
    pub fn fast_pairs(&self) -> impl Iterator<Item = [&str; 2]> {
        let pairs = self.pairs().into_iter();
        pairs.filter(|[net, _]| Link::of_net(net).is_some())
    }

    /// Everything that joins copper layers: vias and plated pads.
    pub fn barrels(&self) -> impl Iterator<Item = &Via> {
        self.vias.iter().chain(&self.plated)
    }

    /// Where ground changes layers, in a grid of `cell` mm.
    pub fn ground_points(&self, cell: f64) -> PointGrid {
        PointGrid::new(
            self.barrels()
                .filter(|barrel| is_ground(&barrel.net))
                .map(|barrel| barrel.at),
            cell,
        )
    }

    /// Distance from an outer layer to its plane: the setting, then the board's
    /// stackup, then a guess from the number of layers.
    pub fn dielectric_mm(&self, layer: &str, given: Option<f64>) -> f64 {
        let heights = self.heights.get_or_init(|| {
            ["F.Cu", "B.Cu"].map(|outer| {
                let to_plane = self.height_above_plane(outer);
                to_plane.or_else(|| self.facts.under_outer(outer))
            })
        });
        let known = match layer {
            "F.Cu" => heights[0],
            "B.Cu" => heights[1],
            _ => None,
        };
        let guess = match self.board.copper_layers.len() <= 2 {
            true => 1.6,
            false => 0.2,
        };
        given.or(known).unwrap_or(guess)
    }

    /// From an outer layer to the next one that is a plane, by the stackup. None
    /// without a stackup or a plane.
    fn height_above_plane(&self, outer: &str) -> Option<f64> {
        let mut planes = self.planes(PLANE_FILL);
        let mut gaps = self.known_gaps();
        if outer == "B.Cu" {
            planes.reverse();
            gaps.reverse();
        }
        let next = planes.iter().skip(1).position(|is_plane| *is_plane)?;
        let mm: f64 = gaps.get(..=next)?.iter().sum();
        (mm > 0.0).then_some(mm)
    }

    /// From an inner layer to the planes on both sides, the nearer one first. `None`
    /// where there is none. The gaps are those of the stackup, or a guess.
    pub fn planes_beside(&self, layer: &str) -> [Option<f64>; 2] {
        let mut layers = self.board.copper_layers.iter();
        let Some(own) = layers.position(|other| other == layer) else {
            return [None, None];
        };
        let (planes, gaps) = (self.planes(PLANE_FILL), self.gaps());
        let above = (0..own).rev().find(|index| planes[*index]);
        let below = (own + 1..planes.len()).find(|index| planes[*index]);
        let up = above.map(|index| gaps[index..own].iter().sum::<f64>());
        let down = below.map(|index| gaps[own..index].iter().sum::<f64>());
        match (up, down) {
            (Some(up), Some(down)) => [Some(up.min(down)), Some(up.max(down))],
            _ => [up.or(down), None],
        }
    }

    /// How deep the nearest ground plane lies below an outer layer, through the
    /// insulation. Without a ground plane the next layer counts.
    pub fn ground_depth(&self, outer: &str) -> f64 {
        let mut grounds = self.ground_planes(PLANE_FILL);
        let mut gaps = self.gaps();
        if outer == "B.Cu" {
            grounds.reverse();
            gaps.reverse();
        }
        let nearest = grounds.iter().skip(1).position(|is_ground| *is_ground);
        gaps.iter().take(nearest.unwrap_or(0) + 1).sum()
    }

    /// From one outer layer to the other.
    pub fn height_mm(&self) -> f64 {
        self.gaps().iter().sum()
    }

    /// The insulation between each copper layer and the next, front to back, by
    /// the stackup of the board. Empty without one.
    pub fn known_gaps(&self) -> Vec<f64> {
        let known = &self.facts.dielectrics;
        let count = self.board.copper_layers.len().saturating_sub(1);
        match known.len() == count {
            true => known.iter().map(|own| own.thickness_mm).collect(),
            false => Vec::new(),
        }
    }

    /// The same with a guess for a board without a stackup.
    fn gaps(&self) -> Vec<f64> {
        let known = self.known_gaps();
        let count = self.board.copper_layers.len().saturating_sub(1);
        if !known.is_empty() {
            return known;
        }
        let outer = self.dielectric_mm("F.Cu", None);
        let mut gaps = vec![outer; count];
        if let [_, inner @ .., _] = gaps.as_mut_slice() {
            // What is left of a board of 1.6 mm.
            let each = (1.6 - 2.0 * outer) / inner.len().max(1) as f64;
            inner.fill(each);
        }
        gaps
    }

    /// What the schematic says, and the board where that says nothing.
    pub fn value<'p>(&'p self, part: &'p Part) -> &'p str {
        let own = self.design.values.get(&part.reference);
        own.map_or(part.value.as_str(), String::as_str)
    }

    /// The capacitance by the Value, which may name more behind it: `1uF 50V`.
    pub fn farads(&self, capacitor: &Part) -> Option<f64> {
        read_written(self.value(capacitor), Unit::Farad).ok()
    }

    pub fn on_net<'p>(&'p self, net: &'p str) -> impl Iterator<Item = &'p Part> {
        let is_there = move |part: &&Part| part.pads.iter().any(|pad| pad.net == net);
        self.parts.iter().filter(is_there)
    }

    pub fn capacitors_to_ground<'p>(&'p self, net: &'p str) -> impl Iterator<Item = &'p Part> {
        self.on_net(net).filter(|part| {
            classify::prefix_is(&part.reference, &["C"])
                && part.pads.iter().any(|pad| is_ground(&pad.net))
        })
    }

    /// Of all capacitors whose value can be read.
    pub fn farads_to_ground(&self, net: &str) -> f64 {
        let capacitors = self.capacitors_to_ground(net);
        capacitors.filter_map(|part| self.farads(part)).sum()
    }

    /// Which copper layers are planes of ground or supplies: one net covers at
    /// least `fill` of the board, or all together most of it. All false without a
    /// board outline.
    pub fn planes(&self, fill: f64) -> Vec<bool> {
        plane_layers(self.board, fill, |net| is_ground(net) || self.is_power(net))
    }

    /// [`Self::planes`] for ground pours alone.
    pub fn ground_planes(&self, fill: f64) -> Vec<bool> {
        plane_layers(self.board, fill, is_ground)
    }

    /// Area inside the closed board outline without its cutouts; the bounding
    /// box when the Edge.Cuts shapes never close.
    pub fn board_area(&self) -> Option<f64> {
        board_area(self.board)
    }

    /// The smaller of the two outer dielectrics, for rules about both sides.
    pub fn thinnest_outer_mm(&self) -> f64 {
        self.dielectric_mm("F.Cu", None)
            .min(self.dielectric_mm("B.Cu", None))
    }
}

/// Whether a part is on the finished board. A connector counts in any case: it is
/// often soldered by hand, and marked as not fitted for the assembler.
fn is_there(part: &Part, design: &Design) -> bool {
    let ports = design.product.ports.as_ref();
    !design.unfitted.contains(&part.reference)
        || classify::is_connector(part)
        || ports.is_some_and(|ports| ports.contains_key(&part.reference))
}

impl Roles {
    fn of(parts: &[Part], design: &Design) -> Self {
        let mut roles = Self::default();
        let coils = parts
            .iter()
            .filter(|part| classify::is_power_inductor(part));
        let at_coil: BTreeSet<&str> = coils
            .flat_map(|part| part.pads.iter().map(|pad| pad.net.as_str()))
            .collect();
        for part in parts {
            for pad in &part.pads {
                let pin = part.pin(pad);
                let role = design.pin_names.get(&pin);
                let role = role.and_then(|name| ConverterPin::named(name));
                let is_switch = role.is_some_and(|own| own.role == ConverterRole::Switch);
                if is_switch && !is_ground(&pad.net) && at_coil.contains(pad.net.as_str()) {
                    roles.switched.insert(pad.net.clone());
                }
                let kind = design.pin_types.get(&pin);
                let takes_power = kind.is_some_and(|kind| kind.starts_with("power_in"));
                if takes_power && has_volts(&pad.net) {
                    roles.fed.insert(pad.net.clone());
                }
            }
        }
        let frequencies = &design.product.frequencies;
        let named = frequencies
            .iter()
            .map(|(name, own)| (name.clone(), own.hertz));
        roles.hertz.extend(named);
        for part in parts.iter().filter(|part| classify::is_crystal(part)) {
            let Some(own) = frequencies.get(&part.reference) else {
                continue;
            };
            let nets = part.pads.iter().map(|pad| &pad.net);
            let lines = nets.filter(|net| !net.is_empty() && !is_ground(net) && !is_power(net));
            roles
                .hertz
                .extend(lines.map(|net| (net.clone(), own.hertz)));
        }
        roles
    }
}

/// Pads are emitted once per copper layer; a through-hole pad on four layers
/// is still one pad.
fn part_of(
    reference: &str,
    shapes: &[&Shape],
    names: &HashMap<&str, &FootprintName>,
    design: &Design,
) -> Part {
    let mut seen = HashSet::new();
    let mut pads = Vec::new();
    for shape in shapes {
        let Some(net) = shape.net.clone() else {
            continue;
        };
        let at = shape_center(shape);
        if !seen.insert((shape.pad.clone(), nanometres(at.x), nanometres(at.y))) {
            continue;
        }
        pads.push(Pad {
            number: shape.pad.clone(),
            net,
            at,
        });
    }
    let center = if pads.is_empty() {
        shape_center(shapes[0])
    } else {
        let (x, y) = pads
            .iter()
            .fold((0.0, 0.0), |(x, y), pad| (x + pad.at.x, y + pad.at.y));
        Point::new(x / pads.len() as f64, y / pads.len() as f64)
    };
    let footprint = names.get(reference);
    let text = |field: fn(&FootprintName) -> &String| {
        footprint
            .map(|footprint| field(footprint).clone())
            .unwrap_or_default()
    };
    let mut value = text(|footprint| &footprint.value);
    if value.is_empty() {
        value = design.values.get(reference).cloned().unwrap_or_default();
    }
    Part {
        reference: reference.to_string(),
        footprint: text(|footprint| &footprint.name),
        value,
        symbol: design.symbols.get(reference).cloned().unwrap_or_default(),
        back: footprint.map(|footprint| footprint.back),
        center,
        pads,
    }
}

/// Pads of one part with copper on more than one layer.
fn plated_pads(shapes: &[&Shape]) -> Vec<Via> {
    let mut found: BTreeMap<(Option<&str>, i64, i64), Via> = BTreeMap::new();
    for shape in shapes {
        let Some(net) = &shape.net else {
            continue;
        };
        let at = shape_center(shape);
        let window = outline_window(&shape.occupied);
        found
            .entry((shape.pad.as_deref(), nanometres(at.x), nanometres(at.y)))
            .or_insert_with(|| Via {
                net: net.clone(),
                at,
                radius: window.width().min(window.height()) / 2.0,
                layers: Vec::new(),
            })
            .layers
            .push(shape.layer.clone());
    }
    found
        .into_values()
        .filter(|pad| pad.layers.len() > 1)
        .collect()
}

fn nanometres(mm: f64) -> i64 {
    (mm * 1e6).round() as i64
}

fn union_window(so_far: Option<Window>, next: Window) -> Window {
    match so_far {
        None => next,
        Some(window) => Window {
            x_min: window.x_min.min(next.x_min),
            x_max: window.x_max.max(next.x_max),
            y_min: window.y_min.min(next.y_min),
            y_max: window.y_max.max(next.y_max),
        },
    }
}

pub(super) fn shape_center(shape: &Shape) -> Point {
    match &shape.occupied {
        Outline::Circle { center, .. } => *center,
        outline => outline_window(outline).center(),
    }
}

/// Pieces an arc track is split into, so that its place and direction are right
/// along the way.
const ARC_PIECES: usize = 12;

/// The centreline of a track. An arc comes as several short pieces.
fn tracks_of(shape: &Shape) -> Vec<Track> {
    let Some(net) = &shape.net else {
        return Vec::new();
    };
    let Some((start, mid, end)) = arc_centreline(&shape.occupied) else {
        return track_of(shape).into_iter().collect();
    };
    let chords = boundary_segments(&Outline::Path(PathOutline {
        start,
        segments: vec![Curve::Arc { to: end, mid }],
    }));
    chords
        .chunks(chords.len().div_ceil(ARC_PIECES))
        .map(|piece| Track {
            net: net.clone(),
            layer: shape.layer.clone(),
            length: piece.iter().map(|(a, b)| distance(*a, *b)).sum(),
            width: shape.width.unwrap_or(0.0),
            a: piece[0].0,
            b: piece[piece.len() - 1].1,
        })
        .collect()
}

/// Start, middle, and end of the route when the outline is an arc track: an
/// outer arc, an end cap, an inner arc back, and a start cap.
fn arc_centreline(outline: &Outline) -> Option<(Point, Point, Point)> {
    let Outline::Path(path) = outline else {
        return None;
    };
    let [Curve::Arc {
        to: end_outer,
        mid: mid_outer,
    }, Curve::Arc { to: end_inner, .. }, Curve::Arc {
        to: start_inner,
        mid: mid_inner,
    }, Curve::Arc { .. }] = path.segments.as_slice()
    else {
        return None;
    };
    Some((
        midpoint(path.start, *start_inner),
        midpoint(*mid_outer, *mid_inner),
        midpoint(*end_outer, *end_inner),
    ))
}

fn track_of(shape: &Shape) -> Option<Track> {
    let net = shape.net.clone()?;
    let window = outline_window(&shape.occupied);
    let width = shape
        .width
        .unwrap_or_else(|| window.width().min(window.height()));
    let (a, b) = centerline(&shape.occupied, width);
    Some(Track {
        net,
        layer: shape.layer.clone(),
        length: distance(a, b),
        width,
        a,
        b,
    })
}

/// Two longest parallel sides of a stadium or a rectangle. Their mid-line is the route.
fn centerline(outline: &Outline, width: f64) -> (Point, Point) {
    let Outline::Path(path) = outline else {
        let center = outline_window(outline).center();
        return (center, center);
    };
    let mut sides = line_segments(path);
    sides.sort_by(|left, right| right.len.total_cmp(&left.len));
    if sides.len() >= 2 && (sides[0].len - sides[1].len).abs() <= sides[0].len * 0.25 + 0.5 {
        let first = &sides[0];
        let second = &sides[1];
        let cross = {
            let u = unit(first.a, first.b);
            let v = unit(second.a, second.b);
            (u.x * v.y - u.y * v.x).abs()
        };
        if cross < 0.05 {
            let (b0, b1) = if distance(first.a, second.a) + distance(first.b, second.b)
                <= distance(first.a, second.b) + distance(first.b, second.a)
            {
                (second.a, second.b)
            } else {
                (second.b, second.a)
            };
            return (midpoint(first.a, b0), midpoint(first.b, b1));
        }
    }
    let window = outline_window(outline);
    let bw = window.width();
    let bh = window.height();
    let inset = (width / 2.0).max(0.0);
    if bw >= bh {
        let y = (window.y_min + window.y_max) / 2.0;
        let pull = inset.min(bw / 2.0);
        (
            Point::new(window.x_min + pull, y),
            Point::new(window.x_max - pull, y),
        )
    } else {
        let x = (window.x_min + window.x_max) / 2.0;
        let pull = inset.min(bh / 2.0);
        (
            Point::new(x, window.y_min + pull),
            Point::new(x, window.y_max - pull),
        )
    }
}

struct Side {
    a: Point,
    b: Point,
    len: f64,
}

fn line_segments(path: &PathOutline) -> Vec<Side> {
    let mut cursor = path.start;
    let mut sides = Vec::new();
    for curve in &path.segments {
        match curve {
            Curve::Line { to } => {
                let len = distance(cursor, *to);
                if len > 1e-6 {
                    sides.push(Side {
                        a: cursor,
                        b: *to,
                        len,
                    });
                }
                cursor = *to;
            }
            Curve::Arc { to, .. } => cursor = *to,
        }
    }
    sides
}

pub(super) fn unit(a: Point, b: Point) -> Point {
    let len = distance(a, b).max(1e-9);
    Point::new((b.x - a.x) / len, (b.y - a.y) / len)
}

fn midpoint(a: Point, b: Point) -> Point {
    Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

/// Shortest distance between pads of two parts, over the pad pairs `wanted` accepts.
pub(super) fn pad_gap(
    left: &Part,
    right: &Part,
    wanted: impl Fn(&Pad, &Pad) -> bool,
) -> Option<f64> {
    left.pads
        .iter()
        .flat_map(|a| right.pads.iter().map(move |b| (a, b)))
        .filter(|(a, b)| wanted(a, b))
        .map(|(a, b)| distance(a.at, b.at))
        .min_by(f64::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;

    #[test]
    fn a_diagonal_stadium_keeps_its_length() {
        let occupied =
            pcbcraft_domain::geometry::stadium(Point::new(0.0, 0.0), Point::new(30.0, 30.0), 0.25);
        let track = track_of(&shape(
            Source::Track,
            "F.Cu",
            None,
            Some("SPI_CLK"),
            occupied,
            Some(0.25),
        ))
        .unwrap();
        let expected = 30.0_f64.hypot(30.0);
        assert!((track.length - expected).abs() < 0.05, "{}", track.length);
    }

    #[test]
    fn a_via_copied_per_layer_is_one_via_with_its_layer_span() {
        let mut board = bare();
        board.copper_layers = four_layers();
        board.shapes.extend(through_via(
            "GND",
            Point::new(10.0, 10.0),
            &[
                "B.Cu".into(),
                "In1.Cu".into(),
                "F.Cu".into(),
                "In2.Cu".into(),
            ],
        ));
        board.shapes.push(via("SDA", Point::new(10.0, 10.0)));
        let design = Design::default();
        let facts = BoardFacts::default();
        let model = Model::new(&board, &facts, &design);
        assert_eq!(model.vias.len(), 2);
        assert_eq!(model.vias[0].layers, four_layers());
        assert!((model.vias[0].radius - 0.3).abs() < 1e-9);
    }

    #[test]
    fn a_through_hole_pad_copied_per_layer_counts_once() {
        let mut board = bare();
        board.shapes.extend(numbered_pad(
            "J1",
            "1",
            "GND",
            Point::new(5.0, 5.0),
            &["F.Cu", "B.Cu"],
        ));
        board.shapes.extend(numbered_pad(
            "J1",
            "2",
            "SDA",
            Point::new(7.54, 5.0),
            &["F.Cu", "B.Cu"],
        ));
        let design = Design::default();
        let facts = BoardFacts::default();
        let model = Model::new(&board, &facts, &design);
        assert_eq!(model.parts[0].pads.len(), 2);
    }

    #[test]
    fn the_board_area_follows_an_l_shaped_outline() {
        let mut board = bare();
        board.shapes[0] = edge_outline(pcbcraft_domain::geometry::polygon(&[
            Point::new(0.0, 0.0),
            Point::new(60.0, 0.0),
            Point::new(60.0, 20.0),
            Point::new(20.0, 20.0),
            Point::new(20.0, 50.0),
            Point::new(0.0, 50.0),
        ]));
        let design = Design::default();
        let facts = BoardFacts::default();
        let model = Model::new(&board, &facts, &design);
        assert!((model.board_area().unwrap() - 1800.0).abs() < 1e-6);
    }

    fn arc_track(start: Point, mid: Point, end: Point, width: f64) -> Outline {
        let center = Point::new(0.0, 0.0);
        let at = |point: Point, by: f64| {
            let radius = distance(center, point);
            let scale = (radius + by) / radius;
            Point::new(point.x * scale, point.y * scale)
        };
        let half = width / 2.0;
        // Caps: any third point on the round end will do.
        Outline::Path(PathOutline {
            start: at(start, half),
            segments: vec![
                Curve::Arc {
                    to: at(end, half),
                    mid: at(mid, half),
                },
                Curve::Arc {
                    to: at(end, -half),
                    mid: Point::new(end.x - half, end.y),
                },
                Curve::Arc {
                    to: at(start, -half),
                    mid: at(mid, -half),
                },
                Curve::Arc {
                    to: at(start, half),
                    mid: Point::new(start.x, start.y - half),
                },
            ],
        })
    }

    #[test]
    fn an_arc_track_is_as_long_as_its_curve() {
        let diagonal = 10.0 * std::f64::consts::FRAC_1_SQRT_2;
        let occupied = arc_track(
            Point::new(10.0, 0.0),
            Point::new(diagonal, diagonal),
            Point::new(0.0, 10.0),
            0.2,
        );
        let pieces = tracks_of(&shape(
            Source::Track,
            "F.Cu",
            None,
            Some("SPI_CLK"),
            occupied,
            Some(0.2),
        ));
        let length: f64 = pieces.iter().map(|piece| piece.length).sum();
        let expected = 5.0 * std::f64::consts::PI;
        assert!((length - expected).abs() < 0.01, "{length}");
        // Every piece stays on the curve, not on its bounding box.
        for piece in &pieces {
            assert!((distance(piece.a, Point::new(0.0, 0.0)) - 10.0).abs() < 1e-6);
        }
        assert!(pieces.len() > 5);
    }

    #[test]
    fn a_round_board_with_a_cutout_has_the_area_of_the_ring() {
        let circle = |radius: f64| {
            Outline::Path(PathOutline {
                start: Point::new(50.0 + radius, 40.0),
                segments: vec![
                    Curve::Arc {
                        to: Point::new(50.0 - radius, 40.0),
                        mid: Point::new(50.0, 40.0 + radius),
                    },
                    Curve::Arc {
                        to: Point::new(50.0 + radius, 40.0),
                        mid: Point::new(50.0, 40.0 - radius),
                    },
                ],
            })
        };
        let mut board = bare();
        board.shapes[0] = edge_outline(circle(20.0));
        let mut cutout = edge_outline(circle(10.0));
        cutout.inset = false;
        board.shapes.push(cutout);
        let design = Design::default();
        let facts = BoardFacts::default();
        let area = Model::new(&board, &facts, &design).board_area().unwrap();
        let expected = std::f64::consts::PI * (400.0 - 100.0);
        assert!((area - expected).abs() < expected * 0.005, "{area}");
    }

    #[test]
    fn a_plated_pad_joins_ground_like_a_via_and_a_surface_pad_does_not() {
        let mut board = bare();
        board.shapes.extend(numbered_pad(
            "J1",
            "1",
            "GND",
            Point::new(5.0, 5.0),
            &["F.Cu", "B.Cu"],
        ));
        board.shapes.extend(numbered_pad(
            "C1",
            "2",
            "GND",
            Point::new(50.0, 40.0),
            &["F.Cu"],
        ));
        let design = Design::default();
        let facts = BoardFacts::default();
        let model = Model::new(&board, &facts, &design);
        let ground = model.ground_points(2.0);
        assert_eq!(ground.nearest(Point::new(5.0, 5.0)), Some(0.0));
        assert!(ground.nearest(Point::new(50.0, 40.0)).unwrap() > 50.0);
    }

    #[test]
    fn the_ground_plane_can_lie_below_other_layers() {
        let mut board = bare();
        board.copper_layers = four_layers();
        let design = Design::default();
        let known = stackup(&[0.1, 1.2, 0.3]);
        // Ground is only on the back.
        let model = Model::new(&board, &known, &design);
        assert!((model.ground_depth("F.Cu") - 1.6).abs() < 1e-9);
        let unknown = BoardFacts::default();
        let model = Model::new(&board, &unknown, &design);
        assert!((model.ground_depth("F.Cu") - 1.6).abs() < 1e-9);
        let inner = zone("GND", "In2.Cu", Point::new(50.0, 40.0), 100.0, 80.0);
        board.shapes.push(inner);
        let model = Model::new(&board, &known, &design);
        assert!((model.ground_depth("F.Cu") - 1.3).abs() < 1e-9);
        assert!((model.ground_depth("B.Cu") - 0.3).abs() < 1e-9);
    }

    #[test]
    fn heights_come_from_the_setting_then_the_stackup_then_a_guess() {
        let board = bare();
        let design = Design::default();
        let known = stackup(&[0.1, 1.2, 0.3]);
        let model = Model::new(&board, &known, &design);
        assert_eq!(model.dielectric_mm("F.Cu", None), 0.1);
        assert_eq!(model.dielectric_mm("B.Cu", None), 0.3);
        assert_eq!(model.dielectric_mm("F.Cu", Some(0.5)), 0.5);
        let unknown = BoardFacts::default();
        let model = Model::new(&board, &unknown, &design);
        assert_eq!(model.dielectric_mm("F.Cu", None), 1.6);
    }
}
