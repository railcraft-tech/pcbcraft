//! Solids, read by KiCad. `kicad-cli pcb export glb` knows every kind of file that
//! a 3D model can be, and turns it into triangles. It is asked with a small board
//! of its own, on which every file stands once at the zero of a part. So parts
//! with the same name cannot be mixed up, and what is read once is kept.

mod cache;
mod export;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_application::ports::{BoardSource, ModelProblem, PartModel, PartModels, SolidSource};
use pcbcraft_domain::footprint::Model;
use pcbcraft_domain::geometry::BarePlate;
use pcbcraft_domain::solid::{Pose, Solid, Vector};

use crate::fabrication::{board_of, read_board, KiCad};
use crate::form::Form;
use cache::Cache;
use export::{Asked, Scene};

/// How a model says that its file is in the board itself.
const EMBEDDED: &str = "kicad-embed://";

type Found = Result<Arc<Solid>, ModelProblem>;

impl SolidSource for KiCad {
    fn models(&self, project: &Path, wanted: &dyn Fn(&str) -> bool) -> Result<Vec<PartModels>> {
        let board = board_of(project)?;
        let parts = self.footprints(project)?;
        let mut asked: Vec<Asked> = Vec::new();
        let mut known: BTreeMap<String, usize> = BTreeMap::new();
        let mut found: Vec<(usize, Vec<(&Model, usize)>)> = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            if !wanted(&part.reference) {
                continue;
            }
            let shown = part.models.iter().filter(|model| !model.is_hidden);
            let models = shown.map(|model| {
                let own = Asked::of(model);
                let known = known.entry(format!("{own:?}")).or_insert_with(|| {
                    asked.push(own);
                    asked.len() - 1
                });
                (model, *known)
            });
            found.push((index, models.collect()));
        }
        let mut scene = Scene::beside(&board);
        let is_embedded = |own: &Asked| own.file.starts_with(EMBEDDED);
        if asked.iter().any(is_embedded) {
            scene.embedded = embedded(&read_board(&board)?);
        }
        let solids = self.solids(&scene, &asked)?;
        let found = found.into_iter().map(|(footprint, models)| {
            let models = models.into_iter().map(|(model, index)| PartModel {
                file: model.file.clone(),
                solid: solids[index].clone().map(|solid| moved(&solid, model)),
            });
            PartModels {
                footprint,
                models: models.collect(),
            }
        });
        Ok(found.collect())
    }

    fn file(&self, path: &Path) -> Result<Arc<Solid>> {
        ensure!(path.is_file(), "there is no file {}", path.display());
        let path = path.canonicalize()?;
        let asked = Asked::new(path.display().to_string(), [1.0; 3], [0.0; 3]);
        let found = self.solids(&Scene::beside(&path), &[asked])?.remove(0);
        found.map_err(|_| {
            let name = path.display();
            anyhow::anyhow!(
                "KiCad finds no solids in {name}; it reads STEP, IGES, BREP, and VRML files"
            )
        })
    }

    fn board(&self, plate: &BarePlate) -> Result<Arc<Solid>> {
        ensure!(
            !plate.edges.boards.is_empty(),
            "the board has no closed outline"
        );
        let text = export::plate(plate)?;
        let cache = Cache::of_user();
        // Before, only the first of several boards was kept under the text alone.
        let key = Cache::key(&format!("all boards {text}"));
        if let Some(solid) = cache.get(&key) {
            return Ok(solid);
        }
        let run = self.export(&text, None, &["--board-only"])?;
        let mut body = Solid::default();
        for own in &run.components {
            body.add(&own.solid);
        }
        if body.is_empty() {
            bail!("KiCad cannot cut the board out of its outline; run DRC to see what is wrong with the outline");
        }
        // KiCad leaves out the copper of the outer layers.
        let extent = body.extent().context("the board has no body")?;
        let height = extent.size().z;
        ensure!(height > 0.0, "the board has no body");
        let stretch = plate.thickness_mm / height;
        for point in &mut body.points {
            point.z = (point.z - extent.max.z) * stretch;
        }
        let body = Arc::new(body);
        cache.put(&key, &body);
        Ok(body)
    }
}

/// The offset of a model has y up, the frame of a part has it down.
fn moved(solid: &Arc<Solid>, model: &Model) -> Arc<Solid> {
    let [x, y, z] = model.offset;
    if [x, y, z] == [0.0; 3] {
        return Arc::clone(solid);
    }
    Arc::new(solid.placed(&Pose::moved(Vector::new(x, -y, z))))
}

/// The files in the text of a board, by their names, as they are written there.
fn embedded(text: &str) -> BTreeMap<String, String> {
    let files = Form::first(text).and_then(|root| root.child(text, "embedded_files"));
    let files = files.map_or_else(Vec::new, |files| files.children(text));
    let named = files.into_iter().filter_map(|file| {
        let name = file.child(text, "name")?.string(text, 0)?;
        Some((name, file.text(text).to_string()))
    });
    named.collect()
}

#[cfg(test)]
mod tests;
