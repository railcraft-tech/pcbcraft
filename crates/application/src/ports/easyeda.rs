//! EasyEDA drawings and the local KiCad footprint library.

use std::path::{Path, PathBuf};

use anyhow::Result;
use pcbcraft_domain::easyeda::{LibraryFootprint, ModelPlacement};
use serde_json::Value;

#[derive(Clone)]
pub enum CadDocument {
    Found(Value),
    Missing,
}

pub trait EasyedaCad {
    fn component(&self, lcsc: &str) -> Result<CadDocument>;
    fn step(&self, uuid: &str) -> Result<Option<Vec<u8>>>;
    fn obj(&self, uuid: &str) -> Result<Option<String>>;
}

pub trait FootprintStore {
    /// The footprint, and with it where its model goes and how its file is called.
    fn save(
        &self,
        pretty_dir: &Path,
        footprint: &LibraryFootprint,
        model: Option<(&ModelPlacement, &str)>,
    ) -> Result<()>;

    /// The STEP file, with the name that the footprint `name` looks for.
    fn save_model(&self, shapes_dir: &Path, name: &str, step: &[u8]) -> Result<PathBuf>;

    fn register(&self, table: &Path, uri: &str) -> Result<()>;
}
