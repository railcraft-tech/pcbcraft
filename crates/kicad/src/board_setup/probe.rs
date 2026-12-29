//! Proof that `kicad-cli` loads the edited files, and the backup that undoes them.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use super::json_edit::{bump, set_number};
use super::profile::NPTH_PAD;
use crate::scratch::scratch;

const CANARY: &str = "pcbcraft-load-check";
const CONDITION_CANARY: &str = "pcbcraft-condition-check";
const PROBE_TRACK_MM: f64 = 20.0;

/// The three project files as `board setup` would write them.
pub(super) struct Edited<'a> {
    /// The project name, which the files in the scratch copy share.
    pub stem: &'a str,
    pub pro: &'a str,
    pub board: &'a str,
    pub dru: &'a str,
}

/// Runs DRC on a scratch copy of the edited files, before the real ones are
/// touched. Three things must show up in the report: the raised project track
/// width, an unconditional custom rule, and a custom rule gated on the same
/// NPTH condition the profile emits, hit by an added NPTH pad.
pub(super) fn probe(edited: &Edited<'_>, kicad_bin: &Path) -> Result<()> {
    probe_with(edited, kicad_bin, NPTH_PAD)
}

fn probe_with(edited: &Edited<'_>, kicad_bin: &Path, condition: &str) -> Result<()> {
    let dir = crate::scratch::ScratchDir::new("board-setup-probe");
    let stem = edited.stem;
    let pro = dir.join(format!("{stem}.kicad_pro"));
    let board = dir.join(format!("{stem}.kicad_pcb"));
    let dru = dir.join(format!("{stem}.kicad_dru"));

    let mut pro_text = edited.pro.to_string();
    let mut changes = Vec::new();
    set_number(
        &mut pro_text,
        &["board", "design_settings", "rules"],
        "min_track_width",
        PROBE_TRACK_MM,
        "probe",
        &mut changes,
    )?;
    bump(
        &mut pro_text,
        &["board", "design_settings", "rule_severities"],
        "drill_out_of_range",
        "error",
        &mut changes,
    )?;
    fs::write(&pro, pro_text)?;

    let mut dru_text = edited.dru.to_string();
    if !dru_text.ends_with('\n') {
        dru_text.push('\n');
    }
    // KiCad stops after 199 violations of one kind, so the two rules must not
    // be of one kind: the unconditional one uses that up on a real board.
    // KiCad 11 no longer takes the bare word `false`.
    dru_text.push_str(&format!(
        "(rule \"{CANARY}\"\n  (constraint hole_size (min 900mm))\n)\n\
         (rule \"{CONDITION_CANARY}\"\n  (constraint assertion \"1 == 0\")\n  (condition \"{condition}\")\n)\n"
    ));
    fs::write(&dru, dru_text)?;

    let mut board_text = edited.board.to_string();
    if !board_text.contains("(segment") && !board_text.contains("(arc") {
        insert_before_close(&mut board_text, PROBE_SEGMENT)?;
    }
    insert_before_close(&mut board_text, PROBE_NPTH)?;
    fs::write(&board, board_text)?;

    let report = dir.join("drc.json");
    let (status, _, stderr) = crate::command::output(
        kicad_bin,
        &[
            "pcb".into(),
            "drc".into(),
            "--format".into(),
            "json".into(),
            "--severity-error".into(),
            "--units".into(),
            "mm".into(),
            "--output".into(),
            report.display().to_string(),
            board.display().to_string(),
        ],
    )?;
    let code = status.code();
    if code == Some(3) || !report.is_file() {
        bail!("kicad-cli could not load the board (exit {code:?})\n{stderr}");
    }
    let text = fs::read_to_string(&report).unwrap_or_default();
    let track_seen = text.contains("20,0000") || text.contains("20.0000");
    if !text.contains(CANARY) || !track_seen {
        bail!("kicad-cli did not apply the project rules or the custom rules\n{stderr}");
    }
    if !text.contains(CONDITION_CANARY) {
        bail!("kicad-cli loaded the custom rules but the condition {condition:?} matched no NPTH pad, so the profile's NPTH rules would never fire\n{stderr}");
    }
    Ok(())
}

const PROBE_SEGMENT: &str =
    "\t(segment (start 0 0) (end 1 0) (width 0.5) (layer \"F.Cu\") (net 0))\n";
const PROBE_NPTH: &str = "\t(footprint \"pcbcraft:probe\" (layer \"F.Cu\") (at 0 0)\n\
     \t\t(pad \"\" np_thru_hole circle (at 0 0) (size 1 1) (drill 1) (layers \"*.Cu\" \"*.Mask\")))\n";

fn insert_before_close(board: &mut String, item: &str) -> Result<()> {
    let end = board
        .rfind(')')
        .context("board has no closing parenthesis")?;
    board.insert_str(end, item);
    Ok(())
}

pub(super) struct Backup {
    pub(super) dir: PathBuf,
    dru_existed: bool,
}

impl Backup {
    pub(super) fn capture(pro: &Path, board: &Path, dru: Option<&Path>) -> Result<Self> {
        let dir = scratch("board-setup-backup");
        fs::copy(pro, dir.join(pro.file_name().context("pro name")?))?;
        fs::copy(board, dir.join(board.file_name().context("board name")?))?;
        let dru_existed = if let Some(dru) = dru {
            fs::copy(dru, dir.join(dru.file_name().context("dru name")?))?;
            true
        } else {
            false
        };
        Ok(Self { dir, dru_existed })
    }

    pub(super) fn restore(&self, pro: &Path, board: &Path, dru: &Path) -> Result<()> {
        fs::copy(self.dir.join(pro.file_name().context("pro")?), pro)?;
        fs::copy(self.dir.join(board.file_name().context("board")?), board)?;
        if self.dru_existed {
            fs::copy(self.dir.join(dru.file_name().context("dru")?), dru)?;
        } else if dru.exists() {
            fs::remove_file(dru)?;
        }
        self.remove();
        Ok(())
    }

    pub(super) fn remove(&self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{sample_pro, two_layer};
    use super::super::profile::edit_rules;
    use super::*;

    const BOARD: &str = r#"(kicad_pcb (version 20240108) (generator "pcbnew")
  (general (thickness 1.6))
  (paper "A4")
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (38 "B.Mask" user)
    (39 "F.Mask" user)
    (44 "Edge.Cuts" user))
  (setup (pad_to_mask_clearance 0))
  (net 0 "")
)
"#;

    /// `None` when no runnable kicad-cli is installed; the test then has nothing to check.
    fn installed_kicad() -> Option<PathBuf> {
        let bin = PathBuf::from(std::env::var("KICAD_CLI").unwrap_or_else(|_| "kicad-cli".into()));
        let runs = std::process::Command::new(&bin)
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success());
        if !runs {
            eprintln!("kicad-cli not installed, skipping");
        }
        runs.then_some(bin)
    }

    fn project(label: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let dir = scratch(&format!("probe-test-{label}"));
        let pro = dir.join("radio.kicad_pro");
        let board = dir.join("radio.kicad_pcb");
        let dru = dir.join("radio.kicad_dru");
        fs::write(&pro, sample_pro()).unwrap();
        fs::write(&board, BOARD).unwrap();
        fs::write(&dru, edit_rules("", &two_layer()).0).unwrap();
        (dir, pro, board, dru)
    }

    fn read_all(pro: &Path, board: &Path, dru: &Path) -> [String; 3] {
        [pro, board, dru].map(|path| fs::read_to_string(path).unwrap())
    }

    fn edited(texts: &[String; 3]) -> Edited<'_> {
        Edited {
            stem: "radio",
            pro: &texts[0],
            board: &texts[1],
            dru: &texts[2],
        }
    }

    #[test]
    #[ignore = "runs the installed kicad-cli, about 15 s of CPU each"]
    fn installed_kicad_loads_the_profile_rules_and_fires_the_npth_condition() {
        let Some(kicad) = installed_kicad() else {
            return;
        };
        let (dir, pro, board, dru) = project("ok");
        let texts = read_all(&pro, &board, &dru);
        let result = probe(&edited(&texts), &kicad);
        let _ = fs::remove_dir_all(&dir);
        result.unwrap();
    }

    /// KiCad reports at most 199 violations of one kind.
    #[test]
    #[ignore = "runs the installed kicad-cli, about 15 s of CPU each"]
    fn a_board_with_many_items_does_not_hide_the_condition() {
        let Some(kicad) = installed_kicad() else {
            return;
        };
        let (dir, pro, board, dru) = project("many");
        let mut texts = read_all(&pro, &board, &dru);
        for row in 0..300 {
            let track = format!(
                "\t(segment (start 0 {row}) (end 5 {row}) (width 0.5) (layer \"F.Cu\") (net 0))\n"
            );
            insert_before_close(&mut texts[1], &track).unwrap();
        }
        let result = probe(&edited(&texts), &kicad);
        let _ = fs::remove_dir_all(&dir);
        result.unwrap();
    }

    #[test]
    #[ignore = "runs the installed kicad-cli, about 15 s of CPU each"]
    fn installed_kicad_rejects_the_bare_npth_pad_type() {
        let Some(kicad) = installed_kicad() else {
            return;
        };
        let (dir, pro, board, dru) = project("bare");
        let texts = read_all(&pro, &board, &dru);
        let result = probe_with(
            &edited(&texts),
            &kicad,
            "A.Type == 'Pad' && A.Pad_Type == 'NPTH'",
        );
        let _ = fs::remove_dir_all(&dir);
        let err = result.unwrap_err();
        assert!(err.to_string().contains("matched no NPTH pad"), "{err:#}");
    }
}
