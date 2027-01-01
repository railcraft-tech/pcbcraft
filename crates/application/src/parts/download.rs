//! Download one or more LCSC footprints, and a STEP model when EasyEDA has one, or
//! only the models.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use pcbcraft_domain::easyeda::{self, LibraryFootprint, ModelPlacement, ModelSpec};
use pcbcraft_domain::parts::lcsc_number;

use crate::ports::{CadDocument, EasyedaCad, FootprintStore, SolidSource};

#[derive(Debug, Clone)]
pub struct DownloadJob {
    pub ids: Vec<String>,
    pub pretty_dir: PathBuf,
    pub shapes_dir: PathBuf,
    pub anchor: PathBuf,
    pub table: Option<PathBuf>,
    /// Write the STEP files and leave the footprints of the library as they are.
    pub models_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadReport {
    /// Where the footprints went, or the models when nothing else was asked for.
    pub library: PathBuf,
    pub parts: Vec<PartOutcome>,
    /// The footprint library for KiCad, when a footprint was written.
    pub lib_uri: Option<String>,
    pub registered: Option<PathBuf>,
    pub register_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartOutcome {
    pub lcsc: String,
    pub kind: PartKind,
    pub footprint: Option<String>,
    pub step: Option<PathBuf>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    Model,
    Footprint,
    Failed,
}

pub fn kicad_alias(anchor: &Path, target: &Path) -> String {
    match target.strip_prefix(anchor) {
        Ok(relative) if relative.as_os_str().is_empty() => "${KIPRJMOD}".to_string(),
        Ok(relative) => {
            let relative = relative.to_string_lossy().replace('\\', "/");
            format!("${{KIPRJMOD}}/{relative}")
        }
        Err(_) => target.to_string_lossy().replace('\\', "/"),
    }
}

/// EasyEDA knows this for certain. A refusal is an error of the source.
const NO_DRAWING: &str = "EasyEDA has no drawing of this number. One of the same maker in the same package may fit: search for the number to learn both, then for the package with `-p manufacturer=…` and `-p package=…`";

/// EasyEDA turns a model as it fits its own drawing, and nobody knows how the other
/// one lies.
const ANOTHER_DRAWING: &str = "the 3D file is another drawing of this part than the one EasyEDA shows. It is in the middle of the footprint, but it can be turned the wrong way: look at pin 1 in the 3D viewer";

/// `solids` reads the STEP files, to place them.
pub fn download_models(
    job: &DownloadJob,
    source: &impl EasyedaCad,
    store: &impl FootprintStore,
    solids: &dyn SolidSource,
) -> DownloadReport {
    let parts = job.ids.iter();
    let parts = parts.map(|raw| one_part(raw, job, source, store, solids));
    let parts: Vec<PartOutcome> = parts.collect();
    let is_saved = parts.iter().any(|part| part.footprint.is_some());
    let lib_uri = is_saved.then(|| kicad_alias(&job.anchor, &job.pretty_dir));
    let mut registered = None;
    let mut register_error = None;
    if let (Some(lib_uri), Some(table)) = (&lib_uri, &job.table) {
        match store.register(table, lib_uri) {
            Ok(()) => registered = Some(table.clone()),
            Err(err) => register_error = Some(format!("could not update fp-lib-table: {err}")),
        }
    }
    let library = match job.models_only {
        true => &job.shapes_dir,
        false => &job.pretty_dir,
    };
    DownloadReport {
        library: library.clone(),
        parts,
        lib_uri,
        registered,
        register_error,
    }
}

fn one_part(
    raw: &str,
    job: &DownloadJob,
    source: &impl EasyedaCad,
    store: &impl FootprintStore,
    solids: &dyn SolidSource,
) -> PartOutcome {
    let Some(lcsc) = lcsc_number(raw) else {
        return failed(raw.trim(), "LCSC number must look like C12345");
    };
    let saved = match source.component(&lcsc) {
        Ok(CadDocument::Found(result)) => match easyeda::convert(&lcsc, &result) {
            Ok(footprint) if job.models_only => only_model(&footprint, job, source, store),
            Ok(footprint) => with_footprint(&footprint, job, source, store, solids),
            Err(err) => Err(err.into()),
        },
        Ok(CadDocument::Missing) => Err(anyhow!(NO_DRAWING)),
        Err(err) => Err(err),
    };
    saved.unwrap_or_else(|err| failed(&lcsc, &format!("{err:#}")))
}

fn only_model(
    footprint: &LibraryFootprint,
    job: &DownloadJob,
    source: &impl EasyedaCad,
    store: &impl FootprintStore,
) -> Result<PartOutcome> {
    let (_, step) = model_of(footprint, source)?;
    Ok(PartOutcome {
        lcsc: footprint.lcsc.clone(),
        kind: PartKind::Model,
        footprint: None,
        step: Some(save_model(footprint, &step, job, store)?),
        notes: Vec::new(),
    })
}

fn with_footprint(
    footprint: &LibraryFootprint,
    job: &DownloadJob,
    source: &impl EasyedaCad,
    store: &impl FootprintStore,
    solids: &dyn SolidSource,
) -> Result<PartOutcome> {
    let mut notes = Vec::new();
    let mut model = None;
    match model_of(footprint, source) {
        Ok((spec, step)) => {
            let path = save_model(footprint, &step, job, store)?;
            let obj = source.obj(&spec.uuid).ok().flatten();
            let (placement, note) = placed(footprint, spec, obj.as_deref(), &path, solids);
            notes.extend(note);
            model = Some((placement, path));
        }
        Err(err) => notes.push(format!("{err:#}")),
    }
    let shapes_uri = kicad_alias(&job.anchor, &job.shapes_dir);
    let file = format!("{shapes_uri}/{}.step", footprint.name);
    let placement = model.as_ref().map(|(own, _)| (own, file.as_str()));
    let saved = store.save(&job.pretty_dir, footprint, placement);
    saved.context("could not write the footprint")?;
    Ok(PartOutcome {
        lcsc: footprint.lcsc.clone(),
        kind: match model {
            Some(_) => PartKind::Model,
            None => PartKind::Footprint,
        },
        footprint: Some(format!("EasyEDA:{}", footprint.name)),
        step: model.map(|(_, path)| path),
        notes,
    })
}

/// Where the model goes, by the file at `path`, and what somebody should look at.
fn placed(
    footprint: &LibraryFootprint,
    spec: &ModelSpec,
    obj: Option<&str>,
    path: &Path,
    solids: &dyn SolidSource,
) -> (ModelPlacement, Option<String>) {
    let file = solids.file(path).map(|solid| {
        // The y of a file points up, and that of a board down.
        let points = solid.points.iter().map(|own| [own.x, -own.y, own.z]);
        points.collect::<Vec<_>>()
    });
    let step = file.as_ref().ok().map(Vec::as_slice);
    let placement = easyeda::place_model(footprint, spec, obj, step);
    let note = match file {
        _ if !placement.bounds_known => {
            Some("3D model placed without its size; check it in the 3D viewer".into())
        }
        _ if placement.is_another_drawing => Some(ANOTHER_DRAWING.into()),
        Ok(_) => None,
        Err(err) => Some(format!(
            "3D model placed by the drawing that EasyEDA shows, and not by its file: {err:#}"
        )),
    };
    (placement, note)
}

fn save_model(
    footprint: &LibraryFootprint,
    step: &[u8],
    job: &DownloadJob,
    store: &impl FootprintStore,
) -> Result<PathBuf> {
    let saved = store.save_model(&job.shapes_dir, &footprint.name, step);
    saved.context("could not write the model")
}

/// The model of a footprint and its STEP file, or why there is none.
fn model_of<'a>(
    footprint: &'a LibraryFootprint,
    source: &impl EasyedaCad,
) -> Result<(&'a ModelSpec, Vec<u8>)> {
    let spec = footprint.model.as_ref();
    let spec = spec.context("no 3D model in the EasyEDA footprint")?;
    let step = source
        .step(&spec.uuid)
        .context("3D model download failed")?;
    Ok((spec, step.context("EasyEDA did not return a STEP file")?))
}

fn failed(lcsc: &str, note: &str) -> PartOutcome {
    PartOutcome {
        lcsc: lcsc.to_string(),
        kind: PartKind::Failed,
        footprint: None,
        step: None,
        notes: vec![note.to_string()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::{CadDocument, PartModels};
    use pcbcraft_domain::geometry::BarePlate;
    use pcbcraft_domain::solid::{Solid, Vector};
    use serde_json::json;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::Arc;

    struct Source {
        documents: HashMap<String, CadDocument>,
        steps: HashMap<String, Vec<u8>>,
        fail_step: bool,
    }

    impl EasyedaCad for Source {
        fn component(&self, lcsc: &str) -> Result<CadDocument> {
            Ok(self
                .documents
                .get(lcsc)
                .cloned()
                .unwrap_or(CadDocument::Missing))
        }

        fn step(&self, uuid: &str) -> Result<Option<Vec<u8>>> {
            if self.fail_step {
                anyhow::bail!("offline");
            }
            Ok(self.steps.get(uuid).cloned())
        }

        fn obj(&self, _: &str) -> Result<Option<String>> {
            Ok(Some("v 0 0 0\nv 2 0 0\nv 2 2 1\nv 0 2 1\n".into()))
        }
    }

    struct Store {
        saved: RefCell<Vec<String>>,
        fail_register: bool,
    }

    impl FootprintStore for Store {
        fn save(
            &self,
            _: &Path,
            footprint: &LibraryFootprint,
            model: Option<(&ModelPlacement, &str)>,
        ) -> Result<()> {
            let file = model.map_or("", |(_, file)| file);
            let height = model.map_or(0.0, |(own, _)| own.offset[2]);
            let own = format!("{} {file} {height}", footprint.name);
            self.saved.borrow_mut().push(own);
            Ok(())
        }

        fn save_model(&self, shapes_dir: &Path, name: &str, _: &[u8]) -> Result<PathBuf> {
            Ok(shapes_dir.join(format!("{name}.step")))
        }

        fn register(&self, _: &Path, _: &str) -> Result<()> {
            if self.fail_register {
                anyhow::bail!("disk full");
            }
            Ok(())
        }
    }

    /// The box that every file holds, or no program that reads one.
    struct Solids(Option<[[f64; 3]; 2]>);

    impl SolidSource for Solids {
        fn models(&self, _: &Path, _: &dyn Fn(&str) -> bool) -> Result<Vec<PartModels>> {
            unreachable!("there is no board")
        }

        fn file(&self, _: &Path) -> Result<Arc<Solid>> {
            let corners = self.0.context("there is no KiCad")?;
            Ok(Arc::new(Solid {
                points: corners.map(|[x, y, z]| Vector::new(x, -y, z)).to_vec(),
                ..Solid::default()
            }))
        }

        fn board(&self, _: &BarePlate) -> Result<Arc<Solid>> {
            unreachable!("there is no board")
        }
    }

    /// As the mesh of [`Source`].
    const ALIKE: Solids = Solids(Some([[0.0; 3], [2.0, 2.0, 1.0]]));

    fn drawing(uuid: Option<&str>) -> CadDocument {
        let mut shapes = vec!["PAD~RECT~3990~3000~10~10~1~~1~0~~0~id~0~~Y~0".to_string()];
        if let Some(uuid) = uuid {
            shapes.push(format!(
                "SVGNODE~{{\"attrs\":{{\"uuid\":\"{uuid}\",\"c_origin\":\"4000,3000\",\"z\":\"0\",\"c_rotation\":\"0,0,0\"}}}}~"
            ));
        }
        CadDocument::Found(json!({
            "packageDetail": {
                "title": "R0805",
                "dataStr": {"head": {"x": 4000, "y": 3000}, "shape": shapes}
            }
        }))
    }

    fn job() -> DownloadJob {
        DownloadJob {
            ids: vec!["c2040".into(), "C0".into(), "nope".into()],
            pretty_dir: PathBuf::from("/proj/.pcbcraft/EasyEDA.pretty"),
            shapes_dir: PathBuf::from("/proj/.pcbcraft/EasyEDA.3dshapes"),
            anchor: PathBuf::from("/proj"),
            table: Some(PathBuf::from("/proj/fp-lib-table")),
            models_only: false,
        }
    }

    #[test]
    fn one_failure_does_not_stop_the_parts_that_can_be_saved() {
        let mut documents = HashMap::new();
        documents.insert("C2040".into(), drawing(Some("model-1")));
        documents.insert("C0".into(), drawing(None));
        let source = Source {
            documents,
            steps: HashMap::from([("model-1".into(), b"ISO-10303-21;".to_vec())]),
            fail_step: false,
        };
        let store = Store {
            saved: RefCell::new(Vec::new()),
            fail_register: false,
        };
        let report = download_models(&job(), &source, &store, &ALIKE);
        assert_eq!(report.parts[0].kind, PartKind::Model);
        assert_eq!(report.parts[0].lcsc, "C2040");
        assert_eq!(report.parts[0].footprint.as_deref(), Some("EasyEDA:R0805"));
        assert!(report.parts[0].notes.is_empty());
        assert_eq!(report.parts[1].kind, PartKind::Footprint);
        assert_eq!(
            report.parts[1].notes,
            vec!["no 3D model in the EasyEDA footprint".to_string()]
        );
        assert_eq!(report.parts[2].kind, PartKind::Failed);
        assert_eq!(report.parts[2].lcsc, "nope");
        let file = "${KIPRJMOD}/.pcbcraft/EasyEDA.3dshapes/R0805.step";
        assert_eq!(
            *store.saved.borrow(),
            [format!("R0805 {file} 0"), "R0805  0".into()]
        );
        let library = "${KIPRJMOD}/.pcbcraft/EasyEDA.pretty";
        assert_eq!(report.lib_uri.as_deref(), Some(library));
        assert!(report.registered.is_some());
    }

    #[test]
    fn a_model_is_placed_by_its_file() {
        let source = Source {
            documents: HashMap::from([("C2040".into(), drawing(Some("model-1")))]),
            steps: HashMap::from([("model-1".into(), b"ISO-10303-21;".to_vec())]),
            fail_step: false,
        };
        let sunk = Solids(Some([[0.0, 0.0, 0.25], [2.0, 2.0, 1.25]]));
        for (solids, height, word) in [
            (&sunk, "-0.25", "look at pin 1"),
            (&Solids(None), "0", "there is no KiCad"),
        ] {
            let store = Store {
                saved: RefCell::new(Vec::new()),
                fail_register: false,
            };
            let report = download_models(&job(), &source, &store, solids);
            let notes = &report.parts[0].notes;
            assert!(notes.len() == 1 && notes[0].contains(word), "{notes:?}");
            let saved = store.saved.borrow();
            assert!(saved[0].ends_with(&format!(".step {height}")), "{saved:?}");
        }
    }

    #[test]
    fn a_missing_model_comes_without_touching_the_footprints() {
        let source = Source {
            documents: HashMap::from([
                ("C2040".into(), drawing(Some("model-1"))),
                ("C0".into(), drawing(None)),
            ]),
            steps: HashMap::from([("model-1".into(), b"ISO-10303-21;".to_vec())]),
            fail_step: false,
        };
        let store = Store {
            saved: RefCell::new(Vec::new()),
            fail_register: true,
        };
        let job = DownloadJob {
            models_only: true,
            ..job()
        };
        let report = download_models(&job, &source, &store, &ALIKE);
        let model = PathBuf::from("/proj/.pcbcraft/EasyEDA.3dshapes/R0805.step");
        assert_eq!(report.parts[0].step, Some(model));
        assert_eq!(report.parts[1].kind, PartKind::Failed);
        assert_eq!(
            report.parts[1].notes,
            ["no 3D model in the EasyEDA footprint"]
        );
        assert!(store.saved.borrow().is_empty());
        assert_eq!((report.lib_uri, report.register_error), (None, None));
        assert_eq!(report.library, job.shapes_dir);
    }

    #[test]
    fn a_number_that_easyeda_does_not_have_is_told_from_a_refusal() {
        struct Refusal;
        impl EasyedaCad for Refusal {
            fn component(&self, lcsc: &str) -> Result<CadDocument> {
                match lcsc {
                    "C2040" => anyhow::bail!("HTTP 403"),
                    _ => Ok(CadDocument::Missing),
                }
            }
            fn step(&self, _: &str) -> Result<Option<Vec<u8>>> {
                unreachable!("there is no drawing")
            }
            fn obj(&self, _: &str) -> Result<Option<String>> {
                unreachable!("there is no drawing")
            }
        }
        let store = Store {
            saved: RefCell::new(Vec::new()),
            fail_register: false,
        };
        let report = download_models(&job(), &Refusal, &store, &ALIKE);
        assert_eq!(report.parts[0].notes, ["HTTP 403"]);
        assert_eq!(report.parts[1].notes, [NO_DRAWING]);
    }

    #[test]
    fn a_library_outside_the_project_uses_an_absolute_model_path() {
        assert_eq!(
            kicad_alias(Path::new("/proj"), Path::new("/other/EasyEDA.pretty")),
            "/other/EasyEDA.pretty"
        );
    }
}
