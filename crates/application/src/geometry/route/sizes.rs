//! How wide the tracks of a net are and how large its vias.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{stadium_axis, Change, GeometryError, Outline, Source};

use super::super::check::{has_ring, size};
use super::super::draft::{length, Draft};
use super::super::dump::round_mm;
use super::copper::Tools;
use super::field::{Drill, Kit, Pen};
use super::RouteOptions;

/// The copper that a net has: millimetres of track for each width, and how
/// many vias of each diameter and drill. The sizes are in nanometres.
#[derive(Default)]
struct Used {
    tracks: BTreeMap<u64, f64>,
    vias: BTreeMap<(u64, u64), usize>,
}

fn nanometres(mm: f64) -> u64 {
    (mm * 1e6).round() as u64
}

fn millimetres(own: u64) -> f64 {
    own as f64 / 1e6
}

impl Draft {
    /// What to route a net with, as the options and its net class say.
    pub(super) fn tools(
        &self,
        net: &str,
        options: &RouteOptions,
        kit: &mut Kit,
    ) -> Result<Tools, GeometryError> {
        let rule = self.rules.net_rule(Some(net));
        let size = |what: &str, given: Option<f64>, class: Option<f64>, least: f64| {
            size(what, given, class).map(|value| value.max(least))
        };
        let least = self.rules.min_track_width;
        let width = size("track width", options.width, rule.track_width, least)?;
        let default = if least > 0.0 { least } else { width };
        let neck = size("neck", options.neck, Some(default), least)?.min(width);
        let mut widths = vec![width];
        if width > 2.0 * neck {
            widths.push((width * neck).sqrt());
        }
        if neck < width {
            widths.push(neck);
        }
        let mut pen = |width| {
            kit.pen(Pen {
                width: round_mm(width),
                clearance: rule.clearance,
            })
        };
        let pens = widths.into_iter().map(&mut pen).collect();
        let drill = if options.no_vias {
            None
        } else {
            let least = self.rules.min_via_diameter;
            let diameter = size("via diameter", options.diameter, rule.via_diameter, least)?;
            let least = self.rules.min_via_drill;
            let drill = size("via drill", options.drill, rule.via_drill, least)?;
            has_ring(diameter, drill)?;
            Some(kit.drill(Drill {
                diameter,
                drill,
                clearance: rule.clearance,
                in_pad: options.via_in_pad,
            }))
        };
        Ok(Tools { pens, drill })
    }

    /// What to make copper that is moved with: as it is, net by net. A net
    /// that has only a pour may need a track where that is cut.
    pub(super) fn used_tools(&self, options: &RouteOptions, kit: &mut Kit) -> Vec<(String, Tools)> {
        let mut nets = Vec::new();
        let mut all = self.used();
        for net in self
            .base()
            .pours
            .iter()
            .filter_map(|pour| pour.net.as_ref())
        {
            all.entry(net).or_default();
        }
        for (net, used) in all {
            let rule = self.rules.net_rule(Some(net));
            let longest = used.tracks.iter();
            let longest = longest.max_by(|one, other| one.1.total_cmp(other.1));
            let width = longest.map(|own| millimetres(*own.0));
            let width = width.or(rule.track_width).or(options.width);
            let Some(width) = width else {
                // Vias alone, and nothing says what a track would be.
                continue;
            };
            let mut widths = vec![width];
            let least = used.tracks.keys().next().map(|own| millimetres(*own));
            widths.extend(least.filter(|least| *least < width));
            let mut pen = |width| {
                kit.pen(Pen {
                    width,
                    clearance: rule.clearance,
                })
            };
            let pens = widths.into_iter().map(&mut pen).collect();
            let vias = used.vias.iter().filter(|own| own.0 .1 < own.0 .0);
            let most = vias.max_by_key(|own| own.1);
            let via = most
                .map(|own| (millimetres(own.0 .0), millimetres(own.0 .1)))
                .or(rule.via_diameter.zip(rule.via_drill))
                .or(options.diameter.zip(options.drill));
            let drill = via.filter(|_| !options.no_vias).map(|(diameter, drill)| {
                kit.drill(Drill {
                    diameter,
                    drill,
                    clearance: rule.clearance,
                    in_pad: options.via_in_pad,
                })
            });
            nets.push((net.to_string(), Tools { pens, drill }));
        }
        nets
    }

    /// The tracks and vias of each net that has some.
    fn used(&self) -> BTreeMap<&str, Used> {
        let mut nets: BTreeMap<&str, Used> = BTreeMap::new();
        let gone = self.gone();
        let base = self.base();
        for (index, item) in base.copper.iter().enumerate() {
            let Some(net) = base.copper_net(index).filter(|_| !gone.contains(&index)) else {
                continue;
            };
            let used = nets.entry(net).or_default();
            let mut shapes = base.shapes[item.shapes.clone()].iter();
            let radius = |outline: &Outline| match outline {
                Outline::Circle { radius, .. } => Some(*radius),
                Outline::Path(path) => stadium_axis(path).map(|axis| axis.2),
            };
            let first = shapes.next().filter(|shape| shape.source == Source::Track);
            if let Some(radius) = first.and_then(|shape| radius(&shape.occupied)) {
                let own = used.tracks.entry(nanometres(2.0 * radius)).or_default();
                *own += item.length_mm;
            } else if item.shapes.len() > 1 {
                let own = &base.shapes[item.shapes.clone()];
                let of = |hole: bool| {
                    let mut own = own.iter();
                    own.find(|shape| (shape.source == Source::Hole) == hole)
                        .and_then(|shape| radius(&shape.occupied))
                };
                if let Some((copper, hole)) = of(false).zip(of(true)) {
                    let sizes = (nanometres(2.0 * copper), nanometres(2.0 * hole));
                    *used.vias.entry(sizes).or_default() += 1;
                }
            }
        }
        for item in &self.items {
            match &item.change {
                Change::Track {
                    net, width, points, ..
                } => {
                    let used = nets.entry(net).or_default();
                    *used.tracks.entry(nanometres(*width)).or_default() += length(points);
                }
                Change::Via {
                    net,
                    diameter,
                    drill,
                    ..
                } => {
                    let sizes = (nanometres(*diameter), nanometres(*drill));
                    let used = nets.entry(net).or_default();
                    *used.vias.entry(sizes).or_default() += 1;
                }
                Change::Move { .. } | Change::Unroute { .. } => {}
            }
        }
        nets
    }
}
