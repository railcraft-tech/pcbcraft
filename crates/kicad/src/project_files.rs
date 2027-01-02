//! Which files a design consists of, and what their title blocks say.

use std::path::{Path, PathBuf};

use pcbcraft_domain::project::Project;
use pcbcraft_domain::schematic::TitleBlock;

use crate::form::Form;
use crate::net::{collect_sheets, parse_sexp};
use crate::title_block::title_block;

/// The files of a project that are there: the project, its own rules, every sheet
/// of the schematic, and the board. Libraries are not among them.
pub fn files_of(project: &Project) -> Vec<PathBuf> {
    let sheets = project.schematic.iter().flat_map(|main| {
        // A sheet that cannot be read is no reason to leave out the main one.
        collect_sheets(main).unwrap_or_else(|_| vec![main.clone()])
    });
    let any = project.pro.as_ref().or(project.board.as_ref());
    let own = any
        .into_iter()
        .flat_map(|any| ["kicad_pro", "kicad_dru"].map(|extension| any.with_extension(extension)));
    let files = own.chain(sheets).chain(project.board.clone());
    files.filter(|path| path.is_file()).collect()
}

/// The title block of a sheet or a board. A text variable in it stays as it is.
pub fn title_of(path: &Path, text: &str) -> Option<TitleBlock> {
    let extension = path.extension()?.to_str()?;
    if !["kicad_sch", "kicad_pcb"].contains(&extension) {
        return None;
    }
    // It stands near the start, so the rest of a large board is not looked at.
    let root = text.find('(')?;
    let mut next = Form::at(text, root + 1);
    let block = loop {
        let own = next?;
        if own.head(text) == "title_block" {
            break own;
        }
        next = Form::at(text, own.end);
    };
    Some(title_block(&parse_sexp(block.text(text)).ok()?))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::project::resolve_in;
    use crate::scratch::ScratchDir;

    #[test]
    fn a_design_has_all_its_sheets_and_its_own_rules() {
        let dir = ScratchDir::new("project-files");
        let sheet = |below: &str| format!("(kicad_sch (version 20250114) {below})");
        let below =
            r#"(sheet (property "Sheetname" "Power") (property "Sheetfile" "power.kicad_sch"))"#;
        for (name, text) in [
            ("own.kicad_pro", "{}"),
            ("own.kicad_dru", "(version 1)"),
            ("own.kicad_sch", &sheet(below)),
            ("power.kicad_sch", &sheet("")),
            ("other.kicad_sch", &sheet("")),
        ] {
            fs::write(dir.join(name), text).unwrap();
        }
        let project = resolve_in(&dir, None, None, None).unwrap();
        let files = files_of(&project);
        let names = files.iter().filter_map(|own| own.file_name()?.to_str());
        let names: Vec<&str> = names.collect();
        let wanted = [
            "own.kicad_pro",
            "own.kicad_dru",
            "own.kicad_sch",
            "power.kicad_sch",
        ];
        assert_eq!(names, wanted);
    }

    #[test]
    fn a_title_block_says_the_revision() {
        let text = r#"(kicad_pcb (version 1) (title_block (title "Own (x) \"y\"") (date "2026-12-30") (rev "C")) (net 0 ""))"#;
        let title = title_of(Path::new("own.kicad_pcb"), text).unwrap();
        assert_eq!(title.title, "Own (x) \"y\"");
        let stamp = &title.stamp;
        assert_eq!((&*stamp.revision, &*stamp.date), ("C", "2026-12-30"));
        assert_eq!(
            title_of(Path::new("own.kicad_pcb"), "(kicad_pcb (net 0 \"\"))"),
            None
        );
        assert_eq!(title_of(Path::new("own.kicad_pro"), text), None);
    }
}
