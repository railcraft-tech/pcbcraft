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
/// touched. The raised project track width and an unconditional custom rule
/// must show up in the report. When the rules have the NPTH condition, a rule
/// with it must too, hit by an added NPTH pad.
pub(super) fn probe(edited: &Edited<'_>, kicad_bin: &Path) -> Result<()> {
    let condition = edited.dru.contains(NPTH_PAD).then_some(NPTH_PAD);
    probe_with(edited, kicad_bin, condition)
}

fn probe_with(edited: &Edited<'_>, kicad_bin: &Path, condition: Option<&str>) -> Result<()> {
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

    fs::write(&dru, with_canaries(edited.dru, condition))?;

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
    if let Some(condition) = condition.filter(|_| !text.contains(CONDITION_CANARY)) {
        bail!("kicad-cli loaded the custom rules but the condition {condition:?} matched no NPTH pad, so the profile's NPTH rules would never fire\n{stderr}");
    }
    Ok(())
}

/// The rules with the ones that must fire on the scratch copy.
fn with_canaries(rules: &str, condition: Option<&str>) -> String {
    let mut out = match rules {
        "" => "(version 1)".to_string(),
        rules => rules.to_string(),
    };
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!(
        "(rule \"{CANARY}\"\n  (constraint hole_size (min 900mm))\n)\n"
    ));
    // KiCad stops after 199 violations of one kind, so the two rules must not
    // be of one kind: the unconditional one uses that up on a real board.
    // KiCad 11 no longer takes the bare word `false`.
    if let Some(condition) = condition {
        out.push_str(&format!(
            "(rule \"{CONDITION_CANARY}\"\n  (constraint assertion \"1 == 0\")\n  (condition \"{condition}\")\n)\n"
        ));
    }
    out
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
    use super::super::fixtures::{sample_pro, tracks_only, two_layer};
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
            Some("A.Type == 'Pad' && A.Pad_Type == 'NPTH'"),
        );
        let _ = fs::remove_dir_all(&dir);
        let err = result.unwrap_err();
        assert!(err.to_string().contains("matched no NPTH pad"), "{err:#}");
    }

    #[test]
    #[ignore = "runs the installed kicad-cli, about 15 s of CPU each"]
    fn installed_kicad_loads_a_project_that_gets_no_rules_file() {
        let Some(kicad) = installed_kicad() else {
            return;
        };
        let (dir, pro, board, dru) = project("no-rules");
        let mut texts = read_all(&pro, &board, &dru);
        texts[2] = edit_rules("", &tracks_only()).0;
        let result = probe(&edited(&texts), &kicad);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(texts[2], "");
        result.unwrap();
    }

    /// One text lies above a filled area, one above a pad, and two on each other.
    const PRINTED_BOARD: &str = r#"(kicad_pcb (version 20240108) (generator "pcbnew")
  (general (thickness 1.6))
  (paper "A4")
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (36 "B.SilkS" user)
    (37 "F.SilkS" user)
    (38 "B.Mask" user)
    (39 "F.Mask" user)
    (44 "Edge.Cuts" user))
  (setup (pad_to_mask_clearance 0))
  (net 0 "")
  (net 1 "GND")
  (gr_rect (start 0 0) (end 60 30) (stroke (width 0.05) (type default)) (fill none) (layer "Edge.Cuts"))
  (gr_text "POUR" (at 10 10) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
  (gr_text "PAD" (at 30 10) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
  (gr_text "UPPER" (at 45 10) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
  (gr_text "LOWER" (at 45 10.4) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
  (footprint "own:R" (layer "F.Cu") (at 30 10)
    (pad "1" smd rect (at 0 0) (size 2 2) (layers "F.Cu" "F.Mask") (net 1 "GND")))
  (zone (net 1) (net_name "GND") (layer "F.Cu") (hatch edge 0.5) (connect_pads (clearance 0.2)) (min_thickness 0.25)
    (fill yes (thermal_gap 0.5) (thermal_bridge_width 0.5))
    (polygon (pts (xy 2 2) (xy 25 2) (xy 25 28) (xy 2 28)))
    (filled_polygon (layer "F.Cu") (pts (xy 2 2) (xy 25 2) (xy 25 28) (xy 2 28))))
)
"#;

    #[test]
    #[ignore = "runs the installed kicad-cli, about 15 s of CPU each"]
    fn installed_kicad_names_print_on_a_pad_and_on_print_but_not_on_a_pour() {
        let Some(kicad) = installed_kicad() else {
            return;
        };
        let (dir, _, board, _) = project("print");
        fs::write(&board, PRINTED_BOARD).unwrap();
        let report = dir.join("drc.json");
        let output = std::process::Command::new(&kicad)
            .args([
                "pcb",
                "drc",
                "--format",
                "json",
                "--severity-all",
                "--output",
            ])
            .args([&report, &board])
            .output()
            .unwrap();
        let text = fs::read_to_string(&report).unwrap_or_default();
        let _ = fs::remove_dir_all(&dir);
        let found: serde_json::Value = serde_json::from_str(&text)
            .unwrap_or_else(|err| panic!("{err}: {}", String::from_utf8_lossy(&output.stderr)));
        let printed: Vec<String> = found["violations"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|violation| violation["type"].as_str().unwrap().starts_with("silk_"))
            .map(ToString::to_string)
            .collect();
        let names = |word: &str| printed.iter().any(|violation| violation.contains(word));
        assert!(names("'PAD'"), "{printed:#?}");
        assert!(names("'UPPER'") && names("'LOWER'"), "{printed:#?}");
        assert!(!names("'POUR'"), "{printed:#?}");
    }
}
