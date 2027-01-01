use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use pcbcraft_domain::project::Project;

use crate::panel::ensure_schematic;

pub fn resolve(
    input: Option<&Path>,
    schematic: Option<&Path>,
    board: Option<&Path>,
) -> Result<Project> {
    let base = std::env::current_dir().context("current directory")?;
    resolve_in(&base, input, schematic, board)
}

/// Resolve a project using `base` when no input file is given.
/// Relative paths are joined onto `base`. This does not change the process directory.
pub fn resolve_in(
    base: &Path,
    input: Option<&Path>,
    schematic: Option<&Path>,
    board: Option<&Path>,
) -> Result<Project> {
    let input = input.map(|path| join_base(base, path));
    let schematic = schematic.map(|path| join_base(base, path));
    let board = board.map(|path| join_base(base, path));
    resolve_anchored(
        base,
        input.as_deref(),
        schematic.as_deref(),
        board.as_deref(),
    )
}

fn join_base(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn resolve_anchored(
    base: &Path,
    input: Option<&Path>,
    schematic: Option<&Path>,
    board: Option<&Path>,
) -> Result<Project> {
    let named = match input {
        Some(input) => Some(project_of(input)?),
        None if schematic.is_none() && board.is_none() => Some(project_of(&only_project(base)?)?),
        None => None,
    };
    let (pro, named_schematic, named_board) = named.map_or((None, None, None), |own| {
        (own.pro, own.schematic, own.board)
    });
    let beside = |file: Option<&Path>, extension: &str| {
        let own = file.map(|file| file.with_extension(extension));
        own.filter(|own| own.is_file())
    };
    let own_board = board.map(Path::to_path_buf).or(named_board);
    let own_schematic = schematic.map(Path::to_path_buf).or(named_schematic);
    let schematic_beside = beside(own_board.as_deref(), "kicad_sch");
    let board_beside = beside(own_schematic.as_deref(), "kicad_pcb");
    let directory = parent_of(
        schematic
            .or(board)
            .or(input)
            .or(pro.as_deref())
            .unwrap_or(base),
    );
    Ok(Project {
        directory,
        pro,
        schematic: own_schematic.or(schematic_beside),
        board: own_board.or(board_beside),
    })
}

/// The files that belong to one of them by their names. Only a board says nothing
/// about its schematic.
fn project_of(input: &Path) -> Result<Project> {
    let file = |extension: &str| Some(input.with_extension(extension));
    let (pro, schematic, board) = match input.extension().and_then(|own| own.to_str()) {
        Some("kicad_pro") => (file("kicad_pro"), file("kicad_sch"), file("kicad_pcb")),
        Some("kicad_sch") => (None, file("kicad_sch"), file("kicad_pcb")),
        Some("kicad_pcb") => (None, None, file("kicad_pcb")),
        _ => bail!("expected a .kicad_pro, .kicad_sch, or .kicad_pcb file"),
    };
    Ok(Project {
        directory: parent_of(input),
        pro,
        schematic,
        board,
    })
}

/// The schematic of a project, for what cannot do without one.
pub fn schematic_of(project: &Project) -> Result<&Path> {
    if let Some(schematic) = &project.schematic {
        return Ok(schematic);
    }
    let board = project
        .board
        .as_deref()
        .context("the project has no schematic")?;
    ensure_schematic(&board.with_extension("kicad_sch"))?;
    bail!(
        "no schematic with the name of {} is beside it. Name the project or the schematic too",
        board.display()
    )
}

fn parent_of(path: &Path) -> PathBuf {
    path.parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

fn only_project(dir: &Path) -> Result<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("{}", dir.display()))? {
        let entry = entry?;
        if entry
            .path()
            .extension()
            .is_some_and(|own| own == "kicad_pro")
        {
            found.push(entry.path());
        }
    }
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => bail!("no .kicad_pro in {}", dir.display()),
        _ => bail!("more than one .kicad_pro in {}", dir.display()),
    }
}

pub fn require_file(path: &Path, label: &str) -> Result<()> {
    if path.is_file() {
        Ok(())
    } else {
        bail!("missing {label}: {}", path.display())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::ScratchDir;

    #[test]
    fn a_project_file_selects_its_siblings() {
        let dir = std::env::temp_dir().join(format!("pcbcraft-proj-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pro = dir.join("radio.kicad_pro");
        std::fs::write(&pro, "{}").unwrap();
        let project = resolve(Some(&pro), None, None).unwrap();
        assert_eq!(project.schematic.unwrap(), dir.join("radio.kicad_sch"));
        assert_eq!(project.board.unwrap(), dir.join("radio.kicad_pcb"));
        assert!(resolve(Some(&dir.join("notes.txt")), None, None).is_err());
        assert!(require_file(&dir.join("missing"), "board").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_board_has_the_schematic_of_the_named_project_or_the_one_beside_it() {
        let dir = ScratchDir::new("boards");
        let file = |name: &str| {
            let path = dir.join(name);
            std::fs::write(&path, "{}").unwrap();
            path
        };
        let (pro, other) = (file("radio.kicad_pro"), file("other.kicad_pcb"));
        let schematic = |input: Option<&Path>, board: Option<&Path>| {
            let project = resolve(input, None, board).unwrap();
            assert_eq!(project.board.as_deref(), board.or(input));
            project.schematic
        };
        let named = schematic(Some(&pro), Some(&other));
        assert_eq!(named, Some(dir.join("radio.kicad_sch")));
        for (input, board) in [(None, Some(&*other)), (Some(&*other), None)] {
            assert_eq!(schematic(input, board), None);
            let project = resolve(input, None, board).unwrap();
            let why = schematic_of(&project).unwrap_err().to_string();
            assert!(why.contains("other.kicad_pcb is beside it"), "{why}");
        }
        let beside = file("other.kicad_sch");
        assert_eq!(schematic(None, Some(&other)), Some(beside.clone()));
        assert_eq!(schematic(Some(&other), None), Some(beside.clone()));
        // And a board that lies beside a schematic that was named.
        let project = resolve(None, Some(&beside), None).unwrap();
        assert_eq!(project.board, Some(other));
    }

    #[test]
    fn an_empty_directory_has_no_project() {
        let dir = std::env::temp_dir().join(format!("pcbcraft-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(&dir).unwrap();
        let missing = resolve(None, None, None);
        std::env::set_current_dir(previous).unwrap();
        assert!(missing.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
