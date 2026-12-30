//! The `FieldSolver` port with the programs of Elmer: ElmerSolver, and
//! ElmerGrid for a mesh that somebody describes by hand.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use pcbcraft_application::ports::{FieldSolver, ProgramMissing, RawCase, RawFiles, RawProgram};
use pcbcraft_domain::field::elmer::{input, values, CASE, RESULT};
use pcbcraft_domain::field::Diffusion;

use crate::left;
use crate::program::{folder, tail, Cancel, Program, Start};

pub struct Elmer {
    solver: Program,
    grid: Program,
    /// Where the files of a run go. They are removed after it.
    scratch: PathBuf,
}

/// Elmer ends with 0 when it stops for want of a procedure or a file. This is
/// what it prints when it came to the end.
const DONE: &str = "ALL DONE";
/// Two runs of a script can go on at once, and a mesh of bricks gains little
/// from more.
const VARIABLES: [(&str, &str); 2] = [("OMP_NUM_THREADS", "2"), ("OPENBLAS_NUM_THREADS", "1")];

impl Elmer {
    /// The ElmerSolver that `ELMERSOLVER` names, or the one that is installed.
    pub fn from_env(scratch: PathBuf, cancel: Cancel) -> Self {
        let solver = Program::from_env("Elmer", "ElmerSolver", "ELMERSOLVER", cancel);
        Self {
            grid: solver.beside("ElmerGrid", "ElmerGrid"),
            solver,
            scratch,
        }
    }

    pub fn ensure_installed(&self) -> Result<(), ProgramMissing> {
        self.solver.ensure_installed()
    }

    /// `None` when it does not say it.
    pub fn version(&self) -> Option<String> {
        self.solver.version(&self.scratch)
    }

    fn start(
        &self,
        program: &Program,
        args: &[&str],
        dir: &Path,
        limit: Duration,
    ) -> Result<(bool, String)> {
        let log = folder(&self.scratch)?.join("log");
        let (status, text) = program.run(&Start {
            args: args.iter().map(Into::into).collect(),
            variables: &VARIABLES,
            dir,
            log: &log,
            results: &[],
            limit,
            instead: "ask for a coarser mesh or a smaller piece",
        })?;
        Ok((status.success(), text))
    }
}

impl FieldSolver for Elmer {
    fn solve(&self, question: &Diffusion, limit: Duration) -> Result<Vec<f64>> {
        let dir = folder(&self.scratch)?;
        let input = input(question);
        for (name, text) in &input.files {
            fs::write(dir.join(name), text).with_context(|| format!("write {name}"))?;
        }
        let (is_success, log) = self.start(&self.solver, &[CASE], &dir, limit)?;
        if !is_success || !log.contains(DONE) {
            bail!("Elmer cannot calculate the field: {}", complaint(&log));
        }
        let text = fs::read_to_string(dir.join(RESULT));
        let text = text.with_context(|| format!("Elmer gave no result: {}", complaint(&log)))?;
        let values = values(&text, input.nodes)?;
        // A mesh takes some ten megabytes, and a script can ask many times.
        let _ = fs::remove_dir_all(&dir);
        Ok(values)
    }
}

impl RawProgram for Elmer {
    fn run_case(&self, case: &RawCase, dir: &Path, limit: Duration) -> Result<RawFiles> {
        left::write(case, dir)?;
        let before = left::before();
        let mut log = String::new();
        for (name, _) in &case.files {
            if name.ends_with(".grd") {
                let (is_success, text) = self.start(&self.grid, &["1", "2", name], dir, limit)?;
                log.push_str(&text);
                if !is_success {
                    return Ok(RawFiles {
                        log,
                        ..RawFiles::default()
                    });
                }
            }
        }
        let mut args = vec![case.main.as_str()];
        args.extend(case.options.iter().map(String::as_str));
        let (is_success, text) = self.start(&self.solver, &args, dir, limit)?;
        log.push_str(&text);
        Ok(RawFiles {
            is_success: is_success && text.contains(DONE),
            files: left::files(case, dir, before, is_scalar),
            log,
        })
    }
}

/// A file of SaveScalars, which has another one with its names, or that one. A
/// field takes many megabytes, and nobody reads it here.
fn is_scalar(path: &Path) -> bool {
    let mut names = path.as_os_str().to_os_string();
    names.push(".names");
    path.extension().is_some_and(|own| own == "names") || Path::new(&names).is_file()
}

/// The lines in which Elmer says what is wrong, or else the last ones.
fn complaint(log: &str) -> String {
    let is_complaint = |line: &&str| line.contains("ERROR") || line.contains("FATAL");
    let own: Vec<&str> = log
        .lines()
        .filter(is_complaint)
        .map(str::trim)
        .take(4)
        .collect();
    match own.is_empty() {
        true => tail(log, 3),
        false => own.join("; "),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::program::tests::{plays, Dir};
    use pcbcraft_domain::field::{Body, Bricks};

    const LIMIT: Duration = Duration::from_secs(10);

    fn elmer(dir: &Dir, script: &str) -> Elmer {
        let solver = plays(dir, "Elmer", script);
        Elmer {
            grid: solver.beside("ElmerGrid", "program"),
            solver,
            scratch: dir.path().into(),
        }
    }

    fn question() -> Diffusion {
        let mut bricks = Bricks::new(vec![0.0, 1.0], vec![0.0, 1.0], vec![0.0, 1.0]);
        bricks.body = vec![1];
        Diffusion {
            bricks,
            bodies: vec![Body {
                conductivity: 1.0,
                source: 0.0,
            }],
            faces: Vec::new(),
            edges: Vec::new(),
        }
    }

    #[test]
    fn the_values_come_from_the_file_beside_the_mesh() {
        let dir = Dir::new("elmer");
        let script = r#"test -f mesh.nodes || exit 1
echo '<DataArray Name="temperature" format="ascii"> 1 2 3 4 5 6 7 8 </DataArray>' > case_t0001.vtu
echo "ELMER SOLVER FINISHED; ALL DONE""#;
        let own = elmer(&dir, script).solve(&question(), LIMIT).unwrap();
        assert_eq!(own, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    }

    #[test]
    fn an_end_that_is_not_the_end_is_a_failure() {
        let dir = Dir::new("elmer-fatal");
        let script = r#"echo "Load: FATAL: Can't load HeatSolve"; echo more"#;
        let err = elmer(&dir, script).solve(&question(), LIMIT).unwrap_err();
        let err = err.to_string();
        assert!(err.ends_with("Load: FATAL: Can't load HeatSolve"), "{err}");
    }

    #[test]
    fn a_raw_run_makes_the_mesh_first_and_lists_what_is_new() {
        let dir = Dir::new("elmer-raw");
        let script = r#"echo "$@"; mkdir -p plate; echo 1.5 > plate/x.dat; echo a > plate/x.dat.names; echo b > plate/x.vtu; echo "ALL DONE""#;
        let case = RawCase {
            main: "case.sif".into(),
            files: vec![
                ("plate.grd".into(), "grid".into()),
                ("case.sif".into(), "Header".into()),
            ],
            options: Vec::new(),
        };
        let place = dir.path().join("work");
        let own = elmer(&dir, script).run_case(&case, &place, LIMIT).unwrap();
        assert!(own.is_success);
        let lines: Vec<&str> = own.log.lines().collect();
        assert_eq!(lines, ["1 2 plate.grd", "ALL DONE", "case.sif", "ALL DONE"]);
        let files = own.files.iter();
        let files: Vec<_> = files.map(|own| (&*own.name, own.text.as_deref())).collect();
        // Of the field itself only the size is told.
        assert_eq!(
            files,
            [
                ("plate/x.dat", Some("1.5\n")),
                ("plate/x.dat.names", Some("a\n")),
                ("plate/x.vtu", None)
            ]
        );
    }
}
