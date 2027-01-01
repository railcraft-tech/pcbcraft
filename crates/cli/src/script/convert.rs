//! The only conversions between Rust values and script values.
//!
//! A script receives `()`, booleans, numbers, strings, arrays, maps, `Blob`,
//! and the allowlisted types. Nothing else leaves Rust.

use rhai::{Dynamic, Map};
use serde_json::Value;

use crate::commands::output::{
    write_file, wrote, Artifact, MediaType, Product, Target, Written, EMITTED_IMAGE_SIDE,
};

use super::board::Shape;
use super::circuit::Circuit;
use super::draft::Draft;
use super::schematic_draft::SchematicDraft;
use super::values::Image;
use super::Session;

/// A command's product as a script value. A file sent to a path the script
/// asked for is written there too.
pub fn into_script(session: &Session, product: Product) -> Result<Dynamic, String> {
    match product {
        Product::Nothing => Ok(Dynamic::UNIT),
        Product::Text(text) => Ok(text.into()),
        Product::Data { value, .. } => {
            rhai::serde::to_dynamic(*value).map_err(|err| err.to_string())
        }
        Product::InlineJson { value, name } => into_script(
            session,
            Product::inline_json_file(&value, name).map_err(|err| err.to_string())?,
        ),
        Product::File { artifact, target } => {
            session.charge(artifact.bytes.len())?;
            if let Target::Given(_) = target {
                if let Written::Path(path) =
                    write_file(&artifact, &target).map_err(|err| format!("{err:#}"))?
                {
                    session.note(&wrote(&path));
                }
            }
            if artifact.media == MediaType::Png {
                Ok(Dynamic::from(Image::new(*artifact)))
            } else {
                Ok(Dynamic::from(*artifact))
            }
        }
        Product::Many(items) => items
            .into_iter()
            .map(|item| into_script(session, item))
            .collect::<Result<rhai::Array, _>>()
            .map(Dynamic::from),
    }
}

/// Tool arguments as JSON. An `Artifact` anywhere inside becomes the path of
/// a file holding it, so every argument that takes a path also takes data.
pub fn from_script(session: &Session, value: Dynamic) -> Result<Value, String> {
    let materialized = materialize(session, value)?;
    to_json(&materialized)
}

/// A script value as JSON. A `Shape` anywhere inside becomes its map, a draft
/// the list of its changes, and a circuit the list of its parts.
pub fn to_json(value: &Dynamic) -> Result<Value, String> {
    if holds_models(value) {
        rhai::serde::from_dynamic(&with_maps(value.flatten_clone())?)
    } else {
        rhai::serde::from_dynamic(value)
    }
    .map_err(|err| err.to_string())
}

fn holds_models(value: &Dynamic) -> bool {
    if let Some(map) = value.read_lock::<Map>() {
        return map.values().any(holds_models);
    }
    if let Some(array) = value.read_lock::<rhai::Array>() {
        return array.iter().any(holds_models);
    }
    value.is::<Shape>()
        || value.is::<Draft>()
        || value.is::<SchematicDraft>()
        || value.is::<Circuit>()
}

fn with_maps(value: Dynamic) -> Result<Dynamic, String> {
    if value.is::<Shape>() {
        return value.cast::<Shape>().to_map();
    }
    if value.is::<Draft>() {
        return value.cast::<Draft>().to_items();
    }
    if value.is::<SchematicDraft>() {
        return value.cast::<SchematicDraft>().to_items();
    }
    if value.is::<Circuit>() {
        return value.cast::<Circuit>().to_parts();
    }
    each_item(value, &with_maps)
}

/// `value` with `change` applied to each item of a map or an array.
fn each_item(
    value: Dynamic,
    change: &dyn Fn(Dynamic) -> Result<Dynamic, String>,
) -> Result<Dynamic, String> {
    if value.is_map() {
        let map = value
            .cast::<Map>()
            .into_iter()
            .map(|(key, item)| Ok((key, change(item)?)))
            .collect::<Result<Map, String>>()?;
        return Ok(map.into());
    }
    if value.is_array() {
        let array = value
            .cast::<rhai::Array>()
            .into_iter()
            .map(change)
            .collect::<Result<rhai::Array, String>>()?;
        return Ok(array.into());
    }
    Ok(value)
}

fn materialize(session: &Session, value: Dynamic) -> Result<Dynamic, String> {
    if value.is::<Image>() {
        let path = session.materialize(&value.cast::<Image>().painted()?)?;
        return Ok(path.display().to_string().into());
    }
    if value.is::<Artifact>() {
        let path = session.materialize(&value.cast::<Artifact>())?;
        return Ok(path.display().to_string().into());
    }
    each_item(value, &|item| materialize(session, item))
}

/// An array with an `Artifact` or `Image` in it, which `emit` takes item by item.
pub fn holds_files(value: &Dynamic) -> bool {
    value.read_lock::<rhai::Array>().is_some_and(|array| {
        array
            .iter()
            .any(|item| item.is::<Artifact>() || item.is::<Image>())
    })
}

/// What `emit` turns a script value into.
pub fn emitted(value: Dynamic) -> Result<Product, String> {
    if value.is_unit() {
        return Ok(Product::Nothing);
    }
    if value.is::<Image>() {
        let mut image = value.cast::<Image>();
        image.scale(EMITTED_IMAGE_SIDE)?;
        return Ok(Product::File {
            artifact: Box::new(image.painted()?),
            target: Target::Inline,
        });
    }
    if value.is::<Artifact>() {
        return Ok(Product::File {
            artifact: Box::new(value.cast::<Artifact>()),
            target: Target::Inline,
        });
    }
    if value.is_string() {
        let mut text = value.into_string().map_err(|kind| kind.to_string())?;
        if !text.ends_with('\n') {
            text.push('\n');
        }
        return Ok(Product::Text(text));
    }
    Product::json(to_json(&value)?).map_err(|err| err.to_string())
}
