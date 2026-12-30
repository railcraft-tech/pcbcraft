use std::collections::BTreeMap;

use anyhow::Result;

use super::component::Component;
use super::connection::{pin_ord, star, Connection, Pin};
use crate::variant::ensure_known;

#[derive(Debug, Clone, PartialEq)]
pub struct CopperNet {
    pub name: String,
    pub track_widths_mm: Vec<f64>,
    /// Every pin of the net, from the schematic, sorted. A net of one pin has
    /// one pin here and no connection.
    pub pins: Vec<Pin>,
    pub connections: Vec<Connection>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct NetGraph {
    /// As they are when nobody asks for a variant.
    pub components: Vec<Component>,
    pub nets: Vec<CopperNet>,
    /// The parts that are not as usual in a variant, by its name.
    pub variants: BTreeMap<String, Vec<Component>>,
}

impl NetGraph {
    /// The same nets with the parts as a variant has them. `None` is the usual way.
    pub fn in_variant(mut self, name: Option<&str>) -> Result<Self> {
        let Some(name) = name else {
            return Ok(self);
        };
        ensure_known(name, self.variants.keys().map(String::as_str))?;
        for part in self.variants.remove(name).unwrap_or_default() {
            let mut usual = self.components.iter_mut();
            if let Some(usual) = usual.find(|own| own.reference == part.reference) {
                *usual = part;
            }
        }
        Ok(self)
    }

    pub fn named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a CopperNet> + 'a {
        self.nets.iter().filter(move |net| net.name == name)
    }
}

/// One electrical KiCad net: a shared name, its pins, and the track widths on that copper.
pub fn copper_net(name: &str, mut pins: Vec<Pin>, mut widths: Vec<f64>) -> CopperNet {
    widths.sort_by(f64::total_cmp);
    widths.dedup_by(|left, right| (*left - *right).abs() < 1e-9);
    pins.sort_by_key(pin_ord);
    pins.dedup_by(|left, right| left.reference == right.reference && left.number == right.number);
    CopperNet {
        name: name.to_string(),
        track_widths_mm: widths,
        connections: star(name, pins.clone()),
        pins,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::Pin;

    #[test]
    fn a_variant_has_its_own_parts_and_the_same_nets() {
        let part = |reference: &str, value: &str| Component {
            reference: reference.into(),
            value: value.into(),
            in_bom: true,
            in_pos_files: true,
            ..Component::default()
        };
        let graph = NetGraph {
            components: vec![part("R1", "10k"), part("R2", "4k7")],
            nets: vec![copper_net("GND", Vec::new(), Vec::new())],
            variants: BTreeMap::from([
                ("Full".into(), Vec::new()),
                ("Lite".into(), vec![part("R2", "1k")]),
            ]),
        };
        let values = |name| {
            let own = graph.clone().in_variant(name).unwrap();
            assert_eq!(own.nets, graph.nets);
            let own = own.components.into_iter().map(|own| own.value);
            own.collect::<Vec<_>>()
        };
        assert_eq!(values(None), ["10k", "4k7"]);
        assert_eq!(values(Some("Full")), ["10k", "4k7"]);
        assert_eq!(values(Some("Lite")), ["10k", "1k"]);
        assert!(graph.in_variant(Some("Light")).is_err());
    }

    #[test]
    fn duplicate_widths_collapse_and_sort() {
        let net = copper_net(
            "VCC",
            vec![
                Pin {
                    reference: "U1".into(),
                    number: "1".into(),
                    name: "VCC".into(),
                },
                Pin {
                    reference: "C1".into(),
                    number: "1".into(),
                    name: String::new(),
                },
            ],
            vec![0.5, 0.2, 0.5],
        );
        assert_eq!(net.track_widths_mm, vec![0.2, 0.5]);
        assert_eq!(net.connections.len(), 1);
    }
}
