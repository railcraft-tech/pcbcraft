//! One `.kicad_sch` file with a change in it. Text that has nothing to do with
//! the change stays byte for byte, also what pcbcraft does not understand.

use std::collections::{BTreeSet, HashMap};

use anyhow::{bail, Context, Result};
use pcbcraft_domain::schematic::{
    paper_name, Area, Difference, Field, Group, Identified, Note, NoteKind, Placed, Sheet,
    SheetBox, Spot, Symbol, Use,
};
use sha2::{Digest, Sha256};

use super::items;
use super::Definition;
use crate::form::{Edits, Form};
use crate::layout::{laid_out, quoted};
use crate::net::parse_sexp;
use crate::schematic::field;
use crate::title_block;
use crate::variants::symbol_form;

/// The file formats that are written here: those of KiCad 10 and 11. What pcbcraft
/// writes looks the same in both.
pub(crate) const KICAD_10: u32 = 20_260_306;
pub(super) const KICAD_11: u32 = 20_261_130;

/// The text of a sheet, with the places of the things on it.
pub(super) struct SheetText {
    pub text: String,
    root: Form,
    /// By their ids.
    forms: HashMap<String, Form>,
    /// The copies of library symbols, by the name that the sheet uses.
    definitions: Vec<(String, Form)>,
}

/// What stands for the sheets around the one that is written.
pub(super) struct Around<'a> {
    pub project: &'a str,
    /// The page numbers for the box of a sheet, each with the path of the page
    /// that the box is on.
    pub numbers: &'a dyn Fn(&str) -> Vec<(String, String)>,
    /// A symbol that was on another sheet: its text, and how it was.
    pub elsewhere: &'a dyn Fn(&str) -> Option<(&'a str, &'a Symbol)>,
    /// What a new symbol on this sheet was made from.
    pub definition: &'a dyn Fn(&Symbol) -> Result<Definition>,
}

impl SheetText {
    pub fn new(text: String) -> Result<Self> {
        let root = Form::first(&text).context("the sheet has no content")?;
        let mut forms = HashMap::new();
        let mut definitions = Vec::new();
        for form in root.children(&text) {
            if form.head(&text) == "lib_symbols" {
                let own = form.children(&text).into_iter();
                definitions.extend(own.filter_map(|own| Some((own.string(&text, 0)?, own))));
            } else if let Some(id) = id_of(&text, form) {
                forms.insert(id, form);
            }
        }
        Ok(Self {
            root,
            forms,
            definitions,
            text,
        })
    }

    /// The text of a sheet without anything on it.
    pub fn empty(sheet: &Sheet, format: u32) -> Result<Self> {
        let title = title_block::written(&sheet.title, &sheet.stamp).unwrap_or_default();
        let text = format!(
            "(kicad_sch (version {format}) (generator \"pcbcraft\") (generator_version {}) {} {} \
             {title} (lib_symbols))",
            quoted(env!("CARGO_PKG_VERSION")),
            items::uuid(&sheet.id),
            paper(sheet.paper),
        );
        Self::new(laid_out(&text, 0) + "\n")
    }

    /// The format, when it is one that can be written. Others have other words for
    /// the same things.
    pub fn format(&self, file: &str) -> Result<u32> {
        let version = self.root.child(&self.text, "version");
        let version = version.and_then(|form| form.numbers(&self.text).first().copied());
        match version.unwrap_or(0.0) as u32 {
            format @ (KICAD_10 | KICAD_11) => Ok(format),
            older @ 0..KICAD_11 => bail!(
                "{file} has the format of an older KiCad ({older}). Open the schematic in KiCad 10 \
                 or 11 and save it once. That updates all of its sheets"
            ),
            newer => bail!(
                "{file} has the format of a newer KiCad ({newer}). pcbcraft writes the sheets of \
                 KiCad 10 and 11"
            ),
        }
    }

    pub fn form(&self, id: &str) -> Option<&str> {
        self.forms.get(id).map(|form| form.text(&self.text))
    }

    pub fn definition(&self, name: &str) -> Option<&str> {
        let mut own = self.definitions.iter();
        let (_, form) = own.find(|(own, _)| own == name)?;
        Some(form.text(&self.text))
    }

    fn place(&self, id: &str) -> Result<Form> {
        let form = self.forms.get(id).copied();
        form.with_context(|| format!("the sheet has nothing with the id {id}"))
    }

    /// The text with everything that `new` has and `old` has not, and without the
    /// opposite.
    pub fn changed(&self, old: &Sheet, new: &Sheet, around: &Around) -> Result<String> {
        let mut change = Change {
            sheet: self,
            edits: Edits::default(),
            added: Vec::new(),
        };
        if old.paper != new.paper {
            let form = self.root.child(&self.text, "paper");
            let form = form.context("the sheet has no paper")?;
            change.edits.replace(form, paper(new.paper));
        }
        if (&old.title, &old.stamp) != (&new.title, &new.stamp) {
            change.title_block(new)?;
        }
        change.symbols(old, new, around)?;
        change.simple("wire", &old.wires, &new.wires, items::wire)?;
        let mark = |write: fn(&_) -> String| move |mark: &_| Some(write(mark));
        change.simple(
            "junction",
            &old.junctions,
            &new.junctions,
            mark(items::junction),
        )?;
        change.simple(
            "no_connect",
            &old.no_connects,
            &new.no_connects,
            mark(items::no_connect),
        )?;
        change.simple("label", &old.labels, &new.labels, items::label)?;
        let note = |own: &Note| match self.form(&own.id) {
            Some(text) if own.kind == NoteKind::Frame => resized(text, own.area),
            Some(text) if matches!(own.kind, NoteKind::Text { .. }) => retold(text, own),
            _ => items::note(own),
        };
        change.simple("drawing", &old.notes, &new.notes, note)?;
        change.boxes(&old.boxes, &new.boxes, around)?;
        change.groups(&old.groups, &new.groups)?;
        Ok(change.finish())
    }
}

struct Change<'a> {
    sheet: &'a SheetText,
    edits: Edits,
    /// The text of new things.
    added: Vec<String>,
}

impl Change<'_> {
    /// Things that are written as a whole. One that was only moved keeps its text.
    fn simple<T: Identified + Placed>(
        &mut self,
        what: &str,
        old: &[T],
        new: &[T],
        write: impl Fn(&T) -> Option<String>,
    ) -> Result<()> {
        let text = |thing: &T| write(thing).with_context(|| format!("cannot write this {what}"));
        let difference = Difference::between(old, new);
        for gone in difference.removed {
            self.remove(gone.id())?;
        }
        for (was, own) in difference.changed {
            let form = self.sheet.place(own.id())?;
            let new = match own.moved_from(was) {
                Some(by) => moved(form.text(&self.sheet.text), by)?,
                None => laid_out(&text(own)?, 1),
            };
            self.edits.replace(form, new);
        }
        for own in difference.added {
            self.added.push(text(own)?);
        }
        Ok(())
    }

    fn title_block(&mut self, new: &Sheet) -> Result<()> {
        let SheetText { text, root, .. } = self.sheet;
        let own = title_block::written(&new.title, &new.stamp).map(|own| laid_out(&own, 1));
        match (root.child(text, "title_block"), own) {
            (Some(old), Some(own)) => self.edits.replace(old, own),
            (Some(old), None) => self.edits.remove(text, old),
            (None, Some(own)) => {
                let paper = root.child(text, "paper");
                let paper = paper.context("the sheet has no paper")?;
                self.edits.insert(paper.end, format!("\n\t{own}"));
            }
            (None, None) => {}
        }
        Ok(())
    }

    fn remove(&mut self, id: &str) -> Result<()> {
        let form = self.sheet.place(id)?;
        self.edits.remove(&self.sheet.text, form);
        Ok(())
    }

    fn symbols(&mut self, old: &Sheet, new: &Sheet, around: &Around) -> Result<()> {
        let difference = Difference::between(&old.symbols, &new.symbols);
        if difference.is_empty() {
            return Ok(());
        }
        let own_name = |symbol: &Symbol| {
            let text = self.sheet.form(&symbol.id)?;
            let form = Form::first(text)?;
            let name = form.child(text, "lib_name");
            let name = name.or_else(|| form.child(text, "lib_id"))?;
            name.string(text, 0)
        };
        let has_other = |was: &Symbol, own: &Symbol| was.lib_id != own.lib_id || was.lib != own.lib;
        let exchanged = difference.changed.iter();
        let exchanged = exchanged.filter(|(was, own)| has_other(was, own));
        let exchanged: BTreeSet<&str> = exchanged.map(|(_, own)| own.id.as_str()).collect();
        let kept = new.symbols.iter();
        let kept = kept.filter(|own| !exchanged.contains(own.id.as_str()));
        let used: BTreeSet<String> = kept.filter_map(own_name).collect();
        let before: BTreeSet<String> = old.symbols.iter().filter_map(own_name).collect();
        let mut definitions = Definitions::of(self.sheet);
        // A new state of a symbol can have the name of the old one, when nothing else
        // needs that.
        definitions
            .own
            .retain(|(name, _)| used.contains(name) || !before.contains(name));

        for gone in &difference.removed {
            self.remove(&gone.id)?;
        }
        for (was, own) in &difference.changed {
            let form = self.sheet.place(&own.id)?;
            let text = form.text(&self.sheet.text);
            let text = edited_symbol(text, own)?;
            let text = with_variants(&text, was, own, around.project)?;
            let text = if exchanged.contains(own.id.as_str()) {
                let name = definitions.name_for(&own.lib_id, &(around.definition)(own)?);
                with_definition(&with_pins(&text, own)?, own, &name)?
            } else {
                text
            };
            self.edits.replace(form, laid_out(&text, 1));
        }
        for own in &difference.added {
            let definition = (around.definition)(own)?;
            let name = definitions.name_for(&own.lib_id, &definition);
            let text = match (around.elsewhere)(&own.id) {
                Some((text, was)) => {
                    let text = edited_symbol(text, own)?;
                    let text = if has_other(was, own) {
                        with_pins(&text, own)?
                    } else {
                        text
                    };
                    let text = with_definition(&text, own, &name)?;
                    with_instances(&text, own, around.project)?
                }
                None => new_symbol(own, &name, &definition, around.project),
            };
            self.added.push(text);
        }
        if definitions.own != Definitions::of(self.sheet).own {
            let form = self.sheet.root.child(&self.sheet.text, "lib_symbols");
            let form = form.context("the sheet has no lib_symbols")?;
            self.edits.replace(form, definitions.text());
        }
        Ok(())
    }

    fn boxes(&mut self, old: &[SheetBox], new: &[SheetBox], around: &Around) -> Result<()> {
        let difference = Difference::between(old, new);
        for gone in difference.removed {
            self.remove(&gone.id)?;
        }
        for (was, own) in difference.changed {
            let form = self.sheet.place(&own.id)?;
            let by = own.spot() - was.spot();
            let text = moved(form.text(&self.sheet.text), by)?;
            let mut there = was.clone();
            there.shift(by);
            let text = edited_box(&text, &there, own)?;
            self.edits.replace(form, laid_out(&text, 1));
        }
        for own in difference.added {
            let numbers = (around.numbers)(&own.id);
            let text = items::sheet_box(own, &numbers, around.project);
            self.added.push(text);
        }
        Ok(())
    }

    fn groups(&mut self, old: &[Group], new: &[Group]) -> Result<()> {
        let difference = Difference::between(old, new);
        for gone in difference.removed {
            self.remove(&gone.id)?;
        }
        for (_, own) in difference.changed {
            let form = self.sheet.place(&own.id)?;
            let members = form.child(&self.sheet.text, "members");
            let members = members.context("a group has no members")?;
            let ids: String = own
                .members
                .iter()
                .map(|id| format!(" {}", quoted(id)))
                .collect();
            let text = laid_out(&format!("(members{ids})"), 2);
            self.edits.replace(members, text);
        }
        if !difference.added.is_empty() {
            bail!("pcbcraft draws no groups of KiCad");
        }
        Ok(())
    }

    /// Puts new things where KiCad would write them, and returns the text.
    fn finish(mut self) -> String {
        let text = &self.sheet.text;
        let forms = self.sheet.root.children(text).into_iter();
        let places: Vec<((usize, String), usize)> = forms
            .filter_map(|form| {
                let id = id_of(text, form).unwrap_or_default();
                Some(((rank(form.text(text))?, id), form.end))
            })
            .collect();
        let mut added: Vec<((usize, String), String)> = self
            .added
            .iter()
            .map(|own| {
                let id = Form::first(own).and_then(|form| id_of(own, form));
                let rank = rank(own).unwrap_or_default();
                ((rank, id.unwrap_or_default()), laid_out(own, 1))
            })
            .collect();
        added.sort();
        for (key, own) in added {
            let before = places.iter().filter(|(other, _)| *other <= key);
            let end = before.map(|(_, end)| *end).max();
            let end = end.unwrap_or(self.sheet.root.end - 1);
            self.edits.insert(end, format!("\n\t{own}"));
        }
        self.edits.made_in(text)
    }
}

/// The id right in a form, not in one of its parts.
fn id_of(text: &str, form: Form) -> Option<String> {
    form.child(text, "uuid")?.string(text, 0)
}

/// Where KiCad writes a thing among the others: by its kind, then by its id.
/// None for a kind that is not known here.
fn rank(text: &str) -> Option<usize> {
    const ORDER: [&[&str]; 19] = [
        &[
            "version",
            "generator",
            "generator_version",
            "uuid",
            "paper",
            "title_block",
            "lib_symbols",
        ],
        &["rectangle", "circle", "arc", "bezier", "polyline"],
        &["text"],
        &["text_box"],
        &["junction"],
        &["no_connect"],
        &["bus_entry"],
        &[WIRES, "bus"],
        &["image"],
        &["table"],
        &["label"],
        &["global_label"],
        &["hierarchical_label"],
        &["rule_area"],
        &["netclass_flag", "directive_label"],
        &["symbol"],
        &["group"],
        &["sheet"],
        &["sheet_instances", "embedded_fonts", "embedded_files"],
    ];
    const WIRES: &str = "wire";
    let head = match Form::first(text)?.head(text) {
        // A line for the reader has the place of a wire.
        "polyline" if text.matches("(xy ").count() == 2 => WIRES,
        head => head,
    };
    ORDER.iter().position(|kind| kind.contains(&head))
}

fn paper(size: Spot) -> String {
    match paper_name(size) {
        Some((name, true)) => format!("(paper {} portrait)", quoted(name)),
        Some((name, false)) => format!("(paper {})", quoted(name)),
        None => format!("(paper \"User\" {})", items::xy(size)),
    }
}

/// The library symbols that a sheet keeps.
struct Definitions {
    /// Name and text, sorted by name.
    own: Vec<(String, String)>,
}

impl Definitions {
    fn of(sheet: &SheetText) -> Self {
        let own = sheet.definitions.iter();
        let own = own.map(|(name, form)| (name.clone(), form.text(&sheet.text).to_string()));
        let mut own: Vec<(String, String)> = own.collect();
        own.sort();
        Self { own }
    }

    /// What this sheet calls a definition. One that it does not have is added.
    /// When it has another one under the same name, the new one gets a number,
    /// as in KiCad.
    fn name_for(&mut self, id: &str, definition: &Definition) -> String {
        let short = id.split_once(':').map_or(id, |(_, name)| name);
        let wanted = definition.called("X", 2);
        let numbered = (1..).map(|number| format!("{short}_{number}"));
        for name in std::iter::once(id.to_string()).chain(numbered) {
            let place = self
                .own
                .binary_search_by(|(own, _)| own.as_str().cmp(&name));
            match place {
                Ok(place) => {
                    let own = Definition(self.own[place].1.clone());
                    if own.called("X", 2) == wanted {
                        return name;
                    }
                }
                Err(place) => {
                    let text = definition.called(&name, 2);
                    self.own.insert(place, (name.clone(), text));
                    return name;
                }
            }
        }
        unreachable!("there is always a free number")
    }

    fn text(&self) -> String {
        if self.own.is_empty() {
            return "(lib_symbols)".to_string();
        }
        let own: String = self
            .own
            .iter()
            .map(|(_, own)| format!("\n\t\t{own}"))
            .collect();
        format!("(lib_symbols{own}\n\t)")
    }
}

/// An id that follows from that of the symbol. A pin gets the same one each time
/// the drawing is written.
fn pin_id(symbol: &str, pin: usize) -> String {
    let hash = Sha256::digest(format!("{symbol} {pin}"));
    let mut bytes: [u8; 16] = [0; 16];
    bytes.copy_from_slice(&hash[..16]);
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let digits: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let parts = [0..8, 8..12, 12..16, 16..20, 20..32].map(|part| &digits[part]);
    parts.join("-")
}

fn new_symbol(own: &Symbol, name: &str, definition: &Definition, project: &str) -> String {
    let lib_name = if name == own.lib_id {
        String::new()
    } else {
        format!("(lib_name {})", quoted(name))
    };
    let (at, mirror) = items::turned(own.at, own.turn);
    let flags = [
        ("exclude_from_sim", definition.says("exclude_from_sim")),
        ("in_bom", own.in_bom),
        ("on_board", own.on_board),
        ("in_pos_files", own.in_pos),
        ("dnp", own.dnp),
    ];
    let flags: String = flags
        .iter()
        .map(|(name, is_on)| items::switch(name, *is_on))
        .collect();
    let fields: String = own.fields.iter().map(items::property).collect();
    // KiCad keeps the pins of all units.
    let pins = own.lib.pins.iter().enumerate();
    let pins = pins.filter(|(_, pin)| [0, own.style].contains(&pin.portion.style));
    let pins: String = pins
        .map(|(index, pin)| items::symbol_pin(pin, &pin_id(&own.id, index)))
        .collect();
    format!(
        "(symbol {lib_name} (lib_id {}) {at} {} (unit {}) (body_style {}) {flags} {} {fields} \
         {pins} {})",
        quoted(&own.lib_id),
        mirror.unwrap_or_default(),
        own.unit,
        own.style,
        items::uuid(&own.id),
        items::instances(&own.uses, project),
    )
}

/// The text of a symbol with its place, its fields, and whether it is fitted as
/// they are now.
fn edited_symbol(text: &str, own: &Symbol) -> Result<String> {
    let form = Form::first(text).context("a symbol has no text")?;
    let child = |name: &str| form.child(text, name);
    let mut edits = Edits::default();
    let at = child("at").context("a symbol has no place")?;
    let (place, mirror) = items::turned(own.at, own.turn);
    let was = parse_sexp(text)?;
    if crate::schematic::place_of(&was) != Some((own.at, own.turn)) {
        edits.replace(at, place);
        match (child("mirror"), mirror) {
            (Some(old), Some(new)) => edits.replace(old, new),
            (Some(old), None) => edits.remove(text, old),
            (None, Some(new)) => edits.insert(at.end, new),
            (None, None) => {}
        }
    }
    for (flag, is_on) in [
        ("in_bom", own.in_bom),
        ("on_board", own.on_board),
        ("in_pos_files", own.in_pos),
        ("dnp", own.dnp),
    ] {
        match child(flag) {
            Some(form) => edits.replace(form, items::switch(flag, is_on)),
            // Sheets from before KiCad 10 do not have it, and it means yes then.
            None if flag == "in_pos_files" && !is_on => {
                edits.insert(at.end, items::switch(flag, is_on));
            }
            None => {}
        }
    }
    edit_fields(text, form, &own.fields, &mut edits)?;
    Ok(edits.made_in(text))
}

/// The text of a symbol with another definition. `name` is what its sheet calls it.
fn with_definition(text: &str, own: &Symbol, name: &str) -> Result<String> {
    let form = Form::first(text).context("a symbol has no text")?;
    let mut edits = Edits::default();
    if let Some(old) = form.child(text, "lib_name") {
        edits.remove(text, old);
    }
    let id = form.child(text, "lib_id");
    let id = id.context("a symbol has no lib_id")?;
    let mut new = format!("(lib_id {})", quoted(&own.lib_id));
    if name != own.lib_id {
        new.insert_str(0, &format!("(lib_name {}) ", quoted(name)));
    }
    edits.replace(id, new);
    Ok(edits.made_in(text))
}

/// The text of a symbol with the references that it has on the pages of its sheet.
fn with_instances(text: &str, own: &Symbol, project: &str) -> Result<String> {
    let form = Form::first(text).context("a symbol has no text")?;
    let mut edits = Edits::default();
    let instances = items::instances(&own.uses, project);
    match form.child(text, "instances") {
        Some(old) => edits.replace(old, instances),
        None => edits.insert(form.end - 1, instances),
    }
    Ok(edits.made_in(text))
}

/// The text of a symbol with what variants change about it on the pages of its
/// sheet. What other projects say about it stays.
fn with_variants(text: &str, was: &Symbol, own: &Symbol, project: &str) -> Result<String> {
    let form = Form::first(text).context("a symbol has no text")?;
    let mut edits = Edits::default();
    let changed = own.uses.iter().filter(|used| {
        let before = was.used_on(&used.path).map(|was| &was.variants);
        before != Some(&used.variants)
    });
    let changed: Vec<&Use> = changed.collect();
    if changed.is_empty() {
        return Ok(text.to_string());
    }
    let Some(instances) = form.child(text, "instances") else {
        return with_instances(text, own, project);
    };
    let projects = instances.children(text).into_iter();
    let mut projects = projects.filter(|own| own.string(text, 0).as_deref() == Some(project));
    let Some(paths) = projects.next().map(|own| own.children(text)) else {
        // The sheet is from another project, or this one has a new name.
        let own = items::in_project(&own.uses, project);
        edits.insert(instances.end - 1, own);
        return Ok(edits.made_in(text));
    };
    for used in changed {
        let mut paths = paths.iter();
        let path = paths.find(|own| own.string(text, 0).as_ref() == Some(&used.path));
        let Some(path) = path else {
            return with_instances(text, own, project);
        };
        let old = path.children(text).into_iter();
        for old in old.filter(|own| own.head(text) == "variant") {
            edits.remove(text, old);
        }
        let new: String = used.variants.values().map(symbol_form).collect();
        edits.insert(path.end - 1, new);
    }
    Ok(edits.made_in(text))
}

/// The text of a symbol with the pins of its definition. Those that were there
/// keep their ids.
fn with_pins(text: &str, own: &Symbol) -> Result<String> {
    let form = Form::first(text).context("a symbol has no text")?;
    let children = form.children(text).into_iter();
    let children: Vec<Form> = children.collect();
    let mut old: Vec<(String, Form)> = Vec::new();
    for pin in children.iter().filter(|child| child.head(text) == "pin") {
        old.push((pin.string(text, 0).unwrap_or_default(), *pin));
    }
    let mut edits = Edits::default();
    let mut new = String::new();
    let mut taken = BTreeSet::new();
    let pins = own.lib.pins.iter().enumerate();
    for (index, pin) in pins.filter(|(_, pin)| [0, own.style].contains(&pin.portion.style)) {
        let known = old.iter().position(|(number, _)| *number == pin.number);
        let known = known.map(|place| old.remove(place).1);
        let known_id = known.and_then(|form| id_of(text, form));
        // The id that this place in the list gives can belong to an old pin.
        let mut places = (index..).step_by(own.lib.pins.len().max(1));
        let id = known_id.unwrap_or_else(|| loop {
            let id = pin_id(&own.id, places.next().unwrap_or(index));
            if !text.contains(&id) && !taken.contains(&id) {
                break id;
            }
        });
        let written = items::symbol_pin(pin, &id);
        taken.insert(id);
        match known {
            Some(form) => edits.replace(form, written),
            None => new.push_str(&written),
        }
    }
    for (_, gone) in &old {
        edits.remove(text, *gone);
    }
    if !new.is_empty() {
        let before = children.iter();
        let before = before.filter(|child| matches!(child.head(text), "property" | "pin"));
        let end = before.map(|child| child.end).max();
        edits.insert(end.context("a symbol has no fields")?, new);
    }
    Ok(edits.made_in(text))
}

/// Gives the properties of a symbol or of a box the values and places of
/// `fields`. How they look otherwise stays.
fn edit_fields(text: &str, form: Form, fields: &[Field], edits: &mut Edits) -> Result<()> {
    let children = form.children(text).into_iter();
    let mut last = None;
    let mut old: Vec<(Form, Field)> = Vec::new();
    for property in children.filter(|child| child.head(text) == "property") {
        last = Some(property.end);
        old.extend(field(&parse_sexp(property.text(text))?, false).map(|own| (property, own)));
    }
    for own in fields {
        let place = old.iter().position(|(_, old)| old.name == own.name);
        let Some((form, was)) = place.map(|place| old.remove(place)) else {
            let last = last.context("a symbol has no fields")?;
            edits.insert(last, items::property(own));
            continue;
        };
        if was.value != own.value {
            let span = form.string_span(text, 1).context("a field has no value")?;
            edits.replace_span(span, quoted(&own.value));
        }
        if (was.at, was.is_vertical) != (own.at, own.is_vertical) {
            let at = form.child(text, "at").context("a field has no place")?;
            edits.replace(at, items::field_at(own));
        }
        if was.style != own.style {
            let new = items::justify(own.style);
            match form.child(text, "effects") {
                Some(effects) => match (effects.child(text, "justify"), new) {
                    (Some(old), Some(new)) => edits.replace(old, new),
                    (Some(old), None) => edits.remove(text, old),
                    (None, Some(new)) => edits.insert(effects.end - 1, new),
                    (None, None) => {}
                },
                None => edits.insert(form.end - 1, items::effects(own.style)),
            }
        }
    }
    Ok(())
}

/// The text of a thing that is somewhere else now, with everything on it.
fn moved(text: &str, by: Spot) -> Result<String> {
    const PLACES: [&str; 6] = ["at", "xy", "start", "mid", "end", "center"];
    fn shift(text: &str, form: Form, by: Spot, edits: &mut Edits) -> Option<()> {
        for child in form.children(text) {
            if !PLACES.contains(&child.head(text)) {
                shift(text, child, by, edits)?;
                continue;
            }
            let [first, second, ..] = child.number_spans(text)[..] else {
                return None;
            };
            let mm = |(start, end): (usize, usize)| text[start..end].parse::<f64>().ok();
            let there = Spot::from_mm(mm(first)?, mm(second)?) + by;
            edits.replace_span((first.0, second.1), items::xy(there));
        }
        Some(())
    }
    if by == Spot::default() {
        return Ok(text.to_string());
    }
    let form = Form::first(text).context("a thing has no text")?;
    let mut edits = Edits::default();
    shift(text, form, by, &mut edits).context("a thing has no place")?;
    Ok(edits.made_in(text))
}

/// The text of a frame that is larger now. Its line looks as before.
fn resized(text: &str, area: Area) -> Option<String> {
    let form = Form::first(text)?;
    let mut edits = Edits::default();
    for (name, corner) in [("start", area.min), ("end", area.max)] {
        let place = format!("({name} {})", items::xy(corner));
        edits.replace(form.child(text, name)?, place);
    }
    Some(edits.made_in(text))
}

/// The text of a note with other words, another place, or another size. Its
/// colour and its font look as before.
fn retold(text: &str, own: &Note) -> Option<String> {
    let NoteKind::Text {
        text: words,
        at,
        style,
    } = &own.kind
    else {
        return None;
    };
    let form = Form::first(text)?;
    let mut edits = Edits::default();
    edits.replace_span(form.string_span(text, 0)?, quoted(words));
    let [x, y, ..] = form.child(text, "at")?.number_spans(text)[..] else {
        return None;
    };
    edits.replace_span((x.0, y.1), items::xy(*at));
    let size = items::font_size(style.size);
    let font = form
        .child(text, "effects")
        .and_then(|own| own.child(text, "font"))?;
    match font.child(text, "size") {
        Some(old) => edits.replace(old, size),
        None => edits.insert(font.end - 1, size),
    }
    Some(edits.made_in(text))
}

/// The text of a box with its new pins and its new size.
fn edited_box(text: &str, was: &SheetBox, own: &SheetBox) -> Result<String> {
    let form = Form::first(text).context("a sheet has no text")?;
    let mut edits = Edits::default();
    if was.area != own.area {
        let at = form.child(text, "at").context("a sheet has no place")?;
        let size = form.child(text, "size").context("a sheet has no size")?;
        let new = Spot::new(own.area.width(), own.area.height());
        edits.replace(at, format!("(at {})", items::xy(own.area.min)));
        edits.replace(size, format!("(size {})", items::xy(new)));
    }
    edit_fields(text, form, &own.fields, &mut edits)?;
    let children = form.children(text).into_iter();
    let before = children.filter(|child| matches!(child.head(text), "property" | "pin"));
    let end = before.map(|child| child.end).max();
    let end = end.context("a sheet has no name")?;
    let place = |id: &str| {
        let mut pins = form.children(text).into_iter();
        let pin = pins
            .find(|own| own.head(text) == "pin" && id_of(text, *own).is_some_and(|own| own == id));
        pin.with_context(|| format!("a sheet has no pin with the id {id}"))
    };
    let pins = Difference::between(&was.pins, &own.pins);
    for pin in pins.removed {
        edits.remove(text, place(&pin.id)?);
    }
    for (_, pin) in pins.changed {
        edits.replace(place(&pin.id)?, items::sheet_pin(pin));
    }
    for pin in pins.added {
        edits.insert(end, items::sheet_pin(pin));
    }
    Ok(edits.made_in(text))
}
