//! Texts and lines beside the copper in the text of a board file: new ones,
//! and texts that look different.

use std::collections::HashMap;

use anyhow::{Context, Result};
use pcbcraft_domain::geometry::{footprint_motion, NewPrint, Placement, Point, Restyle, Text};
use pcbcraft_domain::schematic::Align;

use crate::closed_board::id_of;
use crate::draft::mm;
use crate::form::{Edits, Form};
use crate::geometry::hidden;
use crate::layout::quoted;
use crate::net::parse_sexp;

/// A new text, or one straight line, as KiCad writes it. Longer lines are given
/// piece by piece.
pub(crate) fn print_form(id: &str, print: &NewPrint) -> String {
    match print {
        NewPrint::Text { layer, text } => format!(
            "(gr_text {} (at {} {} {}) (layer {}) (uuid \"{id}\") {})",
            quoted(&text.words),
            mm(text.at.x),
            mm(text.at.y),
            mm(text.rotation),
            quoted(layer),
            effects(text),
        ),
        NewPrint::Line {
            layer,
            width,
            points,
        } => {
            let ends = [points.first(), points.last()].map(|end| end.expect("a line has ends"));
            let [from, to] = ends.map(|end| format!("{} {}", mm(end.x), mm(end.y)));
            format!(
                "(gr_line (start {from}) (end {to}) (stroke (width {}) (type solid)) (layer {}) \
                 (uuid \"{id}\"))",
                mm(*width),
                quoted(layer),
            )
        }
    }
}

fn effects(text: &Text) -> String {
    let across = match text.across {
        Align::Start => " left",
        Align::Centre => "",
        Align::End => " right",
    };
    let mirror = if text.is_mirrored { " mirror" } else { "" };
    let justify = match format!("{across}{mirror}") {
        plain if plain.is_empty() => plain,
        own => format!(" (justify{own})"),
    };
    let thickness = text
        .stroke
        .map_or_else(String::new, |stroke| format!(" (thickness {})", mm(stroke)));
    format!(
        "(effects (font (size {} {}){thickness}){justify})",
        mm(text.height),
        mm(text.width),
    )
}

/// The text of a board with other looks for some of its texts, by their ids.
/// All parts lie where the board has them.
pub(crate) fn restyled(board: &str, looks: &[(&str, &Restyle)]) -> Result<String> {
    if looks.is_empty() {
        return Ok(board.to_string());
    }
    let root = Form::first(board).context("the board file has no content")?;
    let mut texts: HashMap<String, (Form, Placement)> = HashMap::new();
    let on_board = Placement {
        at: Point::new(0.0, 0.0),
        rotation: 0.0,
        back: false,
    };
    for item in root.children(board) {
        match item.head(board) {
            "gr_text" => {
                texts.extend(id_of(board, item).map(|id| (id, (item, on_board))));
            }
            "footprint" => {
                let place = placement(board, item);
                for child in item.children(board) {
                    if matches!(child.head(board), "property" | "fp_text") {
                        texts.extend(id_of(board, child).map(|id| (id, (child, place))));
                    }
                }
            }
            _ => {}
        }
    }
    // One text can have several looks, each on top of the one before.
    let mut merged: Vec<(&str, Restyle)> = Vec::new();
    for (id, look) in looks {
        match merged.iter_mut().find(|(own, _)| own == id) {
            Some((_, own)) => *own = own.then(look),
            None => merged.push((id, **look)),
        }
    }
    let mut edits = Edits::default();
    for (id, look) in &merged {
        let text = texts.get(*id).copied();
        let (form, place) =
            text.with_context(|| format!("the board has no text with the id {id}"))?;
        restyle(board, form, place, look, &mut edits)?;
    }
    Ok(edits.made_in(board))
}

/// Where a footprint lies. In a file its things are placed as if it were on the
/// front, whatever face it is on.
fn placement(board: &str, footprint: Form) -> Placement {
    let children = footprint.children(board);
    let mut places = children.iter();
    let place = places.find(|form| matches!(form.head(board), "at" | "transform"));
    let numbers = place.map_or_else(Vec::new, |place| match place.head(board) {
        "transform" => {
            let part = |name| place.child(board, name).map(|form| form.numbers(board));
            let parts = [part("translate"), part("rotate")].into_iter().flatten();
            parts.flatten().collect()
        }
        _ => place.numbers(board),
    });
    let at = |index: usize| numbers.get(index).copied().unwrap_or(0.0);
    Placement {
        at: Point::new(at(0), at(1)),
        rotation: at(2),
        back: false,
    }
}

fn restyle(
    board: &str,
    form: Form,
    place: Placement,
    look: &Restyle,
    edits: &mut Edits,
) -> Result<()> {
    if let Some(at) = form.child(board, "at") {
        let own = at.numbers(board);
        let own = |index: usize| own.get(index).copied().unwrap_or(0.0);
        let to_part = footprint_motion(
            place,
            Placement {
                at: Point::new(0.0, 0.0),
                rotation: 0.0,
                back: false,
            },
        );
        let to = look.at.map_or(Point::new(own(0), own(1)), to_part);
        let angle = look.rotation.unwrap_or(own(2));
        if look.at.is_some() || look.rotation.is_some() {
            edits.replace(at, format!("(at {} {} {})", mm(to.x), mm(to.y), mm(angle)));
        }
    }
    if let Some(is_hidden) = look.is_hidden {
        set_hidden(board, form, is_hidden, edits)?;
    }
    if look.height.is_none() && look.stroke.is_none() {
        return Ok(());
    }
    // KiCad draws the letters anew.
    if let Some(drawn) = form.child(board, "render_cache") {
        edits.remove(board, drawn);
    }
    let font = form.child(board, "effects");
    let Some(font) = font.and_then(|effects| effects.child(board, "font")) else {
        return Ok(());
    };
    if let (Some(height), Some(size)) = (look.height, font.child(board, "size")) {
        let own = size.numbers(board);
        let ratio = match own[..] {
            [height, width, ..] if height > 0.0 => width / height,
            _ => 1.0,
        };
        edits.replace(
            size,
            format!("(size {} {})", mm(height), mm(height * ratio)),
        );
    }
    if let Some(stroke) = look.stroke {
        let new = format!("(thickness {})", mm(stroke));
        match font.child(board, "thickness") {
            Some(old) => edits.replace(old, new),
            None => edits.insert(font.end - 1, new),
        }
    }
    Ok(())
}

/// Hides or shows a text, when it is not so already.
/// KiCad 8 and later write `(hide yes)` on the text. Older files have the word
/// `hide` there or in its effects, and those are not written any more.
pub(crate) fn set_hidden(text: &str, form: Form, is_hidden: bool, edits: &mut Edits) -> Result<()> {
    if hidden(&parse_sexp(form.text(text))?) == is_hidden {
        return Ok(());
    }
    if is_hidden {
        let layer = form.child(text, "layer").context("a text has no layer")?;
        edits.insert(layer.end, "\n\t\t\t(hide yes)");
        return Ok(());
    }
    let effects = form.child(text, "effects");
    for owner in [Some(form), effects].into_iter().flatten() {
        if let Some(mark) = owner.child(text, "hide") {
            edits.remove(text, mark);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::Print;

    use super::*;
    use crate::geometry::parse_board;

    const BOARD: &str = r#"(kicad_pcb (version 20241229) (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
      (footprint "R" (layer "B.Cu") (uuid "f") (at 30 20 90)
        (property "Reference" "R3" (at 2 1 90) (layer "B.SilkS") (uuid "ref")
          (effects (font (size 1 0.8) (thickness 0.1)) (justify mirror)))
        (property "Value" "1k" (at 0 0 0) (layer "B.Fab") (hide yes) (uuid "value")
          (effects (font (size 1 1)))))
      (gr_text "Memory" (at 5 5) (layer "F.SilkS") (uuid "note")
        (effects (font (size 1 1) (thickness 0.15))))
      (gr_line (start 0 0) (end 9 0) (stroke (width 0.2) (type solid)) (layer "F.SilkS") (uuid "line"))
      (gr_line (start 0 0) (end 9 0) (stroke (width 0.2) (type solid)) (layer "Edge.Cuts") (uuid "edge")))"#;

    fn prints(board: &str) -> Vec<Print> {
        parse_board(board).unwrap().prints
    }

    fn text(board: &str, id: &str) -> Text {
        let mut prints = prints(board).into_iter();
        let own = prints.find(|print| print.has_id(id));
        own.unwrap().text.unwrap()
    }

    #[test]
    fn a_board_lists_its_texts_and_free_lines_but_not_its_edge() {
        let prints = prints(BOARD);
        let ids = prints.iter().filter_map(|print| print.id.as_deref());
        let ids: Vec<&str> = ids.collect();
        assert_eq!(ids, ["ref", "value", "note", "line"]);
        assert_eq!(prints[0].part.as_deref(), Some("R3"));
        let reference = prints[0].text.as_ref().unwrap();
        assert_eq!(reference.field.as_deref(), Some("Reference"));
        assert_eq!(
            (reference.words.as_str(), reference.is_mirrored),
            ("R3", true)
        );
        assert!((reference.at.x - 31.0).abs() < 1e-9 && (reference.at.y - 18.0).abs() < 1e-9);
        assert_eq!(prints[0].shapes.len(), 1);
        assert!(prints[1].text.as_ref().unwrap().is_hidden && prints[1].shapes.is_empty());
        assert!(prints[3].text.is_none());
    }

    #[test]
    fn a_text_that_the_file_gives_no_id_is_listed_without_one() {
        let prints = prints(&BOARD.replacen(" (uuid \"ref\")", "", 1));
        assert_eq!(prints.len(), 4);
        assert_eq!((&prints[0].id, prints[1].has_id("value")), (&None, true));
        assert_eq!(prints[0].text.as_ref().unwrap().words, "R3");
    }

    #[test]
    fn a_text_gets_the_look_that_was_asked_for_and_nothing_else_changes() {
        let look = Restyle {
            at: Some(Point::new(40.0, 22.0)),
            rotation: Some(180.0),
            height: Some(1.5),
            stroke: Some(0.2),
            is_hidden: Some(true),
        };
        let before = text(BOARD, "ref");
        let after = restyled(BOARD, &[("ref", &look)]).unwrap();
        let (now, wanted) = (text(&after, "ref"), look.on(&before));
        assert!((now.at.x - 40.0).abs() < 1e-6 && (now.at.y - 22.0).abs() < 1e-6);
        assert!((now.width - wanted.width).abs() < 1e-6);
        assert_eq!(
            Text {
                at: wanted.at,
                width: wanted.width,
                ..now
            },
            wanted
        );
        for id in ["value", "note"] {
            assert_eq!(text(&after, id), text(BOARD, id));
        }
        let shown = Restyle {
            is_hidden: Some(false),
            ..Restyle::default()
        };
        let again = restyled(&after, &[("ref", &shown), ("value", &shown)]).unwrap();
        assert!(!text(&again, "ref").is_hidden && !text(&again, "value").is_hidden);
        assert!(!again.contains("hide"));
    }

    #[test]
    fn several_looks_of_one_text_add_up() {
        let hidden = Restyle {
            is_hidden: Some(true),
            ..Restyle::default()
        };
        let moved = Restyle {
            at: Some(Point::new(7.0, 8.0)),
            ..Restyle::default()
        };
        let after = restyled(BOARD, &[("note", &hidden), ("note", &moved)]).unwrap();
        let note = text(&after, "note");
        assert_eq!((note.at, note.is_hidden), (Point::new(7.0, 8.0), true));
        let unknown = restyled(BOARD, &[("nothing", &moved)]).unwrap_err();
        assert!(unknown.to_string().contains("nothing"), "{unknown}");
    }

    #[test]
    fn new_texts_and_lines_read_back_as_they_were_drawn() {
        let text = Text {
            words: "a \"b\"".into(),
            field: None,
            at: Point::new(12.0, 34.5),
            rotation: 90.0,
            height: 1.2,
            width: 1.2,
            stroke: Some(0.18),
            across: Align::Start,
            down: Align::Centre,
            is_mirrored: true,
            is_italic: false,
            has_other_font: false,
            stays_upright: false,
            is_hidden: false,
        };
        let new = NewPrint::Text {
            layer: "B.SilkS".into(),
            text: text.clone(),
        };
        let line = NewPrint::Line {
            layer: "F.SilkS".into(),
            width: 0.15,
            points: vec![
                Point::new(0.0, 0.0),
                Point::new(5.0, 0.0),
                Point::new(5.0, 5.0),
            ],
        };
        let pieces = new.pieces().into_iter().chain(line.pieces());
        let forms: Vec<String> = pieces.map(|piece| print_form("new", &piece)).collect();
        assert_eq!(forms.len(), 3);
        let layers = r#"(layers (0 "F.Cu" signal) (2 "B.Cu" signal))"#;
        let board = format!(
            "(kicad_pcb (version 20241229) {layers} {})",
            forms.join("\n")
        );
        let board = parse_board(&board).unwrap();
        assert_eq!(board.prints[0].text.as_ref(), Some(&text));
        let drawn = line.shapes().into_iter();
        let drawn: Vec<_> = drawn.map(|shape| shape.occupied).collect();
        let read = board.shapes[1..].iter();
        let read: Vec<_> = read.map(|shape| shape.occupied.clone()).collect();
        assert_eq!(read, drawn);
    }
}
