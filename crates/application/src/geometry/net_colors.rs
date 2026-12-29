//! A colour for each net of a picture, the same on every layer and also before
//! and after a change.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{outline_area, ClearanceClass, Shape};
use pcbcraft_domain::overlay::Rgba;

/// For the nets with most copper. None is close to the red of a broken rule.
const COLORS: [Rgba; 12] = [
    Rgba(70, 130, 200, 255),
    Rgba(235, 145, 20, 255),
    Rgba(40, 150, 75, 255),
    Rgba(150, 70, 190, 255),
    Rgba(0, 165, 175, 255),
    Rgba(135, 90, 50, 255),
    Rgba(225, 95, 170, 255),
    Rgba(140, 150, 20, 255),
    Rgba(45, 55, 130, 255),
    Rgba(120, 195, 235, 255),
    Rgba(135, 205, 110, 255),
    Rgba(240, 200, 70, 255),
];
/// Copper without a net.
const NONE: Rgba = Rgba(130, 130, 130, 255);

#[derive(Debug, Clone, Default)]
pub struct NetColors {
    /// The place of each net, the one with most copper first.
    nets: BTreeMap<String, usize>,
}

impl NetColors {
    /// For the nets of the copper that a picture shows.
    pub fn of<'a>(shapes: impl Iterator<Item = &'a Shape>) -> Self {
        let mut areas: BTreeMap<&str, f64> = BTreeMap::new();
        for shape in shapes.filter(|shape| is_copper(shape)) {
            if let Some(net) = &shape.net {
                *areas.entry(net).or_default() += outline_area(&shape.occupied);
            }
        }
        let mut areas: Vec<(&str, f64)> = areas.into_iter().collect();
        areas.sort_by(|one, other| other.1.total_cmp(&one.1));
        let nets = areas.into_iter().enumerate();
        Self {
            nets: nets.map(|(rank, (net, _))| (net.into(), rank)).collect(),
        }
    }

    /// The colour of a piece of copper. `None` for everything else.
    pub fn color(&self, shape: &Shape) -> Option<Rgba> {
        is_copper(shape).then(|| {
            let net = shape.net.as_ref().and_then(|net| self.nets.get(net));
            net.map_or(NONE, |rank| color_at(*rank))
        })
    }

    /// The names of the nets that have a colour of their own.
    pub fn legend(&self) -> Vec<(String, Rgba)> {
        let mut nets: Vec<(&String, &usize)> = self.nets.iter().collect();
        nets.sort_by_key(|own| own.1);
        let nets = nets.into_iter().take(COLORS.len());
        nets.map(|(net, rank)| (net.clone(), color_at(*rank)))
            .collect()
    }
}

fn is_copper(shape: &Shape) -> bool {
    matches!(shape.clearance_class, ClearanceClass::Copper { .. })
}

/// The nets after the first ones share paler colours.
fn color_at(rank: usize) -> Rgba {
    let color = COLORS[rank % COLORS.len()];
    if rank < COLORS.len() {
        return color;
    }
    let pale = |own: u8| own / 2 + 110;
    Rgba(pale(color.0), pale(color.1), pale(color.2), 255)
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::{rectangle, Point, Source};

    use super::super::check::tests::shape;
    use super::*;

    #[test]
    fn the_nets_with_most_copper_have_a_colour_of_their_own() {
        let shapes: Vec<Shape> = (1..=20)
            .map(|size| {
                let square = rectangle(Point::new(0.0, 0.0), f64::from(size), 1.0);
                shape(Source::Track, "F.Cu", Some(&format!("N{size}")), square)
            })
            .collect();
        let colors = NetColors::of(shapes.iter());
        let legend = colors.legend();
        assert_eq!(legend.len(), COLORS.len());
        assert_eq!(legend[0], ("N20".into(), COLORS[0]));
        assert_eq!(colors.color(&shapes[19]), Some(COLORS[0]));
        // The next one is paler, and what is no copper has the colour of its layer.
        let next = colors.color(&shapes[7]).unwrap();
        assert!(!COLORS.contains(&next));
        let edge = shape(Source::Edge, "Edge.Cuts", None, shapes[0].occupied.clone());
        assert_eq!(colors.color(&edge), None);
    }
}
