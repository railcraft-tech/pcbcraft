//! Texts and lines beside the copper: what the board has, and what a draft
//! changes about them.

use std::sync::Arc;

use pcbcraft_domain::geometry::{
    filled_separation, is_below, is_print_layer, outline_window, BoardGeometry, Change,
    GeometryError, NewPrint, Outline, Placement, Point, Print, PrintChange, Restyle, Shape, Source,
    Text,
};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::schematic::Align;
use serde::Deserialize;
use serde_json::{json, Value};

use super::bodies::body_boxes;
use super::check::close;
use super::draft::{point_json, Draft};
use super::dump::{point_from_json, round_mm};
use super::shapes::window_json;

/// Where a new text or line goes when nothing is said.
const SILKSCREEN: &str = "F.SilkS";
/// KiCad's letters for the silkscreen, with a stroke that every fabricator
/// prints.
const HEIGHT_MM: f64 = 1.0;
const STROKE_MM: f64 = 0.15;

const ALIGNS: [(&str, Align); 3] = [
    ("left", Align::Start),
    ("center", Align::Centre),
    ("right", Align::End),
];

/// A new text. What is left out is as usual on a silkscreen.
#[derive(Debug, Clone, Default)]
pub struct TextOptions {
    pub layer: Option<String>,
    pub rotation: Option<f64>,
    pub height: Option<f64>,
    pub stroke: Option<f64>,
    /// `left`, `center`, or `right` of the text is at its place.
    pub align: Option<String>,
}

/// How a text is to change, as a script or a list of changes writes it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextLook {
    pub at: Option<Value>,
    pub rotation: Option<f64>,
    pub height: Option<f64>,
    pub stroke: Option<f64>,
    pub hidden: Option<bool>,
}

impl TextLook {
    pub fn restyle(&self) -> Result<Restyle, GeometryError> {
        Ok(Restyle {
            at: self.at.as_ref().map(point_from_json).transpose()?,
            rotation: self.rotation,
            height: self.height,
            stroke: self.stroke,
            is_hidden: self.hidden,
        })
    }
}

/// Which texts of a board to list. An empty filter lists all.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextFilter {
    pub layer: Option<String>,
    pub r#ref: Option<String>,
    pub hidden: Option<bool>,
}

/// The texts of a board, as [`text_json`] writes each.
pub fn texts(board: &BoardGeometry, filter: &TextFilter) -> Result<Vec<Value>, GeometryError> {
    if let Some(part) = &filter.r#ref {
        if !board.footprints.iter().any(|own| own.reference == *part) {
            return Err(board.no_symbol(part));
        }
    }
    if let Some(layer) = &filter.layer {
        print_layer(layer)?;
    }
    let is = |wanted: &Option<String>, own: Option<&String>| match wanted {
        Some(wanted) => own == Some(wanted),
        None => true,
    };
    let prints = board.prints.iter().filter(|print| {
        is(&filter.layer, Some(&print.layer)) && is(&filter.r#ref, print.part.as_ref())
    });
    let texts = prints.filter_map(|print| Some((print, print.text.as_ref()?)));
    let texts = texts.filter(|(_, text)| {
        let hidden = filter.hidden;
        hidden.is_none_or(|hidden| text.is_hidden == hidden)
    });
    Ok(texts.map(|(print, text)| text_json(print, text)).collect())
}

fn text_json(print: &Print, text: &Text) -> Value {
    let mut value = look_json(&print.layer, text);
    value["textId"] = json!(print.id);
    value["ref"] = json!(print.part);
    value["field"] = json!(text.field);
    value["locked"] = json!(print.locked);
    value
}

fn look_json(layer: &str, text: &Text) -> Value {
    let align = ALIGNS.iter().find(|(_, align)| *align == text.across);
    json!({
        "text": text.words,
        "layer": layer,
        "at": point_json(text.at),
        "rotation": round_mm(text.rotation),
        "height": text.height,
        "stroke": text.stroke,
        "align": align.map(|(name, _)| name),
        "hidden": text.is_hidden,
        "window": window_json(outline_window(&text.outline())),
    })
}

fn print_layer(layer: &str) -> Result<(), GeometryError> {
    if is_print_layer(layer) {
        return Ok(());
    }
    Err(GeometryError::Unknown(format!(
        "texts and lines go on F.SilkS, B.SilkS, F.Fab, B.Fab, or a layer for notes such as \
         Cmts.User, not on {layer}"
    )))
}

fn positive(what: &str, mm: f64) -> Result<f64, GeometryError> {
    if mm.is_finite() && mm > 0.0 {
        return Ok(mm);
    }
    Err(GeometryError::BadLength(format!("{what} {mm}")))
}

impl Draft {
    /// Print a new text on the board. It breaks no rule, so it is added in any
    /// case, and `covers` says what is in its way.
    pub fn print_text(
        &mut self,
        words: &str,
        at: Point,
        options: &TextOptions,
    ) -> Result<Value, GeometryError> {
        let layer = options.layer.as_deref().unwrap_or(SILKSCREEN);
        print_layer(layer)?;
        if words.trim().is_empty() {
            return Err(GeometryError::Unknown("the text is empty".into()));
        }
        let height = positive("text height", options.height.unwrap_or(HEIGHT_MM))?;
        let stroke = height.min(HEIGHT_MM) * STROKE_MM;
        let align = options.align.as_deref().unwrap_or("center");
        let across = ALIGNS.iter().find(|(name, _)| *name == align);
        let (_, across) = across.ok_or_else(|| {
            let names = ALIGNS.map(|(name, _)| name);
            GeometryError::Unknown(unknown("alignment", align, &names))
        })?;
        let text = Text {
            words: words.into(),
            field: None,
            at,
            rotation: options.rotation.unwrap_or(0.0).rem_euclid(360.0),
            height,
            width: height,
            stroke: Some(positive("text stroke", options.stroke.unwrap_or(stroke))?),
            across: *across,
            down: Align::Centre,
            is_mirrored: layer.starts_with("B."),
            is_italic: false,
            has_other_font: false,
            stays_upright: false,
            is_hidden: false,
        };
        let layer = layer.into();
        Ok(self.put_print(PrintChange::Add(NewPrint::Text { layer, text })))
    }

    /// Print straight lines through `points`.
    pub fn print_line(
        &mut self,
        points: &[Point],
        layer: Option<&str>,
        width: Option<f64>,
    ) -> Result<Value, GeometryError> {
        let layer = layer.unwrap_or(SILKSCREEN);
        print_layer(layer)?;
        if points.windows(2).all(|ends| ends[0] == ends[1]) {
            return Err(GeometryError::BadOutline(
                "a line needs two different points".into(),
            ));
        }
        Ok(self.put_print(PrintChange::Add(NewPrint::Line {
            layer: layer.into(),
            width: positive("line width", width.unwrap_or(STROKE_MM))?,
            points: points.to_vec(),
        })))
    }

    /// Move, turn, resize, hide, or show a text of the board. `which` is its id,
    /// or a field of a part such as `R1.Reference`. A text of a part goes along
    /// when the part moves, before or after this.
    pub fn restyle(&mut self, which: &str, look: Restyle) -> Result<Value, GeometryError> {
        if look.is_empty() {
            return Err(GeometryError::Unknown(
                "say what changes: at, rotation, height, stroke, or hidden".into(),
            ));
        }
        for (what, mm) in [("text height", look.height), ("text stroke", look.stroke)] {
            mm.map_or(Ok(0.0), |mm| positive(what, mm))?;
        }
        let print = self.text_named(which)?;
        let id = print.id.clone().ok_or_else(|| without_id(which, print))?;
        let look = match &print.part {
            Some(part) => at_home(
                print,
                look,
                self.footprint(part)?.placement(),
                self.home(part),
            ),
            None => look,
        };
        Ok(self.put_print(PrintChange::Restyle { id, look }))
    }

    /// Take texts and lines away that belong to no part.
    pub fn erase(&mut self, ids: &[String]) -> Result<Value, GeometryError> {
        if ids.is_empty() {
            return Err(GeometryError::Unknown(
                "name the ids of the texts and lines to erase".into(),
            ));
        }
        for id in ids {
            let print = self.print_with(id)?;
            if let Some(part) = &print.part {
                return Err(GeometryError::Unknown(format!(
                    "{id} is a text of {part}. Hide it with set_text"
                )));
            }
        }
        let ids = ids.to_vec();
        Ok(self.put_print(PrintChange::Erase { ids }))
    }

    pub(super) fn put_print(&mut self, change: PrintChange) -> Value {
        let id = self.put(Change::Print(change.clone()));
        let mut answer = self.print_json(id, &change);
        answer["ok"] = json!(true);
        answer["added"] = json!(true);
        answer
    }

    fn print_json(&self, id: u32, change: &PrintChange) -> Value {
        let mut value = change_json(self, change);
        value["id"] = json!(id);
        value["covers"] = json!(self.covered_by(id, change));
        value
    }

    /// A text or a line as the board file has it.
    pub(crate) fn print_of_board(&self, id: &str) -> Result<&Print, GeometryError> {
        let print = self.base.prints.iter().find(|print| print.has_id(id));
        print.ok_or_else(|| GeometryError::Unknown(format!("the board has no text or line {id}")))
    }

    /// Every change of what is printed, with what lies there.
    pub(super) fn prints_json(&self) -> Vec<Value> {
        let changes = self.print_changes();
        changes
            .map(|(id, change)| self.print_json(id, change))
            .collect()
    }

    /// The shapes of a change: those that the board file has, and those that
    /// are printed now, texts with their words.
    pub(super) fn print_shapes(
        &self,
        id: u32,
        change: &PrintChange,
    ) -> (Vec<&Shape>, Vec<(Shape, Option<String>)>) {
        if let PrintChange::Add(new) = change {
            let words = match new {
                NewPrint::Text { text, .. } => Some(text.words.clone()),
                NewPrint::Line { .. } => None,
            };
            let shapes = new.shapes().into_iter();
            return (Vec::new(), shapes.map(|own| (own, words.clone())).collect());
        }
        let ids = ids_of(change);
        let old = self.base.prints.iter().filter(|own| is_among(own, ids));
        let old = old.flat_map(|own| &self.base.shapes[own.shapes.clone()]);
        let now = self.board.prints.iter();
        let now = now.filter(|own| is_among(own, ids) && self.changed_by(own) == Some(id));
        let now =
            now.filter_map(|own| Some((own.shape()?, Some(own.text.as_ref()?.words.clone()))));
        (old.collect(), now.collect())
    }

    /// A text by its id, or by its part and its field.
    fn text_named(&self, which: &str) -> Result<&Print, GeometryError> {
        let of_part = |print: &&Print| {
            let field = print.text.as_ref().and_then(|text| text.field.as_ref());
            let named = print.part.as_ref().zip(field);
            named.is_some_and(|(part, field)| which == format!("{part}.{field}"))
        };
        let mut found = self.board.prints.iter().filter(of_part);
        match (found.next(), found.next()) {
            (Some(print), None) => return Ok(print),
            (Some(_), Some(_)) => {
                return Err(GeometryError::Unknown(format!(
                    "several texts are {which}, so name one by its id"
                )))
            }
            _ => {}
        }
        let print = self.print_with(which)?;
        if print.text.is_none() {
            return Err(GeometryError::Unknown(format!(
                "{which} is a line. Erase it, and draw another"
            )));
        }
        Ok(print)
    }

    fn print_with(&self, id: &str) -> Result<&Print, GeometryError> {
        let print = self.board.prints.iter().find(|print| print.has_id(id));
        print.ok_or_else(|| {
            GeometryError::Unknown(format!(
                "the board has no text or line '{id}'. A text of a part is named as \
                 R1.Reference, and b.texts() and b.shapes(#{{ layer: \"F.SilkS\" }}) have the ids"
            ))
        })
    }

    fn print_changes(&self) -> impl Iterator<Item = (u32, &PrintChange)> {
        self.items.iter().filter_map(|item| match &item.change {
            Change::Print(change) => Some((item.id, change)),
            _ => None,
        })
    }

    /// Bring what is printed in line with the parts and the changes, after one
    /// of them was made.
    pub(super) fn settle_prints(&mut self) {
        let base = Arc::clone(&self.base);
        // Texts that the board hides have no place among its shapes, so what
        // is shown of them stands behind it.
        let first = base.shapes.len();
        let is_shown = |owner: &u32| {
            let mut changes = self.print_changes();
            changes.any(|(id, change)| id == *owner && !matches!(change, PrintChange::Add(_)))
        };
        let shown = (0..self.owners.len()).filter(|&index| is_shown(&self.owners[index]));
        for index in shown.collect::<Vec<_>>().into_iter().rev() {
            self.owners.remove(index);
            self.board_mut().remove_shape(first + index);
        }
        let mut prints = Vec::with_capacity(base.prints.len());
        for own in &base.prints {
            let changed = self.changed_by(own);
            let now = self.print_now(own);
            if let Some(change) = changed {
                let mut shape = now.as_ref().and_then(Print::shape);
                let board = self.board_mut();
                for index in own.shapes.clone() {
                    match shape.take() {
                        Some(shape) => board.replace_shape(index, shape),
                        None => board.blank_shape(index),
                    }
                }
                if let Some(shape) = shape {
                    board.push_shape(shape);
                    self.owners.push(change);
                }
            } else if let Some(now) = now.as_ref().filter(|now| *now != own) {
                self.redraw(now);
            }
            prints.extend(now);
        }
        self.board_mut().prints = prints;
    }

    /// Draw a text of a part that went elsewhere. It did not just turn with the
    /// part, because KiCad keeps it upright.
    fn redraw(&mut self, print: &Print) {
        if let Some(shape) = print.shape() {
            for index in print.shapes.clone() {
                self.board_mut().replace_shape(index, shape.clone());
            }
        }
    }

    /// The last change that is about a text or a line.
    fn changed_by(&self, print: &Print) -> Option<u32> {
        let changes = self.print_changes();
        let about = changes.filter(|(_, change)| is_among(print, ids_of(change)));
        about.map(|(change, _)| change).last()
    }

    /// A text or a line of the board file as the draft has it, or nothing when
    /// it is erased.
    fn print_now(&self, own: &Print) -> Option<Print> {
        let mut print = own.clone();
        for (_, change) in self.print_changes() {
            match change {
                PrintChange::Restyle { id, look } if own.has_id(id) => {
                    print.text = print.text.as_ref().map(|text| look.on(text));
                }
                PrintChange::Erase { ids } if is_among(own, ids) => return None,
                _ => {}
            }
        }
        let place = own.part.as_ref();
        let place = place.and_then(|part| Some((part, self.footprint(part).ok()?.placement())));
        Some(match place {
            Some((part, now)) => print.moved(self.home(part), now),
            None => print,
        })
    }

    /// Put texts and lines back as the board file has them, after the change
    /// about them is gone.
    pub(super) fn restore_prints(&mut self, change: &PrintChange) {
        let base = Arc::clone(&self.base);
        let ids = ids_of(change);
        for own in base.prints.iter().filter(|own| is_among(own, ids)) {
            let now = own.part.as_ref();
            let now = now.and_then(|part| Some((part, self.footprint(part).ok()?.placement())));
            match now {
                Some((part, now)) => self.place_part(part, now),
                None => {
                    let board = self.board_mut();
                    for index in own.shapes.clone() {
                        board.replace_shape(index, base.shapes[index].clone());
                    }
                }
            }
        }
        self.settle_prints();
    }

    /// Move the texts of a part with it.
    pub(super) fn move_prints(&mut self, reference: &str, home: Placement, to: Placement) {
        if self.print_changes().next().is_some() {
            return self.settle_prints();
        }
        let base = Arc::clone(&self.base);
        for (index, print) in base.prints.iter().enumerate() {
            if print.part.as_deref() == Some(reference) {
                let moved = print.moved(home, to);
                self.redraw(&moved);
                self.board_mut().prints[index] = moved;
            }
        }
    }

    /// What a changed text or a new line is printed on or too near to, and the
    /// parts that hide it. A text that stays where the footprint has it may be
    /// near the lines of the same footprint.
    fn covered_by(&self, id: u32, change: &PrintChange) -> Vec<Value> {
        let shapes = self.print_shapes(id, change).1;
        let outlines = shapes.iter();
        let outlines = outlines.map(|(shape, _)| (shape.layer.as_str(), &shape.occupied));
        let outlines: Vec<(&str, &Outline)> = outlines.collect();
        // Another change may have moved it before this one.
        let mut looks = self.print_changes().filter_map(|(_, own)| match own {
            PrintChange::Restyle { look, .. } if ids_of(own) == ids_of(change) => Some(look),
            _ => None,
        });
        let is_moved =
            |look: &Restyle| look.at.is_some() || look.rotation.is_some() || look.height.is_some();
        let is_restyled = matches!(change, PrintChange::Restyle { .. });
        let is_at_home = is_restyled && !looks.any(is_moved);
        let prints = self.board.prints.iter();
        let own = prints.filter(|print| is_among(print, ids_of(change)));
        let own: Vec<&Print> = own.collect();
        let first = self.base.shapes.len();
        let is_own = |index: usize, other: &Shape| {
            let is_line = other.source == Source::Graphic && other.text_height_mm.is_none();
            (index >= first && self.owners[index - first] == id)
                || own.iter().any(|own| {
                    let is_of_part = own.part.is_some() && own.part == other.reference;
                    own.shapes.contains(&index) || (is_at_home && is_line && is_of_part)
                })
        };
        let least = self.rules().min_silk_clearance;
        let mut found = covered(&self.board, outlines.iter().copied(), least, is_own);
        found.extend(hidden_by(&self.board, &outlines));
        found
    }

    /// Texts and lines of other parts, or of none, that a part lies on.
    pub(super) fn prints_below(&self, reference: &str) -> Vec<Value> {
        let own = self.part_shapes(reference);
        let own = own.filter(|shape| matches!(shape.source, Source::Pad | Source::Courtyard));
        let own = own.map(|shape| (shape.layer.as_str(), &shape.occupied));
        prints_under(&self.board, own, &[reference.to_string()])
    }
}

fn ids_of(change: &PrintChange) -> &[String] {
    match change {
        PrintChange::Add(_) => &[],
        PrintChange::Restyle { id, .. } => std::slice::from_ref(id),
        PrintChange::Erase { ids } => ids,
    }
}

fn is_among(print: &Print, ids: &[String]) -> bool {
    print.id.as_ref().is_some_and(|id| ids.contains(id))
}

/// Why a text cannot be changed that the file gives no id, and what helps.
fn without_id(which: &str, print: &Print) -> GeometryError {
    let way = match &print.part {
        Some(part) => format!(
            "`pcbcraft kicad update-pcb --refresh {part} --apply` gives one to every text of \
             {part}. So does KiCad when it saves the board"
        ),
        None => "KiCad gives it one when it saves the board".into(),
    };
    GeometryError::Unknown(format!(
        "{which} has no id in the board file, so it cannot be changed. {way}"
    ))
}

/// A look with its place where it is while the part lies at `home`.
fn at_home(print: &Print, look: Restyle, now: Placement, home: Placement) -> Restyle {
    let text = print.text.as_ref().expect("it is a text");
    let wanted = Print {
        text: Some(look.on(text)),
        ..print.clone()
    };
    let wanted = wanted.moved(now, home).text.expect("it is a text");
    Restyle {
        at: look.at.map(|_| wanted.at),
        rotation: look.rotation.map(|_| wanted.rotation),
        ..look
    }
}

/// What lies where the outlines are printed, each with its layer, or nearer
/// than `least`: openings of pads, holes, and other things that are printed.
/// Beside the hole of a via there is solder mask, so only the hole itself
/// counts. `is_own` says which shapes do not.
fn covered<'a>(
    board: &BoardGeometry,
    outlines: impl IntoIterator<Item = (&'a str, &'a Outline)>,
    least: f64,
    is_own: impl Fn(usize, &Shape) -> bool,
) -> Vec<Value> {
    let mut found: Vec<Value> = Vec::new();
    for (layer, outline) in outlines {
        let window = outline_window(outline);
        for (index, other) in board.shapes.iter().enumerate() {
            let is_via = other.source == Source::Hole && other.pad_form.is_none();
            let least = if is_via { 0.0 } else { least };
            let opening = other.mask_expansion_mm.max(0.0);
            let is_near = close(board, index, window, least + opening);
            if !is_near || is_own(index, other) || !shares_face(layer, other) {
                continue;
            }
            let gap = filled_separation(outline, &other.occupied).distance - opening;
            if gap > 0.0 && !is_below(gap, least) {
                continue;
            }
            let entry = json!({
                "what": match other.source {
                    Source::Graphic if other.text_height_mm.is_some() => "text",
                    Source::Graphic => "line",
                    source => source.as_str(),
                },
                "ref": other.reference,
                "pad": other.pad,
                "text": text_at(board, index),
                "at": point_json(outline_window(&other.occupied).center()),
                "gapMm": round_mm(gap.max(0.0)),
            });
            if !found.contains(&entry) {
                found.push(entry);
            }
        }
    }
    found
}

/// The parts that stand on what is printed on the silkscreen, so that nobody
/// can read it once they are on the board.
fn hidden_by(board: &BoardGeometry, outlines: &[(&str, &Outline)]) -> Vec<Value> {
    let faces = [("F.SilkS", false), ("B.SilkS", true)];
    let printed = outlines.iter().filter_map(|(layer, outline)| {
        let (_, is_back) = faces.iter().find(|(own, _)| own == layer)?;
        Some((*is_back, *outline))
    });
    let printed: Vec<(bool, &Outline)> = printed.collect();
    let bodies = match printed.is_empty() {
        true => Vec::new(),
        false => body_boxes(board),
    };
    let on_it = bodies.into_iter().filter(|(_, is_back, body)| {
        let mut printed = printed.iter().filter(|own| own.0 == *is_back);
        printed.any(|(_, outline)| filled_separation(outline, body).distance <= 0.0)
    });
    let told = on_it.map(|(reference, _, body)| {
        json!({
            "what": "body",
            "ref": reference,
            "pad": null,
            "text": null,
            "at": point_json(outline_window(&body).center()),
            "gapMm": 0.0,
        })
    });
    told.collect()
}

/// The texts and lines of the silkscreen that a part would lie on, without
/// those of the parts in `ignore`.
pub(super) fn prints_under<'a>(
    board: &BoardGeometry,
    part: impl IntoIterator<Item = (&'a str, &'a Outline)>,
    ignore: &[String],
) -> Vec<Value> {
    covered(board, part, 0.0, |_, other| {
        let own = other.reference.as_ref();
        other.source != Source::Graphic || own.is_some_and(|own| ignore.contains(own))
    })
}

/// Whether something on the silkscreen meets the other on the same face of the
/// board. Holes go through both.
fn shares_face(layer: &str, other: &Shape) -> bool {
    let face = |layer: &str| layer.split_once('.').map(|(face, _)| face.to_string());
    let same = face(layer) == face(&other.layer);
    match other.source {
        Source::Pad => same,
        Source::Hole => true,
        Source::Graphic => same && other.layer.ends_with(".SilkS"),
        _ => false,
    }
}

fn text_at(board: &BoardGeometry, index: usize) -> Option<&str> {
    let text = board.print_with(index)?.text.as_ref()?;
    Some(&text.words)
}

/// A change as `Draft.items` lists it.
pub(super) fn change_json(draft: &Draft, change: &PrintChange) -> Value {
    match change {
        PrintChange::Add(NewPrint::Text { layer, text }) => {
            let mut value = look_json(layer, text);
            value["kind"] = json!("text");
            value.as_object_mut().map(|value| value.remove("hidden"));
            value
        }
        PrintChange::Add(NewPrint::Line {
            layer,
            width,
            points,
        }) => json!({
            "kind": "line",
            "layer": layer,
            "width": width,
            "points": points.iter().map(|point| point_json(*point)).collect::<Vec<_>>(),
        }),
        PrintChange::Restyle { id, look } => {
            let print = draft.board.prints.iter().find(|print| print.has_id(id));
            let print = print.or_else(|| draft.base.prints.iter().find(|print| print.has_id(id)));
            let mut value = json!({"kind": "set_text", "textId": id});
            let Some((print, text)) = print.and_then(|own| Some((own, own.text.as_ref()?))) else {
                return value;
            };
            value["ref"] = json!(print.part);
            value["field"] = json!(text.field);
            value["text"] = json!(text.words);
            // As it stands now, wherever its part went.
            if look.at.is_some() {
                value["at"] = point_json(text.at);
            }
            if look.rotation.is_some() {
                value["rotation"] = json!(round_mm(text.rotation));
            }
            for (key, own) in [("height", look.height), ("stroke", look.stroke)] {
                if let Some(own) = own {
                    value[key] = json!(own);
                }
            }
            if let Some(hidden) = look.is_hidden {
                value["hidden"] = json!(hidden);
            }
            value
        }
        PrintChange::Erase { ids } => json!({"kind": "erase", "ids": ids}),
    }
}

#[cfg(test)]
mod tests {
    use super::super::draft::MoveTo;
    use super::super::free::{free_json, Fit, FreeOptions};
    use super::super::samples;
    use super::*;
    use pcbcraft_domain::geometry::ClearanceRules;

    fn text(words: &str, field: Option<&str>, at: Point) -> Text {
        Text {
            words: words.into(),
            field: field.map(String::from),
            at,
            rotation: 0.0,
            height: 1.0,
            width: 1.0,
            stroke: Some(0.15),
            across: Align::Centre,
            down: Align::Centre,
            is_mirrored: false,
            is_italic: false,
            has_other_font: false,
            stays_upright: false,
            is_hidden: false,
        }
    }

    /// The board of the other drafts, with a hidden value and a reference that
    /// R1 has, a note, and a line.
    fn draft() -> Draft {
        let plain = samples::draft();
        let mut board = BoardGeometry::clone(plain.board());
        let home = plain.home("R1").at;
        let mut add = |id: &str, part: Option<&str>, text: Text| {
            let mut print = Print {
                id: Some(id.into()),
                layer: SILKSCREEN.into(),
                part: part.map(String::from),
                locked: false,
                shapes: board.shapes.len()..board.shapes.len(),
                text: Some(text),
            };
            if let Some(shape) = print.shape() {
                board.shapes.push(shape);
                print.shapes.end += 1;
            }
            board.prints.push(print);
        };
        let above = Point::new(home.x, home.y - 2.0);
        add("ref", Some("R1"), text("R1", Some("Reference"), above));
        let mut value = text("10k", Some("Value"), home);
        value.is_hidden = true;
        add("value", Some("R1"), value);
        add("note", None, text("Memory", None, Point::new(0.0, -6.0)));
        let line = NewPrint::Line {
            layer: SILKSCREEN.into(),
            width: 0.15,
            points: vec![Point::new(-3.0, -8.0), Point::new(3.0, -8.0)],
        };
        let first = board.shapes.len();
        board.shapes.extend(line.shapes());
        board.prints.push(Print {
            id: Some("line".into()),
            layer: SILKSCREEN.into(),
            part: None,
            locked: false,
            shapes: first..first + 1,
            text: None,
        });
        board.windows = Default::default();
        Draft::new(Arc::new(board), Arc::clone(plain.rules()))
    }

    fn hidden(is_hidden: bool) -> Restyle {
        Restyle {
            is_hidden: Some(is_hidden),
            ..Restyle::default()
        }
    }

    fn at(x: f64, y: f64) -> Restyle {
        Restyle {
            at: Some(Point::new(x, y)),
            ..Restyle::default()
        }
    }

    /// How many shapes the words of a text have on the board.
    fn seen(draft: &Draft, layer: &str) -> usize {
        let board = draft.as_board();
        let texts = board.shapes.iter();
        let texts = texts.filter(|shape| shape.text_height_mm.is_some() && shape.layer == layer);
        texts.count()
    }

    fn place(draft: &Draft, id: &str) -> Point {
        draft.print_with(id).unwrap().text.as_ref().unwrap().at
    }

    #[test]
    fn a_text_is_hidden_and_shown_and_every_change_can_be_taken_back() {
        let mut draft = draft();
        let before = draft.as_board();
        let own = draft.restyle("R1.Reference", hidden(true)).unwrap();
        assert_eq!(
            (&own["textId"], &own["hidden"]),
            (&json!("ref"), &json!(true))
        );
        assert_eq!(seen(&draft, SILKSCREEN), 1);
        draft.restyle("R1.Value", hidden(false)).unwrap();
        assert_eq!(seen(&draft, SILKSCREEN), 2);
        draft.restyle("value", at(5.0, 5.0)).unwrap();
        assert_eq!(seen(&draft, SILKSCREEN), 2);
        for _ in 0..3 {
            draft.undo().unwrap();
        }
        assert_eq!(draft.as_board(), before);
    }

    #[test]
    fn a_text_without_an_id_is_listed_and_the_error_says_what_gives_it_one() {
        let whole = draft();
        let mut board = BoardGeometry::clone(&whole.board);
        for print in &mut board.prints {
            print.id = None;
        }
        let mut draft = Draft::new(Arc::new(board), Arc::clone(whole.rules()));
        let own = TextFilter {
            r#ref: Some("R1".into()),
            ..TextFilter::default()
        };
        let listed = texts(&draft.board, &own).unwrap();
        let listed = listed
            .iter()
            .map(|own| json!([own["field"], own["textId"]]));
        let expected = json!([["Reference", null], ["Value", null]]);
        assert_eq!(listed.collect::<Value>(), expected);
        let refused = draft.restyle("R1.Reference", hidden(true)).unwrap_err();
        let refused = refused.to_string();
        assert!(refused.contains("R1.Reference has no id"), "{refused}");
        assert!(refused.contains("--refresh R1 --apply"), "{refused}");
        // It still goes along with its part.
        let before = draft.board.prints[0].text.clone().unwrap().at;
        let home = draft.home("R1").at;
        let to = MoveTo::at(Point::new(home.x + 40.0, home.y));
        draft.move_part("R1", to, true).unwrap();
        let after = draft.board.prints[0].text.clone().unwrap().at;
        assert!((after.x - before.x - 40.0).abs() < 1e-9, "{after:?}");
    }

    #[test]
    fn a_text_goes_along_with_its_part_whichever_changes_first() {
        let to = |draft: &Draft| {
            let home = draft.home("R1").at;
            MoveTo::at(Point::new(home.x + 40.0, home.y)).rotated(90.0)
        };
        let (mut first, mut last) = (draft(), draft());
        let home = first.home("R1").at;
        first.restyle("ref", at(home.x + 1.0, home.y)).unwrap();
        first.move_part("R1", to(&first), true).unwrap();
        // A quarter turn puts what was on the right above the part.
        let wanted = Point::new(home.x + 40.0, home.y - 1.0);
        let is_there = |draft: &Draft| {
            let own = place(draft, "ref");
            (own.x - wanted.x).abs() < 1e-9 && (own.y - wanted.y).abs() < 1e-9
        };
        assert!(is_there(&first), "{:?}", place(&first, "ref"));
        last.move_part("R1", to(&last), true).unwrap();
        last.restyle(
            "ref",
            Restyle {
                at: Some(wanted),
                ..Restyle::default()
            },
        )
        .unwrap();
        assert!(is_there(&last));
        let looks = |draft: &Draft| draft.print_with("ref").unwrap().clone();
        assert_eq!(looks(&first).text.unwrap().rotation, 90.0);
        // Taken back, the part has its text where the board file has it.
        last.undo().unwrap();
        last.undo().unwrap();
        assert_eq!(last.as_board(), draft().as_board());
    }

    #[test]
    fn a_new_text_says_what_it_would_cover() {
        let mut draft = draft();
        let pads = draft.board.shapes.iter();
        let pad = pads
            .clone()
            .find(|shape| shape.source == Source::Pad && shape.layer == "F.Cu");
        let on_pad = outline_window(&pad.unwrap().occupied).center();
        let answer = draft
            .print_text("GND", on_pad, &TextOptions::default())
            .unwrap();
        assert_eq!(answer["covers"][0]["what"], "pad", "{answer}");
        let on_note = draft
            .print_text("SD", Point::new(0.0, -5.8), &TextOptions::default())
            .unwrap();
        assert_eq!(on_note["covers"][0]["text"], "Memory", "{on_note}");
        let back = TextOptions {
            layer: Some("B.SilkS".into()),
            ..TextOptions::default()
        };
        let other_face = draft
            .print_text("SD", Point::new(0.0, -5.8), &back)
            .unwrap();
        assert_eq!(other_face["covers"], json!([]));
        assert_eq!(
            draft.summary(None).unwrap()["prints"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }

    /// What `covers` names of a text at a place, each with its gap.
    fn names(answer: &Value) -> Vec<(String, f64)> {
        let covers = answer["covers"].as_array().unwrap().iter();
        let names = covers.map(|own| {
            let what = own["what"].as_str().unwrap();
            let of = own["ref"].as_str().or(own["text"].as_str());
            let name = format!("{what} {}", of.unwrap_or("-"));
            (name, own["gapMm"].as_f64().unwrap())
        });
        names.collect()
    }

    /// The draft of these tests, where R1 is drawn as a box below its pads, and
    /// the board asks for a distance between the prints.
    fn with_drawing(layer: &str, least: f64) -> Draft {
        let plain = draft();
        let mut board = BoardGeometry::clone(plain.board());
        let home = plain.home("R1").at;
        let box_of = [
            (-1.0, -0.6),
            (1.0, -0.6),
            (1.0, 0.6),
            (-1.0, 0.6),
            (-1.0, -0.6),
        ];
        let points = box_of.map(|(x, y)| Point::new(home.x + x, home.y + 3.0 + y));
        let lines = NewPrint::Line {
            layer: layer.into(),
            width: 0.1,
            points: points.to_vec(),
        };
        for mut line in lines.shapes() {
            line.reference = Some("R1".into());
            board.shapes.push(line);
        }
        board.windows = Default::default();
        let mut rules = ClearanceRules::clone(plain.rules());
        rules.min_silk_clearance = least;
        Draft::new(Arc::new(board), Arc::new(rules))
    }

    #[test]
    fn a_text_says_which_part_hides_it() {
        let mut draft = with_drawing("F.Fab", 0.0);
        let under = Point::new(draft.home("R1").at.x, draft.home("R1").at.y + 3.0);
        let small = TextOptions {
            height: Some(0.5),
            ..TextOptions::default()
        };
        let answer = draft.print_text("A", under, &small).unwrap();
        assert_eq!(names(&answer), [("body R1".into(), 0.0)], "{answer}");
        // On the other side nothing stands on it, and a note is not printed.
        for layer in ["B.SilkS", "Cmts.User"] {
            let other = TextOptions {
                layer: Some(layer.into()),
                ..small.clone()
            };
            let answer = draft.print_text("A", under, &other).unwrap();
            assert_eq!(names(&answer), [], "{layer} {answer}");
        }
        // The part goes, and its body with it.
        let to = MoveTo::at(Point::new(6.0, 7.0));
        draft.move_part("R1", to, true).unwrap();
        let answer = draft.print_text("A", under, &small).unwrap();
        assert!(
            names(&answer).iter().all(|own| own.0 != "body R1"),
            "{answer}"
        );
    }

    #[test]
    fn a_text_says_what_is_nearer_than_the_board_allows() {
        let beside = Point::new(0.0, -7.15);
        let gap = |least: f64| {
            let mut draft = with_drawing("F.Fab", least);
            // So that only the line is near.
            draft.erase(&["note".into()]).unwrap();
            let answer = draft.print_text("x", beside, &TextOptions::default());
            names(&answer.unwrap())
        };
        assert_eq!(gap(0.0), []);
        let near = gap(0.5);
        let [(name, mm)] = &near[..] else {
            panic!("{near:?}");
        };
        assert!(name == "line -" && *mm > 0.0 && *mm < 0.5, "{near:?}");
        assert_eq!(gap(*mm), [], "what is just as far is far enough");
    }

    #[test]
    fn a_text_that_was_moved_counts_the_lines_of_its_own_part() {
        let mut draft = with_drawing("F.SilkS", 0.0);
        let home = draft.home("R1").at;
        let edge = at(home.x, home.y + 3.6);
        let moved = draft.restyle("R1.Reference", edge).unwrap();
        let found: Vec<String> = names(&moved).into_iter().map(|own| own.0).collect();
        assert!(found.contains(&"line R1".into()), "{moved}");
        // Another change to the text does not bring it home.
        let bolder = || Restyle {
            stroke: Some(0.2),
            ..Restyle::default()
        };
        let still = draft.restyle("R1.Reference", bolder()).unwrap();
        let found: Vec<String> = names(&still).into_iter().map(|own| own.0).collect();
        assert!(found.contains(&"line R1".into()), "{still}");
        draft.undo().unwrap();
        draft.undo().unwrap();
        // Where the footprint has it, its lines are as they are meant.
        let mut board = BoardGeometry::clone(&draft.as_board());
        let text = board.prints[0].text.as_mut().unwrap();
        text.at = Point::new(home.x, home.y + 3.6);
        let shape = board.prints[0].shape().unwrap();
        let index = board.prints[0].shapes.start;
        board.shapes[index] = shape;
        let mut draft = Draft::new(Arc::new(board), Arc::clone(draft.rules()));
        let stays = draft.restyle("R1.Reference", bolder()).unwrap();
        let found: Vec<String> = names(&stays).into_iter().map(|own| own.0).collect();
        assert!(!found.contains(&"line R1".into()), "{stays}");
    }

    #[test]
    fn a_part_on_a_text_is_told_but_not_refused() {
        let mut draft = draft();
        let to = MoveTo::at(Point::new(0.0, -6.0));
        let answer = draft.move_part("R1", to, false).unwrap();
        assert_eq!(answer["added"], true, "{answer}");
        let below = answer["coversPrint"].as_array().unwrap();
        assert!(below.iter().any(|own| own["text"] == "Memory"), "{answer}");
        assert!(below.iter().all(|own| own["ref"] != "R1"), "{answer}");
    }

    #[test]
    fn a_free_place_for_a_part_says_what_is_printed_there() {
        let draft = draft();
        let place = |back: bool, ignore: &[&str], at: Point| {
            let fit = Fit::Part {
                width: 2.0,
                height: 1.0,
                back,
                ignore: ignore.iter().map(|name| name.to_string()).collect(),
            };
            let options = FreeOptions {
                radius: 0.1,
                step: 0.1,
                count: 1,
                almost: Some(0),
            };
            let found = free_json(&draft.board, draft.rules(), at, &fit, &options).unwrap();
            let prints = found["free"][0]["coversPrint"].as_array().unwrap().clone();
            let words = prints.iter().map(|print| print["text"].clone());
            words.collect::<Vec<_>>()
        };
        let note = Point::new(0.0, -6.0);
        assert_eq!(place(false, &[], note), ["Memory"]);
        assert!(place(true, &[], note).is_empty());
        // The part takes its own reference along.
        let own = draft.print_with("ref").unwrap().text.as_ref().unwrap().at;
        assert_eq!(place(false, &[], own), ["R1"]);
        assert!(place(false, &["R1"], own).is_empty());
    }

    #[test]
    fn only_free_texts_and_lines_are_erased() {
        let mut draft = draft();
        let refused = draft.erase(&["ref".into()]).unwrap_err().to_string();
        assert!(refused.contains("Hide it"), "{refused}");
        let unknown = draft.erase(&["nothing".into()]).unwrap_err().to_string();
        assert!(unknown.contains("no text or line 'nothing'"), "{unknown}");
        draft.erase(&["note".into(), "line".into()]).unwrap();
        assert_eq!(
            texts(&draft.as_board(), &TextFilter::default())
                .unwrap()
                .len(),
            2
        );
        assert!(draft.print_with("line").is_err());
        draft.undo().unwrap();
        assert_eq!(draft.as_board(), self::draft().as_board());
    }

    #[test]
    fn a_print_does_not_go_on_copper_or_on_the_edge() {
        let mut draft = draft();
        for layer in ["F.Cu", "Edge.Cuts", "F.Mask"] {
            let ends = [Point::new(0.0, 0.0), Point::new(1.0, 0.0)];
            let refused = draft.print_line(&ends, Some(layer), None).unwrap_err();
            assert!(refused.to_string().contains("F.SilkS"), "{refused}");
        }
        assert!(draft.restyle("line", hidden(true)).is_err());
        assert!(draft.restyle("ref", Restyle::default()).is_err());
    }
}
