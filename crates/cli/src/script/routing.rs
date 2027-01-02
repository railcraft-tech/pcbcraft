//! What scripts say to the router.

use std::collections::BTreeMap;

use anyhow::Context;
use pcbcraft_application::geometry::{
    point_from_json, Avoid, Costs, Cuts, Pitch, RouteEnd, RouteOptions,
};
use serde::Deserialize;
use serde_json::Value;

use super::board::Names;

/// Seconds that connecting one net or several may take when the script does
/// not say.
const ROUTE_TIME: f64 = 60.0;
const AUTOROUTE_TIME: f64 = 300.0;

/// For one net or for many.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RouteArgs {
    net: Option<String>,
    nets: Option<Vec<String>>,
    from: Option<Value>,
    to: Option<Value>,
    width: Option<f64>,
    neck: Option<f64>,
    diameter: Option<f64>,
    drill: Option<f64>,
    #[serde(default)]
    layers: Vec<String>,
    vias: Option<bool>,
    #[serde(default)]
    via_in_pad: bool,
    push: Option<bool>,
    #[serde(default)]
    keep: Vec<String>,
    #[serde(default)]
    spacing: BTreeMap<String, f64>,
    avoid_pours: Option<AvoidPours>,
    #[serde(default)]
    cost: CostArgs,
    #[serde(default)]
    bundles: Vec<Vec<String>>,
    pitch: Option<PitchArg>,
    return_vias: Option<f64>,
    time: Option<f64>,
}

/// What to route, how, and how many seconds it may take.
pub(super) struct Order<T> {
    pub what: T,
    pub options: RouteOptions,
    pub time: f64,
}

impl RouteArgs {
    pub fn of(net: &str) -> Self {
        Self {
            net: Some(net.into()),
            ..Self::default()
        }
    }

    pub fn for_one(mut self) -> anyhow::Result<Order<String>> {
        anyhow::ensure!(
            self.nets.is_none(),
            "nets is for autoroute, route takes one net"
        );
        Ok(Order {
            what: self.net.take().context("net is missing")?,
            time: self.time.unwrap_or(ROUTE_TIME),
            options: self.options(false)?,
        })
    }

    /// Without `nets` for all that are open.
    pub fn for_many(mut self) -> anyhow::Result<Order<Vec<String>>> {
        let sizes = [self.width, self.neck, self.diameter, self.drill];
        let of_one = self.net.is_some() || self.from.is_some() || self.to.is_some();
        anyhow::ensure!(
            !of_one && sizes.iter().all(Option::is_none),
            "net, from, to, width, neck, diameter, and drill are for route; \
             autoroute takes nets, and the sizes of their net classes"
        );
        Ok(Order {
            what: self.nets.take().unwrap_or_default(),
            time: self.time.unwrap_or(AUTOROUTE_TIME),
            options: self.options(true)?,
        })
    }

    /// For the ways from a part to its nets, which are known.
    pub fn for_ways(self) -> anyhow::Result<RouteOptions> {
        let is_known =
            self.net.is_some() || self.nets.is_some() || self.from.is_some() || self.to.is_some();
        anyhow::ensure!(
            !is_known && self.push.is_none() && self.time.is_none(),
            "reach takes the keys of route without net, nets, from, to, push, and time"
        );
        self.options(false)
    }

    fn options(self, push: bool) -> anyhow::Result<RouteOptions> {
        let end = |end: Option<Value>| end.as_ref().map(route_end).transpose();
        Ok(RouteOptions {
            from: end(self.from)?,
            to: end(self.to)?,
            layers: self.layers,
            width: self.width,
            neck: self.neck,
            diameter: self.diameter,
            drill: self.drill,
            no_vias: self.vias == Some(false),
            via_in_pad: self.via_in_pad,
            push: self.push.unwrap_or(push),
            keep: self.keep,
            spacing: self.spacing.into_iter().collect(),
            cuts: cuts(self.avoid_pours),
            costs: self.cost.costs()?,
            bundles: self.bundles,
            pitch: pitch(self.pitch),
            return_vias: self.return_vias,
        })
    }
}

/// `"R1.1"` or `[x, y]`.
pub(super) fn route_end(end: &Value) -> anyhow::Result<RouteEnd> {
    let Some(text) = end.as_str() else {
        return Ok(RouteEnd::At(point_from_json(end)?));
    };
    let (part, pad) = pad_named(text)?;
    Ok(RouteEnd::Pad(part, pad))
}

/// The part and the number of a pad such as `"R1.1"`.
pub(super) fn pad_named(text: &str) -> anyhow::Result<(String, String)> {
    let (part, pad) = text
        .rsplit_once('.')
        .with_context(|| format!("'{text}' is not a pad; write it like \"R1.1\""))?;
    Ok((part.into(), pad.into()))
}

/// `true` for the pours of all other nets, or the nets whose pours stay whole.
#[derive(Deserialize)]
#[serde(untagged)]
enum AvoidPours {
    All(bool),
    Of(Names),
}

/// Without a word the router cuts a pour only when the way around it is long.
fn cuts(avoid: Option<AvoidPours>) -> Cuts {
    match avoid {
        None => Cuts::Rarely,
        Some(AvoidPours::All(false)) => Cuts::Freely,
        Some(AvoidPours::All(true)) => Cuts::Never(Vec::new()),
        Some(AvoidPours::Of(nets)) => Cuts::Never(nets.all()),
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct CostArgs {
    bend: Option<f64>,
    via: Option<f64>,
    #[serde(default)]
    layers: BTreeMap<String, f64>,
    #[serde(default)]
    avoid: Vec<AvoidArgs>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AvoidArgs {
    at: Value,
    radius: f64,
    factor: f64,
}

impl CostArgs {
    fn costs(self) -> anyhow::Result<Costs> {
        let avoid = self.avoid.into_iter().map(|own| {
            Ok(Avoid {
                at: point_from_json(&own.at)?,
                radius: own.radius,
                factor: own.factor,
            })
        });
        Ok(Costs {
            bend: self.bend,
            via: self.via,
            layers: self.layers,
            avoid: avoid.collect::<anyhow::Result<_>>()?,
        })
    }
}

/// One distance for all layers, or some for certain ones.
#[derive(Deserialize)]
#[serde(untagged)]
enum PitchArg {
    All(f64),
    On(BTreeMap<String, f64>),
}

fn pitch(own: Option<PitchArg>) -> Pitch {
    match own {
        None => Pitch::default(),
        Some(PitchArg::All(mm)) => Pitch {
            usual: Some(mm),
            ..Pitch::default()
        },
        Some(PitchArg::On(layers)) => Pitch {
            usual: None,
            layers,
        },
    }
}
