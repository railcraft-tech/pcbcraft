//! What scripts say about areas of a draft: keepouts and new zones.

use pcbcraft_application::geometry::{pad_link, point_from_json, ZoneOptions};
use pcbcraft_application::live::STAYS;
use pcbcraft_domain::geometry::Point;
use serde::Deserialize;
use serde_json::Value;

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
