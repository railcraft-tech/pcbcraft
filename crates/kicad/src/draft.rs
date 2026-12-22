//! A copy of a board with the changes of a draft written into it, for KiCad to
//! check. The project's own files are only read.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::{bail, Context, Result};
use pcbcraft_application::geometry::DraftItem;
use pcbcraft_application::ports::{DraftChecker, DraftFindings};
use pcbcraft_domain::geometry::{footprint_motion, Change, Point};

use crate::fabrication::KiCad;
use crate::net::{atom_at, parse_sexp};
use crate::scratch::ScratchDir;

impl DraftChecker for KiCad {
    fn drc_with(&self, board: &Path, items: &[&DraftItem]) -> Result<DraftFindings> {
        let text =
            std::fs::read_to_string(board).with_context(|| format!("read {}", board.display()))?;
        let dir = ScratchDir::new("draft");
        let copy = dir.join("draft.kicad_pcb");
        let (text, changes) = board_with(&text, items)?;
        std::fs::write(&copy, text)?;
        // The rules KiCad applies are in the files beside the board.
        for extension in ["kicad_pro", "kicad_dru"] {
            let rules = board.with_extension(extension);
            if rules.is_file() {
                std::fs::copy(&rules, copy.with_extension(extension))
                    .with_context(|| format!("copy {}", rules.display()))?;
            }
        }
        Ok(DraftFindings {
            violations: self.run_drc(&copy)?,
            changes,
        })
    }
}

/// The text of a board file with every change of a draft in it, and the change
/// behind each uuid that was added or moved.
fn board_with(text: &str, items: &[&DraftItem]) -> Result<(String, BTreeMap<String, u32>)> {
    let root = Form::first(text).context("the board file has no content")?;
    let mut nets: HashMap<String, String> = HashMap::new();
    let mut footprints: Vec<(String, Form)> = Vec::new();
    for form in root.children(text) {
        match form.head(text) {
            // Files before KiCad 10 number their nets; later ones name them.
            "net" => {
                let net = parse_sexp(form.text(text))?;
                if let (Some(number), Some(name)) = (atom_at(&net, 1), atom_at(&net, 2)) {
                    nets.insert(name.to_string(), number.to_string());
                }
            }
            "footprint" => {
                if let Some(reference) = reference_of(text, form)? {
                    footprints.push((reference, form));
                }
            }
            _ => {}
        }
    }
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut added = String::new();
    let mut changes = BTreeMap::new();
    for item in items {
        match &item.change {
            Change::Move {
                reference,
                at,
                rotation,
            } => {
                let mut named = footprints.iter().filter(|(name, _)| name == reference);
                let (Some((_, form)), None) = (named.next(), named.next()) else {
                    bail!("the board file does not have exactly one footprint '{reference}'");
                };
                move_footprint(text, *form, (*at, *rotation), &mut edits)?;
                changes.extend(uuids(form.text(text)).map(|uuid| (uuid, item.id)));
            }
            change => {
                let mut own = String::new();
                copper(item.id, change, &nets, &mut own);
                changes.extend(uuids(&own).map(|uuid| (uuid, item.id)));
                added.push_str(&own);
            }
        }
    }
    edits.push((root.end - 1, root.end - 1, added));
    edits.sort_by_key(|(start, ..)| std::cmp::Reverse(*start));
    let mut text = text.to_string();
    for (start, end, new) in edits {
        text.replace_range(start..end, &new);
    }
    Ok((text, changes))
}

/// Every uuid in a piece of a board file. Files before KiCad 8 say `tstamp`.
fn uuids(text: &str) -> impl Iterator<Item = String> + '_ {
    ["(uuid ", "(tstamp "].into_iter().flat_map(move |head| {
        text.split(head).skip(1).filter_map(|rest| {
            let uuid = rest.split(')').next()?;
            Some(uuid.trim().trim_matches('"').to_string())
        })
    })
}

/// The uuid of one piece of proposed copper, the same on every run.
fn draft_uuid(id: u32, piece: usize) -> String {
    format!("d4af7000-0000-4000-8000-{id:06x}{piece:06x}")
}

fn copper(id: u32, change: &Change, nets: &HashMap<String, String>, out: &mut String) {
    let net_of = |net: &str| nets.get(net).cloned().unwrap_or_else(|| quoted(net));
    match change {
        Change::Track {
            net,
            layer,
            width,
            points,
        } => {
            for (piece, pair) in points.windows(2).enumerate() {
                out.push_str(&format!(
                    "\t(segment (start {} {}) (end {} {}) (width {}) (layer {}) (net {}) (uuid \"{}\"))\n",
                    mm(pair[0].x),
                    mm(pair[0].y),
                    mm(pair[1].x),
                    mm(pair[1].y),
                    mm(*width),
                    quoted(layer),
                    net_of(net),
                    draft_uuid(id, piece),
                ));
            }
        }
        Change::Via {
            net,
            at,
            diameter,
            drill,
        } => out.push_str(&format!(
            "\t(via (at {} {}) (size {}) (drill {}) (layers \"F.Cu\" \"B.Cu\") (net {}) (uuid \"{}\"))\n",
            mm(at.x),
            mm(at.y),
            mm(*diameter),
            mm(*drill),
            net_of(net),
            draft_uuid(id, 0),
        )),
        Change::Move { .. } => {}
    }
}

/// Pads and texts of a footprint keep places relative to it, but their angles
/// are those on the board. Zones in it are in board coordinates altogether.
fn move_footprint(
    text: &str,
    footprint: Form,
    to: (Point, f64),
    edits: &mut Vec<(usize, usize, String)>,
) -> Result<()> {
    let children = footprint.children(text);
    let place = children
        .iter()
        .find(|form| form.head(text) == "at")
        .context("a footprint has no position")?;
    let from = place.numbers(text);
    let (Some(x), Some(y)) = (from.first(), from.get(1)) else {
        bail!("a footprint has no position");
    };
    let from = (Point::new(*x, *y), from.get(2).copied().unwrap_or(0.0));
    edits.push((
        place.start,
        place.end,
        format!("(at {} {} {})", mm(to.0.x), mm(to.0.y), mm(to.1)),
    ));
    let turn = to.1 - from.1;
    let motion = footprint_motion(from, to);
    for child in &children {
        match child.head(text) {
            "pad" | "property" | "fp_text" if turn != 0.0 => {
                for form in child.children(text) {
                    if form.head(text) != "at" {
                        continue;
                    }
                    let own = form.numbers(text);
                    let (Some(x), Some(y)) = (own.first(), own.get(1)) else {
                        continue;
                    };
                    let angle = (own.get(2).copied().unwrap_or(0.0) + turn).rem_euclid(360.0);
                    edits.push((
                        form.start,
                        form.end,
                        format!("(at {} {} {})", mm(*x), mm(*y), mm(angle)),
                    ));
                }
            }
            "zone" => zone_points(text, *child, &motion, edits),
            _ => {}
        }
    }
    Ok(())
}

fn zone_points(
    text: &str,
    form: Form,
    motion: &impl Fn(Point) -> Point,
    edits: &mut Vec<(usize, usize, String)>,
) {
    for child in form.children(text) {
        let head = child.head(text);
        if !matches!(head, "xy" | "start" | "mid" | "end") {
            zone_points(text, child, motion, edits);
        } else if let [x, y] = child.numbers(text)[..] {
            let moved = motion(Point::new(x, y));
            edits.push((
                child.start,
                child.end,
                format!("({head} {} {})", mm(moved.x), mm(moved.y)),
            ));
        }
    }
}

fn reference_of(text: &str, footprint: Form) -> Result<Option<String>> {
    for child in footprint.children(text) {
        let wanted = match child.head(text) {
            "property" => "Reference",
            "fp_text" => "reference",
            _ => continue,
        };
        let expr = parse_sexp(child.text(text))?;
        if atom_at(&expr, 1) == Some(wanted) {
            return Ok(atom_at(&expr, 2).map(str::to_string));
        }
    }
    Ok(None)
}

/// KiCad keeps nanometres.
fn mm(value: f64) -> String {
    let text = format!("{value:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.to_string()
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Where one parenthesised form lies in the text of a file, so it can be
/// replaced without writing the rest anew.
#[derive(Debug, Clone, Copy)]
struct Form {
    start: usize,
    /// Just past the closing parenthesis.
    end: usize,
}

impl Form {
    fn first(text: &str) -> Option<Self> {
        forms(text, 0, text.len()).into_iter().next()
    }

    fn text(self, text: &str) -> &str {
        &text[self.start..self.end]
    }

    fn head(self, text: &str) -> &str {
        let inside = self.text(text)[1..].trim_start();
        let end = inside
            .find(|c: char| c.is_whitespace() || c == '(' || c == ')')
            .unwrap_or(inside.len());
        &inside[..end]
    }

    fn children(self, text: &str) -> Vec<Self> {
        forms(text, self.start + 1, self.end - 1)
    }

    /// The bare numbers right after the head.
    fn numbers(self, text: &str) -> Vec<f64> {
        self.text(text)
            .trim_matches(['(', ')'])
            .split_whitespace()
            .skip(1)
            .map_while(|word| word.parse().ok())
            .collect()
    }
}

/// The forms directly between `from` and `to`. Parentheses in strings do not count.
fn forms(text: &str, from: usize, to: usize) -> Vec<Form> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let (mut depth, mut start, mut index) = (0_usize, 0, from);
    while index < to {
        match bytes[index] {
            b'"' => {
                index += 1;
                while index < to && bytes[index] != b'"' {
                    index += if bytes[index] == b'\\' { 2 } else { 1 };
                }
            }
            b'(' => {
                if depth == 0 {
                    start = index;
                }
                depth += 1;
            }
            b')' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    found.push(Form {
                        start,
                        end: index + 1,
                    });
                }
            }
            _ => {}
        }
        index += 1;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::parse_board;
    use pcbcraft_application::geometry::{Candidate, Draft};
    use pcbcraft_domain::geometry::{apply_clearance, outline_window, ClearanceRules, NetClass};
    use std::sync::Arc;

    /// A resistor turned by 45 degrees, with a text that looks like a form.
    const NUMBERED: &str = r#"(kicad_pcb (version 20240108)
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (47 "F.CrtYd" user))
      (net 0 "") (net 1 "GND") (net 2 "A \"b\"")
      (footprint "R" (layer "F.Cu") (tstamp 1a2b-3c) (at 30 30 45)
        (property "Reference" "R3" (at 0 -1.4 45) (layer "F.SilkS"))
        (property "Note" "not (at 9 9) here" (at 0 0 45) (layer "F.Fab"))
        (fp_rect (start -1.5 -0.7) (end 1.5 0.7) (stroke (width 0.05)) (layer "F.CrtYd"))
        (pad "1" smd rect (at -0.8 0 45) (size 0.8 0.95) (layers "F.Cu") (net 2 "A \"b\""))
        (pad "2" thru_hole oval (at 0.8 0.3 45) (size 1.6 0.95) (drill 0.5) (layers "*.Cu") (net 1 "GND")))
      (gr_line (start 0 0) (end 50 0) (layer "Edge.Cuts"))
    )"#;

    fn draft(text: &str) -> Draft {
        let rules = ClearanceRules {
            min_clearance: 0.1,
            classes: vec![NetClass {
                name: "Default".into(),
                track_width: Some(0.2),
                via_diameter: Some(0.6),
                via_drill: Some(0.3),
                ..NetClass::default()
            }],
            ..ClearanceRules::default()
        };
        let mut board = parse_board(text).unwrap();
        apply_clearance(&mut board, &rules);
        Draft::new(Arc::new(board), Arc::new(rules))
    }

    /// The model of the draft and the file KiCad gets describe one board.
    #[test]
    fn the_written_copy_reads_back_as_the_draft() {
        for text in [
            NUMBERED.to_string(),
            // KiCad 10 names the net of an item and has no table.
            NUMBERED
                .replace("(net 0 \"\") (net 1 \"GND\") (net 2 \"A \\\"b\\\"\")", "")
                .replace("(net 2 ", "(net ")
                .replace("(net 1 ", "(net "),
        ] {
            let mut draft = draft(&text);
            let at = Point::new;
            draft
                .move_part("R3", Some(at(20.0, 25.5)), Some(-60.0), true)
                .unwrap();
            draft
                .add(
                    "A \"b\"",
                    &Candidate::Track {
                        points: vec![at(1.0, 2.0), at(3.0, 2.0), at(3.0, 4.123456)],
                        layer: "B.Cu".into(),
                        width: None,
                    },
                    true,
                )
                .unwrap();
            draft
                .add(
                    "GND",
                    &Candidate::Via {
                        at: at(5.0, 5.0),
                        diameter: None,
                        drill: None,
                    },
                    true,
                )
                .unwrap();
            let (written, changes) = board_with(&text, &draft.items()).unwrap();
            assert_eq!(changes.get("1a2b-3c"), Some(&1), "the moved part");
            assert_eq!(changes.get(&draft_uuid(2, 1)), Some(&2), "{changes:?}");
            let read = parse_board(&written).unwrap();
            let model = draft.board();
            assert_eq!(read.shapes.len(), model.shapes.len(), "{written}");
            for shape in &model.shapes {
                let same = read.shapes.iter().any(|other| {
                    let (a, b) = (
                        outline_window(&shape.occupied),
                        outline_window(&other.occupied),
                    );
                    shape.source == other.source
                        && shape.layer == other.layer
                        && shape.net == other.net
                        && shape.pad == other.pad
                        && [
                            a.x_min - b.x_min,
                            a.x_max - b.x_max,
                            a.y_min - b.y_min,
                            a.y_max - b.y_max,
                        ]
                        .iter()
                        .all(|gap| gap.abs() < 1e-5)
                });
                assert!(same, "{shape:?}\n{written}");
            }
            assert!(written.contains("not (at 9 9) here"));
            assert!(written.contains(&draft_uuid(2, 1)), "{written}");
        }
    }

    #[test]
    fn a_board_without_changes_is_copied_as_it_is() {
        assert_eq!(board_with(NUMBERED, &[]).unwrap().0, NUMBERED);
    }

    #[test]
    fn numbers_are_written_to_the_nanometre() {
        assert_eq!(mm(12.5), "12.5");
        assert_eq!(mm(-0.0000001), "0");
        assert_eq!(mm(100.0), "100");
        assert_eq!(mm(0.1234567), "0.123457");
    }
}
