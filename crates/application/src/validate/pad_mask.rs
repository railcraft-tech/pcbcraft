//! Every pad that gets solder is open in the solder mask, and one for a
//! soldering oven has paste. KiCad's DRC and the fabs take a pad that is
//! covered with mask without a word.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::footprint::{Footprint, Pad, PadKind};
use pcbcraft_domain::geometry::{window_gap, Window};
use pcbcraft_domain::names::{natural, unknown};
use serde::Deserialize;
use serde_json::{json, Value};

use super::scheduler::TestContext;
use super::validator::{ready_jobs, spec_schema, Job, Line, ValidatorInterface};
use crate::ports::{Finding, TestStatus};

pub struct PadMask;

/// Findings printed for each of the two lines.
const CAP: usize = 20;
/// Pads named in one finding.
const NAMED: usize = 8;
/// Two pads closer than this are one piece of copper.
const TOUCH_MM: f64 = 0.01;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    project: String,
    /// Parts, `J3`, and pads, `BT1.2`, that are covered on purpose.
    #[serde(default)]
    ignore: BTreeSet<String>,
}

impl ValidatorInterface for PadMask {
    fn type_name(&self) -> &'static str {
        "PadMask"
    }

    fn groups(&self) -> &'static [&'static str] {
        &["quick", "pcb"]
    }

    fn schema(&self) -> Value {
        spec_schema(
            json!({
                "project": { "type": "string", "minLength": 1 },
                "ignore": { "type": "array", "items": { "type": "string", "minLength": 1 } }
            }),
            &["project"],
        )
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({ "project": project, "ignore": [] })
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec PadMask")?;
        let board = ctx.boards.footprints(Path::new(&spec.project))?;
        Ok(ready_jobs(file_name, lines(&board, &spec.ignore)))
    }
}

fn lines(board: &[Footprint], ignore: &BTreeSet<String>) -> Vec<Line> {
    let mut parts: Vec<&Footprint> = board.iter().collect();
    parts.sort_by_cached_key(|part| natural(&part.reference));
    let mut mask = unknown_names(board, ignore);
    let mut paste = Vec::new();
    for part in parts {
        if part.ties_nets || ignore.contains(&part.reference) {
            continue;
        }
        let without = |has: &dyn Fn(&Pad) -> bool| -> Vec<&Pad> {
            let pads = part.pads.iter().filter(|pad| is_judged(pad) && !has(pad));
            let is_ignored =
                |pad: &&Pad| ignore.contains(&format!("{}.{}", part.reference, pad.number));
            pads.filter(|pad| !is_ignored(pad)).collect()
        };
        // An antenna, or a part soldered by hand whose openings are forgotten. With
        // one pad it is a via that somebody drew as a footprint.
        let first = part.pads.first().map(|pad| &pad.number);
        let is_alone = part.pads.iter().all(|pad| Some(&pad.number) == first);
        let status = match is_covered(part) {
            false => Some(TestStatus::Failed),
            true if part.is_soldered && !is_alone => Some(TestStatus::Warning),
            true => None,
        };
        if let Some(status) = status {
            let closed = without(&|pad| is_open(part, pad));
            mask.extend(finding(part, &closed, status, "solder mask opening"));
        }
        if part.is_in_position_file && !is_for_contact(part) {
            let dry = without(&|pad| !needs_paste(pad) || has_paste(part, pad));
            paste.extend(finding(part, &dry, TestStatus::Warning, "solder paste"));
        }
    }
    vec![
        Line::from_findings("mask", mask, CAP),
        Line::from_findings("paste", paste, CAP),
    ]
}

/// A hole without copper takes no solder. A pad without a number, or without
/// copper, only adds an opening to another one.
fn is_judged(pad: &Pad) -> bool {
    pad.kind != PadKind::Hole && pad.has_copper() && !pad.number.is_empty()
}

/// A test point, a mark for the machine, or a jumper of solder: open, but
/// without paste.
fn is_for_contact(part: &Footprint) -> bool {
    let is_so = |pad: &Pad| {
        let usage = pad.usage.as_deref().unwrap_or_default();
        usage.starts_with("fiducial") || usage == "testpoint"
    };
    let letters = part
        .reference
        .trim_end_matches(|c: char| c.is_ascii_digit());
    matches!(letters, "TP" | "FID" | "JP") || part.pads.iter().any(is_so)
}

/// Copper that nobody buys or places and that has no opening at all, such as an
/// antenna on the board.
fn is_covered(part: &Footprint) -> bool {
    let has_an_opening = |side: &str| opening(part, side, |_| true, |_| true);
    !part.is_in_bom
        && !part.is_in_position_file
        && !is_for_contact(part)
        && !has_an_opening("F.Mask")
        && !has_an_opening("B.Mask")
}

/// Whether solder gets to the pad.
fn is_open(part: &Footprint, pad: &Pad) -> bool {
    match pad.kind {
        // Soldered from the other side than the part is on, or with paste.
        PadKind::Through if pad.is_on("B.Mask") || pad.is_on("F.Mask") && pad.is_on("F.Paste") => {
            return true
        }
        PadKind::Through => {}
        _ => {
            for (copper, mask) in [("F.Cu", "F.Mask"), ("B.Cu", "B.Mask")] {
                if pad.is_on(copper) && covers(part, pad, mask) {
                    return true;
                }
            }
        }
    }
    // A via under a chip that takes the heat away, or its copper on the other
    // side: solder goes to the pad with the same number that they belong to.
    part.pads.iter().any(|other| {
        let is_soldered = other.kind == PadKind::Smd && other.has_copper();
        let has_opening = other.is_on("F.Mask") && other.is_on("F.Cu")
            || other.is_on("B.Mask") && other.is_on("B.Cu");
        other.number == pad.number && is_soldered && has_opening && touches(other.window(), pad)
    })
}

fn needs_paste(pad: &Pad) -> bool {
    let usage = pad.usage.as_deref().unwrap_or_default();
    pad.kind == PadKind::Smd
        && !usage.starts_with("fiducial")
        && !matches!(usage, "testpoint" | "castellated")
}

fn has_paste(part: &Footprint, pad: &Pad) -> bool {
    // Copper on the other side belongs to a pad on this one.
    let is_heat_spreader = !pad.is_on("F.Cu") && !pad.is_on("B.Mask");
    let sides = [("F.Cu", "F.Paste"), ("B.Cu", "B.Paste")];
    let mut sides = sides.iter();
    is_heat_spreader || sides.any(|(copper, paste)| pad.is_on(copper) && covers(part, pad, paste))
}

/// Whether the pad has the opening of `layer` itself, or something else that
/// lies on it: the paste of a large pad is often split into smaller ones.
fn covers(part: &Footprint, pad: &Pad, layer: &str) -> bool {
    pad.is_on(layer)
        || opening(
            part,
            layer,
            |other| {
                let belongs = other.number.is_empty() || other.number == pad.number;
                belongs && touches(other.window(), pad)
            },
            |drawn| touches(drawn, pad),
        )
}

/// Whether a pad or a drawing of the footprint opens `layer`.
fn opening(
    part: &Footprint,
    layer: &str,
    is_pad: impl Fn(&Pad) -> bool,
    is_drawing: impl Fn(Window) -> bool,
) -> bool {
    let mut pads = part.pads.iter();
    let mut drawings = part
        .drawings
        .iter()
        .filter(|drawing| drawing.layer == layer);
    pads.any(|pad| pad.is_on(layer) && is_pad(pad))
        || drawings.any(|drawing| is_drawing(drawing.window()))
}

fn touches(window: Window, pad: &Pad) -> bool {
    window_gap(window, pad.window()) <= TOUCH_MM
}

fn finding(part: &Footprint, pads: &[&Pad], status: TestStatus, lacks: &str) -> Option<Finding> {
    let first = pads.first()?;
    let mut numbers: Vec<&str> = pads.iter().map(|pad| pad.number.as_str()).collect();
    numbers.sort_by_cached_key(|number| natural(number));
    numbers.dedup();
    let more = numbers.len().saturating_sub(NAMED);
    let mut names = numbers[..numbers.len() - more].join(", ");
    if more > 0 {
        names.push_str(&format!(" and {more} more"));
    }
    let (noun, verb) = match numbers.len() {
        1 => ("pad", "has"),
        _ => ("pads", "have"),
    };
    let text = format!(
        "{} {noun} {names} {verb} no {lacks} ({})",
        part.reference, part.id
    );
    let finding = Finding::new(status, text).part(&part.reference);
    let finding = finding.pad(Some(&first.number));
    Some(finding.at(part.place.on_board(first.middle())))
}

/// A name in `ignore` that is not on the board is a typo.
fn unknown_names(board: &[Footprint], ignore: &BTreeSet<String>) -> Vec<Finding> {
    let mut names: Vec<String> = Vec::new();
    for part in board {
        names.push(part.reference.clone());
        let pads = part.pads.iter().filter(|pad| !pad.number.is_empty());
        names.extend(pads.map(|pad| format!("{}.{}", part.reference, pad.number)));
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let wrong = ignore.iter().filter(|name| !names.contains(&name.as_str()));
    wrong
        .map(|name| format!("ignore: {}", unknown("pad", name, &names)))
        .map(|text| Finding::new(TestStatus::Warning, text))
        .collect()
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::footprint::Drawing;
    use pcbcraft_domain::geometry::Point;

    use super::*;

    const SMD: &[&str] = &["F.Cu", "F.Mask", "F.Paste"];

    fn pad(number: &str, kind: PadKind, layers: &[&str]) -> Pad {
        Pad {
            number: number.into(),
            kind,
            shape: "rect".into(),
            at: Point::new(0.0, 0.0),
            turn: 0.0,
            size: (1.0, 1.0),
            offset: Point::new(0.0, 0.0),
            drill: None,
            corner: 0.0,
            layers: layers.iter().map(|layer| layer.to_string()).collect(),
            parts: Vec::new(),
            net: None,
            pin_name: None,
            pin_type: None,
            usage: None,
        }
    }

    fn at(x: f64, pad: Pad) -> Pad {
        Pad {
            at: Point::new(x, 0.0),
            ..pad
        }
    }

    fn part(reference: &str, pads: Vec<Pad>) -> Footprint {
        Footprint {
            reference: reference.into(),
            id: "own:Part".into(),
            is_in_bom: true,
            is_in_position_file: true,
            pads,
            ..Footprint::default()
        }
    }

    /// What is said about the mask and the paste.
    fn said(part: Footprint) -> (Vec<String>, Vec<String>) {
        let lines = lines(&[part], &BTreeSet::new());
        let texts = |line: &Line| line.texts().iter().map(|text| text.to_string()).collect();
        (texts(&lines[0]), texts(&lines[1]))
    }

    fn assert_passes(part: Footprint) {
        assert_eq!(said(part), (Vec::new(), Vec::new()));
    }

    #[test]
    fn a_pad_under_the_mask_fails_and_one_without_paste_warns() {
        let covered = part(
            "BT1",
            vec![
                pad("1", PadKind::Through, &["*.Cu", "*.Mask"]),
                at(5.0, pad("2", PadKind::Through, &["*.Cu"])),
                at(9.0, pad("3", PadKind::Smd, &["F.Cu", "F.Mask"])),
            ],
        );
        let (mask, paste) = said(covered);
        assert_eq!(mask, ["BT1 pad 2 has no solder mask opening (own:Part)"]);
        assert_eq!(paste, ["BT1 pad 3 has no solder paste (own:Part)"]);
    }

    #[test]
    fn a_through_hole_that_is_open_only_under_the_part_cannot_be_soldered() {
        let open = |layers: &[&str]| said(part("J1", vec![pad("1", PadKind::Through, layers)])).0;
        assert_eq!(open(&["*.Cu", "F.Mask"]).len(), 1);
        assert!(open(&["*.Cu", "B.Mask"]).is_empty());
        assert!(open(&["*.Cu", "F.Mask", "F.Paste"]).is_empty());
    }

    #[test]
    fn the_paste_of_a_heat_pad_can_be_in_other_pads() {
        // A chip with vias, and copper on the other side.
        let big = |layers: &[&str]| Pad {
            size: (4.0, 4.0),
            ..pad("25", PadKind::Smd, layers)
        };
        assert_passes(part(
            "U3",
            vec![
                big(&["F.Cu", "F.Mask"]),
                big(&["B.Cu"]),
                at(1.0, pad("", PadKind::Smd, &["F.Paste"])),
                at(-1.5, pad("25", PadKind::Through, &["*.Cu"])),
            ],
        ));
        // Openings that are drawn.
        let mut drawn = part("U4", vec![pad("1", PadKind::Smd, &["F.Cu"])]);
        for layer in ["F.Mask", "F.Paste"] {
            drawn.drawings.push(Drawing {
                kind: "poly".into(),
                layer: layer.into(),
                points: [(-0.4, -0.4), (0.4, -0.4), (0.4, 0.4)]
                    .map(|(x, y)| Point::new(x, y))
                    .to_vec(),
                sizes: vec![0.0],
                is_filled: true,
                text: String::new(),
            });
        }
        assert_passes(drawn);
        // The opening of another pad with that number does not help this one.
        let shield = part(
            "J2",
            vec![
                pad("SH", PadKind::Smd, SMD),
                at(9.0, pad("SH", PadKind::Smd, &["F.Cu", "F.Paste"])),
            ],
        );
        assert_eq!(said(shield).0.len(), 1);
    }

    #[test]
    fn holes_contacts_and_copper_that_is_no_part_are_let_be() {
        let hole = pad("", PadKind::Hole, &["*.Cu"]);
        let contact = at(3.0, pad("1", PadKind::Contact, &["F.Cu", "F.Mask"]));
        assert_passes(part("J14", vec![hole, contact]));

        let no_part = |reference: &str, layers: &[&str]| Footprint {
            is_in_bom: false,
            is_in_position_file: false,
            ..part(reference, vec![pad("1", PadKind::Smd, layers)])
        };
        assert_passes(no_part("TP1", &["F.Cu", "F.Mask"]));
        assert_passes(no_part("AE1", &["F.Cu"]));
        assert_eq!(said(no_part("TP2", &["F.Cu"])).0.len(), 1);
        // Test points and jumpers of solder are open and have no paste.
        for name in ["TP3", "JP1", "FID1"] {
            assert_passes(part(
                name,
                vec![pad("1", PadKind::Smd, &["F.Cu", "F.Mask"])],
            ));
        }
        assert_passes(Footprint {
            ties_nets: true,
            ..part("NT1", vec![pad("1", PadKind::Smd, &["F.Cu"])])
        });
    }

    #[test]
    fn a_covered_part_that_is_soldered_by_hand_warns() {
        let by_hand = |layers: &[&str]| Footprint {
            is_in_bom: false,
            is_in_position_file: false,
            is_soldered: true,
            ..part(
                "C38",
                vec![
                    pad("1", PadKind::Smd, layers),
                    at(5.0, pad("2", PadKind::Smd, layers)),
                ],
            )
        };
        let line = lines(&[by_hand(&["F.Cu", "F.Paste"])], &BTreeSet::new()).remove(0);
        assert_eq!(line.status, TestStatus::Warning);
        assert_eq!(
            line.texts(),
            ["C38 pads 1, 2 have no solder mask opening (own:Part)"]
        );
        // Nobody prints paste for it.
        assert_passes(by_hand(&["F.Cu", "F.Mask"]));
        // A via that is drawn as a part.
        let mut via = by_hand(&["*.Cu"]);
        via.pads.pop();
        assert_passes(via);
    }

    #[test]
    fn exceptions_are_parts_or_pads_and_a_typo_is_said() {
        let board = [part(
            "BT1",
            vec![
                pad("1", PadKind::Through, &["*.Cu"]),
                at(5.0, pad("2", PadKind::Through, &["*.Cu"])),
            ],
        )];
        let texts = |ignore: &[&str]| {
            let ignore = ignore.iter().map(|name| name.to_string()).collect();
            let mask = lines(&board, &ignore).remove(0).details;
            mask.into_iter().map(|found| found.text).collect::<Vec<_>>()
        };
        assert!(texts(&["BT1"]).is_empty());
        assert_eq!(
            texts(&["BT1.2", "BT1.3"]),
            [
                "BT1 pad 1 has no solder mask opening (own:Part)",
                "ignore: no pad 'BT1.3'; close: 'BT1.1', 'BT1.2'",
            ]
        );
    }
}
