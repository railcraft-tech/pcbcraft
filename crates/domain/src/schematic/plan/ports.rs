//! The boxes of sheets and their pins.

use super::super::{Bus, Label, Placed};
use super::*;

impl Plan {
    /// Where the box of a sheet is: its id, what it stands on, and its place in the
    /// list there.
    pub(super) fn box_of(&self, page: usize) -> Fallible<(String, Place, usize)> {
        let Some((_, id)) = self.schematic.pages[page].parent.clone() else {
            refuse!("the main sheet has no box")
        };
        let Some((place, index)) = self.place_of_box(&id) else {
            refuse!("the box of {} is gone", self.schematic.pages[page].name)
        };
        Ok((id, place, index))
    }

    /// What the box with an id stands on, and its place in the list there.
    fn place_of_box(&self, id: &str) -> Option<(Place, usize)> {
        let sheets = (0..self.schematic.sheets.len()).map(Place::Sheet);
        let mut places = (0..self.groups.len()).map(Place::Group).chain(sheets);
        places.find_map(|place| {
            let mut boxes = self.content(place).boxes.iter();
            Some((place, boxes.position(|own| own.id == id)?))
        })
    }

    /// The pin with a name on the box of a sheet.
    pub(super) fn port(&self, page: usize, wanted: &str) -> Fallible<End> {
        let name = &self.schematic.pages[page].name;
        if self.boxes.contains_key(&page) {
            refuse!(
                "{name} is a new sheet. Its box gets its pins from the nets that lead to the sheet, when the draft is drawn"
            )
        }
        let (id, place, index) = self.box_of(page)?;
        let above = self.schematic.pages[page].parent.as_ref();
        let above = above.map_or(0, |(above, _)| *above);
        let pins = &self.content(place).boxes[index].pins;
        let Some(pin) = pins.iter().position(|pin| shown(&pin.name) == wanted) else {
            let names: Vec<String> = pins.iter().map(|pin| shown(&pin.name)).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            refuse!(
                "{}",
                unknown(&format!("pin of the box of {name}"), wanted, &names)
            )
        };
        Ok(End::port(above, &id, pin))
    }

    /// Where a pin is, and what it stands on.
    pub fn spot_of(&self, end: &End) -> Option<(Spot, Place)> {
        if let Some(found) = self.symbol_of(end) {
            let pin = found.symbol.lib.pins.get(end.pin)?;
            return Some((found.symbol.place(pin.at), found.place));
        }
        let (place, index) = self.place_of_box(&end.owner)?;
        let pin = self.content(place).boxes[index].pins.get(end.pin)?;
        Some((pin.at, place))
    }

    /// Puts the corner of the box of a sheet somewhere else. Its connections are
    /// kept and drawn anew.
    pub fn move_box(&mut self, page: usize, at: Spot) -> Fallible<()> {
        if let Some(own) = self.boxes.get_mut(&page) {
            *own = Some(at);
            return Ok(());
        }
        let (_, from, _) = self.box_of(page)?;
        // One in a group stays there, unless it goes into the frame of another.
        let place = match self.place_at(Place::Sheet(self.sheet_of(from)), at) {
            Place::Group(group) => Place::Group(group),
            Place::Sheet(_) => from,
        };
        self.change_box(page, place, |own| {
            own.shift((at - own.area.min).on_grid());
        })
    }

    /// Gives the box of a sheet another size, or its pins other places. Its
    /// connections are kept and drawn anew.
    pub fn shape_box(&mut self, page: usize, shape: BoxShape) -> Fallible<()> {
        let named = || shape.sides.iter().flatten();
        for (index, name) in named().enumerate() {
            if named().skip(index + 1).any(|other| other == name) {
                refuse!("the pin {name} is in the list twice")
            }
        }
        if let Some(at) = self.boxes.get(&page) {
            if at.is_none() {
                refuse!("the size of a new box and the places of its pins go with at, the corner of the box")
            }
            self.shapes.insert(page, shape);
            return Ok(());
        }
        for name in named() {
            self.port(page, name)?;
        }
        let (_, place, _) = self.box_of(page)?;
        self.change_box(page, place, |own| own.shape(&shape))
    }

    /// Changes the box of a sheet and puts it somewhere. The lines at its pins are
    /// taken away, to be drawn anew.
    fn change_box(
        &mut self,
        page: usize,
        to: Place,
        change: impl FnOnce(&mut SheetBox),
    ) -> Fallible<()> {
        let (id, from, index) = self.box_of(page)?;
        let aliases = &self.schematic.aliases;
        let mut pins = self.content(from).boxes[index].pins.iter();
        if let Some(bus) = pins.find(|pin| Bus::parse(&pin.name, aliases).is_some()) {
            refuse!(
                "the box of {} has the pin {} for a bus, and pcbcraft draws no buses. Change this box in KiCad",
                self.schematic.pages[page].name,
                shown(&bus.name)
            )
        }
        let path = self.path(self.first_page(self.sheet_of(from))).to_string();
        let content = self.content_mut(from);
        let mut own = content.boxes.remove(index);
        let ports = own.pins.iter();
        let supplies = ports.flat_map(|port| content.cut(port.at, &path).supplies);
        let supplies: Vec<Symbol> = supplies.collect();
        change(&mut own);
        self.content_mut(to).boxes.push(own);
        for supply in supplies {
            self.forget(&supply.id);
        }
        for net in &mut self.nets {
            let ports = net.ends.iter().filter(|end| end.owner == id);
            let ports: Vec<End> = ports.cloned().collect();
            net.is_touched |= !ports.is_empty();
            self.loose.extend(ports);
        }
        Ok(())
    }

    /// Takes the pin of a sheet box away, with the label below that belongs to it.
    /// What the net connects on both sides is then two nets, unless its name holds
    /// in the whole project.
    pub fn remove_port(&mut self, end: &End) -> Fallible<()> {
        if !end.is_port {
            refuse!("{} is no pin of a sheet box", self.end_name(end))
        }
        let sheet = self.schematic.pages[end.page].sheet;
        let mut name = String::new();
        // The box is on every page that shows its sheet.
        for page in self.pages_of(sheet).collect::<Vec<_>>() {
            let port = End {
                page,
                ..end.clone()
            };
            let (Some(below), Some(net)) = (self.page_below(&port), self.net_of(&port)) else {
                continue;
            };
            if let Some(pin) = self
                .sheet_box(&end.owner)
                .and_then(|own| own.pins.get(end.pin))
            {
                name.clone_from(&pin.name);
            }
            self.part_nets(net, below);
        }
        let below = self
            .page_below(end)
            .map(|page| self.schematic.pages[page].sheet);
        self.take_port(end);
        if let Some(below) = below.filter(|below| !self.has_port(*below, &name)) {
            self.take_labels(below, &name);
        }
        Ok(())
    }

    /// The page that the box of a pin stands for.
    fn page_below(&self, port: &End) -> Option<usize> {
        let mut pages = self.schematic.pages.iter();
        pages.position(|page| {
            let above = page.parent.as_ref();
            above.is_some_and(|(above, id)| *above == port.page && *id == port.owner)
        })
    }

    /// Whether a box of a sheet has a pin with a name.
    fn has_port(&self, sheet: usize, name: &str) -> bool {
        self.pages_of(sheet).any(|page| {
            let above = self.schematic.pages[page].parent.as_ref();
            let own = above.and_then(|(_, id)| self.sheet_box(id));
            own.is_some_and(|own| own.pins.iter().any(|pin| pin.name == name))
        })
    }

    /// Whether a page is another one or below it.
    fn is_below(&self, page: usize, top: usize) -> bool {
        let rest = self.path(page).strip_prefix(self.path(top));
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }

    /// Makes two nets of one: what it has on a page and below, and the rest.
    fn part_nets(&mut self, net: usize, top: usize) {
        if self.nets[net].global.is_some() {
            return;
        }
        let ends = self.nets[net].ends.iter();
        let (inner, outer): (BTreeSet<End>, BTreeSet<End>) =
            ends.cloned().partition(|end| self.is_below(end.page, top));
        if inner.is_empty() {
            return;
        }
        let names = self.nets[net].names.clone();
        let (inner_names, outer_names) = names
            .into_iter()
            .partition(|(page, _)| self.is_below(*page, top));
        // The name of a single pin would be a label that leads nowhere.
        let named = |ends: &BTreeSet<End>, names| {
            let count = ends.iter().filter(|end| !end.is_port).count();
            if count > 1 {
                names
            } else {
                BTreeMap::default()
            }
        };
        let own = &mut self.nets[net];
        own.names = named(&outer, outer_names);
        own.ends = outer;
        (own.old_name, own.had_name) = (String::new(), false);
        own.is_touched = true;
        self.add_net(PlannedNet {
            names: named(&inner, inner_names),
            ends: inner,
            is_touched: true,
            ..PlannedNet::default()
        });
    }

    /// Takes a pin off its box on every page, with its line.
    pub(super) fn take_port(&mut self, port: &End) {
        let Some((place, index)) = self.place_of_box(&port.owner) else {
            return;
        };
        let path = self.path(self.first_page(self.sheet_of(place))).to_string();
        let content = self.content_mut(place);
        let pin = content.boxes[index].pins.remove(port.pin);
        for supply in content.cut(pin.at, &path).supplies {
            self.forget(&supply.id);
        }
        // The pins after it move up in the list.
        let is_its = |end: &End| end.is_port && end.owner == port.owner && end.pin >= port.pin;
        let moved = |end: &End| {
            (end.pin > port.pin).then(|| End {
                pin: end.pin - 1,
                ..end.clone()
            })
        };
        for net in &mut self.nets {
            let own: Vec<End> = net.ends.extract_if(.., |end| is_its(end)).collect();
            net.is_touched |= own.iter().any(|end| end.pin == port.pin);
            net.ends.extend(own.iter().filter_map(moved));
        }
        let own: Vec<(End, usize)> = self.net_of.extract_if(|end, _| is_its(end)).collect();
        let own = own
            .iter()
            .filter_map(|(end, net)| Some((moved(end)?, *net)));
        self.net_of.extend(own);
        for ends in [&mut self.loose, &mut self.sources] {
            let own: Vec<End> = ends.extract_if(.., |end| is_its(end)).collect();
            ends.extend(own.iter().filter_map(moved));
        }
        let own = self.styles.extract_if(.., |end, _| is_its(end));
        let own: Vec<(End, LineStyle)> = own.collect();
        let own = own
            .iter()
            .filter_map(|(end, style)| Some((moved(end)?, *style)));
        self.styles.extend(own);
    }

    /// Takes the line at the pin of a box away.
    pub(super) fn cut_port(&mut self, port: &End) {
        let Some((place, index)) = self.place_of_box(&port.owner) else {
            return;
        };
        let path = self.path(self.first_page(self.sheet_of(place))).to_string();
        let content = self.content_mut(place);
        // A pin that is there holds its line.
        let own = content.boxes.remove(index);
        let supplies = content.cut(own.pins[port.pin].at, &path).supplies;
        content.boxes.insert(index, own);
        for supply in supplies {
            self.forget(&supply.id);
        }
        self.loose.insert(port.clone());
    }

    /// What is on a sheet: beside its groups, and in them.
    pub(super) fn places_on(&self, sheet: usize) -> Vec<Place> {
        let groups = (0..self.groups.len()).map(Place::Group);
        let places = std::iter::once(Place::Sheet(sheet)).chain(groups);
        places
            .filter(|place| self.sheet_of(*place) == sheet)
            .collect()
    }

    /// Takes the labels with a name away that lead to the box of a sheet, and the
    /// lines that then have an open end.
    fn take_labels(&mut self, sheet: usize, name: &str) {
        let path = self.path(self.first_page(sheet)).to_string();
        for place in self.places_on(sheet) {
            let content = self.content_mut(place);
            let is_it = |label: &mut Label| label.kind == LabelKind::Sheet && label.text == name;
            let gone: Vec<Label> = content.labels.extract_if(.., is_it).collect();
            let mut supplies = Vec::new();
            for label in gone {
                if content.is_open_end(label.at, &path) {
                    supplies.extend(content.cut(label.at, &path).supplies);
                }
            }
            for supply in supplies {
                self.forget(&supply.id);
            }
        }
    }

    /// The plan without the pins of boxes whose labels below went with their lines.
    /// None when there are none.
    pub(super) fn without_lost_ports(&self) -> Option<Self> {
        let mut without: Option<Self> = None;
        while let Some(port) = without.as_ref().unwrap_or(self).lost_port() {
            without.get_or_insert_with(|| self.clone()).take_port(&port);
        }
        without
    }

    /// Whether a sheet has a label for the pin with a name of its box.
    pub(super) fn leads_up(&self, sheet: usize, name: &str) -> bool {
        let places = self.places_on(sheet).into_iter();
        let mut contents = places.map(|place| self.content(place));
        contents.any(|content| content.leads_up(name))
    }

    /// A pin of a box that had a label on the sheet below before the plan, and
    /// needs none any more.
    fn lost_port(&self) -> Option<End> {
        for page in 0..self.original.pages.len() {
            let own = &self.schematic.pages[page];
            let Some((above, id)) = &own.parent else {
                continue;
            };
            let Some(sheet_box) = self.sheet_box(id) else {
                continue;
            };
            for (index, pin) in sheet_box.pins.iter().enumerate() {
                let is_lost = self.original.sheets[own.sheet].leads_up(&pin.name)
                    && !self.leads_up(own.sheet, &pin.name);
                if is_lost
                    && !self
                        .pages_of(own.sheet)
                        .any(|page| self.needs(page, &pin.name))
                {
                    return Some(End::port(*above, id, index));
                }
            }
        }
        None
    }

    /// Whether a net goes through the pin with a name on the box of a page: it has
    /// pins of parts on both sides.
    pub(super) fn needs(&self, page: usize, name: &str) -> bool {
        let Some(net) = self.port_of(page, name) else {
            return false;
        };
        let own = &self.nets[net];
        let pins = own.ends.iter().filter(|end| !end.is_port);
        let (inner, outer): (Vec<&End>, Vec<&End>) =
            pins.partition(|end| self.is_below(end.page, page));
        own.global.is_none() && !inner.is_empty() && !outer.is_empty()
    }
}

impl Sheet {
    fn leads_up(&self, name: &str) -> bool {
        let mut labels = self.labels.iter();
        labels.any(|label| label.kind == LabelKind::Sheet && label.text == name)
    }
}
