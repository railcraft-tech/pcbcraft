//! `arrange` of a draft: better places for many parts at once.

use std::collections::BTreeMap;

use anyhow::Context;
use pcbcraft_application::geometry::{ArrangeOptions, Movable, NearWish, RouteEnd, Sides};
use pcbcraft_domain::geometry::{parse_window, Locks, Window};
use rhai::{Dynamic, Map};
use serde::Deserialize;
use serde_json::Value;

use super::api::Registrar;
use super::board::window_text;
use super::draft::Draft;
use super::place::Rotations;
use super::routing::route_end;
use super::Fallible;

/// Seconds that it may take when the script does not say.
const TIME: f64 = 60.0;
const STEP: f64 = 0.05;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArrangeArgs {
    /// `"R1"`, or `#{ ref: "R1", ... }`.
    parts: Vec<Value>,
    #[serde(default)]
    wishes: Vec<WishArgs>,
    #[serde(default)]
    weights: BTreeMap<String, f64>,
    step: Option<f64>,
    #[serde(default)]
    force: bool,
    time: Option<f64>,
    // For the parts that do not say it themselves.
    side: Option<Sides>,
    rotation: Option<Rotations>,
    window: Option<Value>,
    within: Option<f64>,
    #[serde(default)]
    locked: bool,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct PartArgs {
    r#ref: String,
    side: Option<Sides>,
    rotation: Option<Rotations>,
    window: Option<Value>,
    within: Option<f64>,
    locked: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WishArgs {
    r#ref: String,
    near: Value,
    within: f64,
}

impl PartArgs {
    fn of(value: Value) -> anyhow::Result<Self> {
        match value {
            Value::String(name) => Ok(Self {
                r#ref: name,
                ..Self::default()
            }),
            other => serde_json::from_value(other).context("parts"),
        }
    }
}

fn window(value: Option<&Value>) -> anyhow::Result<Option<Window>> {
    let text = value.map(window_text).transpose()?;
    Ok(text.map(|text| parse_window(&text)).transpose()?)
}

impl ArrangeArgs {
    fn options(self) -> anyhow::Result<ArrangeOptions> {
        anyhow::ensure!(!self.parts.is_empty(), "give at least one part to move");
        let rotations = |own: Option<&Rotations>| own.map(Rotations::all);
        let usual = Movable {
            reference: String::new(),
            sides: self.side.unwrap_or_default(),
            rotations: rotations(self.rotation.as_ref()).unwrap_or_default(),
            window: window(self.window.as_ref())?,
            within: self.within,
            locks: Locks::new(self.locked),
        };
        let parts = self.parts.into_iter().map(|own| {
            let own = PartArgs::of(own)?;
            Ok(Movable {
                sides: own.side.unwrap_or(usual.sides),
                rotations: rotations(own.rotation.as_ref())
                    .unwrap_or_else(|| usual.rotations.clone()),
                window: window(own.window.as_ref())
                    .with_context(|| own.r#ref.clone())?
                    .or(usual.window),
                within: own.within.or(usual.within),
                locks: own.locked.map_or(usual.locks, Locks::new),
                reference: own.r#ref,
            })
        });
        let wishes = self.wishes.into_iter().map(|own| {
            let (reference, pad) = match route_end(&Value::from(own.r#ref.as_str())) {
                Ok(RouteEnd::Pad(part, pad)) => (part, Some(pad)),
                _ => (own.r#ref, None),
            };
            Ok(NearWish {
                reference,
                pad,
                near: route_end(&own.near)?,
                within: own.within,
            })
        });
        Ok(ArrangeOptions {
            parts: parts.collect::<anyhow::Result<_>>()?,
            wishes: wishes.collect::<anyhow::Result<_>>()?,
            weights: self.weights.into_iter().collect(),
            step: self.step.unwrap_or(STEP),
            force: self.force,
        })
    }
}

pub fn register(registrar: &mut Registrar) {
    registrar.method("Draft", "arrange", arrange);
}

fn arrange(draft: &mut Draft, args: Map) -> Fallible<Dynamic> {
    draft.change("arrange", |draft| {
        let args: ArrangeArgs = draft.base().args(args, &["parts", "wishes"])?;
        let left = draft.base().time_for(args.time.unwrap_or(TIME));
        let options = args.options()?;
        Ok(draft.model_mut().arrange(&options, &left)?)
    })
}
