//! A copy of a board with the changes of a draft written into it, for KiCad to
//! check. The project's own files are only read.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::{bail, Context, Result};
use pcbcraft_application::geometry::DraftItem;
use pcbcraft_application::ports::{DraftChecker, DraftFindings};
use pcbcraft_domain::geometry::{
    footprint_motion, Change, OwnRules, Placement, Point, PrintChange,
};

use crate::fabrication::{KiCad, Zones};
use crate::form::{Edits, Form};
use crate::geometry::parse_board;
use crate::layout::quoted;
use crate::net::{atom_at, parse_sexp};
use crate::new_zone::zone_form;
use crate::print::{print_form, restyled};
use crate::turn_over::{copper_layers, Turn};

impl DraftChecker for KiCad {
    fn drc_with(
        &self,
        board: &Path,
        items: &[&DraftItem],
        own: &OwnRules,
    ) -> Result<DraftFindings> {
        let text =
            std::fs::read_to_string(board).with_context(|| format!("read {}", board.display()))?;
        let (text, changes) = board_with(&text, items)?;
        let (violations, loaded) = self.drc_of_copy(board, &text, Zones::RefillAndSave, own)?;
        Ok(DraftFindings {
            violations,
            changes,
            loaded: Some(parse_board(&loaded).context("read the board that KiCad saved")?),
        })
    }
}

/// The text of a board file with every change of a draft in it, and the change
/// behind each uuid that was added or moved.
fn board_with(text: &str, items: &[&DraftItem]) -> Result<(String, BTreeMap<String, u32>)> {
    // Before anything moves, so that a text goes along with its part.
    let looks = items.iter().filter_map(|item| match &item.change {
        Change::Print(PrintChange::Restyle { id, look }) => Some((id.as_str(), look)),
        _ => None,
    });
    let text = &restyled(text, &looks.collect::<Vec<_>>())?;
    let root = Form::first(text).context("the board file has no content")?;
    let mut nets: HashMap<String, String> = HashMap::new();
    let mut footprints: Vec<(String, Form)> = Vec::new();
    let mut routed: HashMap<String, Form> = HashMap::new();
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
            "segment" | "arc" | "via" | "gr_text" | "gr_line" | "gr_rect" | "gr_circle"
            | "gr_arc" | "gr_poly" | "gr_curve" | "gr_text_box" => {
                routed.extend(uuids(form.text(text)).map(|uuid| (uuid, form)));
            }
            _ => {}
        }
    }
    let mut edits = Edits::default();
    let mut added = String::new();
    let mut changes = BTreeMap::new();
    for item in items {
        match &item.change {
            Change::Move { reference, to } => {
                let mut named = footprints.iter().filter(|(name, _)| name == reference);
                let (Some((_, form)), None) = (named.next(), named.next()) else {
                    bail!("the board file does not have exactly one footprint '{reference}'");
                };
                move_footprint(text, root, *form, *to, &mut edits)
                    .with_context(|| format!("move {reference}"))?;
                changes.extend(uuids(form.text(text)).map(|uuid| (uuid, item.id)));
            }
            Change::Unroute { ids } | Change::Print(PrintChange::Erase { ids }) => {
                for id in ids {
                    let form = routed
                        .get(id)
                        .with_context(|| format!("the board file has nothing with the id {id}"))?;
                    edits.replace(*form, "");
                }
            }
            Change::Print(PrintChange::Restyle { id, .. }) => {
                changes.insert(id.clone(), item.id);
            }
            // It is not for the board.
            Change::Keepout { .. } => {}
            change => {
                let mut own = String::new();
                copper(item.id, change, &nets, &mut own);
                changes.extend(uuids(&own).map(|uuid| (uuid, item.id)));
                added.push_str(&own);
            }
        }
    }
    edits.insert(root.end - 1, added);
    Ok((edits.made_in(text), changes))
}

/// The uuid of an item of the board, and every uuid in it.
pub(crate) fn uuids_within(text: &str, id: &str) -> Vec<String> {
    let items = Form::first(text).map_or_else(Vec::new, |root| root.children(text));
    items
        .into_iter()
        .map(|item| uuids(item.text(text)).collect::<Vec<_>>())
        .find(|within| within.iter().any(|uuid| uuid == id))
        .unwrap_or_default()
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
            // While it loads a board, KiCad gives a via that is not free the
            // net of what it touches, and then finds no short.
            "\t(via (at {} {}) (size {}) (drill {}) (layers \"F.Cu\" \"B.Cu\") (free yes) (net {}) (uuid \"{}\"))\n",
            mm(at.x),
            mm(at.y),
            mm(*diameter),
            mm(*drill),
            net_of(net),
            draft_uuid(id, 0),
        )),
        Change::Zone(zone) => {
            let net = net_of(zone.net.as_deref().unwrap_or_default());
            let form = zone_form(&draft_uuid(id, 0), zone, &net);
            out.push_str(&format!("\t{form}\n"));
        }
        Change::Print(PrintChange::Add(print)) => {
            for (piece, print) in print.pieces().iter().enumerate() {
                let form = print_form(&draft_uuid(id, piece), print);
                out.push_str(&format!("\t{form}\n"));
            }
        }
        Change::Move { .. }
        | Change::Unroute { .. }
        | Change::Keepout { .. }
        | Change::Print(_) => {}
    }
}

/// Pads and texts of a footprint keep places relative to it, but their angles
/// are those on the board. Before KiCad 11 zones and points in it are in board
/// coordinates altogether.
pub(crate) fn move_footprint(
    text: &str,
    root: Form,
    footprint: Form,
    to: Placement,
    edits: &mut Edits,
) -> Result<()> {
    let children = footprint.children(text);
    let mut words = children.iter().filter(|form| form.head(text) == "layer");
    let back = words
        .next()
        .is_some_and(|form| form.text(text).contains("B.Cu"));
    let mut places = children.iter();
    let place = places.find(|form| matches!(form.head(text), "at" | "transform"));
    let place = *place.context("a footprint has no position")?;
    // Since KiCad 11 the places of all things in it are relative.
    let is_relative = place.head(text) == "transform";
    let from = if is_relative {
        let part = |name| place.child(text, name).map(|form| form.numbers(text));
        let parts = [part("translate"), part("rotate")].into_iter().flatten();
        parts.flatten().collect()
    } else {
        place.numbers(text)
    };
    let (Some(x), Some(y)) = (from.first(), from.get(1)) else {
        bail!("a footprint has no position");
    };
    let from = Placement {
        at: Point::new(*x, *y),
        rotation: from.get(2).copied().unwrap_or(0.0),
        back,
    };
    let (x, y, angle) = (mm(to.at.x), mm(to.at.y), mm(to.rotation));
    edits.replace(
        place,
        if is_relative {
            format!("(transform (translate {x} {y}) (rotate {angle}) (scale 1 1))")
        } else {
            format!("(at {x} {y} {angle})")
        },
    );
    let turn = to.rotation - from.rotation;
    let motion = footprint_motion(from, to);
    if back != to.back {
        let turn = Turn {
            copper_layers: &copper_layers(text, root)?,
            from: from.rotation,
            to: to.rotation,
        };
        for child in &children {
            match child.head(text) {
                "at" | "transform" => {}
                "barcode" => bail!(
                    "the part has a barcode in it, which pcbcraft cannot put on the other side. Do it in KiCad"
                ),
                "zone" | "point" if !is_relative => {
                    board_points(text, *child, &motion, edits);
                    turn.layers_within(text, *child, edits);
                }
                _ => turn.child(text, *child, edits)?,
            }
        }
        return Ok(());
    }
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
                    edits.replace(form, format!("(at {} {} {})", mm(*x), mm(*y), mm(angle)));
                }
            }
            "zone" | "point" if !is_relative => board_points(text, *child, &motion, edits),
            "barcode" if !is_relative => {
                let Some(at) = child.child(text, "at") else {
                    continue;
                };
                if let [x, y, ref angle @ ..] = at.numbers(text)[..] {
                    let to = motion(Point::new(x, y));
                    let angle = (angle.first().unwrap_or(&0.0) + turn).rem_euclid(360.0);
                    edits.replace(at, format!("(at {} {} {})", mm(to.x), mm(to.y), mm(angle)));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Every corner in a zone or a point at another place.
pub(crate) fn board_points(
    text: &str,
    form: Form,
    motion: &impl Fn(Point) -> Point,
    edits: &mut Edits,
) {
    for child in form.children(text) {
        let head = child.head(text);
        if !matches!(head, "xy" | "start" | "mid" | "end" | "at") {
            board_points(text, child, motion, edits);
        } else if let [x, y] = child.numbers(text)[..] {
            let moved = motion(Point::new(x, y));
            edits.replace(child, format!("({head} {} {})", mm(moved.x), mm(moved.y)));
        }
    }
}

pub(crate) fn reference_of(text: &str, footprint: Form) -> Result<Option<String>> {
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
pub(crate) fn mm(value: f64) -> String {
    let text = format!("{value:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_application::geometry::{Candidate, Draft, MoveTo, ZoneOptions};
    use pcbcraft_domain::geometry::{
        apply_clearance, outline_window, ClearanceRules, Locks, NetClass, Pick,
    };
    use std::sync::Arc;

    /// A resistor turned by 45 degrees, with a text that looks like a form.
    const NUMBERED: &str = r#"(kicad_pcb (version 20240108)
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (47 "F.CrtYd" user))
      (net 0 "") (net 1 "GND") (net 2 "A \"b\"")
      (footprint "R" (layer "F.Cu") (tstamp 1a2b-3c) (at 30 30 45)
        (property "Reference" "R3" (at 0 -1.4 45) (layer "F.SilkS") (tstamp 1a2b-3d) (effects (font (size 1 1))))
        (property "Note" "not (at 9 9) here" (at 0 0 45) (layer "F.Fab"))
        (fp_rect (start -1.5 -0.7) (end 1.5 0.7) (stroke (width 0.05)) (layer "F.CrtYd"))
        (pad "1" smd rect (at -0.8 0 45) (size 0.8 0.95) (layers "F.Cu") (net 2 "A \"b\""))
        (pad "2" thru_hole oval (at 0.8 0.3 45) (size 1.6 0.95) (drill 0.5) (layers "*.Cu") (net 1 "GND"))
        (zone (net 0) (net_name "") (layers "F.Cu") (hatch edge 0.5)
          (keepout (tracks not_allowed) (vias not_allowed) (pads allowed) (copperpour not_allowed) (footprints allowed))
          (polygon (pts (xy 28 31) (xy 33 31) (xy 33 34)))))
      (segment (start 40 40) (end 45 40) (width 0.2) (layer "F.Cu") (net 1 "GND") (tstamp old-1))
      (arc (start 45 40) (mid 46 41) (end 45 42) (width 0.2) (layer "F.Cu") (net 1 "GND") (tstamp old-2))
      (via (at 45 42) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 1 "GND") (tstamp old-3))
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

    /// A track is measured when it is made, and again, with a wider view, in
    /// the summary. Places are taken at the height of the corners of the pads.
    #[test]
    fn a_new_track_and_the_summary_agree() {
        let mut dice = 0x9e37_79b9_u64;
        let mut next = |below: u64| {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            (dice % below) as f64
        };
        let turns = [0.0, 90.0, 180.0, 270.0, 45.0, 33.0];
        let mut pads = String::new();
        let mut heights = Vec::new();
        for index in 0..24 {
            let (x, y) = (f64::from(index % 6) * 3.0 + 2.0, f64::from(index / 6) * 2.3);
            let (width, height, turn) = (1.15, 1.8, turns[index as usize % 6]);
            let ratio = [0.217391, 0.25, 0.5][next(3) as usize];
            pads.push_str(&format!(
                r#"(footprint "C" (layer "F.Cu") (at {x} {y} {turn})
                    (property "Reference" "C{index}" (at 0 0) (layer "F.SilkS"))
                    (pad "1" smd roundrect (at 0 0 {turn}) (size {width} {height})
                        (layers "F.Cu") (roundrect_rratio {ratio}) (net "N{}")))"#,
                index % 5
            ));
            for corner in [height / 2.0, height / 2.0 - ratio * width] {
                // Nobody writes a track at 104.20000035.
                heights.extend([y - corner, y + corner].map(|y| (y * 1e4).round() / 1e4));
            }
        }
        let text = format!(
            r#"(kicad_pcb (version 20260206)
                (layers (0 "F.Cu" signal) (31 "B.Cu" signal)) {pads})"#
        );
        let empty = draft(&text);
        let (mut legal, mut broken) = (0, 0);
        for _ in 0..1500 {
            let mut point = || {
                let height = heights[next(heights.len() as u64) as usize];
                Point::new(next(360) * 0.05, height)
            };
            let from = point();
            // Upright ones begin exactly at that height.
            let aside = if next(2) == 0.0 { 0.0 } else { 0.2 };
            let to = Point::new(from.x + aside, from.y + next(9) * 0.05 - 0.2);
            if from == to {
                continue;
            }
            let mut draft = empty.clone();
            let track = Candidate::Track {
                points: vec![from, to],
                layer: "F.Cu".into(),
                width: Some(0.12),
            };
            let made = draft.add("N0", &track, true).unwrap();
            let summary = draft.summary(None).unwrap();
            assert_eq!(made["ok"], summary["ok"], "{made}\n{summary}");
            *(if made["ok"] == true {
                &mut legal
            } else {
                &mut broken
            }) += 1;
        }
        assert!(legal > 200 && broken > 200, "{legal} {broken}");
    }

    /// The model of the draft and the file KiCad gets describe one board.
    #[test]
    fn the_written_copy_reads_back_as_the_draft() {
        let texts = [
            NUMBERED.to_string(),
            // KiCad 10 names the net of an item and has no table.
            NUMBERED
                .replace("(net 0 \"\") (net 1 \"GND\") (net 2 \"A \\\"b\\\"\")", "")
                .replace("(net 2 ", "(net ")
                .replace("(net 1 ", "(net "),
            // KiCad 11 says in another way where a part is.
            NUMBERED.replace("20240108", "20261031").replace(
                "(at 30 30 45)",
                "(transform (translate 30 30) (rotate 45) (scale 1 1))",
            ),
        ];
        for (text, back) in texts.iter().flat_map(|text| [(text, false), (text, true)]) {
            let mut draft = draft(text);
            let at = Point::new;
            let to = MoveTo {
                back: Some(back),
                ..MoveTo::at(at(20.0, 25.5)).rotated(-60.0)
            };
            draft.move_part("R3", to, true).unwrap();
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
            draft.unroute(Pick::Net("GND"), Locks::Keep).unwrap();
            let (written, changes) = board_with(text, &draft.items()).unwrap();
            assert_eq!(changes.get("1a2b-3c"), Some(&1), "the moved part");
            assert_eq!(changes.get(&draft_uuid(2, 1)), Some(&2), "{changes:?}");
            assert!(!written.contains("old-"), "{written}");
            let read = parse_board(&written).unwrap();
            let model = draft.as_board();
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
                        && shape.reference == other.reference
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
    fn kicad_gets_a_new_zone_to_check_but_not_a_keepout() {
        let mut draft = draft(NUMBERED);
        let corners = [(1.0, 1.0), (20.0, 1.0), (20.0, 20.5)].map(|(x, y)| Point::new(x, y));
        draft.keepout(&[], &corners).unwrap();
        let zone = ZoneOptions {
            net: "A \"b\"".into(),
            layers: vec!["B.Cu".into()],
            points: corners.to_vec(),
            name: Some("supply".into()),
            ..ZoneOptions::default()
        };
        draft.zone(&zone).unwrap();
        let (written, changes) = board_with(NUMBERED, &draft.items()).unwrap();
        assert_eq!(changes, BTreeMap::from([(draft_uuid(2, 0), 2)]));
        let mut read = parse_board(&written).unwrap();
        read.pours[0].id.clone_from(&draft.as_board().pours[0].id);
        assert_eq!(read.pours, draft.as_board().pours);
        assert_eq!(read.shapes, parse_board(NUMBERED).unwrap().shapes);
    }

    /// What the model does not know of: letters are mirrored, corners change
    /// places, and inner layers count from the other side.
    #[test]
    fn a_part_is_turned_over_with_its_texts_and_pads() {
        let text = NUMBERED
            .replace("(31 \"B.Cu\" signal)", "(4 \"In1.Cu\" signal) (6 \"In2.Cu\" signal) (2 \"B.Cu\" signal)")
            .replace(
                "(property \"Note\"",
                r#"(fp_text user "left" (at 1 2 90) (layer "F.SilkS") (effects (font (size 1 1)) (justify left)))
        (fp_text user "drawing" (at 1 2 45) (layer "Dwgs.User") (effects (font (size 1 1))))
        (pad "3" smd custom (at 0 2 45) (size 1 1) (drill (offset 0.1 0.2)) (layers "F.Cu" "In1.Cu" "F.Mask")
          (chamfer_ratio 0.2) (chamfer top_left bottom_right) (tenting (front yes) (back none))
          (primitives (gr_poly (pts (xy 0 1) (xy 1 2)) (width 0))))
        (property "Note""#,
            );
        let mut draft = draft(NUMBERED);
        let over = MoveTo {
            back: Some(true),
            ..MoveTo::default()
        };
        draft.move_part("R3", over.rotated(10.0), true).unwrap();
        let written = board_with(&text, &draft.items()).unwrap().0;
        for part in [
            r#"(footprint "R" (layer "B.Cu") (tstamp 1a2b-3c) (at 30 30 10)"#,
            // 90 degrees was 45 against the part, so it is 135 there now.
            r#"(at 1 -2 145) (layer "B.SilkS") (effects (font (size 1 1)) (justify left mirror))"#,
            r#"(at 1 -2 190) (layer "Dwgs.User") (effects (font (size 1 1)))"#,
            r#"(at 0 -2 10) (size 1 1) (drill (offset 0.1 -0.2)) (layers "B.Cu" "In2.Cu" "B.Mask")"#,
            "(chamfer bottom_left top_right) (tenting (back yes) (front none))",
            "(pts (xy 0 -1) (xy 1 -2))",
        ] {
            assert!(written.contains(part), "{part}\n{written}");
        }
        // And back again.
        let mut home = super::tests::draft(&written);
        let over = MoveTo {
            back: Some(false),
            ..MoveTo::default()
        };
        home.move_part("R3", over.rotated(45.0), true).unwrap();
        let again = board_with(&written, &home.items()).unwrap().0;
        let same = again.replace("(tenting (front yes) (back none))", "").len();
        assert_eq!(
            same,
            text.replace("(tenting (front yes) (back none))", "").len()
        );
        assert_eq!(again, text);

        let table = text.replace("(fp_rect (start", "(fp_text_box \"\" (start");
        let err = format!("{:#}", board_with(&table, &draft.items()).unwrap_err());
        assert!(err.contains("move R3: only KiCad itself turns"), "{err}");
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
