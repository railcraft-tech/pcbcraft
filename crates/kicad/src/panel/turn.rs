//! A board turned by 180° about the corner of its sheet. A turned copy in a panel
//! is made of it like any other copy of the board itself.

use anyhow::{Context, Result};
use pcbcraft_domain::geometry::{Placement, Point};

use crate::draft::{mm, move_footprint};
use crate::form::{Edits, Form};

pub(super) fn turned(text: &str) -> Result<String> {
    let text = &as_drawn(text)?;
    let root = Form::first(text).context("the board has no content")?;
    let mut edits = Edits::default();
    for item in root.children(text) {
        match item.head(text) {
            "footprint" => footprint(text, root, item, &mut edits)?,
            _ => places(text, item, &mut edits),
        }
    }
    Ok(edits.made_in(text))
}

/// KiCad draws a text of a part so that it can be read, whatever its angle is,
/// unless it is unlocked. On a turned board it has to be upside down like
/// everything else, so each gets the angle that it is drawn with.
fn as_drawn(text: &str) -> Result<String> {
    let root = Form::first(text).context("the board has no content")?;
    let mut edits = Edits::default();
    let items = root.children(text).into_iter();
    let parts = items.filter(|item| item.head(text) == "footprint");
    let children = parts.flat_map(|part| part.children(text));
    let is_text = |form: &Form| matches!(form.head(text), "property" | "fp_text");
    for own in children.filter(is_text) {
        let unlocked = own.child(text, "unlocked");
        if unlocked.is_some_and(|own| own.text(text).contains("yes")) {
            continue;
        }
        let Some(at) = own.child(text, "at") else {
            continue;
        };
        if let Some(unlocked) = unlocked {
            edits.remove(text, unlocked);
        }
        if let [x, y, ref angle @ ..] = at.numbers(text)[..] {
            let angle = angle.first().copied().unwrap_or(0.0).rem_euclid(360.0);
            let is_over = angle > 90.0 && angle <= 270.0;
            let angle = if is_over { angle - 180.0 } else { angle };
            let (x, y, angle) = (mm(x), mm(y), mm(angle));
            edits.replace(at, format!("(at {x} {y} {angle})\n\t\t\t(unlocked yes)"));
        }
    }
    Ok(edits.made_in(text))
}

fn footprint(text: &str, root: Form, footprint: Form, edits: &mut Edits) -> Result<()> {
    let children = footprint.children(text);
    let layer = footprint.child(text, "layer");
    let back = layer.is_some_and(|layer| layer.text(text).contains("B.Cu"));
    let place = match footprint.child(text, "transform") {
        Some(form) => {
            let numbers = |name| form.child(text, name).map(|own| own.numbers(text));
            let parts = [numbers("translate"), numbers("rotate")].into_iter();
            parts.flatten().flatten().collect()
        }
        None => {
            let at = footprint.child(text, "at");
            at.map(|at| at.numbers(text)).unwrap_or_default()
        }
    };
    let [x, y, ref angle @ ..] = place[..] else {
        anyhow::bail!("a footprint has no position");
    };
    let to = Placement {
        at: Point::new(-x, -y),
        rotation: over(angle.first().copied()),
        back,
    };
    move_footprint(text, root, footprint, to, edits)?;
    for child in children {
        if child.head(text) == "dimension" {
            places(text, child, edits);
            let shown = child.child(text, "gr_text");
            if let Some(at) = shown.and_then(|shown| shown.child(text, "at")) {
                edits.insert(at.end, "\n\t\t\t\t(unlocked yes)");
            }
        }
    }
    Ok(())
}

fn over(angle: Option<f64>) -> f64 {
    (angle.unwrap_or(0.0) + 180.0).rem_euclid(360.0)
}

/// Every place and angle in an item, however deep.
fn places(text: &str, form: Form, edits: &mut Edits) {
    let head = form.head(text);
    if matches!(head, "gr_text_box" | "table_cell") {
        // Its angle has a form of its own, and none when it is 0.
        let angle = form.child(text, "angle");
        let own = angle.and_then(|own| own.numbers(text).first().copied());
        let new = format!("(angle {})", mm(over(own)));
        match (angle, form.child(text, "layer")) {
            (Some(angle), _) => edits.replace(angle, new),
            (None, Some(layer)) => edits.insert(layer.start, format!("{new}\n\t\t")),
            (None, None) => {}
        }
    }
    let has_angle = matches!(head, "gr_text" | "barcode");
    for child in form.children(text) {
        let numbers = child.numbers(text);
        match (child.head(text), &numbers[..]) {
            (head @ ("xy" | "at" | "start" | "mid" | "end" | "center"), [x, y, more @ ..]) => {
                let angle = more.first().copied();
                let angle = (head == "at" && (has_angle || angle.is_some())).then(|| over(angle));
                let angle = angle.map_or(String::new(), |angle| format!(" {}", mm(angle)));
                edits.replace(child, format!("({head} {} {}{angle})", mm(-x), mm(-y)));
            }
            // KiCad puts the text of a dimension where it can be read. Here it
            // stays at the place and the angle that the file says.
            ("text_position_mode", _) => edits.replace(child, "(text_position_mode 2)"),
            ("keep_text_aligned", _) => edits.replace(child, "(keep_text_aligned no)"),
            // Along one axis, to its positive side.
            ("height", [height, ..]) if is_orthogonal(text, form) => {
                edits.replace(child, format!("(height {})", mm(-height)));
            }
            _ => places(text, child, edits),
        }
    }
}

fn is_orthogonal(text: &str, dimension: Form) -> bool {
    let kind = dimension.child(text, "type");
    kind.is_some_and(|kind| kind.text(text).contains("orthogonal"))
}
