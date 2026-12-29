//! Zones and rule areas that have a name. The conditions of custom rules ask
//! for them by it.

use super::offset::offset_path;
use super::separation::anchor;
use super::{
    boundary_gap, contains, footprint_motion, map_outline, opposite_layer, overlap, Outline,
    Placement,
};

/// KiCad draws an area in by this much before it looks what reaches into it, so
/// that what only touches its edge does not.
const EDGE_MM: f64 = 0.0005;

#[derive(Debug, Clone, PartialEq)]
pub struct NamedArea {
    pub name: String,
    pub layers: Vec<String>,
    pub outline: Outline,
    /// The part whose footprint has it.
    pub part: Option<String>,
    /// Both a little smaller and a little larger.
    inner: Outline,
    outer: Outline,
}

impl NamedArea {
    pub fn new(name: String, layers: Vec<String>, outline: Outline) -> Self {
        let grown = |by: f64| match &outline {
            Outline::Circle { center, radius } => Outline::Circle {
                center: *center,
                radius: radius + by,
            },
            Outline::Path(path) => Outline::Path(offset_path(path, by)),
        };
        Self {
            name,
            layers,
            part: None,
            inner: grown(-EDGE_MM),
            outer: grown(EDGE_MM),
            outline,
        }
    }

    /// The same area in the footprint of a part.
    pub fn of_part(self, part: Option<String>) -> Self {
        Self { part, ..self }
    }

    /// The area after its part went from one place to another.
    pub fn moved(&self, from: Placement, to: Placement, copper_layers: &[String]) -> Self {
        let outline = map_outline(&self.outline, footprint_motion(from, to));
        let layers = self.layers.iter().map(|layer| match from.back != to.back {
            true => opposite_layer(layer, copper_layers),
            false => layer.clone(),
        });
        Self::new(self.name.clone(), layers.collect(), outline).of_part(self.part.clone())
    }

    /// Whether it is on a layer, or on any copper layer.
    pub fn is_on(&self, layer: Option<&str>) -> bool {
        self.layers.iter().any(|own| match layer {
            Some(layer) => own == layer,
            None => own.ends_with(".Cu"),
        })
    }

    /// Whether something reaches into it.
    pub fn is_reached_by(&self, thing: &Outline) -> bool {
        overlap(thing, &self.inner)
    }

    /// Whether something lies in it as a whole.
    pub fn holds(&self, thing: &Outline) -> bool {
        // Its edge is not crossed, so all of it is where one point is.
        contains(&self.outer, anchor(thing))
            && boundary_gap(thing, &self.outer).distance > EDGE_MM / 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::super::{rectangle, stadium, Point};
    use super::*;

    #[test]
    fn what_touches_the_edge_is_not_in_an_area_and_does_not_leave_it() {
        let outline = rectangle(Point::new(0.0, 0.0), 10.0, 10.0);
        let area = NamedArea::new("RF".into(), vec!["F.Cu".into()], outline);
        let track = |from: f64, to: f64| stadium(Point::new(from, 0.0), Point::new(to, 0.0), 0.2);
        let seen = |from, to| {
            let track = track(from, to);
            (area.is_reached_by(&track), area.holds(&track))
        };
        assert_eq!(seen(-2.0, 2.0), (true, true));
        assert_eq!(seen(-2.0, 7.0), (true, false));
        // Its round end touches the edge from inside, and from outside.
        assert_eq!(seen(-2.0, 4.9), (true, true));
        assert_eq!(seen(5.1, 8.0), (false, false));
        assert_eq!(seen(6.0, 8.0), (false, false));
        assert!(area.is_on(Some("F.Cu")) && area.is_on(None) && !area.is_on(Some("B.Cu")));
    }
}
