//! What the custom rules of a board say about the tracks and vias of one net.

use std::fmt::Write as _;

use pcbcraft_domain::geometry::{ClearanceRules, Item, ItemKind, Layers, Listed, Nowhere, Unread};
use pcbcraft_domain::net_class::format_mm;
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct CustomNetRules {
    /// The layers on which no rule forbids tracks of the net everywhere.
    pub track_layers: Vec<String>,
    pub vias: bool,
    /// In the order of the file. Later ones win.
    pub limits: Vec<CustomLimit>,
    pub unread: Vec<Unread>,
}

/// One rule that can hold for the net.
#[derive(Debug, Clone, PartialEq)]
pub struct CustomLimit {
    pub rule: String,
    /// `disallow`, or the length it limits, as KiCad names it.
    pub constraint: String,
    /// `min`, `opt`, and `max`, those that it sets.
    pub lengths: Vec<(&'static str, f64)>,
    pub tracks: bool,
    pub vias: bool,
    /// The layers for tracks when it is not for all.
    pub layers: Option<Vec<String>>,
    /// What else has to be true. A is the track or via, B the other thing.
    pub when: Option<String>,
    /// Its severity is `ignore`, so it lifts rules before it.
    pub ignored: bool,
}

/// `None` when the board has no custom rules.
pub fn custom_net_rules(
    rules: &ClearanceRules,
    layers: &[String],
    net: &str,
) -> Option<CustomNetRules> {
    if rules.custom.is_empty() {
        return None;
    }
    let width = rules.net_rule(Some(net)).track_width;
    let tracks = layers.iter().map(|layer| Item::track(net, layer, width));
    let items: Vec<Item> = tracks.chain([Item::via(net)]).collect();
    let is_open = |item: &Item| rules.demands(item).ban(&Nowhere).is_none();
    let mut found = CustomNetRules {
        unread: rules.unread(items.iter().copied()),
        ..CustomNetRules::default()
    };
    for item in &items {
        match item.layer {
            Some(layer) if is_open(item) => found.track_layers.push(layer.into()),
            None => found.vias = is_open(item),
            _ => {}
        }
    }
    // Each rule as it is for one item, with its place in the file.
    let mut limits: Vec<(usize, CustomLimit)> = Vec::new();
    for item in &items {
        for listed in rules.demands(item).listed() {
            let limit = CustomLimit::new(&listed, item);
            let same = |own: &&mut (usize, CustomLimit)| own.1.is_like(&limit);
            match limits.iter_mut().find(same) {
                Some((_, known)) => known.join(limit),
                None => limits.push((listed.place, limit)),
            }
        }
    }
    limits.sort_by_key(|own| own.0);
    found.limits = limits.into_iter().map(|own| own.1).collect();
    for limit in &mut found.limits {
        limit.layers.take_if(|own| own.len() == layers.len());
    }
    Some(found)
}

impl CustomLimit {
    fn new(listed: &Listed, item: &Item) -> Self {
        let (constraint, lengths) = match listed.limit {
            None => ("disallow", Vec::new()),
            Some((what, lengths)) => {
                let named = [
                    ("min", lengths.least),
                    ("opt", lengths.best),
                    ("max", lengths.most),
                ];
                let named = named.into_iter().filter_map(|(name, mm)| Some((name, mm?)));
                (what.name(), named.collect())
            }
        };
        let is_via = item.kind == ItemKind::Via;
        let on = match listed.layers {
            Layers::All => None,
            Layers::Outer => Some("on the outer layers".to_string()),
            Layers::Inner => Some("on the inner layers".to_string()),
            Layers::Named(name) => Some(format!("on {name}")),
        };
        let when = [listed.when.clone(), on.filter(|_| is_via)];
        let when: Vec<String> = when.into_iter().flatten().collect();
        Self {
            rule: listed.rule.to_string(),
            constraint: constraint.to_string(),
            lengths,
            tracks: !is_via,
            vias: is_via,
            layers: item.layer.map(|layer| vec![layer.to_string()]),
            when: (!when.is_empty()).then(|| when.join(" ")),
            ignored: listed.is_ignored,
        }
    }

    /// Whether the two differ only in the layer, or in being for vias.
    fn is_like(&self, other: &Self) -> bool {
        self.rule == other.rule
            && self.constraint == other.constraint
            && self.lengths == other.lengths
            && self.when == other.when
    }

    fn join(&mut self, other: Self) {
        self.tracks |= other.tracks;
        self.vias |= other.vias;
        match (&mut self.layers, other.layers) {
            (Some(own), Some(other)) => own.extend(other),
            (own @ None, other) => *own = other,
            (_, None) => {}
        }
    }

    fn things(&self) -> Vec<&'static str> {
        let named = [("track", self.tracks), ("via", self.vias)];
        named.iter().filter(|own| own.1).map(|own| own.0).collect()
    }

    fn json(&self) -> Value {
        let mut value = json!({
            "rule": self.rule,
            "constraint": self.constraint,
            "for": self.things(),
        });
        for (name, mm) in &self.lengths {
            value[*name] = json!(mm);
        }
        if let Some(layers) = &self.layers {
            value["layers"] = json!(layers);
        }
        if let Some(when) = &self.when {
            value["when"] = json!(when);
        }
        if self.ignored {
            value["ignored"] = json!(true);
        }
        value
    }

    fn line(&self) -> String {
        let mut line = self.constraint.clone();
        for (name, mm) in &self.lengths {
            let _ = write!(line, " {name} {} mm", format_mm(*mm));
        }
        let _ = write!(line, " for {}", self.things().join(" and "));
        if let Some(layers) = &self.layers {
            let _ = write!(line, " on {}", layers.join(", "));
        }
        if let Some(when) = &self.when {
            let _ = write!(line, " when {when}");
        }
        if self.ignored {
            line.push_str(" is ignored");
        }
        format!("{line}  ({})", self.rule)
    }
}

impl CustomNetRules {
    pub fn to_json(&self) -> Value {
        let unread = self.unread.iter().map(unread_json);
        json!({
            "trackLayers": self.track_layers,
            "vias": self.vias,
            "rules": self.limits.iter().map(CustomLimit::json).collect::<Vec<_>>(),
            "unread": unread.collect::<Vec<_>>(),
        })
    }

    pub fn render(&self) -> String {
        let mut out =
            String::from("\ncustom rules, which win over the above, the last one first:\n");
        let layers = match self.track_layers.is_empty() {
            true => "no layer".into(),
            false => self.track_layers.join(", "),
        };
        let vias = if self.vias { "allowed" } else { "forbidden" };
        let _ = writeln!(out, "  tracks on {layers}; vias {vias}");
        for limit in self.limits.iter().rev() {
            let _ = writeln!(out, "  {}", limit.line());
        }
        for own in &self.unread {
            let _ = writeln!(
                out,
                "  not read, so nothing here is sure to keep it: {} ({}): {}",
                own.rule, own.constraint, own.why
            );
        }
        out
    }
}

/// A rule that pcbcraft cannot read, for an answer.
pub(crate) fn unread_json(own: &Unread) -> Value {
    json!({
        "rule": own.rule,
        "constraint": own.constraint,
        "why": own.why,
    })
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::Quantity;

    use super::*;
    use crate::geometry::samples::{least, no_tracks, no_vias, with};

    #[test]
    fn a_net_is_told_its_layers_its_vias_and_what_else_can_hold() {
        let area = least(Quantity::Clearance, 2.0, "A.intersectsArea('RF')");
        let custom = vec![
            no_tracks("planes", "A.Layer == 'In?.Cu'"),
            no_vias("one side", "A.NetName == 'USB_*'"),
            least(
                Quantity::Clearance,
                0.4,
                "A.NetName == 'USB_*' && B.Type == 'Zone'",
            ),
            area,
        ];
        let rules = with(ClearanceRules::default(), custom);
        let layers: Vec<String> = ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"].map(Into::into).into();
        let of = |net| custom_net_rules(&rules, &layers, net).unwrap();
        let usb = of("USB_P").to_json();
        assert_eq!(usb["trackLayers"], json!(["F.Cu", "B.Cu"]));
        assert_eq!(usb["vias"], false);
        assert_eq!(
            usb["rules"][0],
            json!({
                "rule": "planes",
                "constraint": "disallow",
                "for": ["track"],
                "layers": ["In1.Cu", "In2.Cu"],
            })
        );
        assert_eq!(usb["rules"][1]["for"], json!(["via"]));
        assert_eq!(
            usb["rules"][2],
            json!({
                "rule": "clearance 0.4",
                "constraint": "clearance",
                "for": ["track", "via"],
                "min": 0.4,
                "when": "B.Type == 'Zone'",
            })
        );
        assert_eq!(usb["unread"][0]["rule"], "clearance 2");
        let text = of("USB_P").render();
        assert!(
            text.contains("  tracks on F.Cu, B.Cu; vias forbidden\n"),
            "{text}"
        );
        assert!(
            text.contains("disallow for track on In1.Cu, In2.Cu  (planes)"),
            "{text}"
        );
        assert_eq!(of("GND").to_json()["vias"], true);
        assert_eq!(
            custom_net_rules(&ClearanceRules::default(), &layers, "GND"),
            None
        );
    }
}
