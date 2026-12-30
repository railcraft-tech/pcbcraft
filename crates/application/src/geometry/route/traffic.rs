//! What is in the way but can be moved: tracks and vias. Unlike walls they
//! come and go while the search works.

use pcbcraft_domain::geometry::maze::Owner;
use pcbcraft_domain::geometry::Shape;

use super::super::draft::Draft;
use super::copper::Scene;
use super::field::once;
use super::wishes::Lanes;

/// For each cell how many things close it, and whose they are. The count is in
/// the lowest bits. Above it is the sum of a mark for each net, so that a net
/// can tell whether all of them are its own.
#[derive(Clone)]
pub(super) struct Traffic {
    /// For each pen and layer.
    tracks: Vec<Vec<Vec<u32>>>,
    /// For each drill.
    vias: Vec<Vec<u32>>,
    /// Where nets of a bundle run beside each other.
    pub lanes: Lanes,
    /// A net does not keep its vias away from holes of its own, because they
    /// are those of ways that it takes anew.
    pub own_holes: bool,
}

const COUNT_BITS: u32 = 10;

/// What one thing of a net adds to a cell. The number is mixed well, so that
/// the marks of two nets do not add up to twice that of a third.
fn mark(net: Owner) -> u32 {
    let mixed = u32::from(net).wrapping_mul(0x9E37_79B1);
    let mixed = (mixed ^ mixed >> 15).wrapping_mul(0x85EB_CA6B);
    (mixed ^ mixed >> 13) << COUNT_BITS | 1
}

fn is_busy(cell: u32, net: Owner) -> bool {
    if cell == 0 {
        return false;
    }
    let count = cell & ((1 << COUNT_BITS) - 1);
    cell != count.wrapping_mul(mark(net))
}

impl Traffic {
    pub fn new(scene: &Scene) -> Self {
        let cells = scene.grid().len();
        let layers = scene.field.layers.len();
        Self {
            tracks: vec![vec![vec![0; cells]; layers]; scene.kit.pens.len()],
            vias: vec![vec![0; cells]; scene.kit.drills.len()],
            lanes: Lanes::new(&scene.kit.bundles),
            own_holes: false,
        }
    }

    /// Add the lanes beside tracks, or take them away.
    pub fn count_lanes(&mut self, scene: &Scene, shapes: &[Shape], there: bool) {
        let bundles = &scene.kit.bundles;
        if bundles.is_empty() {
            return;
        }
        for shape in shapes {
            let net = scene.nets.number(shape.net.as_deref());
            let on = (bundles, scene.grid(), &scene.field.layers[..]);
            self.lanes.count(on, shape, net, there);
        }
    }

    /// Add the shapes of tracks and vias, or take them away.
    pub fn count(&mut self, scene: &Scene, draft: &Draft, shapes: &[Shape], there: bool) {
        self.count_lanes(scene, shapes, there);
        let (grid, rules, nets) = (scene.grid(), &draft.rules, &scene.nets);
        let (kit, asked) = (&scene.kit, (&**draft.board(), &**rules));
        let stamp = |cells: &mut [u32], owner: Option<Owner>| {
            let own = mark(owner.unwrap_or_default());
            for cell in cells {
                *cell = if there {
                    cell.wrapping_add(own)
                } else {
                    cell.wrapping_sub(own)
                };
            }
        };
        for (pen, on_layers) in scene.kit.pens.iter().zip(&mut self.tracks) {
            for (layer, cells) in scene.field.layers.iter().zip(on_layers) {
                let custom = kit.for_pen(pen, layer, asked);
                for shape in shapes {
                    // A cell comes more than once from one shape, always in
                    // the same way, so that it is taken away again.
                    if let Some(away) = pen.away(shape, (layer, custom.as_ref()), nets, grid.step) {
                        away.close(grid, &shape.occupied, &mut |span| {
                            stamp(&mut cells[span], away.owner);
                        });
                    }
                }
            }
        }
        for (drill, cells) in scene.kit.drills.iter().zip(&mut self.vias) {
            let custom = kit.for_drill(drill, asked);
            for shape in once(shapes.iter()) {
                for mut away in drill.away(shape, (rules, custom.as_ref()), nets) {
                    if self.own_holes {
                        away.owner = Some(nets.number(shape.net.as_deref()));
                    }
                    away.close(grid, &shape.occupied, &mut |span| {
                        stamp(&mut cells[span], away.owner);
                    });
                }
            }
        }
    }

    /// Whether something of another net is in the way of a pen.
    pub fn on(&self, pen: usize, layer: usize, cell: usize, net: Owner) -> bool {
        is_busy(self.tracks[pen][layer][cell], net)
    }

    pub fn at_via(&self, drill: usize, cell: usize, net: Owner) -> bool {
        is_busy(self.vias[drill][cell], net)
    }
}

/// Where nets wanted the same place, and how often. A way through there costs
/// more each time, until one of them goes elsewhere.
#[derive(Clone)]
pub(super) struct Quarrels {
    /// For each layer for tracks, and then for vias.
    cells: Vec<Vec<u16>>,
}

/// A layer and a cell. For a via the layer is the one past the last.
pub(super) type Place = (usize, usize);

impl Quarrels {
    pub fn new(scene: &Scene) -> Self {
        let cells = scene.grid().len();
        Self {
            cells: vec![vec![0; cells]; scene.field.layers.len() + 1],
        }
    }

    pub fn note(&mut self, (layer, cell): Place) {
        self.cells[layer][cell] += 1;
    }

    pub fn forget(&mut self, (layer, cell): Place) {
        self.cells[layer][cell] -= 1;
    }

    pub fn at(&self, layer: usize, cell: usize) -> u32 {
        u32::from(self.cells[layer][cell])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_is_busy_for_all_but_the_only_owner() {
        let mut cell = 0u32;
        assert!(!is_busy(cell, 7));
        for _ in 0..3 {
            cell = cell.wrapping_add(mark(7));
        }
        assert!(!is_busy(cell, 7) && is_busy(cell, 8));
        cell = cell.wrapping_add(mark(8));
        assert!(is_busy(cell, 7) && is_busy(cell, 8) && is_busy(cell, 9));
        for net in [7, 7, 7] {
            cell = cell.wrapping_sub(mark(net));
        }
        assert!(is_busy(cell, 7) && !is_busy(cell, 8));
        assert_eq!(cell.wrapping_sub(mark(8)), 0);
        // Nor is it free for a net with a number in between.
        for (one, other) in (2..60).flat_map(|one| (2..60).map(move |other| (one, other))) {
            let cell = mark(one).wrapping_add(mark(other));
            let free = (2..60).filter(|net| !is_busy(cell, *net)).count();
            assert_eq!(free, usize::from(one == other), "{one} {other}");
        }
    }
}
