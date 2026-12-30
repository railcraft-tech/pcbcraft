//! What a draft adds up to: what is drawn, what is hard to read, and what is
//! still missing.

use std::collections::BTreeSet;

use pcbcraft_domain::names::natural;
use pcbcraft_domain::schematic::{
    new_flaws, unit_letter, DrawnNet, End, Flaw, GlobalSign, Missed, Mistake, Nets, Place, Plan,
    Reason, Sheet, Spot,
};
use serde_json::{json, Value};

use super::draft::{Act, Draft, Drawn};
use super::read::{area_json, flaw_json, references, set_spot, spot_json};

/// A sheet that a draft changes.
pub(super) struct Changed<'a> {
    /// The first page that shows it, and the path of that.
    pub page: usize,
    pub path: &'a str,
    /// None when it is new.
    pub before: Option<&'a Sheet>,
    pub sheet: &'a Sheet,
}

impl Changed<'_> {
    /// The flaws that the draft is the reason for, and how many others there are.
    pub fn flaws(&self) -> (Vec<Flaw>, usize) {
        let nothing = Sheet::default();
        new_flaws(self.before.unwrap_or(&nothing), self.sheet, self.path)
    }
}

impl Draft {
    /// What the draft adds up to, as data.
    pub fn summary(&self) -> Value {
        let review = Review {
            draft: self,
            drawn: self.drawn(),
        };
        review.json()
    }

    /// The same as text for reading.
    pub fn report(&self) -> String {
        text(&self.summary())
    }

    pub(super) fn changed(&self) -> impl Iterator<Item = Changed<'_>> {
        let schematic = &self.drawn().drawing.schematic;
        let sheets = schematic.sheets.iter().enumerate();
        sheets.filter_map(|(index, sheet)| {
            let before = self.basis().schematic.sheets.get(index);
            let mut pages = schematic.pages.iter().enumerate();
            let (page, own) = pages.find(|(_, page)| page.sheet == index)?;
            (before != Some(sheet)).then_some(Changed {
                page,
                path: &own.path,
                before,
                sheet,
            })
        })
    }

    /// Sets the place of something on a page as a step would have it: with the
    /// `group` that is there, and counted from its zero.
    pub(super) fn set_place(&self, value: &mut Value, page: usize, at: Spot) {
        let drawing = &self.drawn().drawing;
        let sheet_of = |page: usize| drawing.schematic.pages[page].sheet;
        set_spot(value, at, Spot::default());
        for (group, drawn) in self.state.plan.groups().iter().zip(&drawing.groups) {
            let is_there = sheet_of(group.page) == sheet_of(page);
            if let Some(drawn) = drawn.filter(|drawn| is_there && drawn.area.holds(at)) {
                set_spot(value, at, drawn.zero);
                value["group"] = json!(group.name);
            }
        }
    }
}

struct Review<'a> {
    draft: &'a Draft,
    drawn: &'a Drawn,
}

impl Review<'_> {
    fn json(&self) -> Value {
        let nets = &self.drawn.drawing.nets;
        let (violations, old) = self.violations();
        let no_room = self.no_room();
        let open = self.open_pins();
        let without_source = self.without_source();
        let mistakes = self.drawn.drawing.mistakes.iter();
        let mistakes: Vec<Value> = mistakes.map(|own| self.mistake(own)).collect();
        let refused = self.refused();
        let footprints = self.draft.footprints();
        let known = &self.draft.basis().schematic.variants;
        let unused = self.draft.state.plan.unused_variants(known);
        let is_ok = refused.is_empty()
            && unused.is_empty()
            && violations.is_empty()
            && no_room.is_empty()
            && open.is_empty()
            && without_source.is_empty()
            && footprints.bad.is_empty()
            && mistakes.is_empty();
        let labels = nets.iter().filter_map(|net| {
            let why = match net.reason? {
                Reason::Far => "far",
                Reason::Blocked => "blocked",
            };
            // A supply net has a symbol at each place anyway.
            let sign = self.draft.state.plan.sign_of(&net.name);
            let is_supply = matches!(sign, Some(GlobalSign::Supply(_)));
            let label = json!({"net": net.name, "sheet": self.page_name(net.page), "why": why});
            (!is_supply).then_some(label)
        });
        let made_up = nets.iter().filter(|net| net.is_made_up);
        let made_up: BTreeSet<&str> = made_up.map(|net| net.name.as_str()).collect();
        json!({
            "ok": is_ok,
            "steps": self.draft.len(),
            "sheets": self.sheets(),
            "refused": refused,
            "violations": violations,
            "oldViolations": old,
            "noRoom": no_room,
            "openPins": open,
            "withoutSource": without_source,
            "wrong": mistakes,
            "badFootprints": footprints.bad,
            "unusedVariants": unused,
            "labels": labels.collect::<Vec<_>>(),
            "madeUpNames": made_up,
            "withoutGroup": self.without_group(),
            "missingUnits": self.missing_units(),
            "withoutFootprint": footprints.missing,
            "pinsInside": self.pins_inside(),
            "verified": self.draft.verdict.as_ref().map(|own| own.confirmed),
        })
    }

    fn page_name(&self, page: usize) -> &str {
        &self.drawn.drawing.schematic.pages[page].name
    }

    /// Parts that are not where a step wanted them.
    fn refused(&self) -> Vec<Value> {
        let is_there = |part: &str| self.draft.state.plan.part(part).is_ok();
        let refused = self.draft.refused.iter();
        let refused = refused.filter(|own| (own.act != Act::Place) == is_there(&own.part));
        let refused = refused.map(|own| {
            let step = match own.act {
                Act::Place => "place",
                Act::Move => "move",
                Act::Exchange => "set",
            };
            json!({"ref": own.part, "step": step, "near": own.near})
        });
        refused.collect()
    }

    fn sheets(&self) -> Vec<Value> {
        let drawing = &self.drawn.drawing;
        let plan = &self.draft.state.plan;
        let sheets = self.draft.changed().map(|changed| {
            let Changed { page, sheet, .. } = changed;
            let of_page = |net: &&DrawnNet| net.page == page;
            let nets = || drawing.nets.iter().filter(of_page);
            let groups = plan.groups().iter().zip(&drawing.groups).enumerate();
            let groups = groups.filter_map(|(index, (group, drawn))| {
                let drawn = drawn.filter(|_| group.page == page)?;
                let own = plan.content(Place::Group(index));
                // One that was there and is as it was says nothing.
                let is_same = group.frame() == Some(drawn.area)
                    && own == self.draft.basis().plan.content(Place::Group(index));
                (!is_same).then(|| {
                    json!({
                        "group": group.name,
                        "title": group.title,
                        "isNew": !group.is_old(),
                        "area": area_json(drawn.area),
                        "zero": spot_json(drawn.zero),
                        "parts": references(own, &drawing.schematic.pages[page].path),
                    })
                })
            });
            let old = changed.before.map_or(&[][..], |before| &before.boxes);
            let boxes = sheet.boxes.iter().filter(|own| !old.contains(own));
            let boxes = boxes.filter_map(|own| {
                let mut pages = drawing.schematic.pages.iter();
                let below = pages.find(|below| {
                    let above = below.parent.as_ref();
                    above.is_some_and(|(above, id)| *above == page && *id == own.id)
                })?;
                Some(json!({"sheet": below.name, "area": area_json(own.area)}))
            });
            json!({
                "sheet": self.page_name(page),
                "file": sheet.file,
                "isNew": changed.before.is_none(),
                "size": spot_json(sheet.paper),
                "boxes": boxes.collect::<Vec<_>>(),
                "groups": groups.collect::<Vec<_>>(),
                "lines": nets().map(|net| net.lines).sum::<usize>(),
                "signs": nets().map(|net| net.signs).sum::<usize>(),
            })
        });
        sheets.collect()
    }

    /// The flaws that the draft is the reason for, and the number of others on
    /// the same sheets.
    fn violations(&self) -> (Vec<Value>, usize) {
        let mut found = Vec::new();
        let mut old = 0;
        for own in self.draft.changed() {
            let (flaws, others) = own.flaws();
            old += others;
            for flaw in flaws {
                let mut value = flaw_json(own.sheet, own.path, &flaw);
                value["sheet"] = json!(self.page_name(own.page));
                self.draft.set_place(&mut value, own.page, flaw.at);
                found.push(value);
            }
        }
        (found, old)
    }

    fn name(&self, end: &End) -> String {
        self.draft.state.plan.end_name(end)
    }

    /// What was asked for and has no place.
    fn no_room(&self) -> Vec<Value> {
        let drawing = &self.drawn.drawing;
        let mut found = Vec::new();
        for net in &drawing.nets {
            let sheet = self.page_name(net.page);
            let pins = net.missed.iter().map(|own| {
                let what = format!("a line or a label at {}", own.name);
                json!({"what": what, "net": net.name, "sheet": sheet, "near": near(own)})
            });
            found.extend(pins);
            let flags = net.without_flag.iter().map(|end| {
                json!({"what": format!("the source at {}", self.name(end)), "net": net.name, "sheet": sheet})
            });
            found.extend(flags);
        }
        let groups = self.draft.state.plan.groups().iter().zip(&drawing.groups);
        let groups = groups.filter(|(_, drawn)| drawn.is_some_and(|drawn| !drawn.has_room));
        found.extend(groups.map(|(group, _)| {
            json!({"what": format!("the group {}", group.name), "sheet": self.page_name(group.page)})
        }));
        found
    }

    /// Pins that the draft leaves open without saying so.
    fn open_pins(&self) -> Vec<String> {
        let before: BTreeSet<End> = self.draft.basis().plan.open_ends().into_iter().collect();
        let now = self.drawn.drawing.open.iter();
        self.names(now.filter(|end| !before.contains(end)))
    }

    /// Pins by reference and number. Their ends are in the order of random ids.
    fn names<'a>(&self, ends: impl Iterator<Item = &'a End>) -> Vec<String> {
        let mut names: Vec<String> = ends.map(|end| self.name(end)).collect();
        names.sort_by_cached_key(|name| natural(name));
        names
    }

    /// Pins of new symbols that point into their body, `U3.4`.
    fn pins_inside(&self) -> Vec<String> {
        let plan = &self.draft.state.plan;
        let mut found = Vec::new();
        for own in plan.symbols().filter(|found| found.symbol.is_part()) {
            let path = &plan.schematic().pages[own.page].path;
            let reference = own.symbol.reference(path);
            let before = self.draft.basis().plan.part(reference);
            let is_old = before.is_ok_and(|units| {
                let mut units = units.iter();
                units.any(|unit| unit.symbol.lib == own.symbol.lib)
            });
            if !is_old {
                let (lib, unit) = (&own.symbol.lib, own.symbol.unit_on(path));
                let pins = lib.pins_inward(unit, own.symbol.style).into_iter();
                found.extend(pins.map(|pin| format!("{reference}.{}", pin.number)));
            }
        }
        found
    }

    fn without_source(&self) -> Vec<String> {
        let of = |schematic: &pcbcraft_domain::schematic::Schematic| {
            let nets = Nets::of(schematic);
            let open = nets.without_source(schematic).into_iter();
            open.map(|net| pcbcraft_domain::schematic::shown(&net.name))
                .collect::<BTreeSet<String>>()
        };
        let before = of(&self.draft.basis().schematic);
        let now = of(&self.drawn.drawing.schematic).into_iter();
        now.filter(|name| !before.contains(name)).collect()
    }

    fn mistake(&self, mistake: &Mistake) -> Value {
        let (what, ends) = match mistake {
            Mistake::Split(ends) => ("not connected", ends),
            Mistake::Joined(ends) => ("connected by mistake", ends),
        };
        json!({"what": what, "pins": self.names(ends.iter())})
    }

    /// New parts beside the frames of their sheet.
    fn without_group(&self) -> Vec<String> {
        let mut found = Vec::new();
        for own in self.draft.changed() {
            let frames = own.sheet.titled_frames();
            if own.before.is_some() && frames.is_empty() {
                continue;
            }
            let known = own.before.map_or(&[][..], |before| &before.symbols);
            let known: BTreeSet<&str> = known.iter().map(|symbol| symbol.id.as_str()).collect();
            let new = own.sheet.symbols.iter().filter(|symbol| {
                let is_inside = frames.iter().any(|(area, _)| area.holds(symbol.at));
                symbol.is_part() && !is_inside && !known.contains(&*symbol.id)
            });
            found.extend(new.map(|symbol| symbol.reference(own.path).to_string()));
        }
        found
    }

    /// Units of new parts that are nowhere, `U3B`.
    fn missing_units(&self) -> Vec<String> {
        let known: BTreeSet<String> = all_parts(&self.draft.basis().plan).collect();
        let plan = &self.draft.state.plan;
        let new: BTreeSet<String> = all_parts(plan)
            .filter(|name| !known.contains(name))
            .collect();
        let mut found = Vec::new();
        for reference in new {
            let Ok(units) = plan.part(&reference) else {
                continue;
            };
            let pages = &plan.schematic().pages;
            let placed: Vec<u32> = units
                .iter()
                .map(|found| found.symbol.unit_on(&pages[found.page].path))
                .collect();
            let all = 1..=units[0].symbol.lib.units();
            let missing = all.filter(|unit| !placed.contains(unit));
            found.extend(missing.map(|unit| format!("{reference}{}", unit_letter(unit))));
        }
        found
    }
}

/// What is in the way at a pin.
fn near(missed: &Missed) -> Vec<String> {
    let part = missed.name.split('.').next().unwrap_or_default();
    let near = missed.near.iter().map(|what| {
        if what == part {
            format!("{part} itself")
        } else {
            what.clone()
        }
    });
    near.collect()
}

/// The references of all parts.
fn all_parts(plan: &Plan) -> impl Iterator<Item = String> + '_ {
    let parts = plan.symbols().filter(|found| found.symbol.is_part());
    parts.map(|found| {
        let path = &plan.schematic().pages[found.page].path;
        found.symbol.reference(path).to_string()
    })
}

/// A summary as text. What is empty is left out.
fn text(summary: &Value) -> String {
    let list = |key: &str| summary[key].as_array().cloned().unwrap_or_default();
    let word = |value: &Value| match value.as_str() {
        Some(text) => text.to_string(),
        None => value.to_string(),
    };
    let words = |values: &[Value]| values.iter().map(word).collect::<Vec<_>>().join(", ");
    let amount = |count: u64, one: &str, many: &str| match count {
        1 => format!("1 {one}"),
        count => format!("{count} {many}"),
    };
    let counted = |key: &str, one: &str, many: &str| {
        let count = list(key).len() as u64;
        (count > 0).then(|| amount(count, one, many))
    };
    let left = [
        counted("refused", "refused part", "refused parts"),
        counted("violations", "violation", "violations"),
        counted("noRoom", "thing without room", "things without room"),
        counted("openPins", "open pin", "open pins"),
        counted(
            "withoutSource",
            "net without a source",
            "nets without a source",
        ),
        counted("wrong", "wrong connection", "wrong connections"),
        counted(
            "unusedVariants",
            "variant without a part",
            "variants without a part",
        ),
        counted(
            "badFootprints",
            "footprint that does not fit",
            "footprints that do not fit",
        ),
    ];
    let left: Vec<String> = left.into_iter().flatten().collect();
    let state = if left.is_empty() {
        "complete".to_string()
    } else {
        format!("left to do: {}", left.join(", "))
    };
    let kicad = match summary["verified"] {
        Value::Bool(true) => "KiCad found nothing wrong",
        Value::Bool(false) => "KiCad found errors",
        _ => "Not checked by KiCad yet",
    };
    let steps = summary["steps"].as_u64().unwrap_or_default();
    let steps = amount(steps, "step", "steps");
    let mut lines = vec![format!("{steps}, {state}. {kicad}.")];
    for sheet in list("sheets") {
        let is_new = if sheet["isNew"] == true { ", new" } else { "" };
        lines.push(format!(
            "{}  {}{is_new}",
            word(&sheet["sheet"]),
            word(&sheet["file"])
        ));
        let area = |area: &Value| {
            let [left, top, right, bottom] =
                ["xMin", "yMin", "xMax", "yMax"].map(|key| area[key].clone());
            format!("[{left}, {top}] to [{right}, {bottom}]")
        };
        for own in sheet["boxes"].as_array().into_iter().flatten() {
            let (name, area) = (word(&own["sheet"]), area(&own["area"]));
            lines.push(format!("  box of {name} at {area}"));
        }
        for group in sheet["groups"].as_array().into_iter().flatten() {
            let (area, parts) = (area(&group["area"]), group["parts"].as_array());
            lines.push(format!(
                "  {} at {area}: {}",
                word(&group["group"]),
                words(parts.map_or(&[], Vec::as_slice))
            ));
        }
        let [drawn, signs] = ["lines", "signs"].map(|key| sheet[key].as_u64().unwrap_or_default());
        lines.push(format!(
            "  {}, {}",
            amount(drawn, "line", "lines"),
            amount(signs, "label or supply symbol", "labels and supply symbols")
        ));
    }
    for own in list("refused") {
        let what = match own["step"].as_str() {
            Some("move") => "was not moved",
            Some("set") => "did not get its symbol",
            _ => "is not placed",
        };
        lines.push(format!(
            "{} {what}, it would be too near to {}. {}",
            word(&own["ref"]),
            word(&own["near"]),
            if own["step"] == "set" {
                "Move the part first"
            } else {
                "Choose another place"
            }
        ));
    }
    for own in list("violations") {
        let mut line = format!("{}: {}", word(&own["rule"]), word(&own["what"]));
        if let Some(other) = own["other"].as_str() {
            line.push_str(&format!(" and {other}"));
        }
        let place = match own["group"].as_str() {
            Some(group) => format!("in {group}"),
            None => format!("on {}", word(&own["sheet"])),
        };
        line.push_str(&format!(" at {} {place}", own["at"]));
        if own["requiredMm"].is_number() {
            line.push_str(&format!(
                ", {} mm apart, {} needed",
                own["gapMm"], own["requiredMm"]
            ));
        }
        lines.push(line);
    }
    for own in list("noRoom") {
        let near = own["near"].as_array().map_or(&[][..], Vec::as_slice);
        let near = match near {
            [] => String::new(),
            near => format!(", near {}", words(near)),
        };
        lines.push(format!(
            "no room for {} on {}{near}",
            word(&own["what"]),
            word(&own["sheet"])
        ));
    }
    for own in list("wrong") {
        let pins = own["pins"].as_array().map_or(&[][..], Vec::as_slice);
        lines.push(format!(
            "{}: {}. This is a mistake of pcbcraft",
            word(&own["what"]),
            words(pins)
        ));
    }
    for own in list("badFootprints") {
        let parts = own["parts"].as_array().map_or(&[][..], Vec::as_slice);
        lines.push(format!(
            "footprint {} of {}: {}",
            word(&own["footprint"]),
            words(parts),
            word(&own["what"])
        ));
    }
    let mut note = |key: &str, title: &str, advice: &str| {
        let own = list(key);
        if !own.is_empty() {
            lines.push(format!("{title}: {}. {advice}", words(&own)));
        }
    };
    note(
        "openPins",
        "open pins",
        "Connect them, or leave them open with no_connect",
    );
    note(
        "withoutSource",
        "nets without a source",
        "Say at which pin the power comes in with source",
    );
    note(
        "madeUpNames",
        "names made from a pin",
        "Give the nets a name with net",
    );
    note(
        "withoutGroup",
        "parts without a group",
        "Place them with group",
    );
    note(
        "missingUnits",
        "units that are not placed",
        "Place them with unit",
    );
    note(
        "withoutFootprint",
        "parts without a footprint",
        "Give them one with footprint, find_footprint looks for it",
    );
    note(
        "pinsInside",
        "pins that point into their symbol",
        "Lines there go through it. Turn the pins in the library",
    );
    let labels = list("labels");
    if !labels.is_empty() {
        let labels = labels.iter().map(|own| {
            let why = if own["why"] == "far" {
                "too far, or around too many corners"
            } else {
                "something in the way"
            };
            format!("{} ({why})", word(&own["net"]))
        });
        let labels: Vec<String> = labels.collect();
        lines.push(format!("labels instead of lines: {}", labels.join(", ")));
    }
    if summary["oldViolations"] != 0 {
        lines.push(format!(
            "{} violations were on these sheets before",
            summary["oldViolations"]
        ));
    }
    lines.join("\n") + "\n"
}
