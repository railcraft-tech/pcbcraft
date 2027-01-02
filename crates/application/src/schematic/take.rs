//! What each step does to the plan.

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_domain::schematic::{
    BoxShape, Crowd, End, Exchanged, GlobalSign, LabelShape, LibSymbol, Marks, Moving, NewSymbol,
    Place, Plan, Spot, Stamp, Swept, Symbol, Turn,
};
use serde_json::{json, Value};

use super::read::{area_json, part_pins, pins_json, spot_json, variation_json};
use super::steps::*;
use super::Basis;

/// The plan with some steps on it, and where the next one goes when it does not
/// say so.
#[derive(Clone)]
pub(super) struct State {
    pub plan: Arc<Plan>,
    /// The page of the sheet or group that was made last.
    pub page: Option<usize>,
    group: Option<usize>,
    /// What every title block says, also that of a sheet that is made later.
    for_all: StampTexts,
}

/// What steps write into title blocks. A text that no step gave stays as it is.
#[derive(Clone, Default)]
struct StampTexts {
    revision: Option<String>,
    date: Option<String>,
    company: Option<String>,
    comments: Option<Vec<String>>,
}

impl StampTexts {
    fn of(own: &SheetStep) -> Self {
        let comments = own.comments.as_ref().map(|texts| {
            let filled = texts.iter().rposition(|text| !text.is_empty());
            texts[..filled.map_or(0, |last| last + 1)].to_vec()
        });
        Self {
            revision: own.rev.clone(),
            date: own.date.clone(),
            company: own.company.clone(),
            comments,
        }
    }

    fn is_empty(&self) -> bool {
        let texts = [&self.revision, &self.date, &self.company];
        texts.iter().all(|own| own.is_none()) && self.comments.is_none()
    }

    /// These, and the earlier ones where these say nothing.
    fn over(self, earlier: Self) -> Self {
        Self {
            revision: self.revision.or(earlier.revision),
            date: self.date.or(earlier.date),
            company: self.company.or(earlier.company),
            comments: self.comments.or(earlier.comments),
        }
    }

    fn write(&self, stamp: &mut Stamp) {
        for (place, text) in [
            (&mut stamp.revision, &self.revision),
            (&mut stamp.date, &self.date),
            (&mut stamp.company, &self.company),
        ] {
            if let Some(text) = text {
                place.clone_from(text);
            }
        }
        if let Some(comments) = &self.comments {
            stamp.comments.clone_from(comments);
        }
    }
}

/// What became of a step.
pub(super) struct Taken {
    /// It with everything written out. None when a part would stand too near to
    /// something, and when there was nothing to do.
    pub step: Option<Step>,
    pub answer: Value,
    /// What a part stands too near to.
    pub crowd: Vec<Crowd>,
}

/// The two ways to say where a part goes.
struct Target<'a> {
    at: Option<Steps>,
    pin: Option<&'a str>,
    from: Option<&'a str>,
    by: Option<Steps>,
}

impl State {
    pub fn new(plan: Arc<Plan>) -> Self {
        Self {
            plan,
            page: None,
            group: None,
            for_all: StampTexts::default(),
        }
    }

    /// Does a step. After an error, and when it was refused, the state is not to
    /// be used any more.
    pub fn take(&mut self, step: Step, basis: &Basis) -> Result<Taken> {
        match step {
            Step::Sheet(own) => self.sheet(own),
            Step::Group(own) => self.group(own),
            Step::Place(own) => self.place(own, basis),
            Step::Move(own) => self.move_part(own),
            Step::Set(own) => self.set(own, basis),
            Step::Variant(own) => self.variant(own),
            Step::Delete(own) => self.delete(own),
            Step::Connect(own) => self.connect(own),
            Step::Net(own) => self.net(own),
            Step::Power(own) => self.power(own, basis),
            Step::Source(own) => self.source(own, basis),
            Step::Disconnect(own) => self.disconnect(own),
            Step::NoConnect(own) => self.no_connect(own),
            Step::Text(own) => self.text(own),
            Step::SetText(own) => self.set_text(own),
            Step::Clear(own) => self.clear(own),
            Step::Sweep(own) => self.sweep(own),
        }
    }

    fn plan(&mut self) -> &mut Plan {
        Arc::make_mut(&mut self.plan)
    }

    fn page_name(&self, page: usize) -> String {
        self.plan.schematic().pages[page].name.clone()
    }

    fn sheet(&mut self, mut own: SheetStep) -> Result<Taken> {
        let known = self.known_page(&own)?;
        let is_new = known.is_none();
        let page = match known {
            Some(page) => {
                self.check_known(page, &own)?;
                if let Some(at) = own.at {
                    self.plan().move_box(page, at.spot())?;
                }
                if let Some(title) = &own.title {
                    self.plan().set_title(page, title);
                }
                page
            }
            None => self.add_sheet(&mut own)?,
        };
        if let Some(text) = &own.description {
            self.plan().describe(page, text)?;
        }
        if let Some(paper) = &own.paper {
            self.plan().set_paper(page, paper)?;
        }
        if own.size.is_some() || own.pins.is_some() {
            let pins = own.pins.clone().unwrap_or_default();
            let shape = BoxShape {
                size: own.size.map(Steps::spot),
                sides: [pins.left, pins.right],
            };
            self.plan().shape_box(page, shape)?;
        }
        self.stamp(page, &own)?;
        (self.page, self.group) = (Some(page), None);
        let schematic = self.plan.schematic();
        let sheet = &schematic.sheets[schematic.pages[page].sheet];
        let name = self.page_name(page);
        let answer = json!({"sheet": name, "file": sheet.file, "isNew": is_new});
        if !is_new {
            own.name = name;
        }
        Ok(Taken::done(Step::Sheet(own), answer))
    }

    /// Fills in the title block.
    fn stamp(&mut self, page: usize, own: &SheetStep) -> Result<()> {
        let comments = own.comments.as_deref();
        ensure!(
            comments.is_none_or(|own| own.len() <= Stamp::MOST_COMMENTS),
            "a title block has room for {} comments",
            Stamp::MOST_COMMENTS
        );
        let texts = StampTexts::of(own);
        let is_for_all = own.all_sheets == Some(true);
        ensure!(
            !texts.is_empty() || !is_for_all,
            "all_sheets is for rev, date, company, and comments"
        );
        if texts.is_empty() {
            return Ok(());
        }
        let pages = if is_for_all {
            0..self.plan.schematic().pages.len()
        } else {
            page..page + 1
        };
        for page in pages {
            self.plan().set_stamp(page, |stamp| texts.write(stamp));
        }
        if is_for_all {
            self.for_all = texts.over(std::mem::take(&mut self.for_all));
        }
        Ok(())
    }

    /// The page that a step means, when it is there already.
    fn known_page(&self, own: &SheetStep) -> Result<Option<usize>> {
        if own.name.contains('/') {
            return Ok(Some(self.plan.page(&own.name)?));
        }
        let above = self.plan.page(own.parent.as_deref().unwrap_or("/"))?;
        let name = format!("{}{}/", self.page_name(above), own.name);
        let mut pages = self.plan.schematic().pages.iter();
        Ok(pages.position(|page| page.name.eq_ignore_ascii_case(&name)))
    }

    /// Whether a step means the sheet that is there. Its file and the sheet with
    /// its box cannot change.
    fn check_known(&self, page: usize, own: &SheetStep) -> Result<()> {
        let schematic = self.plan.schematic();
        let sheet = &schematic.sheets[schematic.pages[page].sheet];
        let above = schematic.pages[page].parent.as_ref();
        let above = above.map_or_else(String::new, |(above, _)| self.page_name(*above));
        let parent = own.parent.as_deref().map(|name| self.plan.page(name));
        let parent = parent.transpose()?.map(|page| self.page_name(page));
        for (what, given, is) in [
            ("file", &own.file, &sheet.file),
            ("parent", &parent, &above),
        ] {
            ensure!(
                given.as_ref().is_none_or(|given| given == is),
                "the sheet {} is there already, with the {what} '{is}'. Leave out {what}, or give the new sheet another name",
                self.page_name(page)
            );
        }
        Ok(())
    }

    fn add_sheet(&mut self, own: &mut SheetStep) -> Result<usize> {
        let above = self.plan.page(own.parent.as_deref().unwrap_or("/"))?;
        let file = match own.file.take() {
            Some(file) => file,
            None => {
                let schematic = self.plan.schematic();
                let beside = &schematic.sheets[schematic.pages[above].sheet].file;
                let folder = beside.rfind('/').map_or("", |end| &beside[..=end]);
                format!("{folder}{}.kicad_sch", file_name(&own.name))
            }
        };
        let is_inside = !file.starts_with('/') && !file.contains(['\\', ':']);
        ensure!(
            file.ends_with(".kicad_sch") && is_inside && !file.split('/').any(|part| part == ".."),
            "'{file}' is not a file for a sheet. Write one such as power.kicad_sch, in the folder of the project"
        );
        let title = own.title.as_ref().unwrap_or(&own.name).clone();
        let at = own.at.map(Steps::spot);
        let page = self.plan().add_sheet(above, &own.name, &file, &title, at)?;
        if !self.for_all.is_empty() {
            let texts = self.for_all.clone();
            self.plan().set_stamp(page, |stamp| texts.write(stamp));
        }
        own.parent = Some(self.page_name(above));
        own.file = Some(file);
        Ok(page)
    }

    fn group(&mut self, mut own: GroupStep) -> Result<Taken> {
        let known = self.plan.find_group(&own.name)?;
        let group = match known {
            Some(group) => {
                let is = &self.plan.groups()[group];
                let title = own.title.as_ref();
                ensure!(
                    title.is_none_or(|title| *title == is.title),
                    "the group {} is there already, with the title '{}'. Leave out title, or give the new group another name",
                    own.name,
                    is.title
                );
                self.check_sheet(Place::Group(group), own.sheet.as_deref(), || {
                    format!("the group {}", own.name)
                })?;
                if let Some(at) = own.at {
                    self.plan().move_group(group, at.spot());
                }
                group
            }
            None => {
                let page = self.page_for(own.sheet.as_deref())?;
                let title = own.title.as_ref().unwrap_or(&own.name).clone();
                let at = own.at.map(Steps::spot);
                self.plan().add_group(page, &own.name, &title, at)?
            }
        };
        let page = self.plan.groups()[group].page;
        (self.page, self.group) = (Some(page), Some(group));
        let sheet = self.page_name(page);
        let answer = json!({"group": own.name, "sheet": sheet, "isNew": known.is_none()});
        own.sheet = Some(sheet);
        Ok(Taken::done(Step::Group(own), answer))
    }

    /// Whether something is on the sheet that a step names.
    fn check_sheet(
        &self,
        place: Place,
        sheet: Option<&str>,
        what: impl Fn() -> String,
    ) -> Result<()> {
        let Some(sheet) = sheet else { return Ok(()) };
        let own = self.plan.sheet_of(place);
        ensure!(
            own == self.plan.schematic().pages[self.plan.page(sheet)?].sheet,
            "{} is on the sheet {}. Leave out sheet",
            what(),
            self.names_of(place).0
        );
        Ok(())
    }

    /// The page with a name. Without one that of the last sheet or group, or the
    /// only one there is.
    fn page_for(&self, name: Option<&str>) -> Result<usize> {
        let pages = &self.plan.schematic().pages;
        match (name, self.page) {
            (Some(name), _) => Ok(self.plan.page(name)?),
            (None, Some(page)) => Ok(page),
            (None, None) if pages.len() == 1 => Ok(0),
            (None, None) => {
                let names: Vec<&str> = pages.iter().map(|page| page.name.as_str()).collect();
                bail!("say on which sheet with sheet: {}", names.join(", "))
            }
        }
    }

    /// Where something goes: into the group that the step names, to the pin `from`,
    /// to `at` on the sheet that it names, or to the last group or sheet. What is
    /// put into the frame of a group belongs to the group.
    fn place_for(
        &self,
        sheet: Option<&str>,
        group: Option<&str>,
        from: Option<&str>,
        at: Option<Steps>,
    ) -> Result<Place> {
        let place = match (group, from, sheet, self.group) {
            (Some(group), ..) => Place::Group(self.plan.group(group)?),
            (None, Some(from), ..) => self.pin_at(from)?.1,
            (None, None, None, Some(group)) => Place::Group(group),
            _ => {
                let page = self.page_for(sheet)?;
                let sheet = Place::Sheet(self.plan.schematic().pages[page].sheet);
                at.map_or(sheet, |at| self.plan.place_at(sheet, at.spot()))
            }
        };
        self.check_sheet(place, sheet, || match (group, from) {
            (Some(group), _) => format!("the group {group}"),
            _ => from.unwrap_or("it").to_string(),
        })?;
        Ok(place)
    }

    /// The names of a place: its sheet and its group.
    fn names_of(&self, place: Place) -> (String, Option<String>) {
        let page = self.plan.pages_of(self.plan.sheet_of(place)).next();
        let group = match place {
            Place::Group(group) => Some(self.plan.groups()[group].name.clone()),
            Place::Sheet(_) => None,
        };
        (self.page_name(page.unwrap_or(0)), group)
    }

    /// Where a single pin of a part is.
    fn pin_at(&self, text: &str) -> Result<(Spot, Place)> {
        let ends = self.plan.ends(text)?;
        let spots = ends.iter().filter_map(|end| self.plan.spot_of(end));
        let mut spots: Vec<(Spot, Place)> = spots.collect();
        spots.dedup_by_key(|(spot, _)| *spot);
        match spots[..] {
            [spot] => Ok(spot),
            _ => bail!(
                "{text} are several pins: {}. Say which one by its number",
                self.names(&ends)
            ),
        }
    }

    /// Where a symbol has to be so that it, or one of its pins, is at a target.
    fn origin(
        &self,
        to: &Target,
        lib: &LibSymbol,
        unit: u32,
        turn: Turn,
        place: Place,
    ) -> Result<Option<Spot>> {
        let spot = match (to.at, to.from) {
            (Some(_), Some(_)) => bail!("say where with at, or with from and by, not with both"),
            (Some(at), None) => {
                ensure!(to.by.is_none(), "by goes with from, the pin to count from");
                at.spot()
            }
            (None, Some(from)) => {
                let by = to.by.with_context(|| {
                    format!("say how far from {from} with by: [x, y], in steps of 1.27 mm to the right and down")
                })?;
                let (spot, its_place) = self.pin_at(from)?;
                let name = |place: Place| match self.names_of(place) {
                    (_, Some(group)) => format!("in the group {group}"),
                    (sheet, None) => format!("on the sheet {sheet}"),
                };
                ensure!(
                    its_place == place,
                    "{from} is {}, and this part {}. Places are counted from a pin that is there too",
                    name(its_place),
                    name(place)
                );
                spot + by.spot()
            }
            (None, None) => {
                let is_loose = to.pin.is_some() || to.by.is_some();
                ensure!(!is_loose, "pin and by go with from, the pin to count from");
                return Ok(None);
            }
        };
        let Some(pin) = to.pin else {
            return Ok(Some(spot));
        };
        let pins = lib.pins_called(pin, unit, 1);
        let Some(first) = pins.first() else {
            let known = lib.pins_of(unit, 1).map(|pin| pin.number.as_str());
            bail!(pcbcraft_domain::names::unknown(
                &format!("pin of {}", lib.id),
                pin,
                &known.collect::<Vec<_>>()
            ));
        };
        ensure!(
            pins.iter().all(|own| own.at == first.at),
            "{} has several pins {pin}. Say which one by its number",
            lib.id
        );
        Ok(Some(spot - turn.apply(first.at)))
    }

    fn place(&mut self, mut own: PlaceStep, basis: &Basis) -> Result<Taken> {
        let (sheet, group) = (own.sheet.as_deref(), own.group.as_deref());
        let place = self.place_for(sheet, group, own.from.as_deref(), own.at)?;
        // One more unit of a part is like the others.
        let known = self.plan.part(&own.r#ref).ok();
        let known = known.map(|found| found[0].symbol);
        let lib = match (known, &own.symbol) {
            (Some(known), None) => Arc::clone(&known.lib),
            (Some(known), Some(id)) if known.lib_id == *id => Arc::clone(&known.lib),
            (_, Some(id)) => basis.libraries.symbol(id, &basis.schematic)?,
            (None, None) => bail!("say which symbol {} has, such as Device:R", own.r#ref),
        };
        let mut fields = Vec::new();
        for field in known.iter().flat_map(|known| &known.fields) {
            if field.name != "Reference" {
                fields.push((field.name.clone(), field.value.clone()));
            }
        }
        // One more unit is as the others are.
        let marks = Marks {
            dnp: own.dnp.or(known.map(|known| known.dnp)),
            in_bom: own.in_bom.or(known.map(|known| known.in_bom)),
            in_pos: own.in_pos.or(known.map(|known| known.in_pos)),
        };
        fields.extend(named_fields(&own.value, &own.footprint, &own.fields)?);
        let unit = own.unit.unwrap_or(1);
        let turn = turn(own.rotation, own.mirror, Turn::default())?;
        let target = Target {
            at: own.at,
            pin: own.pin.as_deref(),
            from: own.from.as_deref(),
            by: own.by,
        };
        let at = self.origin(&target, &lib, unit, turn, place)?;
        let new = NewSymbol {
            at: at.context(NO_PLACE)?,
            lib,
            reference: own.r#ref.clone(),
            turn,
            unit,
            fields,
            marks,
        };
        let mut crowd = Vec::new();
        let mut placed = self.plan().place(new.clone(), place, false)?;
        if let (Err(near), Some(true)) = (&placed, own.force) {
            crowd.clone_from(near);
            placed = self.plan().place(new, place, true)?;
        }
        let id = match placed {
            Ok(id) => id,
            Err(near) => return Ok(Taken::refused(near)),
        };
        let answer = self.part_answer(&id, place);
        own.r#ref = answer["ref"].as_str().unwrap_or_default().to_string();
        own.symbol = answer["symbol"].as_str().map(str::to_string);
        (own.sheet, own.group) = self.stored(place);
        Ok(Taken {
            crowd,
            ..Taken::done(Step::Place(own), answer)
        })
    }

    /// How a step names a place: a group is enough.
    fn stored(&self, place: Place) -> (Option<String>, Option<String>) {
        match self.names_of(place) {
            (_, Some(group)) => (None, Some(group)),
            (sheet, None) => (Some(sheet), None),
        }
    }

    /// A part as it stands now.
    fn part_answer(&self, id: &str, place: Place) -> Value {
        let mut symbols = self.plan.symbols().filter(|found| found.symbol.id == id);
        let Some(found) = symbols.next() else {
            return json!({});
        };
        let symbol = found.symbol;
        let path = &self.plan.schematic().pages[found.page].path;
        let (sheet, group) = self.names_of(place);
        let unit = symbol.unit_on(path);
        let body = symbol.drawn_body(0, path);
        let body = body.parts.iter().map(|(_, area)| *area);
        let mut answer = json!({
            "ref": symbol.reference(path),
            "symbol": symbol.lib_id,
            "sheet": sheet,
            "at": spot_json(symbol.at),
            "area": body.reduce(|one, other| one.with(other)).map(area_json),
            "pins": pins_json(symbol, unit),
        });
        if let Some(group) = group {
            answer["group"] = json!(group);
        }
        if symbol.lib.units() > 1 {
            answer["unit"] = json!(unit);
        }
        let others = symbols.map(|found| {
            let path = &self.plan.schematic().pages[found.page].path;
            found.symbol.reference(path)
        });
        let others: Vec<&str> = others.collect();
        if !others.is_empty() {
            // The same symbol on the other pages of its sheet.
            answer["also"] = json!(others);
        }
        answer
    }

    /// Where a part goes that is moved to a spot on its sheet. It stays in its
    /// group, unless it goes into the frame of another.
    fn place_near(&self, old: Place, at: Option<Steps>) -> Place {
        let is_on_sheet = match old {
            Place::Sheet(_) => true,
            Place::Group(group) => self.plan.groups()[group].is_old(),
        };
        let sheet = Place::Sheet(self.plan.sheet_of(old));
        let there = at.filter(|_| is_on_sheet);
        match there.map(|at| self.plan.place_at(sheet, at.spot())) {
            Some(Place::Group(group)) => Place::Group(group),
            _ => old,
        }
    }

    fn move_part(&mut self, mut own: MoveStep) -> Result<Taken> {
        let found = self.plan.unit(&own.r#ref, own.unit)?;
        let (old, symbol) = (found.place, found.symbol);
        let unit = symbol.unit_on(&self.plan.schematic().pages[found.page].path);
        let (sheet, group) = (own.sheet.as_deref(), own.group.as_deref());
        let place = match (sheet, group, own.from.as_deref()) {
            (None, None, None) => self.place_near(old, own.at),
            (sheet, group, from) => self.place_for(sheet, group, from, own.at)?,
        };
        let turn = turn(own.rotation, own.mirror, symbol.turn)?;
        let target = Target {
            at: own.at,
            pin: own.pin.as_deref(),
            from: own.from.as_deref(),
            by: own.by,
        };
        let at = self.origin(&target, &symbol.lib, unit, turn, place)?;
        ensure!(at.is_some() || place == old, NO_PLACE);
        ensure!(
            at.is_some() || turn != symbol.turn,
            "a move needs at, from and by, rotation, or mirror"
        );
        let to = Moving {
            at,
            turn: Some(turn),
            place: Some(place),
        };
        let has_new_sheet = self.plan.sheet_of(place) != self.plan.sheet_of(old);
        let mut crowd = Vec::new();
        let mut moved = self.plan().move_part(&own.r#ref, own.unit, to, false)?;
        if let (Err(near), Some(true)) = (&moved, own.force) {
            crowd.clone_from(near);
            moved = self.plan().move_part(&own.r#ref, own.unit, to, true)?;
        }
        let id = match moved {
            Ok(id) => id,
            Err(near) => return Ok(Taken::refused(near)),
        };
        let mut answer = self.part_answer(&id, place);
        if has_new_sheet {
            answer["note"] = json!("The board finds the part by its sheet. Update the PCB with the option to re-link footprints by their references");
        }
        (own.sheet, own.group) = self.stored(place);
        Ok(Taken {
            crowd,
            ..Taken::done(Step::Move(own), answer)
        })
    }

    fn variant(&mut self, own: VariantStep) -> Result<Taken> {
        let is_new = self.plan().add_variant(&own.name)?;
        let answer = json!({"variant": own.name, "isNew": is_new});
        Ok(Taken::done(Step::Variant(own), answer))
    }

    /// Changes a part in one variant only.
    fn vary(&mut self, own: SetStep, variant: &str) -> Result<Taken> {
        ensure!(
            own.symbol.is_none() && own.refresh.is_none() && own.pins_by.is_none(),
            "a part has the same symbol in every variant"
        );
        ensure!(own.force.is_none(), "force goes with symbol");
        let fields = named_fields(&own.value, &own.footprint, &own.fields)?;
        let marks = own.marks();
        ensure!(
            !fields.is_empty() || !marks.is_empty(),
            "set in a variant needs value, fields, dnp, in_bom, or in_pos"
        );
        self.plan().vary(&own.r#ref, variant, marks, &fields)?;
        let found = &self.plan.part(&own.r#ref)?[0];
        let path = &self.plan.schematic().pages[found.page].path;
        let used = found.symbol.used_on(path);
        let differs = used.and_then(|used| used.variants.get(variant));
        let answer = json!({
            "ref": own.r#ref,
            "variant": variant,
            "differs": differs.map_or_else(|| json!({}), variation_json),
        });
        Ok(Taken::done(Step::Set(own), answer))
    }

    fn set(&mut self, mut own: SetStep, basis: &Basis) -> Result<Taken> {
        if let Some(variant) = own.variant.clone() {
            return self.vary(own, &variant);
        }
        if own.refresh.take() == Some(true) {
            ensure!(
                own.symbol.is_none(),
                "refresh is for the symbol that the part has. Leave out symbol or refresh"
            );
            own.symbol = Some(self.plan.part(&own.r#ref)?[0].symbol.lib_id.clone());
        }
        let fields = named_fields(&own.value, &own.footprint, &own.fields)?;
        let marks = own.marks();
        ensure!(
            !fields.is_empty() || !marks.is_empty() || own.symbol.is_some(),
            "set needs value, footprint, fields, dnp, in_bom, in_pos, symbol, or refresh"
        );
        ensure!(
            own.symbol.is_some() || (own.pins_by.is_none() && own.force.is_none()),
            "pins_by and force go with symbol"
        );
        let mut exchanged = None;
        let mut crowd = Vec::new();
        if let Some(id) = &own.symbol {
            let lib = basis.libraries.installed(id, &basis.schematic)?;
            ensure!(
                lib.power.is_none(),
                "{id} is a supply symbol. power puts it on a net"
            );
            let by = own.pins_by.map(PinsBy::pin_match).unwrap_or_default();
            let mut answer = self.plan().exchange(&own.r#ref, &lib, by, false)?;
            if let (Err(near), Some(true)) = (&answer, own.force) {
                crowd.clone_from(near);
                answer = self.plan().exchange(&own.r#ref, &lib, by, true)?;
            }
            match answer {
                Ok(answer) => exchanged = Some(answer),
                Err(near) => return Ok(Taken::refused(near)),
            }
        }
        self.plan().set_fields(&own.r#ref, &fields)?;
        if !marks.is_empty() {
            self.plan().set_marks(&own.r#ref, marks)?;
        }
        let found = self.plan.part(&own.r#ref)?[0];
        let mut answer = json!({
            "ref": own.r#ref,
            "dnp": found.symbol.dnp,
            "in_bom": found.symbol.in_bom,
            "in_pos": found.symbol.in_pos,
        });
        for name in ["Value", "Footprint"] {
            answer[name.to_lowercase()] = json!(found.symbol.field(name).unwrap_or_default());
        }
        if let Some(exchanged) = exchanged {
            let part = self.part_answer(&found.symbol.id, found.place);
            for key in ["symbol", "area", "pins"] {
                answer[key] = part[key].clone();
            }
            let Exchanged {
                gone,
                new,
                renamed,
                renumbered,
                retyped,
                is_changed,
            } = exchanged;
            answer["isChanged"] = json!(is_changed);
            let gone = gone
                .iter()
                .map(|(pin, net)| json!({"pin": pin, "net": net}));
            answer["gonePins"] = gone.collect();
            answer["newPins"] = json!(new);
            let renamed = renamed.iter();
            let renamed = renamed.map(|(pin, was, is)| json!({"pin": pin, "was": was, "is": is}));
            answer["renamedPins"] = renamed.collect();
            let renumbered = renumbered.iter();
            let renumbered = renumbered.map(|(was, is)| json!({"was": was, "is": is}));
            answer["renumberedPins"] = renumbered.collect();
            let retyped = retyped
                .iter()
                .map(|(pin, was, is)| json!({"pin": pin, "was": was.as_str(), "is": is.as_str()}));
            answer["retypedPins"] = retyped.collect();
        }
        Ok(Taken {
            crowd,
            ..Taken::done(Step::Set(own), answer)
        })
    }

    fn delete(&mut self, own: DeleteStep) -> Result<Taken> {
        if own.r#ref.contains('.') && self.plan.part(&own.r#ref).is_err() {
            return self.delete_port(own);
        }
        let found = self.plan.part(&own.r#ref)?;
        let units = found.iter().map(|found| {
            let path = &self.plan.schematic().pages[found.page].path;
            found.symbol.unit_on(path)
        });
        let units: Vec<u32> = match own.unit {
            Some(unit) => vec![unit],
            None => units.collect(),
        };
        let symbol = found[0].symbol;
        let others = symbol.uses.iter().map(|used| used.reference.clone());
        let others: Vec<String> = others.filter(|name| *name != own.r#ref).collect();
        for unit in units {
            self.plan().remove_part(&own.r#ref, Some(unit))?;
        }
        let mut answer = json!({"ref": own.r#ref});
        if !others.is_empty() {
            answer["also"] = json!(others);
        }
        Ok(Taken::done(Step::Delete(own), answer))
    }

    /// Takes the pin of a sheet box away, with its label on the sheet below.
    fn delete_port(&mut self, own: DeleteStep) -> Result<Taken> {
        let ends = self.plan.ends(&own.r#ref)?;
        let [end] = &ends[..] else {
            bail!("{} are several pins", own.r#ref)
        };
        ensure!(
            end.is_port,
            "{} is the pin of a part, which stays with its part. disconnect takes it off its net",
            own.r#ref
        );
        ensure!(own.unit.is_none(), "unit is for parts");
        self.plan().remove_port(end)?;
        let answer = json!({"ref": own.r#ref});
        Ok(Taken::done(Step::Delete(own), answer))
    }

    /// The pins that texts such as `U1.7` and `U1.GND` mean.
    fn ends(&self, pins: &[String]) -> Result<Vec<End>> {
        ensure!(!pins.is_empty(), "there are no pins in the list");
        let mut ends = Vec::new();
        for pin in pins {
            for end in self.plan.ends(pin)? {
                if !ends.contains(&end) {
                    ends.push(end);
                }
            }
        }
        Ok(ends)
    }

    fn names(&self, ends: &[End]) -> String {
        self.pin_names(ends).join(", ")
    }

    fn pin_names(&self, ends: &[End]) -> Vec<String> {
        ends.iter().map(|end| self.plan.end_name(end)).collect()
    }

    /// What a net is after pins were put on it.
    fn net_answer(&self, net: usize, ends: &[End]) -> Value {
        json!({
            "net": self.plan.net_name(net),
            "pins": self.pin_names(ends),
            "onNet": part_pins(&self.plan, net).len(),
        })
    }

    fn connect(&mut self, own: ConnectStep) -> Result<Taken> {
        let ends = self.ends(&own.pins)?;
        ensure!(
            ends.len() > 1,
            "connect needs two pins or more. To give the net of one a name use net"
        );
        let net = self.plan().connect(&ends, own.force == Some(true))?;
        if let Some(word) = own.style {
            self.plan().set_style(&ends, word.style());
        }
        let answer = self.net_answer(net, &ends);
        Ok(Taken::done(Step::Connect(own), answer))
    }

    fn net(&mut self, own: NetStep) -> Result<Taken> {
        let ends = self.ends(&own.pins)?;
        let sign = GlobalSign::Label(LabelShape::Passive);
        let sign = (own.global == Some(true)).then_some(sign);
        let net = self
            .plan()
            .name(&ends, &own.name, sign, own.force == Some(true))?;
        if let Some(word) = own.style {
            self.plan().set_style(&ends, word.style());
        }
        let answer = self.net_answer(net, &ends);
        Ok(Taken::done(Step::Net(own), answer))
    }

    fn power(&mut self, mut own: PowerStep, basis: &Basis) -> Result<Taken> {
        let ends = self.ends(&own.pins)?;
        let supply = |id: &str| -> Result<GlobalSign> {
            let lib = basis.libraries.symbol(id, &basis.schematic)?;
            let symbol = single(lib);
            GlobalSign::supply(&symbol)
                .with_context(|| format!("{id} is not a supply symbol such as power:GND"))
        };
        // A net that is there already keeps its symbol.
        let known = self.plan.sign_of(&own.name).cloned();
        let sign = match (&own.symbol, known) {
            (Some(id), _) => supply(id)?,
            (None, Some(known)) => known,
            (None, None) => {
                let mut found = usual_symbols(&own.name).into_iter().map(|id| {
                    let sign = supply(&id);
                    (id, sign)
                });
                let first = found
                    .find(|(_, sign)| sign.is_ok())
                    .or_else(|| found.next());
                let (id, sign) = first.context("no supply symbol fits. Say which with symbol")?;
                own.symbol = Some(id);
                sign?
            }
        };
        let force = own.force == Some(true);
        let net = self.plan().name(&ends, &own.name, Some(sign), force)?;
        let mut answer = self.net_answer(net, &ends);
        if let Some(symbol) = &own.symbol {
            answer["symbol"] = json!(symbol);
        }
        Ok(Taken::done(Step::Power(own), answer))
    }

    fn source(&mut self, own: PinsStep, basis: &Basis) -> Result<Taken> {
        let ends = self.ends(&own.pins)?;
        let flag = single(basis.libraries.symbol("power:PWR_FLAG", &basis.schematic)?);
        let (chosen, already) = self.plan().add_sources(&ends, flag);
        let answer = json!({"pins": self.pin_names(&chosen), "already": already});
        Ok(Taken::done(Step::Source(own), answer))
    }

    fn disconnect(&mut self, own: PinsStep) -> Result<Taken> {
        let ends = self.ends(&own.pins)?;
        self.plan().disconnect(&ends)?;
        let answer = json!({"pins": self.pin_names(&ends)});
        Ok(Taken::done(Step::Disconnect(own), answer))
    }

    fn no_connect(&mut self, mut own: PinsStep) -> Result<Taken> {
        ensure!(!own.pins.is_empty(), "there are no pins in the list");
        let mut ends = Vec::new();
        for text in &own.pins {
            if text.contains('.') {
                ends.extend(self.ends(std::slice::from_ref(text))?);
                continue;
            }
            // A whole part: its pins that are not connected yet.
            let part = self.plan.part(text)?;
            let is_its = |end: &End| {
                let mut units = part.iter();
                units.any(|found| (found.page, &found.symbol.id) == (end.page, &end.owner))
            };
            ends.extend(self.plan.open_ends().into_iter().filter(is_its));
        }
        own.pins = self.pin_names(&ends);
        let answer = json!({"pins": own.pins});
        if ends.is_empty() {
            return Ok(Taken::nothing(answer));
        }
        self.plan().leave_open(&ends)?;
        Ok(Taken::done(Step::NoConnect(own), answer))
    }

    fn text(&mut self, mut own: TextStep) -> Result<Taken> {
        let (sheet, group) = (own.sheet.as_deref(), own.group.as_deref());
        let place = self.place_for(sheet, group, None, Some(own.at))?;
        let size = own.size.unwrap_or(1.27);
        check_text(Some(&own.text), Some(size))?;
        self.plan().write(&own.text, own.at.spot(), size, place);
        let (sheet, group) = self.names_of(place);
        (own.sheet, own.group) = self.stored(place);
        let answer = json!({"sheet": sheet, "group": group});
        Ok(Taken::done(Step::Text(own), answer))
    }

    fn set_text(&mut self, own: SetTextStep) -> Result<Taken> {
        let (words, at) = (own.text.as_deref(), own.at.map(Steps::spot));
        ensure!(
            words.is_some() || at.is_some() || own.size.is_some(),
            "say what is to be different: text, at, or size. d.clear(#{{ ids: [\"{}\"] }}) takes it away",
            own.id
        );
        check_text(words, own.size)?;
        let place = self.plan().edit_text(&own.id, words, at, own.size)?;
        let (sheet, group) = self.names_of(place);
        let answer = json!({"sheet": sheet, "group": group});
        Ok(Taken::done(Step::SetText(own), answer))
    }

    fn clear(&mut self, mut own: ClearStep) -> Result<Taken> {
        if let Some(ids) = &own.ids {
            ensure!(
                own.sheet.is_none() && own.group.is_none() && own.what.is_none(),
                "ids say all. Leave out sheet, group, and what"
            );
            ensure!(!ids.is_empty(), "there are no ids in the list");
            self.plan().remove_notes(ids)?;
            let answer = json!({"count": ids.len()});
            return Ok(Taken::done(Step::Clear(own), answer));
        }
        let place = self.place_for(own.sheet.as_deref(), own.group.as_deref(), None, None)?;
        let what = own.what.as_deref();
        let what = what.unwrap_or(&[Clearable::Text, Clearable::Graphics]);
        let kinds: Vec<_> = what.iter().map(|own| own.decoration()).collect();
        let count = self.plan().clear(place, &kinds);
        let (sheet, group) = self.names_of(place);
        let answer = json!({"count": count, "sheet": sheet, "group": group});
        if count == 0 {
            return Ok(Taken::nothing(answer));
        }
        (own.sheet, own.group) = self.stored(place);
        Ok(Taken::done(Step::Clear(own), answer))
    }

    fn sweep(&mut self, mut own: SweepStep) -> Result<Taken> {
        let schematic = self.plan.schematic();
        let sheets = match own.sheet.as_deref() {
            Some(name) => {
                let page = self.plan.page(name)?;
                own.sheet = Some(self.page_name(page));
                let sheet = self.plan.schematic().pages[page].sheet;
                sheet..sheet + 1
            }
            None => 0..schematic.sheets.len(),
        };
        let mut swept = Vec::new();
        for sheet in sheets {
            swept.extend(self.plan().sweep(sheet));
        }
        let gone: Vec<Value> = swept
            .iter()
            .map(|own| swept_json(&self.plan, own))
            .collect();
        let answer = json!({"gone": gone});
        if swept.is_empty() {
            return Ok(Taken::nothing(answer));
        }
        Ok(Taken::done(Step::Sweep(own), answer))
    }
}

fn check_text(words: Option<&str>, size: Option<f64>) -> Result<()> {
    ensure!(
        words.is_none_or(|words| !words.trim().is_empty()),
        "the text is empty"
    );
    ensure!(
        size.is_none_or(|size| (0.5..=20.0).contains(&size)),
        "the size of a text is in millimetres, from 0.5 to 20"
    );
    Ok(())
}

const NO_PLACE: &str = "say where with at: [x, y], or with from: \"U1.3\" and by: [x, y], in steps of 1.27 mm to the right and down";

impl Taken {
    fn done(step: Step, answer: Value) -> Self {
        Self {
            step: Some(step),
            answer,
            crowd: Vec::new(),
        }
    }

    /// There was nothing to do.
    fn nothing(answer: Value) -> Self {
        Self {
            step: None,
            answer,
            crowd: Vec::new(),
        }
    }

    fn refused(crowd: Vec<Crowd>) -> Self {
        Self {
            step: None,
            answer: json!({}),
            crowd,
        }
    }
}

/// Something that no part is connected to.
pub(super) fn swept_json(plan: &Plan, own: &Swept) -> Value {
    let page = plan.pages_of(own.sheet).next().unwrap_or(0);
    json!({
        "what": own.what,
        "at": spot_json(own.at),
        "sheet": plan.schematic().pages[page].name,
    })
}

/// How a part is turned, with what is left out as it is.
fn turn(rotation: Option<f64>, mirror: Option<MirrorWord>, now: Turn) -> Result<Turn> {
    let degrees = rotation.unwrap_or(now.degrees() as f64);
    ensure!(
        degrees % 90.0 == 0.0,
        "a part on a sheet turns by 90 degrees at a time, not by {degrees}"
    );
    let mirror = mirror.map_or(now.mirror(), MirrorWord::mirror);
    Ok(Turn::new(degrees, mirror))
}

/// A symbol that stands for itself, with its pin at zero.
fn single(lib: Arc<LibSymbol>) -> Symbol {
    Symbol::new(String::new(), lib, Spot::default(), Turn::default(), 1)
}

/// The fields that a step gives, by their names.
fn named_fields(
    value: &Option<String>,
    footprint: &Option<String>,
    others: &Option<BTreeMap<String, String>>,
) -> Result<Vec<(String, String)>> {
    let named = [("Value", value), ("Footprint", footprint)];
    let named = named
        .into_iter()
        .filter_map(|(name, own)| Some((name.to_string(), own.clone()?)));
    let mut fields: Vec<(String, String)> = named.collect();
    for (name, value) in others.iter().flatten() {
        ensure!(
            !name.eq_ignore_ascii_case("reference"),
            "the reference of a part is no field. Place it with the reference it should have"
        );
        fields.push((name.clone(), value.clone()));
    }
    Ok(fields)
}

/// The symbols that can stand for a supply net, the best one first. Any of them
/// can carry any name.
fn usual_symbols(name: &str) -> [String; 2] {
    let is_ground = name.contains("GND") || name.starts_with("VSS");
    let general = if is_ground { "power:GND" } else { "power:VCC" };
    [format!("power:{name}"), general.to_string()]
}

/// `power-supply` for `Power supply`.
pub(super) fn file_name(name: &str) -> String {
    let words = name.split(|letter: char| !letter.is_alphanumeric() && letter != '_');
    let words = words.filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join("-").to_lowercase()
}
