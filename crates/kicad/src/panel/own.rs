//! What a panel has beside its copies: the outline, the holes of the tabs, the
//! marks in the rails, and the lines of the V-cuts.

use anyhow::{Context, Result};
use pcbcraft_domain::geometry::{Piece, Point};
use pcbcraft_domain::panel::{Panel, BITE_MM, FIDUCIAL_MASK_MM, FIDUCIAL_MM, TOOLING_MM};

use super::board::EDGE;
use super::template::new_id;
use crate::draft::mm;
use crate::form::Form;
use crate::layout::{laid_out, quoted};

/// What the layer with the V-cuts is called. The export of the Gerbers looks
/// for it.
const V_CUT: &str = "V-Cut";
const LINE_MM: f64 = 0.1;
/// `User.1` to `User.45`, with the numbers 39, 41, and so on.
const USER_LAYERS: usize = 45;
const FIRST_USER: usize = 39;

pub(super) struct UserLayer {
    /// What items call it, whatever name it has for people.
    pub name: String,
    /// To add to the layers of the board, when they do not have it.
    pub entry: Option<String>,
}

pub(super) struct Own {
    pub text: String,
    pub id: String,
}

/// The layer of a board that people call [`V_CUT`].
pub(super) fn named_v_cut(text: &str, root: Form) -> Option<String> {
    let layers = root.child(text, "layers")?.children(text);
    let mut layers = layers.into_iter();
    let found = layers.find(|layer| layer.string(text, 1).as_deref() == Some(V_CUT))?;
    found.string(text, 0)
}

/// The number that a layer has in this file.
pub(super) fn layer_number(text: &str, root: Form, name: &str) -> Option<u32> {
    let layers = root.child(text, "layers")?.children(text);
    let mut layers = layers.into_iter();
    let found = layers.find(|layer| layer.string(text, 0).as_deref() == Some(name))?;
    found.head(text).parse().ok()
}

pub(super) fn v_cut_layer(text: &str, root: Form) -> Result<UserLayer> {
    if let Some(name) = named_v_cut(text, root) {
        return Ok(UserLayer { name, entry: None });
    }
    let layers = root.child(text, "layers");
    let layers = layers.context("the board has no layers")?.children(text);
    let used: Vec<String> = layers
        .iter()
        .filter_map(|own| own.string(text, 0))
        .collect();
    let mut names = (0..USER_LAYERS).map(|index| (index, format!("User.{}", index + 1)));
    let free = names.find(|(_, name)| !used.contains(name));
    let (index, name) =
        free.context("the board uses all layers from User.1 to User.45, and the V-cuts need one")?;
    let id = FIRST_USER + 2 * index;
    let entry = Some(format!("({id} {} user {})", quoted(&name), quoted(V_CUT)));
    Ok(UserLayer { name, entry })
}

/// Those of the two outer copper layers that the board has.
pub(super) fn outer_copper(text: &str, root: Form) -> Vec<String> {
    let layers = root.child(text, "layers");
    let layers = layers.map_or_else(Vec::new, |layers| layers.children(text));
    let names = layers.iter().filter_map(|layer| layer.string(text, 0));
    names
        .filter(|name| matches!(name.as_str(), "F.Cu" | "B.Cu"))
        .collect()
}

/// Each with whether it is a piece of the outline.
pub(super) fn items(
    panel: &Panel,
    v_cut: Option<&str>,
    copper: &[String],
    is_relative: bool,
) -> Vec<(Own, bool)> {
    let mut found: Vec<(Own, bool)> = panel
        .edges
        .iter()
        .enumerate()
        .map(|(index, piece)| (line(piece, EDGE, &format!("edge {index}")), true))
        .collect();
    let mut add = |own: Own| found.push((own, false));
    if let Some(layer) = v_cut {
        for (index, (from, to)) in panel.v_cuts.iter().enumerate() {
            let piece = Piece {
                from: *from,
                to: *to,
                mid: None,
            };
            add(line(&piece, layer, &format!("v-cut {index}")));
            add(label(*from, *to, layer, &format!("v-cut {index} text")));
        }
    }
    let foot = |name: &str, number: usize, at: Point, holes: Vec<String>| {
        footprint(
            name,
            &format!("{name}{}", number + 1),
            at,
            &holes,
            is_relative,
        )
    };
    for (index, tab) in panel.tabs.iter().enumerate() {
        let holes = tab.holes().map(|hole| {
            let by = Point::new(hole.x - tab.at.x, hole.y - tab.at.y);
            hole_pad(by, BITE_MM)
        });
        add(foot("TAB", index, tab.at, holes.collect()));
    }
    for (index, at) in panel.fiducials.iter().enumerate() {
        let pads = copper.iter().map(|layer| fiducial_pad(layer));
        add(foot("FID", index, *at, pads.collect()));
    }
    for (index, at) in panel.tooling.iter().enumerate() {
        let hole = hole_pad(Point::new(0.0, 0.0), TOOLING_MM);
        add(foot("TOOL", index, *at, vec![hole]));
    }
    found
}

fn xy(at: Point) -> String {
    format!("{} {}", mm(at.x), mm(at.y))
}

fn made(form: &str, id: String) -> Own {
    Own {
        text: laid_out(form, 1),
        id,
    }
}

fn line(piece: &Piece, layer: &str, seed: &str) -> Own {
    let id = new_id(&format!("panel {seed}"));
    let (head, mid) = match piece.mid {
        Some(mid) => ("gr_arc", format!("(mid {})", xy(mid))),
        None => ("gr_line", String::new()),
    };
    let form = format!(
        "({head} (start {}) {mid} (end {}) (stroke (width {LINE_MM}) (type solid)) (layer {}) (uuid {}))",
        xy(piece.from),
        xy(piece.to),
        quoted(layer),
        quoted(&id)
    );
    made(&form, id)
}

/// Says beside the panel what a line is.
fn label(from: Point, to: Point, layer: &str, seed: &str) -> Own {
    let id = new_id(&format!("panel {seed}"));
    let is_level = from.y == to.y;
    let (at, angle) = match is_level {
        true => (Point::new(to.x + 1.0, to.y), 0),
        false => (Point::new(from.x, from.y - 1.0), 90),
    };
    let form = format!(
        "(gr_text \"V-CUT\" (at {} {angle}) (layer {}) (uuid {}) (effects (font (size 1 1) (thickness 0.15)) (justify left)))",
        xy(at),
        quoted(layer),
        quoted(&id)
    );
    made(&form, id)
}

fn hole_pad(at: Point, size: f64) -> String {
    format!(
        "(pad \"\" np_thru_hole circle (at {}) (size {size} {size}) (drill {size}) (layers \"*.Cu\" \"*.Mask\")",
        xy(at)
    )
}

fn fiducial_pad(copper: &str) -> String {
    let mask = copper.replace(".Cu", ".Mask");
    let margin = mm((FIDUCIAL_MASK_MM - FIDUCIAL_MM) / 2.0);
    format!(
        "(pad \"\" smd circle (at 0 0) (size {FIDUCIAL_MM} {FIDUCIAL_MM}) (property pad_prop_fiducial_glob) (layers {} {}) (solder_mask_margin {margin})",
        quoted(copper),
        quoted(&mask)
    )
}

/// `pads` are without their ids and the last parenthesis.
fn footprint(kind: &str, name: &str, at: Point, pads: &[String], is_relative: bool) -> Own {
    let id = new_id(&format!("panel {name}"));
    let place = match is_relative {
        true => format!("(transform (translate {}) (rotate 0) (scale 1 1))", xy(at)),
        false => format!("(at {})", xy(at)),
    };
    let field = |key: &str, value: &str| {
        let id = new_id(&format!("panel {name} {key}"));
        format!(
            "(property {} {} (at 0 0 0) (layer \"F.Fab\") (hide yes) (uuid {}) (effects (font (size 1 1) (thickness 0.15))))",
            quoted(key),
            quoted(value),
            quoted(&id)
        )
    };
    let pads = pads.iter().enumerate().map(|(index, pad)| {
        let id = new_id(&format!("panel {name} pad {index}"));
        format!("{pad} (uuid {}))", quoted(&id))
    });
    let form = format!(
        "(footprint {} (layer \"F.Cu\") (uuid {}) {place} {} {} (attr exclude_from_pos_files exclude_from_bom allow_missing_courtyard) {} (embedded_fonts no))",
        quoted(&format!("pcbcraft:{kind}")),
        quoted(&id),
        field("Reference", name),
        field("Value", kind),
        pads.collect::<String>()
    );
    made(&form, id)
}
