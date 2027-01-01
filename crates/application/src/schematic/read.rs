//! What there is on the sheets.

use anyhow::{Context, Result};
use pcbcraft_domain::circuit::NetParts;
use pcbcraft_domain::names::natural;
use pcbcraft_domain::schematic::{
    flaws, mm, Area, Flaw, FlawKind, Found, LibSymbol, NoteKind, Page, Place, Plan, Sheet, Spot,
    Symbol, Turn, GRID,
};
use pcbcraft_domain::variant::Variation;
use serde_json::{json, Value};

use super::draft::round;
use super::steps::{Clearable, MirrorWord};
use super::take::swept_json;
use super::{Basis, Sheets};

/// A length in steps of 1.27 mm, whole on the grid.
pub(super) fn steps(units: i64) -> Value {
    if units % GRID == 0 {
        json!(units / GRID)
    } else {
        json!(round(units as f64 / GRID as f64))
    }
}

pub(super) fn spot_json(spot: Spot) -> Value {
    json!([steps(spot.x), steps(spot.y)])
}

/// Sets where something is: in steps from the zero of a group or of the sheet,
/// and in millimetres from the corner of the sheet, as KiCad shows it.
pub(super) fn set_spot(value: &mut Value, at: Spot, zero: Spot) {
    value["at"] = spot_json(at - zero);
    value["atMm"] = json!([round(mm(at.x)), round(mm(at.y))]);
}

pub(super) fn area_json(area: Area) -> Value {
    json!({
        "xMin": steps(area.min.x),
        "yMin": steps(area.min.y),
        "xMax": steps(area.max.x),
        "yMax": steps(area.max.y),
    })
}

/// The parts on a sheet or in a group.
pub(super) fn references<'a>(sheet: &'a Sheet, path: &'a str) -> Vec<&'a str> {
    let parts = sheet.symbols.iter().filter(|symbol| symbol.is_part());
    let mut names: Vec<&str> = parts.map(|symbol| symbol.reference(path)).collect();
    names.sort_by_key(|name| natural(name));
    names
}

/// The pins of a unit, where they are.
pub(super) fn pins_json(symbol: &Symbol, unit: u32) -> Value {
    let pins = symbol.pins_of(unit).map(|own| {
        json!({
            "pin": own.pin.number,
            "name": own.pin.shown_name(),
            "at": spot_json(own.at),
            "way": own.out.as_str(),
        })
    });
    pins.collect()
}

/// What a variant changes about a part, by the names that `set` has.
pub(super) fn variation_json(own: &Variation) -> Value {
    let mut value = json!({});
    let marks = [
        ("dnp", own.dnp),
        ("in_bom", own.in_bom),
        ("on_board", own.on_board),
        ("in_pos", own.in_pos),
    ];
    for (name, mark) in marks {
        if let Some(mark) = mark {
            value[name] = json!(mark);
        }
    }
    let mut fields = own.fields.clone();
    if let Some(own) = fields.remove("Value") {
        value["value"] = json!(own);
    }
    if !fields.is_empty() {
        value["fields"] = json!(fields);
    }
    value
}

/// A flaw of a sheet.
pub(super) fn flaw_json(sheet: &Sheet, path: &str, flaw: &Flaw) -> Value {
    let mut value = json!({
        "rule": flaw.kind,
        "what": sheet.name_of(flaw.owner, path),
    });
    set_spot(&mut value, flaw.at, Spot::default());
    if let Some(other) = flaw.other {
        value["other"] = json!(sheet.name_of(other, path));
    }
    if flaw.kind == FlawKind::Near {
        value["gapMm"] = json!(round(mm(flaw.gap)));
        value["requiredMm"] = json!(round(mm(flaw.needed)));
    }
    value
}

/// The pins of parts on a net. Those of supply symbols and of sheet boxes only
/// draw it.
pub(super) fn part_pins(plan: &Plan, net: usize) -> Vec<String> {
    let ends = plan.net_ends(net).filter(|end| {
        let found = plan.symbol_of(end);
        found.is_some_and(|found| found.symbol.is_part())
    });
    let mut names: Vec<String> = ends.map(|end| plan.end_name(end)).collect();
    names.sort_by_cached_key(|name| natural(name));
    names
}

/// A part as a circuit sees it.
pub struct PartOnNets {
    pub value: String,
    pub is_fitted: bool,
    pub pins: Vec<PinOnNet>,
}

pub struct PinOnNet {
    /// In the symbol, such as `K`.
    pub name: String,
    pub net: String,
}

impl PartOnNets {
    /// Whether somebody puts it on the board. Many write `DNP` into the value.
    pub(crate) fn is_fitted(value: &str, dnp: bool) -> bool {
        let is_left_out = |word: &str| word.eq_ignore_ascii_case("DNP");
        !dnp && !value.split_whitespace().any(is_left_out)
    }
}

impl Sheets {
    fn page_name(&self, page: usize) -> &str {
        &self.schematic.pages[page].name
    }

    /// The ways to fit the board besides the usual one.
    pub fn variants(&self) -> Value {
        let variants = self.schematic.variants.iter();
        variants
            .map(|own| json!({"name": own.name, "description": own.description}))
            .collect()
    }

    /// Every page with its file, its groups, and how many parts it has, by the page
    /// numbers. Also the frames with a title that are no groups, and the texts and
    /// drawings.
    pub fn sheets(&self) -> Value {
        let mut pages: Vec<&Page> = self.schematic.pages.iter().collect();
        pages.sort_by_cached_key(|page| natural(&page.number));
        let pages = pages.into_iter().map(|page| {
            let sheet = &self.schematic.sheets[page.sheet];
            let parts = sheet.symbols.iter().filter(|symbol| symbol.is_part());
            let groups = self.plan.groups().iter().enumerate();
            let groups = groups.filter_map(|(index, group)| {
                let own = Place::Group(index);
                let area = group.frame()?;
                (self.plan.sheet_of(own) == page.sheet).then(|| {
                    json!({
                        "group": group.name,
                        "title": group.title,
                        "area": area_json(area),
                        "parts": references(self.plan.content(own), &page.path),
                    })
                })
            });
            let frames = self.plan.other_frames().iter();
            let frames = frames.filter(|frame| frame.sheet == page.sheet).map(|frame| {
                json!({"title": frame.title, "area": area_json(frame.area), "why": frame.why})
            });
            let same = self
                .schematic
                .pages
                .iter()
                .filter(|other| other.sheet == page.sheet);
            let mut boxes = page.parent.iter().flat_map(|(above, id)| {
                let above = &self.schematic.sheets[self.schematic.pages[*above].sheet];
                above.boxes.iter().filter(move |own| own.id == *id)
            });
            let description = boxes.next().map_or("", |own| own.description());
            json!({
                "sheet": page.name,
                "page": page.number,
                "file": sheet.file,
                "title": sheet.title,
                "rev": sheet.stamp.revision,
                "date": sheet.stamp.date,
                "company": sheet.stamp.company,
                "comments": sheet.stamp.comments,
                "description": description,
                "size": spot_json(sheet.paper),
                "parts": parts.count(),
                "groups": groups.collect::<Vec<_>>(),
                "frames": frames.collect::<Vec<_>>(),
                "notes": self.notes(page.sheet),
                "isShared": same.count() > 1,
            })
        });
        pages.collect()
    }

    /// The texts and drawings of a sheet, as `clear` takes them.
    fn notes(&self, sheet: usize) -> Vec<Value> {
        let notes = self.plan.decorations(sheet).map(|own| {
            let mut value = json!({
                "id": own.note.id,
                "kind": Clearable::of(own.kind),
                "area": area_json(own.note.area),
            });
            if let NoteKind::Text { text, at, style } = &own.note.kind {
                value["text"] = json!(text);
                value["at"] = spot_json(*at);
                value["size"] = json!(round(mm(style.size)));
            }
            if let Place::Group(group) = own.place {
                value["group"] = json!(self.plan.groups()[group].name);
            }
            value
        });
        notes.collect()
    }

    /// Every part, one entry for each of its units.
    pub fn parts(&self) -> Value {
        let parts = self.plan.symbols().filter(|found| found.symbol.is_part());
        let mut parts: Vec<Found> = parts.collect();
        // The order in a file means nothing.
        parts.sort_by_cached_key(|found| {
            let path = &self.schematic.pages[found.page].path;
            let symbol = found.symbol;
            (natural(symbol.reference(path)), symbol.unit_on(path))
        });
        parts.iter().map(|found| self.part_json(found)).collect()
    }

    fn part_json(&self, found: &Found) -> Value {
        let symbol = found.symbol;
        let path = &self.schematic.pages[found.page].path;
        let text = |name: &str| symbol.field(name).unwrap_or_default().to_string();
        let fitting = self.schematic.fitting(found.page, symbol, None);
        let mut value = json!({
            "ref": symbol.reference(path),
            "value": symbol.value(),
            "symbol": symbol.lib_id,
            "footprint": text("Footprint"),
            "sheet": self.page_name(found.page),
            "at": spot_json(symbol.at),
            "rotation": symbol.turn.degrees(),
            "dnp": fitting.dnp,
            "in_bom": fitting.in_bom,
            "in_pos": fitting.in_pos,
        });
        let others = ["Reference", "Value", "Footprint"];
        let fields = symbol.fields.iter();
        let fields = fields.filter(|own| !others.contains(&&*own.name) && !own.value.is_empty());
        value["fields"] = fields
            .map(|field| (field.name.clone(), json!(field.value)))
            .collect();
        if !self.schematic.variants.is_empty() {
            let own = symbol.used_on(path).into_iter();
            let own = own.flat_map(|used| &used.variants);
            let own = own.map(|(name, own)| (name.clone(), variation_json(own)));
            value["variants"] = own.collect();
        }
        if let Place::Group(group) = found.place {
            value["group"] = json!(self.plan.groups()[group].name);
        }
        if let Some(mirror) = symbol.turn.mirror() {
            value["mirror"] = json!(MirrorWord::of(Some(mirror)));
        }
        if symbol.lib.units() > 1 {
            value["unit"] = json!(symbol.unit_on(path));
        }
        value
    }

    /// One part, and all pins with the nets that they are on.
    pub fn part(&self, reference: &str) -> Result<Value> {
        let units = self.plan.part(reference)?;
        let first = &units[0];
        let mut value = self.part_json(first);
        value["pins"] = self.pins_of(&units);
        if units.len() > 1 {
            value["units"] = units.iter().map(|found| self.part_json(found)).collect();
        }
        Ok(value)
    }

    /// The pins of a part with the nets that they are on.
    pub fn pins(&self, reference: &str) -> Result<Value> {
        Ok(self.pins_of(&self.plan.part(reference)?))
    }

    fn pins_of(&self, units: &[Found]) -> Value {
        let pins = units.iter().flat_map(|found| {
            let unit = found.symbol.unit_on(&self.schematic.pages[found.page].path);
            let rows = pins_json(found.symbol, unit);
            let rows = rows.as_array().cloned().unwrap_or_default();
            let own = found.symbol.pins_of(unit).zip(rows);
            own.map(|(own, mut row)| {
                let mut all = found.symbol.lib.pins.iter();
                let index = all.position(|pin| std::ptr::eq(pin, own.pin));
                let net = index.and_then(|index| self.plan.net_of(&found.end(index)));
                let net = net.filter(|net| self.plan.is_used(*net));
                row["kind"] = json!(own.pin.kind.as_str());
                row["net"] = json!(net.map(|net| self.plan.net_name(net)));
                row
            })
        });
        pins.collect()
    }

    /// Every net that has a name or connects something.
    pub fn nets(&self) -> Value {
        let nets = self.plan.nets().map(|net| (self.plan.net_name(net), net));
        let mut nets: Vec<(String, usize)> = nets.collect();
        nets.sort_by_cached_key(|(name, _)| natural(name));
        let nets = nets.into_iter().map(|(name, net)| {
            json!({
                "net": name,
                "pins": part_pins(&self.plan, net).len(),
                "sheets": self.sheets_of(net),
            })
        });
        nets.collect()
    }

    /// Whether somebody puts it on the board. A sheet that is left out takes its parts
    /// with it.
    pub fn is_fitted(&self, reference: &str) -> Result<bool> {
        Ok(self.is_found_fitted(&self.plan.part(reference)?[0]))
    }

    fn is_found_fitted(&self, found: &Found) -> bool {
        let fitting = self.schematic.fitting(found.page, found.symbol, None);
        PartOnNets::is_fitted(found.symbol.value(), fitting.dnp)
    }

    /// What a circuit takes from a part: its value, and the net of each pin.
    pub fn part_on_nets(&self, reference: &str) -> Result<PartOnNets> {
        let units = self.plan.part(reference)?;
        let symbol = units[0].symbol;
        let value = symbol.value().to_string();
        let mut ends = Vec::new();
        for found in &units {
            let unit = found.symbol.unit_on(&self.schematic.pages[found.page].path);
            for own in found.symbol.pins_of(unit) {
                let mut pins = found.symbol.lib.pins.iter();
                let index = pins.position(|pin| std::ptr::eq(pin, own.pin));
                let net = index.and_then(|index| self.plan.net_of(&found.end(index)));
                let net = net.filter(|net| self.plan.is_used(*net));
                let net = net.map(|net| self.plan.net_name(net));
                let number = &own.pin.number;
                ends.push(PinOnNet {
                    name: own.pin.name.clone(),
                    net: net.with_context(|| format!("pin {number} is not connected"))?,
                });
            }
        }
        Ok(PartOnNets {
            is_fitted: self.is_found_fitted(&units[0]),
            value,
            pins: ends,
        })
    }

    /// Every net with the parts on it, each of them once.
    pub fn parts_on_nets(&self) -> NetParts {
        let nets = self.plan.nets().map(|net| {
            let ends = self.plan.net_ends(net);
            let parts = ends.filter_map(|end| {
                let found = self.plan.symbol_of(end)?;
                let path = &self.schematic.pages[found.page].path;
                let is_part = found.symbol.is_part();
                is_part.then(|| found.symbol.reference(path).to_string())
            });
            let mut parts: Vec<String> = parts.collect();
            parts.sort_by_cached_key(|name| natural(name));
            parts.dedup();
            (self.plan.net_name(net), parts)
        });
        nets.collect()
    }

    fn sheets_of(&self, net: usize) -> Vec<&str> {
        let pages = self.plan.net_ends(net).map(|end| end.page);
        let pages: std::collections::BTreeSet<usize> = pages.collect();
        pages.into_iter().map(|page| self.page_name(page)).collect()
    }

    /// One net with its pins.
    pub fn net(&self, name: &str) -> Result<Value> {
        let net = self.plan.net(name)?;
        let name = self.plan.net_name(net);
        Ok(json!({
            "net": name,
            "isGlobal": self.plan.sign_of(&name).is_some(),
            "pins": part_pins(&self.plan, net),
            "sheets": self.sheets_of(net),
        }))
    }

    /// What makes the sheets hard to read, and what no part is connected to.
    pub fn problems(&self) -> Value {
        let mut found = Vec::new();
        for (index, sheet) in self.schematic.sheets.iter().enumerate() {
            let mut pages = self.schematic.pages.iter();
            let Some(page) = pages.find(|page| page.sheet == index) else {
                continue;
            };
            for flaw in flaws(sheet, &page.path) {
                let mut value = flaw_json(sheet, &page.path, &flaw);
                value["sheet"] = json!(page.name);
                found.push(value);
            }
            found.extend(self.plan.sweepings(index).iter().map(|own| {
                let mut value = swept_json(&self.plan, own);
                value["rule"] = json!("orphan");
                value
            }));
        }
        json!(found)
    }
}

impl Basis {
    /// A symbol of the libraries: its pins as they are when it is not turned.
    pub fn symbol(&self, id: &str) -> Result<Value> {
        let lib = self.libraries.symbol(id, &self.schematic)?;
        Ok(symbol_json(&lib))
    }

    /// The symbols with all of the words in their name, keywords, or description.
    pub fn find_symbol(&self, words: &str) -> Result<Value> {
        let found = self.libraries.find_symbols(words)?.into_iter();
        let found = found.take(MOST_FOUND);
        Ok(found
            .map(|own| json!({"symbol": own.id, "description": own.description}))
            .collect())
    }
}

/// A search that finds more is not a precise one.
pub(super) const MOST_FOUND: usize = 40;

fn symbol_json(lib: &LibSymbol) -> Value {
    let units = (1..=lib.units()).map(|unit| {
        let symbol = Symbol::new(
            String::new(),
            std::sync::Arc::new(lib.clone()),
            Spot::default(),
            Turn::default(),
            unit,
        );
        let mut rows = pins_json(&symbol, unit);
        let inward = symbol.lib.pins_inward(unit, symbol.style);
        for (row, pin) in rows
            .as_array_mut()
            .into_iter()
            .flatten()
            .zip(symbol.pins_of(unit))
        {
            row["kind"] = json!(pin.pin.kind.as_str());
            if inward.iter().any(|own| std::ptr::eq(*own, pin.pin)) {
                row["pointsInside"] = json!(true);
            }
        }
        let body = symbol.drawn_body(0, "");
        let areas = body.parts.iter().map(|(_, area)| *area);
        json!({
            "unit": unit,
            "area": areas.reduce(|one, other| one.with(other)).map(area_json),
            "pins": rows,
        })
    });
    let mut units: Vec<Value> = units.collect();
    let mut value = json!({
        "symbol": lib.id,
        "description": lib.field("Description").unwrap_or_default(),
        "value": lib.field("Value").unwrap_or_default(),
        "footprint": lib.field("Footprint").unwrap_or_default(),
        "datasheet": lib.field("Datasheet").unwrap_or_default(),
    });
    if units.len() == 1 {
        let only = units.remove(0);
        value["area"] = only["area"].clone();
        value["pins"] = only["pins"].clone();
    } else {
        value["units"] = json!(units);
    }
    value
}
