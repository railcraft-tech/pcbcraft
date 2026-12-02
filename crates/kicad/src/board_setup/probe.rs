//! Proof that `kicad-cli` loads the edited files, and the backup that undoes them.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{bail, Context, Result};

use super::json_edit::set_number;
use super::profile::NPTH_PAD;

const CANARY: &str = "pcbcraft-load-check";
const CONDITION_CANARY: &str = "pcbcraft-condition-check";
const PROBE_TRACK_MM: f64 = 20.0;

/// Runs DRC on a scratch copy. Three things must show up in the report: the
/// raised project track width, an unconditional custom rule, and a custom rule
/// gated on the same NPTH condition the profile emits, hit by an added NPTH pad.
pub(super) fn probe(
    pro_path: &Path,
    board_path: &Path,
    dru_path: &Path,
    kicad_bin: &Path,
) -> Result<()> {
    probe_with(pro_path, board_path, dru_path, kicad_bin, NPTH_PAD)
}

fn probe_with(
    pro_path: &Path,
    board_path: &Path,
    dru_path: &Path,
    kicad_bin: &Path,
    condition: &str,
) -> Result<()> {
    let dir = scratch("probe");
    let stem = pro_path
        .file_stem()
        .context("project name")?
        .to_string_lossy()
        .into_owned();
    let pro = dir.join(format!("{stem}.kicad_pro"));
    let board = dir.join(format!("{stem}.kicad_pcb"));
    let dru = dir.join(format!("{stem}.kicad_dru"));
    fs::copy(pro_path, &pro)?;
    fs::copy(board_path, &board)?;
    fs::copy(dru_path, &dru)?;

    let mut pro_text = fs::read_to_string(&pro)?;
    let mut changes = Vec::new();
    set_number(
        &mut pro_text,
        &["board", "design_settings", "rules"],
        "min_track_width",
        PROBE_TRACK_MM,
        "probe",
        &mut changes,
    )?;
    fs::write(&pro, pro_text)?;

    let mut dru_text = fs::read_to_string(&dru)?;
    if !dru_text.ends_with('\n') {
        dru_text.push('\n');
    }
    dru_text.push_str(&format!(
        "(rule \"{CANARY}\"\n  (constraint assertion \"false\")\n)\n\
         (rule \"{CONDITION_CANARY}\"\n  (constraint assertion \"false\")\n  (condition \"{condition}\")\n)\n"
    ));
    fs::write(&dru, dru_text)?;

    let mut board_text = fs::read_to_string(&board)?;
    if !board_text.contains("(segment") && !board_text.contains("(arc") {
        insert_before_close(&mut board_text, PROBE_SEGMENT)?;
    }
    insert_before_close(&mut board_text, PROBE_NPTH)?;
    fs::write(&board, board_text)?;

    let report = dir.join("drc.json");
    let output = Command::new(kicad_bin)
        .args([
            "pcb",
            "drc",
            "--format",
            "json",
            "--severity-error",
            "--units",
            "mm",
            "--output",
            &report.display().to_string(),
            &board.display().to_string(),
        ])
        .output()
        .with_context(|| format!("cannot run {}", kicad_bin.display()))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let code = output.status.code();
    if code == Some(3) || !report.is_file() {
        let _ = fs::remove_dir_all(&dir);
        bail!("kicad-cli could not load the board (exit {code:?})\n{stderr}");
    }
    let text = fs::read_to_string(&report).unwrap_or_default();
    let _ = fs::remove_dir_all(&dir);
    let track_seen = text.contains("20,0000") || text.contains("20.0000");
    if !text.contains(CANARY) || !track_seen {
        bail!("kicad-cli did not apply the project rules or the custom rules\n{stderr}{text}");
    }
    if !text.contains(CONDITION_CANARY) {
        bail!("kicad-cli loaded the custom rules but the condition {condition:?} matched no NPTH pad, so the profile's NPTH rules would never fire\n{stderr}{text}");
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
        let dir = scratch("backup");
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

fn scratch(label: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "pcbcraft-board-setup-{label}-{}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).ok();
    path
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
        let runs = Command::new(&bin)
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

    #[test]
    #[ignore = "runs the installed kicad-cli, about 15 s of CPU each"]
    fn installed_kicad_loads_the_profile_rules_and_fires_the_npth_condition() {
        let Some(kicad) = installed_kicad() else {
            return;
        };
        let (dir, pro, board, dru) = project("ok");
        let result = probe(&pro, &board, &dru, &kicad);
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
        let result = probe_with(
            &pro,
            &board,
            &dru,
            &kicad,
            "A.Type == 'Pad' && A.Pad_Type == 'NPTH'",
        );
        let _ = fs::remove_dir_all(&dir);
        let err = result.unwrap_err();
        assert!(err.to_string().contains("matched no NPTH pad"), "{err:#}");
    }
}
