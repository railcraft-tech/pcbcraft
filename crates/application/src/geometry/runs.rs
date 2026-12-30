//! The tracks of a draft that may be changed, to put others in their place.

use pcbcraft_domain::geometry::{stadium_axis, Change, Outline, Point, Source};

use super::draft::Draft;
use super::dump::round_mm;

/// A track that may be changed: one of the draft, with its corners, or a
/// straight one of the board.
pub(super) struct Run {
    pub id: RunId,
    pub net: String,
    pub layer: String,
    pub width: f64,
    pub points: Vec<Point>,
}

#[derive(Clone, PartialEq)]
pub(super) enum RunId {
    Base(String),
    Item(u32),
}

impl Run {
    /// Whether it is the track of the board with this id.
    pub(super) fn is(&self, id: &str) -> bool {
        matches!(&self.id, RunId::Base(own) if own == id)
    }
}

impl Draft {
    /// The tracks that may be changed. Those of the draft are lines with
    /// corners, those of the board are straight. Arcs and tracks that are
    /// locked or in a group are left out.
    pub(super) fn runs(&self, nets: &[String]) -> Vec<Run> {
        let is_wanted = |net: &str| nets.is_empty() || nets.iter().any(|own| own == net);
        let (base, gone) = (self.base(), self.gone());
        let mut runs = Vec::new();
        for (index, item) in base.copper.iter().enumerate() {
            let Some(net) = base.copper_net(index).filter(|net| is_wanted(net)) else {
                continue;
            };
            let shape = &base.shapes[item.shapes.start];
            let Outline::Path(path) = &shape.occupied else {
                continue;
            };
            let is_free = shape.source == Source::Track && item.hold.is_none();
            let axis = stadium_axis(path).filter(|_| is_free && !gone.contains(&index));
            if let Some((.., half)) = axis {
                runs.push(Run {
                    id: RunId::Base(item.id.clone()),
                    net: net.into(),
                    layer: shape.layer.clone(),
                    width: shape.width.unwrap_or_else(|| round_mm(2.0 * half)),
                    points: item.ends.to_vec(),
                });
            }
        }
        for item in self.items() {
            if let Change::Track {
                net,
                layer,
                width,
                points,
            } = &item.change
            {
                if is_wanted(net) {
                    runs.push(Run {
                        id: RunId::Item(item.id),
                        net: net.clone(),
                        layer: layer.clone(),
                        width: *width,
                        points: points.clone(),
                    });
                }
            }
        }
        runs
    }

    /// Take these tracks away, whoever they are of.
    pub(super) fn lift<'a>(&mut self, runs: impl Iterator<Item = &'a Run>) {
        let mut ids = Vec::new();
        for run in runs {
            match &run.id {
                RunId::Base(id) if ids.contains(id) => {}
                RunId::Base(id) => ids.push(id.clone()),
                RunId::Item(id) => self.remove(*id).expect("it is there"),
            }
        }
        if !ids.is_empty() {
            self.put(Change::Unroute { ids });
        }
    }

    /// Make everything from the change `first` on one step for `undo`.
    pub(super) fn as_one_step(&mut self, first: u32) {
        let new = self.items.iter_mut().filter(|item| item.id >= first);
        new.for_each(|item| item.batch = first);
    }
}
