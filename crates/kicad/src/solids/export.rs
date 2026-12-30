//! The small boards that KiCad is asked with, and what it answers.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_application::ports::ModelProblem;
use pcbcraft_domain::footprint::Model;
use pcbcraft_domain::geometry::{stadium_axis, BarePlate, Outline, Piece, Point, Rim};
use pcbcraft_domain::solid::{read_glb, Component};

use super::cache::Cache;
use super::{Found, EMBEDDED};
use crate::draft::mm;
use crate::fabrication::KiCad;
use crate::layout::quoted;
use crate::libraries::model_file;
use crate::scratch::ScratchDir;

/// Everything is read this many times as large. KiCad cuts round faces into
/// triangles that are up to 0.07 mm off, whatever the size, so they are only
/// 0.014 mm off then.
const LARGER: f64 = 5.0;
/// Files that are packed, for which KiCad forgets the scale.
const PACKED: [&str; 2] = ["stpz", "gz"];
/// The library of KiCad 10 has no `.wrl` files any more. Its 3D view takes the
/// file with one of these endings then, but the export does not.
const INSTEAD_OF_WRL: [&str; 4] = ["step", "stp", "stpz", "step.gz"];
/// KiCad works on one file at a time, so several of it share the work. Starting
/// one takes as long as reading a few small files.
const PROGRAMS: usize = 4;
const FILES_OF_ONE: usize = 4;

const HEAD: &str = r#"(kicad_pcb (version 20241229) (generator "pcbcraft") (paper "A4")
(layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))"#;

/// A file that KiCad has to read, and how it is turned.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Asked {
    pub file: String,
    scale: [f64; 3],
    turn: [f64; 3],
    /// How much larger KiCad makes it.
    larger: f64,
}

impl Asked {
    pub fn new(file: String, scale: [f64; 3], turn: [f64; 3]) -> Self {
        let larger = match PACKED.iter().any(|end| ends_with(&file, end)) {
            true => 1.0,
            false => LARGER,
        };
        Self {
            file,
            scale,
            turn,
            larger,
        }
    }

    pub fn of(model: &Model) -> Self {
        Self::new(model.file.clone(), model.scale, model.turn)
    }

    /// What is tried when KiCad gives nothing for it.
    fn instead(&self, problem: ModelProblem) -> Vec<Self> {
        match (problem, self.file.rsplit_once('.')) {
            (ModelProblem::NotFound, Some((name, end))) if end.eq_ignore_ascii_case("wrl") => {
                let other = |end| Self::new(format!("{name}.{end}"), self.scale, self.turn);
                INSTEAD_OF_WRL.map(other).to_vec()
            }
            // A few files can be read, but not be made larger.
            (ModelProblem::Unreadable, _) if self.larger != 1.0 => vec![Self {
                larger: 1.0,
                ..self.clone()
            }],
            _ => Vec::new(),
        }
    }
}

fn ends_with(file: &str, ending: &str) -> bool {
    let own = file.rsplit_once('.');
    own.is_some_and(|(_, own)| own.eq_ignore_ascii_case(ending))
}

/// Where the names of files lead to.
pub(super) struct Scene {
    folder: PathBuf,
    /// It can have variables of its own.
    project: PathBuf,
    /// The files in the board, by their names.
    pub embedded: BTreeMap<String, String>,
}

impl Scene {
    /// For names in a file, which are relative to its folder.
    pub fn beside(file: &Path) -> Self {
        Self {
            folder: file.parent().map(Path::to_path_buf).unwrap_or_default(),
            project: file.with_extension("kicad_pro"),
            embedded: BTreeMap::new(),
        }
    }

    /// The name of a file as it is found from another folder.
    fn led(&self, file: &str) -> String {
        let folder = self.folder.display().to_string();
        let own = file
            .replace("${KIPRJMOD}", &folder)
            .replace("$(KIPRJMOD)", &folder);
        let beside = self.folder.join(&own);
        match beside.is_file() {
            true => beside.display().to_string(),
            false => own,
        }
    }

    /// What says that a file is still the one that was read, if anything does.
    fn key(&self, asked: &Asked) -> Option<String> {
        let state = match asked.file.strip_prefix(EMBEDDED) {
            Some(name) => self.embedded.get(name)?.clone(),
            None => Cache::state(&model_file(&self.folder, &self.led(&asked.file))?)?,
        };
        let how = (asked.larger, asked.scale, asked.turn);
        Some(Cache::key(&format!("{how:?} {state}")))
    }

    /// A board with each of the files once, called by its number.
    fn text(&self, asked: &[&Asked]) -> String {
        let mut text = format!("{HEAD} (general (thickness 1.6)) {SMALL_BOARD}\n");
        let mut embedded = BTreeMap::new();
        for (index, own) in asked.iter().enumerate() {
            let name = name_of(index);
            let three = |own: [f64; 3]| own.map(|own| own.to_string()).join(" ");
            let mut files = String::new();
            if let Some(file) = own.file.strip_prefix(EMBEDDED) {
                if let Some(content) = self.embedded.get(file) {
                    files = format!(
                        "(embedded_files (file (name {}) (type model)))",
                        quoted(file)
                    );
                    embedded.insert(file, content.as_str());
                }
            }
            let _ = writeln!(
                text,
                r#"(footprint "pcbcraft:model" (layer "F.Cu") (at 0 0) (attr smd) (property "Reference" "{name}" (at 0 0 0) (layer "F.Cu")) {files}
(model {} (offset (xyz 0 0 0)) (scale (xyz {})) (rotate (xyz {}))))"#,
                quoted(&self.led(&own.file)),
                three(own.scale.map(|scale| scale * own.larger)),
                three(own.turn),
            );
        }
        if !embedded.is_empty() {
            let files: Vec<&str> = embedded.into_values().collect();
            let _ = writeln!(text, "(embedded_files {})", files.join("\n"));
        }
        text + ")\n"
    }
}

/// Something that KiCad can always export, far from being in the way of anything:
/// the models of a scene can all be missing.
const SMALL_BOARD: &str = r#"(gr_rect (start 0 0) (end 1 1) (stroke (width 0.1) (type solid)) (fill no) (layer "Edge.Cuts"))"#;

/// No name of another is a part of it.
fn name_of(index: usize) -> String {
    format!("m{index}m")
}

/// A board with an outline and holes, and nothing else.
pub(super) fn plate(plate: &BarePlate) -> Result<String> {
    let mut text = format!("{HEAD} (general (thickness {}))\n", mm(plate.thickness_mm));
    let xy = |at: Point| format!("{} {}", mm(at.x), mm(at.y));
    for edge in plate.edges.boards.iter().chain(&plate.edges.cutouts) {
        for Piece { from, to, mid } in Rim::of(edge).pieces() {
            let (kind, mid) = match mid {
                Some(mid) => ("gr_arc", format!("(mid {})", xy(*mid))),
                None => ("gr_line", String::new()),
            };
            let _ = writeln!(
                text,
                r#"({kind} (start {}) {mid} (end {}) (stroke (width 0.1) (type solid)) (layer "Edge.Cuts"))"#,
                xy(*from),
                xy(*to)
            );
        }
    }
    text.push_str(r#"(footprint "pcbcraft:holes" (layer "F.Cu") (at 0 0) (attr smd)"#);
    for hole in &plate.holes {
        let (at, turn, kind, size) = match hole {
            Outline::Circle { center, radius } => {
                let size = mm(radius * 2.0);
                (*center, 0.0, "circle", format!("{size} {size}"))
            }
            Outline::Path(path) => {
                let axis = stadium_axis(path).context("a hole of the board is not round")?;
                let (from, to, width) = (axis.0, axis.1, axis.2 * 2.0);
                let middle = Point::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
                let way = Point::new(to.x - from.x, to.y - from.y);
                let length = way.x.hypot(way.y) + width;
                let turn = (-way.y).atan2(way.x).to_degrees();
                (
                    middle,
                    turn,
                    "oval",
                    format!("{} {}", mm(length), mm(width)),
                )
            }
        };
        let oval = if kind == "oval" { "oval " } else { "" };
        let _ = writeln!(
            text,
            r#"(pad "" np_thru_hole {kind} (at {} {}) (size {size}) (drill {oval}{size}) (layers "*.Cu" "*.Mask"))"#,
            xy(at),
            mm(turn)
        );
    }
    Ok(text + "))\n")
}

/// What one run of KiCad gives.
pub(super) struct Exported {
    pub components: Vec<Component>,
    /// What it said meanwhile, in the language of the user.
    said: String,
}

impl Exported {
    /// KiCad names the part, and in the next line the file, when there is none.
    fn problem(&self, name: &str, file: &str) -> ModelProblem {
        let lines: Vec<&str> = self.said.lines().collect();
        let mut pairs = lines.windows(2);
        let is_missing = pairs.any(|own| own[0].contains(name) && own[1].contains(file));
        match is_missing {
            true => ModelProblem::NotFound,
            false => ModelProblem::Unreadable,
        }
    }
}

impl KiCad {
    /// The solids of these files, in the frame of a part whose zero is theirs.
    pub(super) fn solids(&self, scene: &Scene, asked: &[Asked]) -> Result<Vec<Found>> {
        let mut found = self.read_all(scene, asked)?;
        let others = found.iter().zip(asked).enumerate();
        let others = others.flat_map(|(index, (found, asked))| {
            let others = found.as_ref().err().map(|own| asked.instead(*own));
            let others = others.unwrap_or_default().into_iter();
            others.map(move |other| (index, other))
        });
        let (places, others): (Vec<usize>, Vec<Asked>) = others.unzip();
        for (place, own) in places.into_iter().zip(self.read_all(scene, &others)?) {
            if own.is_ok() && found[place].is_err() {
                found[place] = own;
            }
        }
        Ok(found)
    }

    fn read_all(&self, scene: &Scene, asked: &[Asked]) -> Result<Vec<Found>> {
        let cache = Cache::of_user();
        let keys: Vec<Option<String>> = asked.iter().map(|own| scene.key(own)).collect();
        let mut found: Vec<Option<Found>> = keys
            .iter()
            .map(|key| Some(Ok(cache.get(key.as_ref()?)?)))
            .collect();
        let missing: Vec<usize> = (0..asked.len())
            .filter(|own| found[*own].is_none())
            .collect();
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let programs = missing.len().div_ceil(FILES_OF_ONE);
        let programs = programs.clamp(1, PROGRAMS.min(cores.div_ceil(2)));
        let shares = (0..programs).map(|own| {
            let mine = missing.iter().skip(own).step_by(programs);
            mine.copied().collect::<Vec<usize>>()
        });
        let read = std::thread::scope(|scope| {
            let runs = shares.filter(|share| !share.is_empty()).map(|share| {
                scope.spawn(move || {
                    let own: Vec<&Asked> = share.iter().map(|index| &asked[*index]).collect();
                    let read = self.read_some(scene, &own)?;
                    Ok(share.into_iter().zip(read).collect::<Vec<_>>())
                })
            });
            let runs: Vec<_> = runs.collect();
            let runs = runs.into_iter().map(|run| {
                run.join()
                    .unwrap_or_else(|_| bail!("reading the 3D models failed"))
            });
            runs.collect::<Result<Vec<_>>>()
        })?;
        for (index, own) in read.into_iter().flatten() {
            if let (Some(key), Ok(solid)) = (&keys[index], &own) {
                cache.put(key, solid);
            }
            found[index] = Some(own);
        }
        Ok(found.into_iter().flatten().collect())
    }

    fn read_some(&self, scene: &Scene, asked: &[&Asked]) -> Result<Vec<Found>> {
        let run = self.export(&scene.text(asked), Some(&scene.project), &[]);
        let mut run = match (run, asked) {
            (Ok(run), _) => run,
            // One that KiCad falls over takes the others with it.
            (Err(_), [_, _, ..]) => {
                let alone = asked.iter().map(|own| self.read_some(scene, &[own]));
                return Ok(alone.collect::<Result<Vec<_>>>()?.concat());
            }
            // Unless it cannot do anything at all.
            (Err(_), _) => {
                self.export(&scene.text(&[]), None, &[])?;
                return Ok(vec![Err(ModelProblem::Unreadable); asked.len()]);
            }
        };
        let found = asked.iter().enumerate().map(|(index, own)| {
            let name = name_of(index);
            let solid = run.components.iter_mut().find(|own| own.name == name);
            let solid = solid.map(|own| std::mem::take(&mut own.solid));
            match solid.filter(|solid| !solid.is_empty()) {
                Some(mut solid) => {
                    for point in &mut solid.points {
                        *point = *point * (1.0 / own.larger);
                    }
                    Ok(Arc::new(solid))
                }
                None => Err(run.problem(&name, &scene.led(&own.file))),
            }
        });
        Ok(found.collect())
    }

    /// What `kicad-cli` makes of the text of a board. Every run has a folder of
    /// its own, because KiCad writes its result under one fixed name first.
    pub(super) fn export(
        &self,
        text: &str,
        project: Option<&Path>,
        options: &[&str],
    ) -> Result<Exported> {
        let folder = ScratchDir::new("solids");
        let board = folder.join("solids.kicad_pcb");
        let result = folder.join("solids.glb");
        fs::write(&board, text).with_context(|| format!("cannot write {}", board.display()))?;
        if let Some(project) = project.filter(|own| own.is_file()) {
            fs::copy(project, board.with_extension("kicad_pro"))?;
        }
        let mut args: Vec<String> = ["pcb", "export", "glb"].map(String::from).to_vec();
        args.extend(options.iter().map(|own| own.to_string()));
        args.extend(["--user-origin", "0x0mm", "--output"].map(String::from));
        args.extend([&result, &board].map(|path| path.display().to_string()));
        // The status is that of a failure as soon as one file cannot be read.
        let (_, stdout, stderr) = crate::command::output(&self.cli.bin, &args)?;
        let said = format!("{stdout}\n{stderr}");
        ensure!(
            result.is_file(),
            "kicad-cli cannot export solids:\n{}",
            said.trim()
        );
        Ok(Exported {
            components: read_glb(&fs::read(&result)?)?,
            said,
        })
    }
}
