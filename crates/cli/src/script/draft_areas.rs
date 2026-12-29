//! What scripts say about areas of a draft: keepouts, new zones, and how far
//! and around which pours the router goes.

use pcbcraft_application::geometry::{pad_link, point_from_json, Cuts, ZoneOptions};
use pcbcraft_application::live::STAYS;
use pcbcraft_domain::geometry::Point;
use serde::Deserialize;
use serde_json::Value;

use super::board::Names;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct KeepoutArgs {
    points: Vec<Value>,
    #[serde(default, alias = "layer")]
    pub layers: Vec<String>,
    #[serde(default)]
    temporary: bool,
}

impl KeepoutArgs {
    pub fn corners(&self) -> anyhow::Result<Vec<Point>> {
        anyhow::ensure!(self.temporary, STAYS);
        corners(&self.points)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ZoneArgs {
    net: String,
    #[serde(default, alias = "layer")]
    layers: Vec<String>,
    points: Vec<Value>,
    priority: Option<u32>,
    name: Option<String>,
    clearance: Option<f64>,
    min_width: Option<f64>,
    pads: Option<String>,
}

impl ZoneArgs {
    pub fn options(self) -> anyhow::Result<ZoneOptions> {
        Ok(ZoneOptions {
            points: corners(&self.points)?,
            pads: self.pads.as_deref().map(pad_link).transpose()?,
            net: self.net,
            layers: self.layers,
            priority: self.priority,
            name: self.name,
            clearance: self.clearance,
            min_width: self.min_width,
        })
    }
}

fn corners(points: &[Value]) -> anyhow::Result<Vec<Point>> {
    let points = points.iter().map(point_from_json);
    Ok(points.collect::<Result<_, _>>()?)
}

/// `true` for the pours of all other nets, or the nets whose pours stay whole.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum AvoidPours {
    All(bool),
    Of(Names),
}

/// Without a word the router cuts a pour only when the way around it is long.
pub(super) fn cuts(avoid: Option<AvoidPours>) -> Cuts {
    match avoid {
        None => Cuts::Rarely,
        Some(AvoidPours::All(false)) => Cuts::Freely,
        Some(AvoidPours::All(true)) => Cuts::Never(Vec::new()),
        Some(AvoidPours::Of(nets)) => Cuts::Never(nets.all()),
    }
}
