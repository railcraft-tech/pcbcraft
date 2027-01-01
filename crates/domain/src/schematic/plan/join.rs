//! Which pins belong together.

use super::super::Bus;
use super::edit::{inner_nets, Lifted};
use super::*;

/// What stands for a net that has one name in the whole project.
#[derive(Debug, Clone, PartialEq)]
pub enum GlobalSign {
    Label(LabelShape),
    /// A supply symbol with its pin at zero.
    Supply(Box<Symbol>),
}

impl GlobalSign {
    /// Supply symbols like this one. None for a symbol that names no net.
    pub fn supply(symbol: &Symbol) -> Option<Self> {
        symbol.lib.power?;
        let own = single(symbol, PinKind::PowerIn)?;
        Some(Self::Supply(Box::new(own)))
    }
}

/// A symbol as the pattern for others like it, with its only pin at zero.
fn single(symbol: &Symbol, kind: PinKind) -> Option<Symbol> {
    let mut pins = symbol.pins();
    let pin = pins.next().filter(|pin| pin.pin.kind == kind)?;
    let mut own = symbol.moved(-pin.at);
    own.id.clear();
    own.uses.clear();
    pins.next().is_none().then_some(own)
}

/// How pins are connected on their sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineStyle {
    /// Each has a label, and no line leads from one to another.
    Label,
    /// By lines, also where they are long and have many corners.
    Line,
}

/// What pins are to be joined to.
struct Joining {
    target: Option<usize>,
    /// How many other nets with a name may be among theirs.
    named: usize,
    /// One name for the whole project needs no way between the pages.
    is_global: bool,
    force: bool,
}

/// A way from a page to the one above it that a net takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Link {
    /// The page below.
    pub page: usize,
    /// The page above, and the box of the page below on it.
    pub above: (usize, String),
    /// The pin of the box. None when the net has none there yet.
    pub port: Option<End>,
}

impl PlannedNet {
    pub(super) fn is_named(&self) -> bool {
        self.global.is_some() || !self.names.is_empty()
    }

    /// Whether a name that holds in the whole project is one of its.
    pub(super) fn is_called(&self, name: &str) -> bool {
        self.global.as_ref().is_some_and(|(own, _)| own == name) || self.more_names.contains(name)
    }
}

impl Plan {
    /// Connects pins with each other. Two nets that have a name are only joined
    /// with `force`.
    pub fn connect(&mut self, ends: &[End], force: bool) -> Fallible<usize> {
        let lists = self.on_all_pages(ends)?;
        for list in &lists {
            let to = Joining {
                target: None,
                named: 1,
                is_global: false,
                force,
            };
            self.check_join(list, &to)?;
        }
        let joined = lists.iter().map(|list| self.join(list, None));
        Ok(joined.min().unwrap_or(0))
    }

    /// Puts pins on the net with a name, which can be new. A name such as
    /// `/Power/VOUT` is that of a net on another sheet. With a sign the net is
    /// one in the whole project.
    pub fn name(
        &mut self,
        ends: &[End],
        name: &str,
        sign: Option<GlobalSign>,
        force: bool,
    ) -> Fallible<usize> {
        if name.is_empty() || name.contains(char::is_whitespace) || name.ends_with('/') {
            refuse!("'{name}' is not a name for a net. Use a name without spaces, such as USB_DP")
        }
        if Bus::parse(name, &self.schematic.aliases).is_some() {
            refuse!("'{name}' is the name of a bus. Only single nets can be drawn")
        }
        if let Some(sign) = sign {
            return self.name_everywhere(ends, name, sign, force);
        }
        let (page, short) = match name.strip_prefix('/').and_then(|_| name.rsplit_once('/')) {
            Some((path, short)) => (Some(self.page(&format!("{path}/"))?), escaped(short)),
            None => (None, escaped(name)),
        };
        let lists = self.on_all_pages(ends)?;
        let pages: BTreeSet<usize> = lists.iter().flatten().map(|end| end.page).collect();
        let target = self.target(page, &pages, &short, name)?;
        if target.is_some() && lists.len() > 1 && !self.is_global(target) {
            refuse!(
                "{} is shown on several pages, and {name} is a net on one of them. Use a net that is global: true",
                self.schematic.sheets[self.schematic.pages[ends[0].page].sheet].file
            )
        }
        let to = Joining {
            target,
            named: 0,
            is_global: self.is_global(target),
            force,
        };
        for list in &lists {
            self.check_join(list, &to)?;
        }
        let mut first = None;
        for list in &lists {
            let net = self.join(list, target);
            first.get_or_insert(net);
            for end in list {
                let is_free = self.named_on(end.page, &short).is_none_or(|own| own == net);
                if is_free && self.nets[net].global.is_none() {
                    let names = self.nets[net].names.entry(end.page).or_default();
                    // A known net keeps the name that it has on this page.
                    if names.is_empty() || (target.is_none() && !names.contains(&short)) {
                        names.insert(0, short.clone());
                    }
                }
            }
        }
        Ok(first.unwrap_or(0))
    }

    /// The net that a name means for pins on some pages. None for a new one.
    fn target(
        &self,
        page: Option<usize>,
        pages: &BTreeSet<usize>,
        short: &str,
        name: &str,
    ) -> Fallible<Option<usize>> {
        let page_name = |page: usize| &*self.schematic.pages[page].name;
        if let Some(page) = page {
            let known = self.named_on(page, short);
            if known.is_none() && !pages.contains(&page) {
                refuse!(
                    "there is no net {name}, and none of the pins is on the sheet {}",
                    page_name(page)
                )
            }
            return Ok(known);
        }
        let here: BTreeSet<usize> = pages
            .iter()
            .filter_map(|page| self.named_on(*page, short))
            .collect();
        let elsewhere = || {
            let pages = 0..self.schematic.pages.len();
            pages.filter(|page| self.named_on(*page, short).is_some())
        };
        let names = || {
            let names = elsewhere().map(|page| format!("{}{}", page_name(page), shown(short)));
            names.collect::<Vec<_>>().join(", ")
        };
        match here.len() {
            0 if elsewhere().next().is_none() => Ok(None),
            0 => {
                let own = pages.first().copied().unwrap_or(0);
                refuse!(
                    "{name} is a net on another sheet: {}. Use that name to join it, or {}{name} for a net of its own on this sheet",
                    names(),
                    page_name(own)
                )
            }
            1 => Ok(here.first().copied()),
            _ => refuse!(
                "the sheets of these pins have different nets called {name}: {}. Use one of these names",
                names()
            ),
        }
    }

    fn is_global(&self, net: Option<usize>) -> bool {
        net.is_some_and(|net| self.nets[net].global.is_some())
    }

    fn name_everywhere(
        &mut self,
        ends: &[End],
        name: &str,
        sign: GlobalSign,
        force: bool,
    ) -> Fallible<usize> {
        let name = escaped(name);
        // The net can be used anywhere, so all uses of a sheet go into it.
        let list: Vec<End> = ends
            .iter()
            .flat_map(|end| {
                let sheet = self.schematic.pages[end.page].sheet;
                self.pages_of(sheet).map(|page| End {
                    page,
                    ..end.clone()
                })
            })
            .collect();
        let known = self.nets.iter().position(|net| net.is_called(&name));
        let own: BTreeSet<usize> = list.iter().map(|end| self.net_of[end]).collect();
        // Nets on single sheets that would become a part of it.
        let same = |net: &PlannedNet| net.names.values().flatten().all(|own| *own == name);
        for page in list.iter().map(|end| end.page) {
            if let Some(other) = self.named_on(page, &name) {
                if Some(other) != known && !own.contains(&other) && !force {
                    refuse!(
                        "{} is a net of the sheet already. Add one of its pins, or use another name",
                        self.net_name(other)
                    )
                }
            }
        }
        let target = known.or_else(|| {
            let mut own = own.iter().copied();
            own.find(|net| self.nets[*net].is_named() && same(&self.nets[*net]))
        });
        let to = Joining {
            target,
            named: 0,
            is_global: true,
            force,
        };
        self.check_join(&list, &to)?;
        let net = self.join(&list, target);
        let own = &mut self.nets[net];
        if !own.is_called(&name) {
            let old = own.global.replace((name, sign));
            own.more_names.extend(old.map(|(name, _)| name));
        }
        Ok(net)
    }

    /// The net that has a name on a page.
    pub(super) fn named_on(&self, page: usize, name: &str) -> Option<usize> {
        self.nets.iter().position(|net| {
            let own = net.names.get(&page);
            let is_own = own.is_some_and(|names| names.iter().any(|own| own == name));
            !net.ends.is_empty() && (is_own || net.is_called(name))
        })
    }

    /// The net of the pin with a name on the box of a page.
    pub(super) fn port_of(&self, page: usize, name: &str) -> Option<usize> {
        let (above, id) = self.schematic.pages[page].parent.as_ref()?;
        let pins = self.sheet_box(id)?.pins.iter();
        let mut pins = pins.enumerate().filter(|(_, pin)| pin.name == name);
        pins.find_map(|(pin, _)| self.net_of(&End::port(*above, id, pin)))
    }

    /// Whether a net has a name or connects something.
    pub fn is_used(&self, net: usize) -> bool {
        let net = &self.nets[net];
        !net.ends.is_empty() && (net.is_named() || net.ends.len() > 1)
    }

    /// The nets that have a name or connect something.
    pub fn nets(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.nets.len()).filter(|net| self.is_used(*net))
    }

    /// What stands for a name that holds in the whole project, when it is one.
    pub fn sign_of(&self, name: &str) -> Option<&GlobalSign> {
        let name = escaped(name);
        let mut nets = self.nets.iter();
        let own = nets.find(|net| !net.ends.is_empty() && net.is_called(&name))?;
        own.global.as_ref().map(|(_, sign)| sign)
    }

    /// The net with a name: `/Power/VOUT`, or `VOUT` when only one net has it. A
    /// net with several labels is found by each of them.
    pub fn net(&self, name: &str) -> Fallible<usize> {
        let nets: Vec<usize> = self.nets().collect();
        let is_exact = |net: &&usize| self.all_names(**net).iter().any(|own| own == name);
        if let Some(net) = nets.iter().find(is_exact) {
            return Ok(*net);
        }
        let last = |own: &String| own.rsplit('/').next() == Some(name);
        let is_close = |net: &usize| self.all_names(*net).iter().any(last);
        let close: Vec<usize> = nets.iter().copied().filter(is_close).collect();
        let names = |nets: &[usize]| {
            let names = nets.iter().map(|net| self.net_name(*net));
            names.collect::<Vec<String>>()
        };
        match close[..] {
            [net] => Ok(net),
            [] => {
                let names = names(&nets);
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                refuse!("{}", unknown("net", name, &names))
            }
            _ => refuse!(
                "'{name}' can be one of several nets: {}",
                names(&close).join(", ")
            ),
        }
    }

    /// Everything that a net is called, the names of its labels on each page too.
    fn all_names(&self, net: usize) -> Vec<String> {
        let own = &self.nets[net];
        let global = own.global.iter().map(|(name, _)| name);
        let global = global.chain(&own.more_names).map(|name| shown(name));
        let on_pages = own.names.iter().flat_map(|(page, names)| {
            let page = &self.schematic.pages[*page].name;
            names
                .iter()
                .map(move |name| format!("{page}{}", shown(name)))
        });
        let mut found = vec![self.net_name(net), own.old_name.clone()];
        found.extend(global.chain(on_pages));
        found.retain(|name| !name.is_empty());
        found
    }

    /// The same pins on every page that shows their sheet, one list for each
    /// page: a line on a sheet is on all of them.
    fn on_all_pages(&self, ends: &[End]) -> Fallible<Vec<Vec<End>>> {
        let pages: BTreeSet<usize> = ends.iter().map(|end| end.page).collect();
        let Some(first) = pages.first() else {
            refuse!("there are no pins to connect")
        };
        let same = |page: usize| {
            let ends = ends.iter().map(|end| End {
                page,
                ..end.clone()
            });
            ends.collect::<Vec<End>>()
        };
        if pages.len() == 1 {
            let sheet = self.schematic.pages[*first].sheet;
            return Ok(self.pages_of(sheet).map(same).collect());
        }
        for page in &pages {
            let own = &self.schematic.pages[*page];
            if self.pages_of(own.sheet).nth(1).is_some() {
                refuse!(
                    "{} is one of several pages that show {}. A net that leads out of it has to be global: use power(), or net() with global: true",
                    own.name,
                    self.schematic.sheets[own.sheet].file
                )
            }
        }
        Ok(vec![ends.to_vec()])
    }

    /// Whether pins can become one net.
    fn check_join(&self, ends: &[End], to: &Joining) -> Fallible<()> {
        let mut nets: BTreeSet<usize> = ends.iter().map(|end| self.net_of[end]).collect();
        let is_other = |net: &usize| self.nets[*net].is_named() && Some(*net) != to.target;
        let others: Vec<usize> = nets.iter().copied().filter(is_other).collect();
        if others.len() > to.named && !to.force {
            let is_on = |net: &usize| {
                let end = ends.iter().find(|end| self.net_of[*end] == *net);
                let end = end.map(|end| self.end_name(end)).unwrap_or_default();
                format!("{end} is on {}", self.net_name(*net))
            };
            let list: Vec<String> = others.iter().map(is_on).collect();
            refuse!(
                "{}. Take the pin off its net with disconnect first, or join the two nets with force: true",
                list.join(", and ")
            )
        }
        nets.extend(to.target);
        if !to.is_global && !nets.iter().any(|net| self.is_global(Some(*net))) {
            let ends = nets.iter().flat_map(|net| &self.nets[*net].ends);
            self.links(ends)?;
        }
        Ok(())
    }

    /// Makes one net of the nets that pins are on, and returns it.
    pub(super) fn join(&mut self, ends: &[End], target: Option<usize>) -> usize {
        for end in ends {
            if self.open.remove(end) {
                self.unmark(end);
            }
            if end.is_port {
                self.loose.insert(end.clone());
            }
        }
        let mut nets: BTreeSet<usize> = ends.iter().map(|end| self.net_of[end]).collect();
        let named = |net: &&usize| self.nets[**net].is_named();
        let own = nets.iter().find(named).or_else(|| nets.iter().next());
        let target = target.or(own.copied()).unwrap_or(0);
        nets.remove(&target);
        for other in nets {
            let other = std::mem::take(&mut self.nets[other]);
            for end in &other.ends {
                self.net_of.insert(end.clone(), target);
            }
            let own = &mut self.nets[target];
            own.ends.extend(other.ends);
            for (page, names) in other.names {
                let known = own.names.entry(page).or_default();
                let new = names.into_iter().filter(|name| !known.contains(name));
                known.extend(new.collect::<Vec<_>>());
            }
            own.more_names.extend(other.more_names);
            match (&own.global, other.global) {
                (Some(_), Some((name, _))) => {
                    own.more_names.insert(name);
                }
                (None, global) => own.global = global,
                (Some(_), None) => {}
            }
            if own.old_name.is_empty() || (other.had_name && !own.had_name) {
                own.old_name = other.old_name;
                own.had_name = other.had_name;
            }
        }
        self.nets[target].is_touched = true;
        target
    }

    /// Removes the no-connect mark at a pin.
    fn unmark(&mut self, end: &End) {
        let Some(found) = self.symbol_of(end) else {
            return;
        };
        let at = found.symbol.place(found.symbol.lib.pins[end.pin].at);
        let place = found.place;
        self.content_mut(place)
            .no_connects
            .retain(|mark| mark.at != at);
    }

    /// The ways between the pages that a net has pins of parts on.
    pub(super) fn links<'a>(&self, ends: impl Iterator<Item = &'a End>) -> Fallible<Vec<Link>> {
        let (ports, pins): (Vec<&End>, Vec<&End>) = ends.partition(|end| end.is_port);
        let mut pages: BTreeSet<usize> = pins.iter().map(|end| end.page).collect();
        let mut links = Vec::new();
        // Pages come after the one above them, so the last one goes up first.
        while pages.len() > 1 {
            let Some(page) = pages.pop_last() else {
                break;
            };
            let own = &self.schematic.pages[page];
            let Some(above) = own.parent.clone() else {
                refuse!(
                    "no sheet is above both {} and {}. Use a net that is global: power(), or net() with global: true",
                    own.name,
                    self.schematic.pages[pages.first().copied().unwrap_or(0)].name
                )
            };
            let mut ports = ports.iter();
            let port = ports.find(|end| end.page == above.0 && end.owner == above.1);
            if port.is_none() {
                for sheet in [own.sheet, self.schematic.pages[above.0].sheet] {
                    if self.pages_of(sheet).nth(1).is_some() {
                        refuse!(
                            "{} is shown on several pages, so it gets no new sheet pins. Use a net that is global: power(), or net() with global: true",
                            self.schematic.sheets[sheet].file
                        )
                    }
                }
            }
            pages.insert(above.0);
            links.push(Link {
                page,
                above,
                port: port.map(|end| (*end).clone()),
            });
        }
        Ok(links)
    }

    /// Takes pins off their nets, with the lines that then lead nowhere.
    pub fn disconnect(&mut self, ends: &[End]) -> Fallible<()> {
        for end in ends {
            if end.is_port {
                let name = self.end_name(end);
                refuse!(
                    "{name} is the pin of a sheet box. Take the pin away with delete(\"{name}\")"
                )
            }
            if self.is_alone(end) {
                refuse!("{} is not connected to anything", self.end_name(end))
            }
        }
        for end in ends {
            let pages = self.on_all_pages(std::slice::from_ref(end))?;
            for end in pages.iter().flatten() {
                let twins = self.twins(end);
                self.free(&twins);
            }
        }
        Ok(())
    }

    /// Says how pins are connected. Their lines are drawn anew, and those of the boxes
    /// between their sheets.
    pub fn set_style(&mut self, ends: &[End], style: LineStyle) {
        for end in ends {
            let sheet = self.schematic.pages[end.page].sheet;
            for page in self.pages_of(sheet).collect::<Vec<_>>() {
                let end = End {
                    page,
                    ..end.clone()
                };
                self.nets[self.net_of[&end]].is_touched = true;
                self.styles.insert(end, style);
            }
            self.cut_line(end);
        }
        let nets: BTreeSet<usize> = ends.iter().map(|end| self.net_of[end]).collect();
        for net in nets {
            if self.style_across(net) == Some(style) {
                let ports = self.nets[net].ends.iter().filter(|end| end.is_port);
                for port in ports.cloned().collect::<Vec<_>>() {
                    self.cut_line(&port);
                }
            }
        }
    }

    /// How pins of a net on more than one sheet are to be connected, when somebody
    /// wants the same for all of them. It goes for the boxes between these sheets too.
    pub(super) fn style_across(&self, net: usize) -> Option<LineStyle> {
        let pins = self.nets[net].ends.iter().filter(|end| !end.is_port);
        let mut styled = pins.filter_map(|end| {
            let style = self.styles.get(end)?;
            Some((self.schematic.pages[end.page].sheet, *style))
        });
        let (first, style) = styled.next()?;
        let mut is_across = false;
        for (sheet, own) in styled {
            if own != style {
                return None;
            }
            is_across |= sheet != first;
        }
        is_across.then_some(style)
    }

    /// Takes the line at a pin away. The pin stays on its net.
    fn cut_line(&mut self, end: &End) {
        if end.is_port {
            self.cut_port(end);
            return;
        }
        let Some(place) = self.symbol_of(end).map(|found| found.place) else {
            return;
        };
        let first = self.first_page(self.schematic.pages[end.page].sheet);
        if let Some(lifted) = self.lift(place, &end.owner, &[end.pin]) {
            let symbols = &mut self.content_mut(place).symbols;
            symbols.insert(lifted.index, lifted.symbol);
            for (pin, flag) in lifted.flags {
                self.keep_source(End::of(first, &end.owner, pin), &flag);
            }
        }
    }

    /// The pins of a part that it connects with this one by itself.
    fn twins(&self, end: &End) -> Vec<End> {
        let Some(Found { symbol, .. }) = self.symbol_of(end) else {
            return vec![end.clone()];
        };
        let nets = inner_nets(symbol, self.path(end.page)).into_iter();
        let mut own = nets.filter(|(pins, _)| pins.contains(&end.pin));
        let pins = own.next().map(|(pins, _)| pins).unwrap_or_default();
        let ends = pins.into_iter().map(|pin| End { pin, ..end.clone() });
        ends.collect()
    }

    /// Whether a pin has no net: it is connected to nothing outside of its part,
    /// and has no name.
    fn is_alone(&self, end: &End) -> bool {
        let twins = self.twins(end);
        let net = &self.nets[self.net_of[end]];
        !net.is_named() && net.ends.iter().all(|other| twins.contains(other))
    }

    /// Gives pins a net of their own, and removes their lines.
    fn free(&mut self, ends: &[End]) {
        for end in ends {
            let old = self.net_of[end];
            self.nets[old].ends.remove(end);
            self.nets[old].is_touched = true;
            self.open.remove(end);
            self.sources.remove(end);
        }
        self.add_net(PlannedNet {
            ends: ends.iter().cloned().collect(),
            ..PlannedNet::default()
        });
        if let Some(first) = ends.first() {
            let pins: Vec<usize> = ends.iter().map(|end| end.pin).collect();
            if let Some(place) = self.symbol_of(first).map(|found| found.place) {
                // Lines are cut where no pin holds them.
                if let Some(Lifted { index, symbol, .. }) = self.lift(place, &first.owner, &pins) {
                    self.content_mut(place).symbols.insert(index, symbol);
                }
            }
        }
    }

    /// Marks pins as open on purpose.
    pub fn leave_open(&mut self, ends: &[End]) -> Fallible<()> {
        // A mark on a sheet is on every page that shows it.
        let ends: Vec<End> = ends
            .iter()
            .flat_map(|end| {
                let pages = self.pages_of(self.schematic.pages[end.page].sheet);
                pages.map(|page| End {
                    page,
                    ..end.clone()
                })
            })
            .collect();
        for end in &ends {
            if end.is_port {
                let name = self.end_name(end);
                refuse!("{name} is the pin of a sheet box, which cannot stay open. Take the pin away with delete(\"{name}\")")
            }
            if !self.is_alone(end) {
                refuse!(
                    "{} is connected to {}. Take it off with disconnect first",
                    self.end_name(end),
                    self.net_name(self.net_of[end])
                )
            }
        }
        for end in &ends {
            let twins = self.twins(end);
            self.open.extend(twins);
        }
        Ok(())
    }

    /// Pins of parts that nothing is connected to and that are not marked as
    /// open. Of pins that their part connects itself, the first.
    pub fn open_ends(&self) -> Vec<End> {
        let parts = self.symbols().filter(|found| found.symbol.is_part());
        let parts = parts.map(|found| ((found.page, &*found.symbol.id), found.symbol));
        let parts: HashMap<(usize, &str), &Symbol> = parts.collect();
        let mut found = BTreeSet::new();
        for net in self.nets.iter().filter(|net| !net.is_named()) {
            let Some(first) = net.ends.first() else {
                continue;
            };
            let Some(part) = parts.get(&(first.page, &*first.owner)) else {
                continue;
            };
            let is_meant = net.ends.iter().any(|end| {
                let kind = part.lib.pins.get(end.pin).map(|pin| pin.kind);
                matches!(kind, Some(PinKind::Free | PinKind::NoConnect)) || self.open.contains(end)
            });
            let is_alone = !is_meant && (net.ends.len() == 1 || self.is_alone(first));
            // Lines on a sheet are the same on all of its pages.
            let sheet = self.schematic.pages[first.page].sheet;
            if is_alone && first.page == self.first_page(sheet) {
                found.insert(first.clone());
            }
        }
        found.into_iter().collect()
    }

    /// Says that power comes in at these pins, so that KiCad finds a source on
    /// their nets. `flag` is the symbol for it, with its pin at zero. A net gets
    /// one source, at the first of its pins, because KiCad allows no second one.
    /// Returns those pins, and the nets that have a source already.
    pub fn add_sources(&mut self, ends: &[End], flag: Symbol) -> (Vec<End>, Vec<String>) {
        let mut nets = BTreeSet::new();
        let mut chosen = Vec::new();
        let mut already = Vec::new();
        for end in ends {
            let net = self.net_of[end];
            if !nets.insert(net) {
                continue;
            }
            if self.source_of(net).is_some() {
                already.push(self.net_name(net));
            } else {
                chosen.push(end.clone());
            }
        }
        for end in &chosen {
            self.nets[self.net_of[end]].is_touched = true;
            self.sources.insert(End {
                page: self.first_page(self.schematic.pages[end.page].sheet),
                ..end.clone()
            });
        }
        self.flag = Some(Box::new(flag));
        (chosen, already)
    }

    /// Where the power of a net comes in.
    fn source_of(&self, net: usize) -> Option<&End> {
        let mut ends = self.nets[net].ends.iter();
        ends.find(|end| {
            let found = self.symbol_of(end);
            let gives = |found: Found| found.symbol.lib.pins[end.pin].kind == PinKind::PowerOut;
            self.sources.contains(end) || found.is_some_and(gives)
        })
    }

    /// Power still comes in at a pin when the symbol that said so went with its
    /// lines.
    pub(super) fn keep_source(&mut self, end: End, flag: &Symbol) {
        let has_one = self
            .net_of
            .get(&end)
            .is_none_or(|net| self.source_of(*net).is_some());
        if let Some(flag) = single(flag, PinKind::PowerOut).filter(|_| !has_one) {
            self.sources.insert(end);
            self.flag.get_or_insert(Box::new(flag));
        }
    }
}
