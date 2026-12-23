//! A footprint in the text of a board, turned to the other face of it. KiCad
//! itself turns the parts of an open board. This is for the copy that its DRC
//! checks before that.

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::geometry::opposite_layer;

use crate::draft::mm;
use crate::form::{Edits, Form};
use crate::layout::quoted;

/// How the things in a footprint are turned over. Their places are relative to
/// it, their angles are those on the board.
pub(crate) struct Turn<'a> {
    pub copper_layers: &'a [String],
    /// The rotation of the footprint before and after.
    pub from: f64,
    pub to: f64,
}

/// What pcbcraft does not know how to turn over. A picture that is not where
/// KiCad puts it would make the DRC wrong, so the change is refused.
const UNKNOWN: [&str; 6] = [
    "fp_text_box",
    "table",
    "dimension",
    "image",
    "barcode",
    "padstack",
];
const LAYERS: [&str; 4] = [
    "layer",
    "layers",
    "private_layers",
    "zone_layer_connections",
];
/// These say nothing about places on the board.
const NO_PLACE: [&str; 3] = ["model", "embedded_files", "stroke"];

impl Turn<'_> {
    /// One child of a footprint, except for its position and its zones.
    pub fn child(&self, text: &str, form: Form, edits: &mut Edits) -> Result<()> {
        let head = form.head(text);
        ensure!(
            !UNKNOWN.contains(&head),
            "only KiCad itself turns a part with a {head} to the other side, so this draft is \
             checked when it is applied"
        );
        match head {
            _ if NO_PLACE.contains(&head) => {}
            _ if LAYERS.contains(&head) => self.layers(text, form, edits),
            "pad" => {
                self.at(text, form, 0.0, edits);
                self.children(text, form, edits)?;
            }
            "property" | "fp_text" => self.words(text, form, edits)?,
            // In a pad, by the corner.
            "chamfer" => {
                let turned = form.text(text).replace("top_", "\u{0}");
                let turned = turned
                    .replace("bottom_", "top_")
                    .replace('\u{0}', "bottom_");
                edits.replace(form, turned);
            }
            "tenting" | "covering" | "plugging" => {
                for face in form.children(text) {
                    let other = match face.head(text) {
                        "front" => "back",
                        "back" => "front",
                        _ => continue,
                    };
                    let old = face.text(text);
                    edits.replace(face, old.replacen(face.head(text), other, 1));
                }
            }
            "start" | "mid" | "end" | "center" | "xy" | "offset" | "rect_delta" => {
                mirrored(text, form, edits);
            }
            _ => self.children(text, form, edits)?,
        }
        Ok(())
    }

    fn children(&self, text: &str, form: Form, edits: &mut Edits) -> Result<()> {
        for child in form.children(text) {
            if child.head(text) != "at" {
                self.child(text, child, edits)?;
            } else if form.head(text) != "pad" {
                mirrored(text, child, edits);
            }
        }
        Ok(())
    }

    /// The `at` of something that lies `more` degrees from where the mirror
    /// puts it.
    fn at(&self, text: &str, form: Form, more: f64, edits: &mut Edits) {
        let Some(at) = form.child(text, "at") else {
            return;
        };
        if let [x, y, ref angle @ ..] = at.numbers(text)[..] {
            let own = angle.first().copied().unwrap_or(0.0) - self.from;
            let angle = (self.to + more - own).rem_euclid(360.0);
            let new = format!("(at {} {} {})", mm(x), mm(-y), mm(angle));
            edits.replace(at, new);
        }
    }

    /// A text is mirrored, so that it can be read from the other face. What is
    /// on a layer without a face is only moved.
    fn words(&self, text: &str, form: Form, edits: &mut Edits) -> Result<()> {
        self.at(text, form, 180.0, edits);
        let layer = form.child(text, "layer");
        let layer = layer.and_then(|layer| layer.string(text, 0));
        let has_face = layer.is_some_and(|layer| opposite_layer(&layer, &[]) != layer);
        for child in form.children(text) {
            match child.head(text) {
                "at" => {}
                // KiCad draws the letters anew.
                "render_cache" => edits.remove(text, child),
                "effects" if has_face => mirror_letters(text, child, edits),
                _ => self.child(text, child, edits)?,
            }
        }
        Ok(())
    }

    /// The layers of a zone, whose points are moved on their own.
    pub fn layers_within(&self, text: &str, form: Form, edits: &mut Edits) {
        if LAYERS.contains(&form.head(text)) {
            return self.layers(text, form, edits);
        }
        for child in form.children(text) {
            self.layers_within(text, child, edits);
        }
    }

    fn layers(&self, text: &str, form: Form, edits: &mut Edits) {
        for index in 0.. {
            let (Some(span), Some(layer)) =
                (form.string_span(text, index), form.string(text, index))
            else {
                break;
            };
            let other = opposite_layer(&layer, self.copper_layers);
            if other != layer {
                edits.replace_span(span, quoted(&other));
            }
        }
    }
}

fn mirror_letters(text: &str, effects: Form, edits: &mut Edits) {
    let Some(justify) = effects.child(text, "justify") else {
        edits.insert(effects.end - 1, "(justify mirror)");
        return;
    };
    let old = justify.text(text);
    let new = match old.replace(" mirror", "") {
        plain if plain == "(justify)" => String::new(),
        plain if plain != old => plain,
        _ => old.replacen(')', " mirror)", 1),
    };
    edits.replace(justify, new);
}

/// The second number with the other sign.
fn mirrored(text: &str, form: Form, edits: &mut Edits) {
    if let Some(&(start, end)) = form.number_spans(text).get(1) {
        let y: f64 = text[start..end].parse().expect("it is a number");
        edits.replace_span((start, end), mm(-y));
    }
}

/// The names of the copper layers of a board, from the front to the back.
pub(crate) fn copper_layers(text: &str, root: Form) -> Result<Vec<String>> {
    let Some(table) = root.child(text, "layers") else {
        bail!("the board file has no layers");
    };
    let names = table.children(text).into_iter();
    let names = names.filter_map(|layer| layer.string(text, 0));
    Ok(names.filter(|name| name.ends_with(".Cu")).collect())
}
