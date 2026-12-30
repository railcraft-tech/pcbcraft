//! Write a fabrication profile into the KiCad project, or a stackup into its
//! board.
//!
//! The numbers of a profile only go up. Custom rules named `pcbcraft …` are
//! replaced. Every other rule is left byte for byte. A copy is checked with
//! `kicad-cli pcb drc` before the new files are kept.

mod copper_layers;
pub(crate) mod json_edit;
mod loose;
mod probe;
mod profile;
mod sexp_edit;
mod stackup;

use std::fs;
use std::path::Path;

use anyhow::{bail, Context, Result};
use pcbcraft_domain::fab::Limits;

use crate::net::{atom_at, children, parse_sexp};
use crate::saved::open_in_kicad;
use crate::sexp_util::{child, layer_thickness};
use json_edit::{
    end_of_value, find_value, object_fields, object_number_token, object_string, skip_ws,
};
pub use loose::{loose_rules, LooseRules};
use probe::{probe, Backup, Edited};
use profile::{edit_board, edit_project, edit_rules};
use sexp_edit::{sexp_number, split_forms, Piece};
pub use stackup::{apply_stackup, read_build, StackupChange};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub label: String,
    pub from: String,
    pub to: String,
}

pub struct Copper {
    pub layers: u32,
    pub outer_mm: f64,
}

pub fn read_copper(board: &str) -> Result<Copper> {
    let expr = parse_sexp(board).context("board file")?;
    let mut layers = 0_u32;
    if let Some(list) = child(&expr, "layers") {
        for item in children(list).iter().skip(1) {
            let Some(name) = atom_at(item, 1) else {
                continue;
            };
            let kind = atom_at(item, 2).unwrap_or("");
            if kind == "signal" || kind == "power" || name.ends_with(".Cu") {
                layers += 1;
            }
        }
    }
    let front = layer_thickness(&expr, "F.Cu");
    let back = layer_thickness(&expr, "B.Cu");
    let outer_mm = match (front, back) {
        (Some(front), Some(back)) => front.max(back),
        (Some(front), None) => front,
        (None, Some(back)) => back,
        (None, None) => 0.035,
    };
    Ok(Copper {
        layers: layers.max(1),
        outer_mm,
    })
}

pub fn show(pro_path: &Path, board_path: &Path) -> Result<String> {
    let pro =
        fs::read_to_string(pro_path).with_context(|| format!("read {}", pro_path.display()))?;
    let board =
        fs::read_to_string(board_path).with_context(|| format!("read {}", board_path.display()))?;
    let dru_path = pro_path.with_extension("kicad_dru");
    let dru = if dru_path.is_file() {
        fs::read_to_string(&dru_path).with_context(|| format!("read {}", dru_path.display()))?
    } else {
        String::new()
    };
    render(&pro_path.display().to_string(), &pro, &board, &dru)
}

pub fn apply(
    pro_path: &Path,
    board_path: &Path,
    limits: &Limits,
    kicad_bin: &Path,
) -> Result<String> {
    let dru_path = pro_path.with_extension("kicad_dru");
    let pro =
        fs::read_to_string(pro_path).with_context(|| format!("read {}", pro_path.display()))?;
    let board =
        fs::read_to_string(board_path).with_context(|| format!("read {}", board_path.display()))?;
    let dru_existed = dru_path.is_file();
    let dru = if dru_existed {
        fs::read_to_string(&dru_path).with_context(|| format!("read {}", dru_path.display()))?
    } else {
        String::new()
    };

    let (pro_next, mut changes) = edit_project(&pro, limits)?;
    let (dru_next, dru_changed) = edit_rules(&dru, limits);
    let (board_next, board_changes) = edit_board(&board, limits)?;
    changes.extend(board_changes);

    let same = pro_next == pro && dru_next == dru && board_next == board;
    let header = format!(
        "{}  {} layers  {} oz  mask {}",
        limits.name,
        limits.layers,
        format_mm(limits.outer_oz),
        limits.mask
    );
    if same {
        return Ok(format!("{header}\nalready at the profile floors\n"));
    }

    let stem = pro_path
        .file_stem()
        .context("project name")?
        .to_string_lossy()
        .into_owned();
    // Checked on a copy first: a failure, a kill, or a Ctrl-C during the slow
    // DRC run leaves the project as it was.
    probe(
        &Edited {
            stem: &stem,
            pro: &pro_next,
            board: &board_next,
            dru: &dru_next,
        },
        kicad_bin,
    )
    .context("kicad-cli does not load the edited rules; the project files were not changed")?;

    let backup = Backup::capture(
        pro_path,
        board_path,
        dru_existed.then_some(dru_path.as_path()),
    )?;
    let wrote = (|| -> Result<()> {
        if pro_next != pro {
            replace(pro_path, &pro_next)?;
        }
        if board_next != board {
            replace(board_path, &board_next)?;
        }
        if dru_next != dru {
            replace(&dru_path, &dru_next)?;
        }
        Ok(())
    })();
    if let Err(err) = wrote {
        match backup.restore(pro_path, board_path, &dru_path) {
            Ok(()) => bail!("restored the board files\n{err:#}"),
            Err(restore) => {
                bail!("board setup failed and the backup restore failed: {restore:#}\nbackup: {}\n{err:#}", backup.dir.display())
            }
        }
    }
    backup.remove();

    let mut lines = vec![header];
    if changes.is_empty() && !dru_changed {
        lines.push("already at the profile floors".into());
    }
    for change in &changes {
        lines.push(format!(
            "raised {} {} -> {}",
            change.label, change.from, change.to
        ));
    }
    if dru_changed {
        lines.push(format!("wrote {}", dru_path.display()));
    }
    if open_in_kicad(board_path) {
        lines.push(
            "KiCad has this board open, or left its lock file behind in a crash. If it is open, close it without saving and open it again, or its next save puts the old rules back".into(),
        );
    }
    lines.push(String::new());
    Ok(lines.join("\n"))
}

/// Write `text` beside `path`, then rename it over: a reader never sees half a file.
fn replace(path: &Path, text: &str) -> Result<()> {
    let name = path.file_name().context("file name")?.to_string_lossy();
    let temp = path.with_file_name(format!(".{name}.{}.tmp", crate::scratch::unique_suffix()));
    fs::write(&temp, text).with_context(|| format!("cannot write {}", temp.display()))?;
    fs::rename(&temp, path).with_context(|| format!("cannot replace {}", path.display()))
}

fn render(name: &str, pro: &str, board: &str, dru: &str) -> Result<String> {
    let expr = parse_sexp(board).context("board file")?;
    let copper = read_copper(board)?;
    let front = layer_thickness(&expr, "F.Cu");
    let back = layer_thickness(&expr, "B.Cu");
    let outer = match (front, back) {
        (Some(front), Some(back)) => Some(front.max(back)),
        (Some(side), None) | (None, Some(side)) => Some(side),
        (None, None) => None,
    };
    let headline = match outer {
        Some(mm) => format!(
            "{name}  {} layers  outer {} mm ({} oz)",
            copper.layers,
            format_mm(mm),
            format_mm(mm / 0.035)
        ),
        None => format!("{name}  {} layers  outer missing", copper.layers),
    };
    let mut lines = vec![headline];
    lines.push(format!(
        "copper  F.Cu {}  B.Cu {}",
        side_mm(front),
        side_mm(back)
    ));
    lines.push(String::new());
    lines.push("rules".into());
    push_fields(&mut lines, pro, &["board", "design_settings", "rules"])?;
    lines.push(String::new());
    lines.push("net classes".into());
    push_classes(&mut lines, pro)?;
    lines.push(String::new());
    lines.push("mask".into());
    for token in ["pad_to_mask_clearance", "solder_mask_min_width"] {
        let value = sexp_number(board, token)
            .map(|(_, _, number)| format_mm(number))
            .unwrap_or_else(|| "missing".into());
        lines.push(format!("  {token}  {value}"));
    }
    lines.push(String::new());
    lines.push("custom rules".into());
    let names: Vec<String> = split_forms(dru)
        .iter()
        .filter_map(|piece| match piece {
            Piece::Form { rule, .. } => rule.clone(),
            Piece::Gap(_) => None,
        })
        .collect();
    if names.is_empty() {
        lines.push("  none".into());
    } else {
        for name in names {
            lines.push(format!("  {name}"));
        }
    }
    lines.push(String::new());
    Ok(lines.join("\n"))
}

fn side_mm(value: Option<f64>) -> String {
    value.map(format_mm).unwrap_or_else(|| "missing".into())
}

fn push_fields(lines: &mut Vec<String>, pro: &str, path: &[&str]) -> Result<()> {
    let object = match find_value(pro, path) {
        Ok(span) => span,
        Err(_) => {
            lines.push("  missing".into());
            return Ok(());
        }
    };
    let fields = object_fields(pro, object)?;
    if fields.is_empty() {
        lines.push("  none".into());
    }
    for (key, value) in fields {
        lines.push(format!("  {key}  {value}"));
    }
    Ok(())
}

fn push_classes(lines: &mut Vec<String>, pro: &str) -> Result<()> {
    let array = match find_value(pro, &["net_settings", "classes"]) {
        Ok(span) => span,
        Err(_) => {
            lines.push("  missing".into());
            return Ok(());
        }
    };
    let mut index = array.0 + 1;
    let mut any = false;
    while index < array.1 {
        index = skip_ws(pro, index);
        if pro.as_bytes().get(index) == Some(&b',') {
            index += 1;
            continue;
        }
        if index >= array.1 || pro.as_bytes().get(index) == Some(&b']') {
            break;
        }
        let end = end_of_value(pro, index)?;
        let body = &pro[index..end];
        let name = object_string(body, "name").unwrap_or_else(|| "?".into());
        let mut parts = Vec::new();
        for key in [
            "clearance",
            "track_width",
            "via_diameter",
            "via_drill",
            "diff_pair_width",
            "diff_pair_gap",
        ] {
            if let Some((_, token)) = object_number_token(body, key) {
                parts.push(format!("{key} {token}"));
            }
        }
        lines.push(format!("  {name}  {}", parts.join("  ")));
        any = true;
        index = end;
    }
    if !any {
        lines.push("  none".into());
    }
    Ok(())
}

fn format_mm(value: f64) -> String {
    let rounded = (value * 10000.0).round() / 10000.0;
    let mut text = format!("{rounded:.4}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    text
}

#[cfg(test)]
pub(crate) mod fixtures {
    use pcbcraft_domain::fab::{from_json, jlcpcb, limits, Limits};

    pub(crate) fn sample_pro() -> String {
        r#"{
  "board": {
    "design_settings": {
      "defaults": {
        "silk_line_width": 0.1,
        "silk_text_size_h": 1.0,
        "silk_text_size_v": 1.0,
        "silk_text_thickness": 0.1,
        "zones": { "min_clearance": 0.0, "min_thickness": 0.2 }
      },
      "rule_severities": {
        "clearance": "ignore",
        "hole_to_hole": "warning",
        "track_width": "error",
        "text_height": "ignore"
      },
      "rules": {
        "min_clearance": 0.2,
        "min_track_width": 0.0,
        "min_connection": 0.0,
        "min_hole_to_hole": 0.25,
        "min_silk_clearance": 0.0
      }
    }
  },
  "net_settings": {
    "classes": [
      {
        "name": "Default",
        "clearance": 0.05,
        "track_width": 0.2,
        "via_diameter": 0.6,
        "via_drill": 0.3
      },
      { "name": "Power", "clearance": 0.2, "track_width": 0.5 }
    ]
  }
}
"#
        .to_string()
    }

    pub(crate) fn sample_board() -> &'static str {
        r#"(kicad_pcb
  (layers
    (0 "F.Cu" signal)
    (2 "B.Cu" signal))
  (setup
    (stackup
      (layer "F.Cu" (type "copper") (thickness 0.035))
      (layer "B.Cu" (type "copper") (thickness 0.035)))
    (pad_to_mask_clearance 0))
  (segment (start 0 0) (end 10 0) (width 0.2) (layer "F.Cu") (net 0)))
"#
    }

    pub(crate) fn two_layer() -> Limits {
        limits(&jlcpcb(), 2, 0.035, "green").unwrap()
    }

    /// The least that a profile of the user may hold.
    pub(crate) fn tracks_only() -> Limits {
        let profile = from_json(
            r#"{ "name": "acme", "tracks": [
                { "minLayers": 1, "maxLayers": 2, "minOz": 1, "widthMm": 0.1, "spaceMm": 0.1 }
            ] }"#,
        );
        limits(&profile.unwrap(), 2, 0.035, "green").unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{sample_board, sample_pro, tracks_only, two_layer};
    use super::*;

    #[test]
    fn show_lists_rules_classes_mask_and_custom_rules() {
        let text = render(
            "radio.kicad_pro",
            &sample_pro(),
            sample_board(),
            "(version 1)\n(rule \"U4 keep\" (constraint clearance (min 0.12mm)))\n",
        )
        .unwrap();
        assert!(text.contains("2 layers"), "{text}");
        assert!(text.contains("F.Cu 0.035"), "{text}");
        assert!(text.contains("min_clearance  0.2"), "{text}");
        assert!(text.contains("Default  clearance 0.05"), "{text}");
        assert!(text.contains("Power  clearance 0.2"), "{text}");
        assert!(text.contains("pad_to_mask_clearance  0"), "{text}");
        assert!(text.contains("solder_mask_min_width  missing"), "{text}");
        assert!(text.contains("U4 keep"), "{text}");
    }

    #[test]
    fn copper_uses_the_thicker_outer_layer() {
        let copper = read_copper(sample_board()).unwrap();
        assert_eq!(copper.layers, 2);
        assert!((copper.outer_mm - 0.035).abs() < 1e-9);
    }

    #[test]
    fn a_failed_probe_leaves_the_files_and_a_passing_probe_keeps_the_raise() {
        let dir = std::env::temp_dir().join(format!("pcbcraft-setup-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let pro = dir.join("radio.kicad_pro");
        let board = dir.join("radio.kicad_pcb");
        fs::write(&pro, sample_pro()).unwrap();
        fs::write(&board, sample_board()).unwrap();
        let original_pro = fs::read_to_string(&pro).unwrap();
        let script = dir.join("kicad-cli");
        crate::scratch::write_program(&script, "#!/bin/sh\nexit 3\n");
        let err = apply(&pro, &board, &two_layer(), &script).unwrap_err();
        assert!(format!("{err:#}").contains("were not changed"), "{err:#}");
        assert_eq!(fs::read_to_string(&pro).unwrap(), original_pro);
        assert!(!dir.join("radio.kicad_dru").exists());

        crate::scratch::write_program(
            &script,
            r#"#!/bin/sh
out=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "--output" ]; then out=$arg; fi
  prev=$arg
done
printf '%s\n' '{"violations":[{"description":"pcbcraft-load-check 20,0000 mm pcbcraft-condition-check"}]}' > "$out"
exit 0
"#,
        );
        let ok = apply(&pro, &board, &two_layer(), &script).unwrap();
        assert!(ok.contains("raised"), "{ok}");
        assert!(fs::read_to_string(&pro)
            .unwrap()
            .contains("\"min_track_width\": 0.1"));
        assert!(dir.join("radio.kicad_dru").is_file());
        let again = apply(&pro, &board, &two_layer(), &script).unwrap();
        assert!(again.contains("already at the profile floors"), "{again}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_silent_rules_drop_leaves_the_files() {
        let dir = std::env::temp_dir().join(format!("pcbcraft-setup-drop-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let pro = dir.join("radio.kicad_pro");
        let board = dir.join("radio.kicad_pcb");
        fs::write(&pro, sample_pro()).unwrap();
        fs::write(&board, sample_board()).unwrap();
        let script = dir.join("kicad-cli");
        crate::scratch::write_program(
            &script,
            r#"#!/bin/sh
out=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "--output" ]; then out=$arg; fi
  prev=$arg
done
printf '%s\n' '{"violations":[]}' > "$out"
exit 0
"#,
        );
        let err = apply(&pro, &board, &two_layer(), &script).unwrap_err();
        assert!(format!("{err:#}").contains("were not changed"), "{err:#}");
        assert!(!fs::read_to_string(&pro)
            .unwrap()
            .contains("\"min_track_width\": 0.1"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_condition_rule_that_matches_nothing_leaves_the_files() {
        let dir = std::env::temp_dir().join(format!("pcbcraft-setup-cond-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let pro = dir.join("radio.kicad_pro");
        let board = dir.join("radio.kicad_pcb");
        fs::write(&pro, sample_pro()).unwrap();
        fs::write(&board, sample_board()).unwrap();
        let script = dir.join("kicad-cli");
        crate::scratch::write_program(
            &script,
            r#"#!/bin/sh
out=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "--output" ]; then out=$arg; fi
  prev=$arg
done
printf '%s\n' '{"violations":[{"description":"pcbcraft-load-check 20,0000 mm"}]}' > "$out"
exit 0
"#,
        );
        let err = apply(&pro, &board, &two_layer(), &script).unwrap_err();
        assert!(format!("{err:#}").contains("were not changed"), "{err:#}");
        assert!(
            format!("{err:#}").contains("matched no NPTH pad"),
            "{err:#}"
        );
        assert!(!format!("{err:#}").contains("violations"), "{err:#}");
        assert_eq!(fs::read_to_string(&pro).unwrap(), sample_pro());
        assert!(!dir.join("radio.kicad_dru").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_profile_without_a_rule_for_holes_asks_for_none_and_leaves_no_empty_rules_file() {
        let dir = crate::scratch::ScratchDir::new("setup-tracks-only");
        let pro = dir.join("radio.kicad_pro");
        let board = dir.join("radio.kicad_pcb");
        fs::write(&pro, sample_pro()).unwrap();
        fs::write(&board, sample_board()).unwrap();
        let script = dir.join("kicad-cli");
        crate::scratch::write_program(
            &script,
            r#"#!/bin/sh
out=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "--output" ]; then out=$arg; fi
  prev=$arg
done
printf '%s\n' '{"violations":[{"description":"pcbcraft-load-check 20,0000 mm"}]}' > "$out"
exit 0
"#,
        );
        let done = apply(&pro, &board, &tracks_only(), &script).unwrap();
        assert!(done.contains("raised"), "{done}");
        assert!(!done.contains("wrote"), "{done}");
        assert!(!dir.join("radio.kicad_dru").exists());
    }
}
