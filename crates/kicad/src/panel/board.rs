//! The text of a panel from the text of its board. What pcbcraft does not know
//! is an error: left out in silence, or at the place of the first copy, it would
//! be found only when the boards arrive.

use std::collections::{BTreeSet, HashMap, HashSet};

use anyhow::{bail, Context, Result};
use pcbcraft_application::ports::Origin;
use pcbcraft_domain::panel::{Copy, Panel};

use super::once::{Once, Whole};
use super::own;
use super::template::{nanometres, Bit, Gaps, Place, Template};
use super::texts::Shown;
use super::turn::turned;
use super::v_cut;
use crate::board_text::TRANSFORMS;
use crate::form::Form;
use crate::layout::quoted;

pub(super) const EDGE: &str = "Edge.Cuts";

/// Only for who edits the board. The tracks in them are items of their own.
const LEFT_OUT: [&str; 2] = ["group", "generated"];
const COPIED: [&str; 10] = [
    "footprint",
    "segment",
    "arc",
    "via",
    "zone",
    "point",
    "target",
    "image",
    "barcode",
    "table",
];
const REFERENCE: &str = "${REFERENCE}";

/// A board to be copied.
pub(super) struct BoardText<'a> {
    /// For messages.
    pub name: String,
    pub text: &'a str,
    /// Leads from the folder of the panel to that of the board.
    pub folder: &'a str,
}

pub(super) struct PanelText {
    pub text: String,
    /// The nets of each board, by their names on it.
    pub nets: Vec<BTreeSet<String>>,
    /// The names of the rule areas of all boards, those in footprints too.
    pub areas: BTreeSet<String>,
    pub origins: HashMap<String, Origin>,
}

/// The ids of all that is drawn on the layer of the outline.
pub(super) fn edge_ids(text: &str) -> HashSet<String> {
    let root = Form::first(text);
    let items = root.map_or_else(Vec::new, |root| root.children(text));
    let within = items.into_iter().flat_map(|item| match item.head(text) {
        "footprint" => item.children(text),
        _ => vec![item],
    });
    within
        .filter(|item| is_edge(text, *item))
        .filter_map(|item| item.child(text, "uuid")?.string(text, 0))
        .collect()
}

pub(super) fn panel_text(boards: &[BoardText], panel: &Panel) -> Result<PanelText> {
    let wholes = boards.iter().map(|own| whole(own.text));
    let wholes = wholes.collect::<Result<Vec<Whole>>>()?;
    let (first, others) = wholes.split_first().context("a panel needs a board")?;
    let Whole { text, root } = *first;
    let is_relative = has_transforms(*first);
    if others.iter().any(|own| has_transforms(*own) != is_relative) {
        bail!("one board is in the format of KiCad 11 and another one is not. Save them all with the same KiCad");
    }
    let v_cut = match panel.v_cuts.is_empty() {
        true => None,
        false => Some(own::v_cut_layer(text, root)?),
    };
    let names = boards.iter().map(|own| own.name.as_str());
    let cuts_on = v_cut::of_all(&names.zip(wholes.iter().copied()).collect::<Vec<_>>())?;
    let once = Once {
        first: *first,
        others: others.to_vec(),
        panel,
        v_cut: v_cut.as_ref(),
        cuts_on: cuts_on.as_deref(),
        outline: own::layer_number(text, root, EDGE),
    };
    let mut out = "(kicad_pcb".to_string();
    let once_items = root.children(text).into_iter();
    for item in once_items.filter(|item| first.is_setting(*item)) {
        out.push_str("\n\t");
        out.push_str(&once.item(item)?);
    }
    for list in once.lists()? {
        out.push_str("\n\t");
        out.push_str(&list);
    }
    let mut origins = HashMap::new();
    let mut nets = Vec::new();
    for (index, own) in boards.iter().enumerate() {
        let copies = panel.copies.iter().filter(|copy| copy.board == index);
        let copies: Vec<&Copy> = copies.collect();
        nets.push(copied(
            own,
            is_relative,
            &copies,
            panel,
            &mut out,
            &mut origins,
        )?);
    }
    let layer = v_cut.as_ref().map(|layer| layer.name.as_str());
    let copper = own::outer_copper(text, root);
    for (own, is_edge) in own::items(panel, layer, &copper, is_relative) {
        out.push_str("\n\t");
        out.push_str(&own.text);
        if is_edge {
            origins.insert(own.id, Origin::Edge);
        }
    }
    out.push_str("\n)\n");
    Ok(PanelText {
        text: out,
        nets,
        areas: wholes
            .iter()
            .flat_map(|own| rule_areas(own.text, own.root))
            .collect(),
        origins,
    })
}

/// A board of which pcbcraft knows every item.
fn whole(text: &str) -> Result<Whole<'_>> {
    let root = Form::first(text).filter(|root| root.head(text) == "kicad_pcb");
    let root = root.context("expected a kicad_pcb file")?;
    let whole = Whole { text, root };
    for item in root.children(text) {
        let head = item.head(text);
        if head == "net" {
            bail!("the board is in the format of KiCad 9 or older, which kicad-cli 10 turns into the new one");
        } else if !whole.is_setting(item) && !is_copied(head) && !LEFT_OUT.contains(&head) {
            bail!("the board has an item '{head}', and pcbcraft does not know how to copy it into a panel");
        }
    }
    Ok(whole)
}

/// Whether it is in the format in which parts have places of their own.
fn has_transforms(own: Whole) -> bool {
    let format = own.root.child(own.text, "version");
    let format = format.and_then(|format| format.numbers(own.text).first().copied());
    format.is_some_and(|format| format >= TRANSFORMS)
}

/// Writes the copies of one board, and gives its nets.
fn copied(
    own: &BoardText,
    is_relative: bool,
    copies: &[&Copy],
    panel: &Panel,
    out: &mut String,
    origins: &mut HashMap<String, Origin>,
) -> Result<BTreeSet<String>> {
    let templates = |text: &str| {
        let folder = own.folder;
        let board = Board {
            text,
            folder,
            is_relative,
        };
        board.all()
    };
    let straight = templates(own.text)?;
    let turned = match copies.iter().any(|copy| copy.is_turned) {
        true => templates(&turned(own.text)?)?,
        false => Vec::new(),
    };
    for copy in copies {
        let number = copy.number;
        let place = Place {
            number,
            by: [copy.by.x, copy.by.y].map(nanometres),
            names: panel.names,
        };
        let mut known = |id: String, of: &str| {
            let of = of.to_string();
            if !of.is_empty() {
                origins.insert(id, Origin::Copy { number, id: of });
            }
        };
        for item in if copy.is_turned { &turned } else { &straight } {
            out.push_str("\n\t");
            item.write(&place, out, &mut known);
        }
    }
    let nets = straight.iter().flat_map(Template::nets);
    Ok(nets.map(str::to_string).collect())
}

fn is_copied(head: &str) -> bool {
    COPIED.contains(&head) || head.starts_with("gr_") || head == "dimension"
}

fn rule_areas(text: &str, root: Form) -> BTreeSet<String> {
    let items = root.children(text).into_iter();
    let zones = items.flat_map(|item| match item.head(text) {
        "footprint" => item.children(text),
        _ => vec![item],
    });
    zones
        .filter(|item| item.head(text) == "zone" && item.child(text, "keepout").is_some())
        .filter_map(|area| area.child(text, "name")?.string(text, 0))
        .collect()
}

fn is_edge(text: &str, item: Form) -> bool {
    let head = item.head(text);
    let layer = item.child(text, "layer");
    (head.starts_with("gr_") || head.starts_with("fp_"))
        && layer.and_then(|layer| layer.string(text, 0)).as_deref() == Some(EDGE)
}

struct Board<'a> {
    text: &'a str,
    folder: &'a str,
    /// Since KiCad 11 the places of all things in a footprint are relative to it.
    is_relative: bool,
}

impl Board<'_> {
    /// All that is in each copy.
    fn all(&self) -> Result<Vec<Template>> {
        let text = self.text;
        let root = Form::first(text).context("expected a kicad_pcb file")?;
        let items = root.children(text).into_iter();
        let items = items.filter(|item| is_copied(item.head(text)));
        let templates = items.map(|item| {
            self.templates(item).with_context(|| {
                let id = item.child(text, "uuid").and_then(|id| id.string(text, 0));
                format!("the {} {}", item.head(text), id.unwrap_or_default())
            })
        });
        let templates: Vec<Vec<Template>> = templates.collect::<Result<_>>()?;
        let templates = templates.into_iter().flatten();
        let shown = Shown::on(text);
        Ok(templates.map(|own| own.with_parts(&shown)).collect())
    }

    /// What becomes of an item in each copy. A zone is as many polygons as it has
    /// areas, and an edge is nothing.
    fn templates(&self, item: Form) -> Result<Vec<Template>> {
        let text = self.text;
        if is_edge(text, item) {
            return Ok(Vec::new());
        }
        let mut gaps = Gaps::default();
        match item.head(text) {
            "zone" if item.child(text, "keepout").is_none() => return self.frozen(item),
            "footprint" => self.footprint(item, &mut gaps)?,
            _ => {
                self.shift(item, &mut gaps);
                self.rename(item, &mut gaps);
            }
        }
        Ok(vec![gaps.template(text, item)])
    }

    /// The copper of a zone as polygons, which nobody fills again.
    fn frozen(&self, zone: Form) -> Result<Vec<Template>> {
        let text = self.text;
        // KiCad gives none to the teardrops that it makes.
        let of = zone.child(text, "uuid").and_then(|id| id.string(text, 0));
        let of = of.unwrap_or_default();
        let seed = if of.is_empty() {
            format!("zone {}", zone.text(text))
        } else {
            of.clone()
        };
        let net = zone.child(text, "net").and_then(|net| net.string(text, 0));
        let areas = zone.children(text).into_iter();
        let areas = areas.filter(|area| area.head(text) == "filled_polygon");
        let mut found = Vec::new();
        for (index, area) in areas.enumerate() {
            let layer = area.child(text, "layer").context("an area has no layer")?;
            let points = area.child(text, "pts").context("an area has no corners")?;
            let mut gaps = Gaps::default();
            self.shift(points, &mut gaps);
            let mut bits = vec![Bit::text("(gr_poly\n\t\t")];
            bits.extend(gaps.template(text, points).into_bits());
            bits.push(Bit::text(format!(
                "\n\t\t(stroke\n\t\t\t(width 0)\n\t\t\t(type solid)\n\t\t)\n\t\t(fill yes)\n\t\t{}",
                layer.text(text)
            )));
            if let Some(net) = net.as_ref().filter(|net| !net.is_empty()) {
                bits.push(Bit::text("\n\t\t(net "));
                bits.push(Bit::Net(net.clone()));
                bits.push(Bit::text(")"));
            }
            bits.push(Bit::text("\n\t\t(uuid "));
            bits.push(Bit::Id {
                seed: format!("{seed} {index}"),
                of: of.clone(),
            });
            bits.push(Bit::text(")\n\t)"));
            found.push(Template::of(bits));
        }
        Ok(found)
    }

    fn footprint(&self, footprint: Form, gaps: &mut Gaps) -> Result<()> {
        let text = self.text;
        let children = footprint.children(text);
        let is_reference = |form: &Form| {
            form.head(text) == "property" && form.string(text, 0).as_deref() == Some("Reference")
        };
        let reference = children.iter().find(|form| is_reference(form));
        let reference = reference.and_then(|form| form.string(text, 1));
        let reference = reference.unwrap_or_default();
        for child in &children {
            match child.head(text) {
                "at" => self.shift_numbers(*child, gaps),
                "transform" => {
                    let place = child.child(text, "translate");
                    self.shift_numbers(place.context("it has no place")?, gaps);
                }
                "zone" | "point" | "dimension" | "barcode" => {
                    if !self.is_relative {
                        self.shift(*child, gaps);
                    }
                    self.rename(*child, gaps);
                }
                "property" if is_reference(child) => {
                    self.reference(*child, &reference, gaps);
                }
                "property" | "fp_text" | "fp_text_box" => {
                    self.keep_reference(*child, &reference, gaps);
                    self.rename(*child, gaps);
                    // KiCad makes it anew. It has places on the board.
                    if let Some(cache) = child.child(text, "render_cache") {
                        gaps.remove(text, cache);
                    }
                }
                "model" => self.lead_model(*child, gaps),
                _ if is_edge(text, *child) => gaps.remove(text, *child),
                "uuid" => self.new_id(*child, gaps),
                // Their places are counted from the footprint.
                head if head.starts_with("fp_") || matches!(head, "pad" | "property" | "model") => {
                    self.rename(*child, gaps);
                }
                head if self.has_places(*child) => {
                    bail!("it has an item '{head}', and pcbcraft does not know how to copy it into a panel")
                }
                _ => self.rename(*child, gaps),
            }
        }
        Ok(())
    }

    /// The part gets the name that it has in the copy. What is printed on the
    /// board stays: a text of its own in the place of the reference.
    fn reference(&self, property: Form, reference: &str, gaps: &mut Gaps) {
        let text = self.text;
        if let Some(span) = property.string_span(text, 1) {
            gaps.put(span, vec![Bit::Part(reference.to_string())]);
        }
        let children = property.children(text);
        let hidden = property.child(text, "hide");
        let is_hidden = hidden.is_some_and(|hide| hide.text(text).contains("yes"));
        let id = property.child(text, "uuid");
        if let Some(id) = id {
            self.new_id(id, gaps);
        }
        if let Some(cache) = property.child(text, "render_cache") {
            gaps.remove(text, cache);
        }
        if is_hidden || reference.is_empty() {
            return;
        }
        if let Some(shown) = hidden {
            gaps.remove(text, shown);
        }
        let place = children.iter().find(|child| child.head(text) == "layer");
        let place = place.map_or(property.end - 1, |layer| layer.end);
        gaps.put((place, place), vec![Bit::text("\n\t\t\t(hide yes)")]);
        let own = |child: &&Form| !matches!(child.head(text), "uuid" | "hide" | "render_cache");
        let mut bits = vec![Bit::text(format!(
            "\n\t\t(fp_text user {}",
            quoted(reference)
        ))];
        for child in children.iter().filter(own) {
            // KiCad wants the id before the look of the text.
            if child.head(text) == "effects" {
                bits.extend(shown_id(text, id));
            }
            bits.push(Bit::text(format!("\n\t\t\t{}", child.text(text))));
        }
        bits.push(Bit::text("\n\t\t)"));
        gaps.put((property.end, property.end), bits);
    }

    /// A text that shows the reference shows the one of the board.
    fn keep_reference(&self, form: Form, reference: &str, gaps: &mut Gaps) {
        let index = usize::from(form.head(self.text) == "property");
        let Some(own) = form.string(self.text, index) else {
            return;
        };
        if let (true, Some(span)) = (own.contains(REFERENCE), form.string_span(self.text, index)) {
            let shown = own.replace(REFERENCE, reference);
            gaps.put(span, vec![Bit::text(quoted(&shown))]);
        }
    }

    /// A model beside the project of the board is found from the panel as well.
    fn lead_model(&self, model: Form, gaps: &mut Gaps) {
        const PROJECT: &str = "${KIPRJMOD}";
        let path = model.string(self.text, 0);
        let span = model.string_span(self.text, 0);
        if let (Some(path), Some(span)) = (path.filter(|own| own.contains(PROJECT)), span) {
            let folder = format!("{PROJECT}/{}", self.folder);
            gaps.put(
                span,
                vec![Bit::text(quoted(&path.replace(PROJECT, &folder)))],
            );
        }
    }

    fn is_place(&self, form: Form) -> bool {
        let head = form.head(self.text);
        let is_named = matches!(head, "xy" | "at" | "start" | "mid" | "end" | "center");
        is_named && form.number_spans(self.text).len() >= 2
    }

    fn has_places(&self, form: Form) -> bool {
        let mut children = form.children(self.text).into_iter();
        children.any(|child| self.is_place(child) || self.has_places(child))
    }

    /// Every place in an item, however deep.
    fn shift(&self, form: Form, gaps: &mut Gaps) {
        for child in form.children(self.text) {
            if self.is_place(child) {
                self.shift_numbers(child, gaps);
            } else {
                self.shift(child, gaps);
            }
        }
    }

    fn shift_numbers(&self, form: Form, gaps: &mut Gaps) {
        let numbers = form.numbers(self.text);
        let spans = form.number_spans(self.text);
        if let ([x, y, ..], [at_x, at_y, ..]) = (&numbers[..], &spans[..]) {
            gaps.put(*at_x, vec![Bit::X(nanometres(*x))]);
            gaps.put(*at_y, vec![Bit::Y(nanometres(*y))]);
        }
    }

    /// Every net and id in an item, however deep.
    fn rename(&self, form: Form, gaps: &mut Gaps) {
        for child in form.children(self.text) {
            match child.head(self.text) {
                "net" => {
                    let net = child.string(self.text, 0);
                    let span = child.string_span(self.text, 0);
                    if let (Some(net), Some(span)) = (net.filter(|net| !net.is_empty()), span) {
                        gaps.put(span, vec![Bit::Net(net)]);
                    }
                }
                "uuid" => self.new_id(child, gaps),
                _ => self.rename(child, gaps),
            }
        }
    }

    fn new_id(&self, form: Form, gaps: &mut Gaps) {
        let id = form.string(self.text, 0);
        if let (Some(id), Some(span)) = (id, form.string_span(self.text, 0)) {
            gaps.put(span, vec![Bit::id(&id)]);
        }
    }
}

fn shown_id(text: &str, id: Option<Form>) -> Vec<Bit> {
    let Some(id) = id.and_then(|id| id.string(text, 0)) else {
        return Vec::new();
    };
    vec![
        Bit::text("\n\t\t\t(uuid "),
        Bit::Id {
            seed: format!("{id} shown"),
            of: id,
        },
        Bit::text(")"),
    ]
}
