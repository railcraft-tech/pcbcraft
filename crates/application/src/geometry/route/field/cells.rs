//! The open cells of many nets at once, for a question that routes nothing.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::maze::Owner;
use pcbcraft_domain::geometry::{GeometryError, Outline};

use super::super::super::draft::Draft;
use super::super::super::pours::Group;
use super::super::super::via_places::Reached;
use super::super::copper::Tools;
use super::super::RouteOptions;
use super::{grids, Drill, Field, Kit, Nets, Pen};

/// Where the narrowest track and the via of each net may be.
pub(in crate::geometry) struct NetCells {
    field: Field,
    nets: BTreeMap<String, Own>,
    /// The number of the last search that may still enter a cell.
    open: Vec<u32>,
    searches: u32,
}

struct Own {
    number: Owner,
    /// The place of the pen in the field on each of its layers. None where the
    /// rules allow no track.
    pens: Vec<Option<usize>>,
    /// The same for the via, with its size.
    via: Option<(usize, Drill)>,
}

impl NetCells {
    /// The places for a via that a track on a layer reaches from copper of its
    /// net without going farther away than `distance`, those with the shortest
    /// way first. `None` when the rules allow the net no such track or no via.
    pub fn vias_from(
        &mut self,
        (net, layer): (&str, &str),
        copper: &[Outline],
        distance: f64,
    ) -> Option<Reached> {
        let own = self.nets.get(net)?;
        let layer = self.field.layers.iter().position(|own| own == layer)?;
        let tracks = &self.field.tracks[own.pens[layer]?][layer];
        let (place, size) = own.via?;
        let vias = &self.field.vias[place];
        let (grid, open) = (&self.field.grid, &mut self.open);
        self.searches += 1;
        let search = self.searches;
        let mut from = Vec::new();
        for copper in copper {
            grid.near(copper, distance, &mut |cells| open[cells].fill(search));
            grid.near(copper, grid.step, &mut |cells| from.extend(cells));
        }
        let mut reached = grid.reached(from, |cell| {
            let enters = open[cell] == search && tracks.is_open(cell, own.number);
            if enters {
                open[cell] = 0;
            }
            enters
        });
        reached.retain(|&cell| vias.is_open(cell, own.number));
        Some(Reached {
            diameter: size.diameter,
            drill: size.drill,
            clearance: size.clearance,
            places: reached.into_iter().map(|cell| grid.point(cell)).collect(),
        })
    }
}

/// The narrowest pen that the rules allow a net on a layer.
fn narrowest(kit: &Kit, tools: &Tools, layer: &str) -> Option<Pen> {
    let pens = tools.only.get(layer).unwrap_or(&tools.pens).iter();
    let pens = pens.map(|&pen| kit.pens[pen]);
    pens.min_by(|one, other| one.width.total_cmp(&other.width))
}

impl Draft {
    /// The open cells for some nets, with tracks on some layers. The shapes
    /// that `skip` names are not in the way. `None` for a board without a size.
    pub(in crate::geometry) fn net_cells<'a>(
        &self,
        nets: impl Iterator<Item = &'a str>,
        layers: &[String],
        options: &RouteOptions,
        skip: &(dyn Fn(usize) -> bool + Sync),
    ) -> Result<Option<NetCells>, GeometryError> {
        let mut all = Kit::default();
        let tools: Vec<(&str, Tools)> = nets
            .map(|net| Ok((net, self.tools(net, options, &mut all)?)))
            .collect::<Result<_, GeometryError>>()?;
        // Each size takes time, so only those that are asked for.
        let mut kit = Kit {
            askers: all.askers.clone(),
            ..Kit::default()
        };
        let numbers = Nets::of(self.board(), &kit.spacing);
        let nets = tools.into_iter().map(|(net, tools)| {
            let pens = layers.iter().map(|layer| narrowest(&all, &tools, layer));
            let pens = pens.map(|pen| pen.map(|pen| kit.pen(pen))).collect();
            let drill = tools.drills.first().map(|&drill| all.drills[drill]);
            let own = Own {
                number: numbers.number(Some(net)),
                pens,
                via: drill.map(|drill| (kit.drill(drill), drill)),
            };
            (net.to_string(), own)
        });
        let nets = nets.collect();
        let Some(grid) = grids(self.board(), &kit.pens).pop() else {
            return Ok(None);
        };
        let rules = (&**self.rules(), &numbers);
        let field = Field::of(self.board(), rules, grid, layers, &kit, skip);
        Ok(Some(NetCells {
            open: vec![0; field.grid.len()],
            field,
            nets,
            searches: 0,
        }))
    }

    /// The copper of a net in connected groups, the pours as they would be
    /// filled now.
    pub(in crate::geometry) fn connected_groups(&self, net: &str) -> Vec<Group> {
        self.groups(net)
    }
}
