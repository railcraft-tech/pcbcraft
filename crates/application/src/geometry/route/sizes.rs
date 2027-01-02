//! How wide the tracks of a net are and how large its vias.

use std::collections::{BTreeMap, BTreeSet};

use pcbcraft_domain::geometry::{
    stadium_axis, AskedLengths, BoardGeometry, Change, CopperItem, GeometryError, Item, Nowhere,
    Outline, Quantity, Source,
};

use super::super::check::{has_ring, size};
use super::super::draft::{length, Draft};
use super::super::dump::round_mm;
use super::copper::Tools;
use super::field::{Drill, Kit};
use super::RouteOptions;

/// The copper that a net has: millimetres of track for each width, and how
/// many vias of each diameter and drill. The sizes are in nanometres.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Used {
    tracks: BTreeMap<u64, f64>,
    vias: BTreeMap<(u64, u64), usize>,
}

impl Used {
    fn add_track(&mut self, width: f64, length: f64) {
        *self.tracks.entry(nanometres(width)).or_default() += length;
    }

    fn add_via(&mut self, diameter: f64, drill: f64) {
        let sizes = (nanometres(diameter), nanometres(drill));
        *self.vias.entry(sizes).or_default() += 1;
    }

    /// A track or via of the board file.
    pub fn add_copper(&mut self, base: &BoardGeometry, item: &CopperItem) {
        let radius = |outline: &Outline| match outline {
            Outline::Circle { radius, .. } => Some(*radius),
            Outline::Path(path) => stadium_axis(path).map(|axis| axis.2),
        };
        let shapes = &base.shapes[item.shapes.clone()];
        let track = shapes.first().filter(|own| own.source == Source::Track);
        if let Some(track) = track {
            let straight = radius(&track.occupied).map(|own| 2.0 * own);
            if let Some(width) = straight.or(track.width) {
                self.add_track(width, item.length_mm);
            }
        } else if shapes.len() > 1 {
            let of = |hole: bool| {
                let mut own = shapes.iter();
                let own = own.find(|shape| (shape.source == Source::Hole) == hole);
                own.and_then(|shape| radius(&shape.occupied))
            };
            if let Some((copper, hole)) = of(false).zip(of(true)) {
                self.add_via(2.0 * copper, 2.0 * hole);
            }
        }
    }

    /// A track or via of a draft.
    pub fn add_change(&mut self, change: &Change) {
        match change {
            Change::Track { width, points, .. } => self.add_track(*width, length(points)),
            Change::Via {
                diameter, drill, ..
            } => self.add_via(*diameter, *drill),
            _ => {}
        }
    }

    /// The diameter and the drill of most of its vias.
    pub fn usual_via(&self) -> Option<(f64, f64)> {
        let vias = self.vias.iter().filter(|own| own.0 .1 < own.0 .0);
        let most = vias.max_by_key(|own| own.1)?;
        Some((millimetres(most.0 .0), millimetres(most.0 .1)))
    }

    /// The copper of another net besides.
    pub fn add(&mut self, other: &Self) {
        for (width, length) in &other.tracks {
            *self.tracks.entry(*width).or_default() += length;
        }
        for (sizes, count) in &other.vias {
            *self.vias.entry(*sizes).or_default() += count;
        }
    }

    /// The size of most vias below a diameter, and which share of all vias is
    /// below it.
    pub fn smaller_via(&self, diameter: f64) -> Option<((f64, f64), f64)> {
        let mut small = self.clone();
        small.vias.retain(|own, _| own.0 < nanometres(diameter));
        let count = |used: &Self| used.vias.values().sum::<usize>() as f64;
        Some((small.usual_via()?, count(&small) / count(self)))
    }

    /// The width of most of the track below a width, and which share of the
    /// length is below it.
    pub fn narrower(&self, width: f64) -> Option<(f64, f64)> {
        let small = self.tracks.range(..nanometres(width));
        let most = small
            .clone()
            .max_by(|one, other| one.1.total_cmp(other.1))?;
        let length = small.map(|own| own.1).sum::<f64>();
        Some((
            millimetres(*most.0),
            length / self.tracks.values().sum::<f64>(),
        ))
    }
}

/// The tracks and vias of each net that a board has some of, but for some.
pub(super) fn used_on<'a>(
    board: &'a BoardGeometry,
    but: &BTreeSet<usize>,
) -> BTreeMap<&'a str, Used> {
    let mut nets: BTreeMap<&str, Used> = BTreeMap::new();
    for (index, item) in board.copper.iter().enumerate() {
        if let Some(net) = board.copper_net(index).filter(|_| !but.contains(&index)) {
            nets.entry(net).or_default().add_copper(board, item);
        }
    }
    nets
}

fn nanometres(mm: f64) -> u64 {
    (mm * 1e6).round() as u64
}

fn millimetres(own: u64) -> f64 {
    own as f64 / 1e6
}

/// A size that is given, or else what the rules prefer or the net class says,
/// as far as the rules allow it. `least` is the minimum of the board, for when
/// no custom rule has one.
fn within(
    what: &str,
    asked: &AskedLengths,
    given: Option<f64>,
    class: Option<f64>,
    least: f64,
) -> Result<f64, GeometryError> {
    let usual = size(what, given, asked.usual(class))?;
    let least = asked.least.as_ref().map_or(least, |asked| asked.mm);
    let most = asked.most.as_ref().map_or(f64::INFINITY, |asked| asked.mm);
    Ok(usual.max(least).min(most))
}

/// The widths of a track on a layer, the widest first. The others are for
/// places beside pads.
fn widths(
    options: &RouteOptions,
    asked: &AskedLengths,
    class: Option<f64>,
    least: f64,
) -> Result<Vec<f64>, GeometryError> {
    let width = within("track width", asked, options.width, class, least)?;
    let least = asked.least.as_ref().map_or(least, |asked| asked.mm);
    let default = if least > 0.0 { least } else { width };
    let neck = size("neck", options.neck, Some(default))?.max(least);
    let neck = neck.min(width);
    let mut widths = vec![width];
    if width > 2.0 * neck {
        widths.push((width * neck).sqrt());
    }
    if neck < width {
        widths.push(neck);
    }
    Ok(widths.into_iter().map(round_mm).collect())
}

impl Draft {
    /// What to route a net with, as the options, the custom rules, and its net
    /// class say.
    pub(super) fn tools(
        &self,
        net: &str,
        options: &RouteOptions,
        kit: &mut Kit,
    ) -> Result<Tools, GeometryError> {
        let rules = &self.rules;
        let rule = rules.net_rule(Some(net));
        let layers = &self.base.copper_layers;
        let asker = kit.asker(rules, layers, net);
        let mut on_layers = Vec::new();
        for layer in layers {
            let demands = rules.demands(&Item::track(net, layer, rule.track_width));
            let widths = match demands.ban(&Nowhere) {
                Some(_) => Vec::new(),
                None => {
                    let asked = demands.range(Quantity::TrackWidth, &Nowhere);
                    widths(options, &asked, rule.track_width, rules.min_track_width)?
                }
            };
            on_layers.push((layer, widths));
        }
        let mut all: Vec<f64> = on_layers.iter().flat_map(|own| own.1.clone()).collect();
        all.sort_by(|one, other| other.total_cmp(one));
        all.dedup();
        if all.is_empty() {
            // No layer is open, but a pen says how wide a track would be.
            let asked = AskedLengths::default();
            all = widths(options, &asked, rule.track_width, rules.min_track_width)?;
        }
        let pens = kit.pens_of(net, &all, (rule.clearance, asker));
        // Those that keep only the rules of the board come once more.
        let starts = (0..pens.len()).step_by(all.len());
        let only = on_layers.into_iter().filter(|own| own.1 != all);
        let only = only.map(|(layer, own)| {
            let places = (0..all.len()).filter(|&place| own.contains(&all[place]));
            let places: Vec<usize> = places.collect();
            let each = starts.clone();
            let each = each.flat_map(|start| places.iter().map(move |place| start + place));
            (layer.clone(), each.collect())
        });
        let only = only.collect();
        let demands = rules.demands(&Item::via(net));
        let drills = if options.no_vias || demands.ban(&Nowhere).is_some() {
            Vec::new()
        } else {
            let size = |what: &str, of: Quantity, given: Option<f64>, class: Option<f64>, least| {
                let asked = demands.range(of, &Nowhere);
                within(what, &asked, given, class, least)
            };
            let what = "via diameter";
            let of = Quantity::ViaDiameter;
            let least = rules.min_via_diameter;
            let diameter = size(what, of, options.diameter, rule.via_diameter, least)?;
            let of = Quantity::HoleSize;
            let least = rules.min_via_drill;
            let drill = size("via drill", of, options.drill, rule.via_drill, least)?;
            has_ring(diameter, drill)?;
            let drill = Drill {
                diameter,
                drill,
                clearance: rule.clearance,
                in_pad: options.via_in_pad,
                asker,
                apart: None,
            };
            kit.drills_of(net, drill)
        };
        Ok(Tools { pens, drills, only })
    }

    /// The layers that custom rules close for a net.
    fn closed(&self, net: &str) -> BTreeMap<String, Vec<usize>> {
        let layers = self.base.copper_layers.iter().filter(|layer| {
            let demands = self.rules.demands(&Item::track(net, layer, None));
            demands.ban(&Nowhere).is_some()
        });
        layers.map(|layer| (layer.clone(), Vec::new())).collect()
    }

    /// What to make copper that is moved with: as it is, net by net. A net
    /// that has only a pour may need a track where that is cut.
    pub(super) fn used_tools(&self, options: &RouteOptions, kit: &mut Kit) -> Vec<(String, Tools)> {
        let mut nets = Vec::new();
        let mut all = self.used();
        for net in self
            .board()
            .pours
            .iter()
            .filter_map(|pour| pour.net.as_ref())
        {
            all.entry(net).or_default();
        }
        for (net, used) in all {
            let tools = self.tools_as(net, &used, options, kit);
            nets.extend(tools.map(|tools| (net.to_string(), tools)));
        }
        nets
    }

    /// What to make copper of a net with, so that it is like this. None when it
    /// has vias alone, and nothing says what a track would be.
    pub(super) fn tools_as(
        &self,
        net: &str,
        used: &Used,
        options: &RouteOptions,
        kit: &mut Kit,
    ) -> Option<Tools> {
        let rule = self.rules.net_rule(Some(net));
        let asker = kit.asker(&self.rules, &self.base.copper_layers, net);
        let longest = used.tracks.iter();
        let longest = longest.max_by(|one, other| one.1.total_cmp(other.1));
        let width = longest.map(|own| millimetres(*own.0));
        let width = width.or(rule.track_width).or(options.width)?;
        let mut widths = vec![width];
        let least = used.tracks.keys().next().map(|own| millimetres(*own));
        widths.extend(least.filter(|least| *least < width));
        let pens = kit.pens_of(net, &widths, (rule.clearance, asker));
        let via = used
            .usual_via()
            .or(rule.via_diameter.zip(rule.via_drill))
            .or(options.diameter.zip(options.drill));
        let banned = self.rules.demands(&Item::via(net)).ban(&Nowhere).is_some();
        let via = via.filter(|_| !options.no_vias && !banned);
        let drills = via.map(|(diameter, drill)| Drill {
            diameter,
            drill,
            clearance: rule.clearance,
            in_pad: options.via_in_pad,
            asker,
            apart: None,
        });
        let drills = drills.map_or_else(Vec::new, |drill| kit.drills_of(net, drill));
        let only = self.closed(net);
        Some(Tools { pens, drills, only })
    }

    /// The via that a net gets beside others: that of its net class, or else the
    /// one that it has most of.
    pub(super) fn usual_via(
        &self,
        net: &str,
        options: &RouteOptions,
        kit: &mut Kit,
    ) -> Result<usize, GeometryError> {
        let rule = self.rules.net_rule(Some(net));
        let used = || self.used().remove(net).and_then(|used| used.usual_via());
        let size = rule.via_diameter.zip(rule.via_drill).or_else(used);
        let (diameter, drill) = size.ok_or_else(|| {
            GeometryError::BadLength(format!("nothing says how large a via of {net} is"))
        })?;
        let asker = kit.asker(&self.rules, &self.base.copper_layers, net);
        Ok(kit.drill(Drill {
            diameter,
            drill,
            clearance: rule.clearance,
            in_pad: options.via_in_pad,
            asker,
            apart: None,
        }))
    }

    /// The tracks and vias of each net that has some.
    fn used(&self) -> BTreeMap<&str, Used> {
        let mut nets = used_on(self.base(), &self.gone());
        for item in &self.items {
            if let Change::Track { net, .. } | Change::Via { net, .. } = &item.change {
                nets.entry(net).or_default().add_change(&item.change);
            }
        }
        nets
    }
}
