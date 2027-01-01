//! Turns a plan into a drawing: ways between the pages, boxes for new sheets,
//! lines and names in each group, and places for the groups on the paper.

use super::super::drawn::drawn;
use super::super::pack::{frame, Block, Standing};
use super::super::place::{Area, GRID};
use super::super::{
    clusters, draw, in_rows, Across, Canvas, Linked, Mark, NewBox, NewPin, Note, Outcome, Placed,
    Reason, SheetPin, Sign, Use, Way, Wish,
};
use super::join::Link;
use super::*;
use std::collections::HashSet;

/// A plan as it looks on the sheets.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    pub schematic: Schematic,
    /// The groups of the plan, in the same order. None for one without parts.
    pub groups: Vec<Option<DrawnGroup>>,
    pub nets: Vec<DrawnNet>,
    /// Pins that nothing is connected to, see [`Plan::open_ends`].
    pub open: Vec<End>,
    /// Where the drawing is not what the plan says.
    pub mistakes: Vec<Mistake>,
}

/// A pin that found no room for a line or a label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missed {
    pub end: End,
    /// `U4.2`, or `Power.EN` for the pin of a sheet box, which can be a new one.
    pub name: String,
    /// What is in the way, `U1` or `the label SDA`.
    pub near: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawnGroup {
    /// The frame.
    pub area: Area,
    /// Where the zero of the group is on the sheet. For a group that was there
    /// before, this is how far it was moved.
    pub zero: Spot,
    /// Whether there was a free place for it. Otherwise it is below the paper.
    pub has_room: bool,
}

/// What was drawn for a net in one place: on a sheet, or in one group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnNet {
    /// The net of the plan.
    pub net: usize,
    pub page: usize,
    pub group: Option<usize>,
    /// What it is called there.
    pub name: String,
    /// Nobody gave it a name, so its labels have one made from a pin.
    pub is_made_up: bool,
    /// How many lines join two parts of it, and how many labels and supply
    /// symbols do the rest.
    pub lines: usize,
    pub signs: usize,
    /// Why there is no line between the pins with a label.
    pub reason: Option<Reason>,
    /// Pins that found no room for a line or a label, all of them when the label
    /// for the sheet above has none. Those of a sheet that is shown on several
    /// pages are named once, for the first one.
    pub missed: Vec<Missed>,
    /// Pins without room for the symbol that power comes in there.
    pub without_flag: Vec<End>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mistake {
    /// A net of the plan that is in pieces: one pin of each.
    Split(Vec<End>),
    /// Pins of different nets that are connected.
    Joined(Vec<End>),
}

/// What is drawn on its own.
struct Frame {
    /// The page that stands for its sheet.
    page: usize,
    kind: Kind,
    content: Sheet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A group that is on the sheet already.
    Old(usize),
    /// What is on the sheet in no group, and what has a fixed place there.
    Sheet,
    /// The boxes of new sheets.
    Boxes,
    /// A group of the plan.
    New(usize),
}

impl Kind {
    /// Whether it was on the sheet before, with its connections.
    fn is_there(self) -> bool {
        matches!(self, Self::Old(_) | Self::Sheet)
    }
}

/// How a net is called on the pages, and where it needs a label for the sheet
/// above.
#[derive(Default)]
struct Names {
    on_page: BTreeMap<usize, String>,
    up: BTreeMap<usize, LabelShape>,
    is_made_up: bool,
}

/// Pins of a sheet that are on one net, whichever page shows the sheet. What is
/// drawn between them is on all of these pages.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Strand {
    sheet: usize,
    /// The pages of the sheet, each with the net there.
    nets: Vec<(usize, usize)>,
}

/// Pins, and where they are in the lists of their sheet.
type Ends = Vec<(End, Item)>;

/// The old groups at the places that they have now, each with its frame and its
/// title.
type Settled = BTreeMap<usize, (DrawnGroup, [Note; 2])>;

/// What a strand is called on its sheet.
struct Title<'a> {
    name: String,
    is_made_up: bool,
    /// The name has to be seen.
    is_shown: bool,
    global: Option<&'a GlobalSign>,
    /// It needs a label for the sheet above.
    up: Option<LabelShape>,
}

/// The labels of a sheet, each with the pins that it names there.
type Labels = HashMap<String, Option<Strand>>;

/// How pins are connected before anything new is drawn.
#[derive(Default)]
struct Joined {
    knots: HashMap<End, Knot>,
    /// The names of such a net that hold in the whole project.
    names: HashMap<(usize, usize), BTreeSet<String>>,
}

/// Longer than any sheet.
const FAR: i64 = 1_000_000_000;

/// Around the box of a new sheet, and how much farther than needed it may be from
/// the one beside it.
const ROOM: i64 = 4 * GRID;
const FARTHER: i64 = 24 * GRID;

/// The drawing that a pin is on, and its net there on every page that shows it.
/// Pins with the same are connected.
type Knot = (usize, Vec<Option<usize>>);

struct Work<'a> {
    plan: &'a Plan,
    schematic: Schematic,
    /// What is in each group.
    contents: Vec<Sheet>,
    /// The nets to draw.
    touched: BTreeSet<usize>,
    /// The nets of new pins of sheet boxes.
    ports: HashMap<End, usize>,
    names: BTreeMap<usize, Names>,
    /// The nets that names on a page were given to here.
    taken: BTreeMap<(usize, String), usize>,
    /// Pins for the boxes of new sheets, by the page of the sheet.
    new_pins: BTreeMap<usize, Vec<NewPin>>,
}

impl Plan {
    /// The plan as a drawing. The same plan always looks the same. A pin of a
    /// sheet box whose label below went with its lines goes too.
    pub fn draw(&self) -> Drawing {
        let without = self.without_lost_ports();
        without.as_ref().unwrap_or(self).draw_all()
    }

    fn draw_all(&self) -> Drawing {
        let nets = self.nets.iter().enumerate();
        let touched = nets.filter(|(_, net)| net.is_touched && !net.ends.is_empty());
        let mut work = Work {
            plan: self,
            schematic: self.schematic.clone(),
            contents: self.groups.iter().map(|own| own.content.clone()).collect(),
            touched: touched.map(|(index, _)| index).collect(),
            ports: HashMap::new(),
            names: BTreeMap::new(),
            taken: BTreeMap::new(),
            new_pins: BTreeMap::new(),
        };
        for net in work.touched.clone() {
            work.lead_between_pages(net);
        }
        let mut frames = work.frames();
        let (nets, cut_off, settled) = work.draw(&mut frames);
        let groups = work.arrange(frames, settled);
        work.number_symbols();
        let schematic = work.schematic;
        let missed = nets.iter().flat_map(|net| &net.missed);
        let missed = missed.map(|own| &own.end);
        let mistakes = self.mistakes(&schematic, &missed.collect(), &cut_off);
        Drawing {
            schematic,
            groups,
            nets,
            open: self.open_ends(),
            mistakes,
        }
    }

    /// Where a drawing is not what the plan says, except for what found no room:
    /// pins, and ways between two pages.
    fn mistakes(
        &self,
        schematic: &Schematic,
        missed: &BTreeSet<&End>,
        cut_off: &BTreeSet<usize>,
    ) -> Vec<Mistake> {
        let drawn = Nets::of(schematic);
        let mut net_of: HashMap<End, usize> = HashMap::new();
        for (index, net) in drawn.nets.iter().enumerate() {
            for cluster in net.clusters.iter().map(|index| &drawn.clusters[*index]) {
                let sheet = &schematic.sheets[schematic.pages[cluster.page].sheet];
                let ends = ends_among(&cluster.items, sheet, cluster.page);
                net_of.extend(ends.filter(|end| !end.is_port).map(|end| (end, index)));
            }
        }
        // A pin without room has none on the other pages of its sheet either.
        let is_missed = |end: &End| {
            let page = self.first_page(self.schematic.pages[end.page].sheet);
            missed.contains(&End {
                page,
                ..end.clone()
            })
        };
        let mut found = Vec::new();
        let mut owners: BTreeMap<usize, Vec<End>> = BTreeMap::new();
        for (index, net) in self.nets.iter().enumerate() {
            let ends = net.ends.iter();
            let ends = ends.filter(|end| !end.is_port && !is_missed(end));
            // One pin for each piece of the net.
            let mut pieces: BTreeMap<Option<usize>, End> = BTreeMap::new();
            for end in ends {
                let piece = net_of.get(end).copied();
                pieces.entry(piece).or_insert_with(|| end.clone());
            }
            for (piece, end) in &pieces {
                if let Some(piece) = piece {
                    owners.entry(*piece).or_default().push(end.clone());
                }
            }
            if pieces.len() > 1 && !cut_off.contains(&index) {
                found.push(Mistake::Split(pieces.into_values().collect()));
            }
        }
        let joined = owners.into_values().filter(|ends| ends.len() > 1);
        found.extend(joined.map(Mistake::Joined));
        found
    }
}

impl Work<'_> {
    /// Gives a net the sheet pins that it needs, and names on all its pages.
    fn lead_between_pages(&mut self, net: usize) {
        let own = &self.plan.nets[net];
        if own.global.is_some() {
            return;
        }
        let chosen = own.names.iter();
        let chosen = chosen.filter_map(|(page, names)| Some((*page, names.first()?.clone())));
        let mut names = Names {
            on_page: chosen.collect(),
            ..Names::default()
        };
        let general = names.on_page.values().next().cloned();
        let general = general.unwrap_or_else(|| {
            names.is_made_up = true;
            self.name_from_pin(net)
        });
        // The plan joins no pins that have no way to each other.
        let links = self.plan.links(own.ends.iter()).unwrap_or_default();
        for link in &links {
            let (above, box_id) = &link.above;
            let below = &self.schematic.pages[link.page];
            let labels = || self.on_sheet(below.sheet).flat_map(|own| &own.labels);
            let leads_down = |port: &SheetPin| {
                let mut labels = labels();
                labels.any(|label| label.kind == LabelKind::Sheet && label.text == port.name)
            };
            let port = link.port.as_ref().and_then(|end| {
                let own = self.plan.sheet_box(&end.owner)?;
                let port = own.pins[end.pin].clone();
                // The way of a pin ends at the box when there is no label for it
                // and another net below has its name.
                let is_there = leads_down(&port);
                (is_there || self.is_free(net, link.page, &port.name)).then_some((port, is_there))
            });
            let name = match port {
                Some((port, is_there)) => {
                    if !is_there {
                        self.taken.insert((link.page, port.name.clone()), net);
                        names.up.insert(link.page, port.shape);
                    }
                    port.name
                }
                None => {
                    let shape = self.shape_below(net, link.page);
                    let known = [link.page, *above].into_iter();
                    let mut known = known.filter_map(|page| names.on_page.get(&page));
                    let name = known.next().unwrap_or(&general).clone();
                    let name = self.free_name(net, link.page, &name);
                    let pin = NewPin {
                        id: new_pin_id(box_id, net),
                        name: name.clone(),
                        shape,
                        net,
                    };
                    let across = self.across_boxes(net, link, &links);
                    let sheets = self.schematic.sheets.iter_mut().chain(&mut self.contents);
                    let mut boxes = sheets.flat_map(|sheet| &mut sheet.boxes);
                    if let Some(own) = boxes.find(|own| own.id == *box_id) {
                        own.add_pin(&pin, across);
                        let end = End::port(*above, box_id, own.pins.len() - 1);
                        self.ports.insert(end, net);
                    } else {
                        self.new_pins.entry(link.page).or_default().push(pin);
                    }
                    names.up.insert(link.page, shape);
                    name
                }
            };
            // Beside the pin of the box the net needs a name only when no line
            // reaches it.
            if !names.on_page.contains_key(above) {
                let name = self.free_name(net, *above, &name);
                names.on_page.insert(*above, name);
            }
            names.on_page.insert(link.page, name);
        }
        for page in own.ends.iter().map(|end| end.page).collect::<BTreeSet<_>>() {
            let own = names.on_page.entry(page);
            own.or_insert_with(|| self.free_name(net, page, &general));
        }
        self.names.insert(net, names);
    }

    /// Where the box of a link has its pin for a net best: across from the boxes of
    /// the other links, and from the parts on the page above.
    fn across_boxes(&self, net: usize, link: &Link, links: &[Link]) -> Option<Across> {
        let (page, id) = &link.above;
        let sheet = self.schematic.pages[*page].sheet;
        let find = |id: &String| {
            let mut boxes = self.on_sheet(sheet).flat_map(|content| &content.boxes);
            boxes.find(|own| own.id == *id)
        };
        let own = find(id)?;
        let others = links.iter();
        let others = others.filter(|other| other.above.0 == *page && other.above.1 != *id);
        let others = others.map(|other| {
            if let Some(there) = find(&other.above.1) {
                return (there.area, self.port_on(*page, there, net));
            }
            // The box of a new sheet comes to the right, when nobody says where.
            let at = self.plan.boxes.get(&other.page).copied().flatten();
            let at = at.unwrap_or(Spot::new(own.area.max.x, own.area.min.y));
            (Area::between(at, at), None)
        });
        self.across(net, *page, own.area, others)
    }

    /// Where a net goes on from an area on a page: to parts there, or to boxes,
    /// each with its pin for the net. None when that is to both sides, or when
    /// nobody knows.
    fn across<'b>(
        &self,
        net: usize,
        page: usize,
        area: Area,
        boxes: impl Iterator<Item = (Area, Option<&'b SheetPin>)>,
    ) -> Option<Across> {
        let side_of = |other: Area| {
            let is_right = other.min.x >= area.max.x;
            let is_left = other.max.x <= area.min.x;
            (is_right != is_left).then_some(if is_right { Way::Right } else { Way::Left })
        };
        let boxes = boxes.filter_map(|(own, port)| {
            let side = side_of(own)?;
            let port = port.filter(|port| port.out == side.back());
            let y = port.map(|port| port.at.y);
            Some(Across { side, y })
        });
        let ends = self.plan.nets[net].ends.iter();
        let ends = ends.filter(|end| !end.is_port && end.page == page);
        let parts = ends.filter_map(|end| {
            let found = self.plan.symbol_of(end)?;
            let has_place = match found.place {
                Place::Sheet(_) => true,
                Place::Group(group) => self.plan.groups[group].is_old(),
            };
            let at = found.symbol.place(found.symbol.lib.pins[end.pin].at);
            let side = side_of(Area::between(at, at)).filter(|_| has_place)?;
            Some(Across { side, y: None })
        });
        let mut all = boxes.chain(parts);
        let first = all.next()?;
        all.try_fold(first, |one, other| {
            (one.side == other.side).then_some(Across {
                side: one.side,
                y: one.y.or(other.y),
            })
        })
    }

    /// The pin of a box on a page that is on a net.
    fn port_on<'b>(&self, page: usize, own: &'b SheetBox, net: usize) -> Option<&'b SheetPin> {
        let mut pins = own.pins.iter().enumerate();
        let found = pins.find(|(index, pin)| {
            let old = || self.plan.net_of(&End::port(page, &own.id, *index));
            net_of_new_pin(own, pin).or_else(old) == Some(net)
        });
        found.map(|(_, pin)| pin)
    }

    /// The box of a new sheet beside the one on the page that it shares most nets
    /// with, so that lines can join them. None when it shares none, or has no room
    /// there.
    fn box_beside(&self, page: usize, new: &NewBox) -> Option<SheetBox> {
        let index = self.schematic.pages[page].sheet;
        let sheet = &self.schematic.sheets[index];
        let shared = sheet.boxes.iter().filter_map(|other| {
            let across = new.pins.iter().map(|pin| {
                let port = self.port_on(page, other, pin.net);
                let port = port.filter(|port| port.out == Way::Right);
                let shared = port.map(|port| Across {
                    side: Way::Left,
                    y: Some(port.at.y),
                });
                let mut next = self.boxes_to_come(page, pin.net);
                let right = Across {
                    side: Way::Right,
                    y: None,
                };
                shared.or_else(|| {
                    let goes_on = next.any(|at| at.is_none_or(|at| at.x > other.area.max.x));
                    goes_on.then_some(right)
                })
            });
            let across: Vec<Option<Across>> = across.collect();
            let known = across.iter().flatten().filter(|own| own.y.is_some());
            let count = known.count();
            (count > 0).then(|| (count, new.beside(other, &across)))
        });
        let mut shared: Vec<(usize, SheetBox)> = shared.collect();
        shared.sort_by_key(|(count, _)| std::cmp::Reverse(*count));

        let contents = self.on_sheet(index);
        let things = contents.flat_map(|content| drawn(content, self.plan.path(page)));
        let mut taken: Vec<Area> = things.filter_map(|thing| thing.area()).collect();
        let groups = self.plan.groups.iter();
        let groups = groups.filter(|group| self.schematic.pages[group.page].sheet == index);
        taken.extend(groups.filter_map(PlannedGroup::frame));
        taken.push(sheet.title_block());
        let room = sheet.room();
        let is_free = |own: &SheetBox| {
            let area = own.with_labels();
            let mut others = taken.iter();
            room.shared(area) == area && !others.any(|other| other.overlaps(area.grown(ROOM)))
        };
        shared.into_iter().find_map(|(_, own)| {
            let steps = (0..=FARTHER / (2 * GRID)).map(|step| Spot::new(2 * GRID * step, 0));
            let mut places = steps.map(|by| {
                let mut own = own.clone();
                own.shift(by);
                own
            });
            places.find(is_free)
        })
    }

    /// The box of a new sheet with its corner at a given place.
    fn box_at(&self, page: usize, new: &NewBox, corner: Spot) -> SheetBox {
        let sheet = self.schematic.pages[page].sheet;
        let area = Area::between(corner, corner);
        let across = new.pins.iter().map(|pin| {
            let boxes = self.on_sheet(sheet).flat_map(|content| &content.boxes);
            let boxes = boxes.filter_map(|own| {
                let port = self.port_on(page, own, pin.net)?;
                Some((own.area, Some(port)))
            });
            let next = self.boxes_to_come(page, pin.net).map(|at| {
                let at = at.unwrap_or(corner + Spot::new(GRID, 0));
                (Area::between(at, at), None)
            });
            self.across(pin.net, page, area, boxes.chain(next))
        });
        new.at(corner, &across.collect::<Vec<_>>())
    }

    /// Where the boxes go that a net leads to and that are not placed yet. Those
    /// without a place come to the right.
    fn boxes_to_come(&self, page: usize, net: usize) -> impl Iterator<Item = Option<Spot>> + '_ {
        let next = self.new_pins.iter().filter(move |(below, pins)| {
            let above = self.schematic.pages[**below].parent.as_ref();
            above.is_some_and(|(above, _)| *above == page) && pins.iter().any(|pin| pin.net == net)
        });
        next.map(|(below, _)| self.plan.boxes.get(below).copied().flatten())
    }

    /// What is on a sheet: in its groups, and beside them.
    fn on_sheet(&self, sheet: usize) -> impl Iterator<Item = &Sheet> {
        let groups = self.plan.groups.iter().zip(&self.contents);
        let own = groups.filter(move |(group, _)| self.schematic.pages[group.page].sheet == sheet);
        let own = own.map(|(_, content)| content);
        std::iter::once(&self.schematic.sheets[sheet]).chain(own)
    }

    /// Whether no other net of a page has a name.
    fn is_free(&self, net: usize, page: usize, name: &str) -> bool {
        let given = self.taken.get(&(page, name.to_string())).copied();
        let own = given.or_else(|| self.plan.named_on(page, name));
        own.is_none_or(|own| own == net)
    }

    /// A name that no other net of a page has, and none of the pins of its box.
    fn free_name(&mut self, net: usize, page: usize, name: &str) -> String {
        let is_free = |name: &str| {
            let port = self.plan.port_of(page, name);
            self.is_free(net, page, name) && port.is_none_or(|own| own == net)
        };
        let numbered = (2..).map(|number| format!("{name}_{number}"));
        let mut names = std::iter::once(name.to_string()).chain(numbered);
        let free = names.find(|name| is_free(name)).unwrap_or_default();
        self.taken.insert((page, free.clone()), net);
        free
    }

    /// `U1_PB6`, after the pin that says most about the net.
    fn name_from_pin(&self, net: usize) -> String {
        let plain = |name: &str| {
            let first = shown(name).replace("~{", "").replace('}', "");
            let first = first.split('/').next().unwrap_or_default().to_string();
            first.replace(|letter: char| !letter.is_ascii_alphanumeric(), "_")
        };
        let ends = self.plan.nets[net].ends.iter();
        let pins = ends.filter_map(|end| {
            let found = self.plan.symbol_of(end).filter(|_| !end.is_port)?;
            let lib = &found.symbol.lib;
            let pin = &lib.pins[end.pin];
            let name = plain(pin.shown_name());
            let tells = name.contains(|letter: char| letter.is_ascii_alphabetic());
            let reference = found.symbol.reference(self.plan.path(found.page));
            let rank = (tells, lib.pins.len(), std::cmp::Reverse(end.clone()));
            let last = if tells { name } else { plain(&pin.number) };
            Some((rank, format!("{reference}_{last}")))
        });
        let best = pins.max_by(|(rank, _), (other, _)| rank.cmp(other));
        best.map_or_else(|| "NET".to_string(), |(_, name)| name)
    }

    /// The direction of a signal at the box of a page: out of it when something
    /// drives it there.
    fn shape_below(&self, net: usize, page: usize) -> LabelShape {
        let path = self.plan.path(page);
        let ends = self.plan.nets[net].ends.iter();
        let below = ends.filter(|end| {
            let own = self.plan.path(end.page).strip_prefix(path);
            !end.is_port && own.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        });
        let kinds = below.filter_map(|end| {
            let found = self.plan.symbol_of(end)?;
            Some(found.symbol.lib.pins[end.pin].kind)
        });
        let kinds: Vec<PinKind> = kinds.collect();
        let has = |wanted: &[PinKind]| kinds.iter().any(|kind| wanted.contains(kind));
        if has(&[PinKind::Bidirectional]) {
            LabelShape::Bidirectional
        } else if has(&[
            PinKind::Output,
            PinKind::PowerOut,
            PinKind::TriState,
            PinKind::OpenCollector,
            PinKind::OpenEmitter,
        ]) {
            LabelShape::Output
        } else if has(&[PinKind::Input, PinKind::PowerIn]) {
            LabelShape::Input
        } else {
            LabelShape::Passive
        }
    }

    /// The parts of the drawing that are drawn on their own.
    fn frames(&mut self) -> Vec<Frame> {
        let mut boxes: BTreeMap<usize, Vec<NewBox>> = BTreeMap::new();
        for (page, at) in &self.plan.boxes {
            let own = &self.schematic.pages[*page];
            let Some((above, id)) = own.parent.clone() else {
                continue;
            };
            let name = own.name.trim_end_matches('/').rsplit('/').next();
            let new = NewBox {
                id,
                name: name.unwrap_or_default().to_string(),
                file: self.file_from(above, own.sheet),
                description: self
                    .plan
                    .descriptions
                    .get(page)
                    .cloned()
                    .unwrap_or_default(),
                pins: self.new_pins.remove(page).unwrap_or_default(),
            };
            let mut own = match at {
                Some(at) => Some(self.box_at(above, &new, at.on_grid())),
                None => self.box_beside(above, &new),
            };
            if let (Some(own), Some(shape)) = (&mut own, self.plan.shapes.get(page)) {
                own.shape(shape);
            }
            match own {
                Some(own) => {
                    let sheet = self.schematic.pages[above].sheet;
                    self.schematic.sheets[sheet].boxes.push(own);
                }
                None => boxes.entry(above).or_default().push(new),
            }
        }
        let groups = self
            .plan
            .groups
            .iter()
            .zip(std::mem::take(&mut self.contents));
        let groups = groups.enumerate().map(|(index, (group, content))| Frame {
            page: group.page,
            kind: if group.is_old() {
                Kind::Old(index)
            } else {
                Kind::New(index)
            },
            content,
        });
        // How much room the old groups need has to be known for the rest of their
        // sheet.
        let (mut frames, new): (Vec<Frame>, Vec<Frame>) =
            groups.partition(|frame| frame.kind.is_there());
        for sheet in 0..self.schematic.sheets.len() {
            let mut content = std::mem::take(&mut self.schematic.sheets[sheet]);
            if content.paper == Spot::default() {
                // What is on it already is drawn before its groups say how much room
                // they need.
                content.paper = USUAL_PAPER;
            }
            frames.push(Frame {
                page: self.plan.first_page(sheet),
                kind: Kind::Sheet,
                content,
            });
        }
        for (page, boxes) in boxes {
            frames.push(Frame {
                page,
                kind: Kind::Boxes,
                content: Sheet {
                    boxes: in_rows(&boxes),
                    ..Sheet::default()
                },
            });
        }
        frames.extend(new);
        // The pins that the boxes were given above.
        for frame in &frames {
            for own in &frame.content.boxes {
                for (index, pin) in own.pins.iter().enumerate() {
                    if let Some(net) = net_of_new_pin(own, pin) {
                        let end = End::port(frame.page, &own.id, index);
                        self.ports.insert(end, net);
                    }
                }
            }
        }
        for frame in &mut frames {
            self.mark_open_pins(frame);
        }
        frames
    }

    /// The file of a sheet as the box on a page names it: from the folder of the
    /// sheet that has the box.
    fn file_from(&self, above: usize, sheet: usize) -> String {
        let from = &self.schematic.sheets[self.schematic.pages[above].sheet].file;
        let folder = from.rsplit_once('/').map_or("", |(folder, _)| folder);
        let file = &self.schematic.sheets[sheet].file;
        let own = file.strip_prefix(folder).unwrap_or(file);
        own.trim_start_matches('/').to_string()
    }

    fn mark_open_pins(&self, frame: &mut Frame) {
        let content = &mut frame.content;
        for symbol in &content.symbols {
            for (index, pin) in symbol.lib.pins.iter().enumerate() {
                let at = symbol.place(pin.at);
                let is_open = self
                    .plan
                    .open
                    .contains(&End::of(frame.page, &symbol.id, index));
                if is_open && !content.no_connects.iter().any(|mark| mark.at == at) {
                    let id = format!("{}-open-{index}", symbol.id);
                    content.no_connects.push(Mark { id, at });
                }
            }
        }
    }

    /// Draws the nets in each frame, and finds places for the old groups. Also
    /// returns the nets that have no way between two of their pages.
    fn draw(&self, frames: &mut [Frame]) -> (Vec<DrawnNet>, BTreeSet<usize>, Settled) {
        let mut joined = self.joined(frames);
        // The frames of each strand, in their order.
        let mut spread: BTreeMap<Strand, Vec<usize>> = BTreeMap::new();
        let mut items: Vec<BTreeMap<Strand, Ends>> = Vec::new();
        for (index, frame) in frames.iter().enumerate() {
            let own = self.strands(frame);
            for strand in own.keys() {
                spread.entry(strand.clone()).or_default().push(index);
            }
            items.push(own);
        }
        let titles = self.titles(frames, spread.keys());
        let mut found = Vec::new();
        // The strands with the label that they need for the sheet above.
        let mut led_up: BTreeSet<Strand> = BTreeSet::new();
        let mut cut_off = BTreeSet::new();
        let mut settled = Settled::new();
        for (index, items) in items.into_iter().enumerate() {
            if frames[index].kind == Kind::Sheet {
                // Its groups are drawn, so it is known how much room they need.
                settled.extend(self.settled(frames, index));
            }
            let frame = &mut frames[index];
            let wishes = items.into_iter().map(|(strand, ends)| {
                let title = &titles[&strand];
                // One label is enough. It is in the first frame with room for it.
                let up = title.up.filter(|_| !led_up.contains(&strand));
                let is_spread = spread[&strand].len() > 1;
                let wish = self.wish(title, up, is_spread, &ends, &joined);
                (strand, ends, wish)
            });
            let mut wishes: Vec<(Strand, Ends, Wish)> = wishes.collect();
            wishes.retain(|(.., wish)| {
                wish.is_shown || wish.parts.len() > 1 || !wish.sources.is_empty()
            });
            let symbols = frame.content.symbols.iter().enumerate();
            let fresh = symbols.filter(|(_, symbol)| self.plan.fresh.contains(&symbol.id));
            let fresh: Vec<usize> = fresh.map(|(index, _)| index).collect();
            if wishes.is_empty() && fresh.is_empty() {
                continue;
            }
            let only: Vec<Wish> = wishes.iter().map(|(.., wish)| wish.clone()).collect();
            let kept_free = self.kept_free(frame, &settled);
            let outcomes = frame.draw(self.plan.path(frame.page), fresh, index, &only, kept_free);
            for ((strand, ends, wish), outcome) in wishes.into_iter().zip(outcomes) {
                let title = &titles[&strand];
                if title.global.is_some() {
                    joined.name(&shown(&title.name), &ends, &outcome.missed);
                }
                let of = |items: &[Item]| {
                    let own = ends.iter().filter(|(_, item)| items.contains(item));
                    own.map(|(end, _)| end.clone()).collect::<Vec<End>>()
                };
                let mut missed = of(&outcome.missed);
                let name = |end: End| Missed {
                    name: self.name_in(&frame.content, &end),
                    near: outcome.near.clone(),
                    end,
                };
                if matches!(wish.sign, Sign::Sheet(_)) {
                    if !outcome.is_cut_off {
                        led_up.insert(strand.clone());
                    } else if spread[&strand].last() == Some(&index) {
                        missed = ends.iter().map(|(end, _)| end.clone()).collect();
                        cut_off.extend(strand.nets.iter().map(|(_, net)| *net));
                    }
                }
                if missed.iter().any(|end| end.is_port) {
                    cut_off.extend(strand.nets.iter().map(|(_, net)| *net));
                }
                found.push(DrawnNet {
                    net: strand.nets[0].1,
                    page: frame.page,
                    group: match frame.kind {
                        Kind::Old(group) | Kind::New(group) => Some(group),
                        Kind::Sheet | Kind::Boxes => None,
                    },
                    name: shown(&wish.name),
                    is_made_up: outcome.signs > 0 && title.is_made_up,
                    lines: outcome.lines,
                    signs: outcome.signs,
                    reason: outcome.reason,
                    missed: missed.into_iter().map(name).collect(),
                    without_flag: of(&outcome.without_flag),
                });
            }
        }
        (found, cut_off, settled)
    }

    /// A pin as text, also one that the drawing gave to a sheet box.
    fn name_in(&self, content: &Sheet, end: &End) -> String {
        let mut boxes = content.boxes.iter().filter(|_| end.is_port);
        let own = boxes.find(|own| own.id == end.owner);
        let pin = own.and_then(|own| Some((own, own.pins.get(end.pin)?)));
        pin.map_or_else(
            || self.plan.end_name(end),
            |(own, pin)| format!("{}.{}", own.name, shown(&pin.name)),
        )
    }

    /// Places for the old groups of a sheet.
    fn settled(&self, frames: &[Frame], sheet: usize) -> Settled {
        let sheet = &frames[sheet];
        let path = self.plan.path(sheet.page);
        let mut found = Vec::new();
        for frame in frames.iter().filter(|frame| frame.page == sheet.page) {
            let Kind::Old(index) = frame.kind else {
                continue;
            };
            let group = &self.plan.groups[index];
            let framed = group.framed.as_ref().filter(|_| !group.is_cleared);
            if let Some(notes) = framed.and_then(|own| own.around(&frame.content, path)) {
                let standing = Standing {
                    was: framed.map_or(notes[0].area, |own| own.frame.area),
                    area: notes[0].area,
                    at: group.at,
                };
                found.push((index, standing, notes));
            }
        }
        let standing: Vec<Standing> = found.iter().map(|(_, own, _)| *own).collect();
        let before = &self.plan.schematic.sheets[self.schematic.pages[sheet.page].sheet];
        let moves = sheet.content.settle(before, path, &standing);
        let taken = drawn(&sheet.content, path).into_iter();
        let taken = taken.filter_map(|thing| thing.area());
        let standing = standing.iter().zip(&moves);
        let standing = standing.filter_map(|(own, by)| Some(own.area.moved((*by)?)));
        let mut below = Below::new(&sheet.content, taken.chain(standing));
        let settled = found.into_iter().zip(moves);
        let settled = settled.map(|((index, own, notes), by)| {
            let zero = by.unwrap_or_else(|| below.next(own.area));
            let drawn = DrawnGroup {
                area: own.area.moved(zero),
                zero,
                has_room: by.is_some(),
            };
            (index, (drawn, notes))
        });
        settled.collect()
    }

    /// Where nothing is drawn in a frame although nothing is there in it.
    fn kept_free(&self, frame: &Frame, settled: &Settled) -> Vec<Area> {
        match frame.kind {
            Kind::Sheet => {
                let groups = settled.iter();
                let groups =
                    groups.filter(|(index, _)| self.plan.groups[**index].page == frame.page);
                let groups = groups.map(|(_, (drawn, _))| drawn.area);
                groups.chain([frame.content.title_block()]).collect()
            }
            Kind::Old(index) => {
                let framed = self.plan.groups[index].framed.iter();
                framed.map(|own| own.title.area).collect()
            }
            Kind::Boxes | Kind::New(_) => Vec::new(),
        }
    }

    /// The pins of a frame that are on nets to draw.
    fn strands(&self, frame: &Frame) -> BTreeMap<Strand, Ends> {
        let sheet = self.schematic.pages[frame.page].sheet;
        let pages: Vec<usize> = self.plan.pages_of(sheet).collect();
        let mut found: BTreeMap<Strand, Ends> = BTreeMap::new();
        for (end, item) in items_of(&frame.content, frame.page) {
            let strand = self.strand(sheet, &pages, &end);
            let mut nets = strand.nets.iter();
            if nets.any(|(_, net)| self.touched.contains(net)) {
                found.entry(strand).or_default().push((end, item));
            }
        }
        found
    }

    fn strand(&self, sheet: usize, pages: &[usize], end: &End) -> Strand {
        let nets = pages.iter().filter_map(|page| {
            let end = End {
                page: *page,
                ..end.clone()
            };
            let net = self.plan.net_of(&end);
            Some((*page, net.or_else(|| self.ports.get(&end).copied())?))
        });
        Strand {
            sheet,
            nets: nets.collect(),
        }
    }

    fn titles<'a>(
        &self,
        frames: &[Frame],
        strands: impl Iterator<Item = &'a Strand>,
    ) -> HashMap<Strand, Title<'_>> {
        let mut labels: HashMap<usize, Labels> = HashMap::new();
        for frame in frames.iter().filter(|frame| frame.kind.is_there()) {
            let sheet = self.schematic.pages[frame.page].sheet;
            let pages: Vec<usize> = self.plan.pages_of(sheet).collect();
            if pages.len() > 1 {
                let own = labels.entry(sheet).or_default();
                self.add_labels(frame, sheet, &pages, own);
            }
        }
        let titles = strands.map(|strand| {
            let title = match labels.get_mut(&strand.sheet) {
                Some(labels) => {
                    let title = self.shared_title(strand, labels);
                    labels.insert(title.name.clone(), Some(strand.clone()));
                    title
                }
                None => self.title(strand),
            };
            (strand.clone(), title)
        });
        titles.collect()
    }

    /// Adds what the labels name in a part of a sheet that is shown on several
    /// pages.
    fn add_labels(&self, frame: &Frame, sheet: usize, pages: &[usize], found: &mut Labels) {
        let content = &frame.content;
        for items in clusters(content, self.plan.path(frame.page)) {
            let mut ends = ends_among(&items, content, frame.page);
            let strand = ends.next().map(|end| self.strand(sheet, pages, &end));
            for item in &items {
                if let Item::Label(index) = item {
                    let own = found.entry(content.labels[*index].text.clone());
                    let own = own.or_default();
                    *own = own.take().or_else(|| strand.clone());
                }
            }
        }
    }

    fn title(&self, strand: &Strand) -> Title<'_> {
        let (page, net) = strand.nets[0];
        let own = &self.plan.nets[net];
        if let Some((name, sign)) = &own.global {
            return Title::global(name, sign);
        }
        let names = self.names.get(&net);
        let up = names.and_then(|names| names.up.get(&page).copied());
        let name = names.and_then(|names| names.on_page.get(&page));
        Title {
            name: name.cloned().unwrap_or_default(),
            is_made_up: names.is_some_and(|names| names.is_made_up),
            is_shown: own.names.contains_key(&page) || up.is_some(),
            global: None,
            up,
        }
    }

    /// The name for a sheet that is shown on several pages. Its nets can have
    /// other names on each of them, and be one net on one of them only.
    fn shared_title(&self, strand: &Strand, labels: &Labels) -> Title<'_> {
        let (_, first) = strand.nets[0];
        if strand.nets.iter().all(|(_, net)| *net == first) {
            if let Some((name, sign)) = &self.plan.nets[first].global {
                return Title::global(name, sign);
            }
        }
        let is_free = |name: &str| {
            let label = labels.get(name);
            label.is_none_or(|own| own.as_ref() == Some(strand))
        };
        let uses = || {
            let nets = strand.nets.iter();
            nets.filter_map(|(page, net)| {
                let names = self.names.get(net)?;
                Some((*page, *net, names, names.on_page.get(page)?))
            })
        };
        let mut lost = uses().filter(|(.., name)| is_free(name));
        let lost = lost.find_map(|(page, _, names, name)| Some((name, *names.up.get(&page)?)));
        if let Some((name, shape)) = lost {
            return Title {
                name: name.clone(),
                is_made_up: false,
                is_shown: true,
                global: None,
                up: Some(shape),
            };
        }
        let own = labels.iter();
        let own = own.filter(|(_, owner)| owner.as_ref() == Some(strand));
        if let Some(name) = own.map(|(name, _)| name).min() {
            return Title {
                name: name.clone(),
                is_made_up: false,
                is_shown: true,
                global: None,
                up: None,
            };
        }
        let mut given = uses().filter(|(.., name)| is_free(name));
        if let Some((page, net, names, name)) = given.next() {
            return Title {
                name: name.clone(),
                is_made_up: names.is_made_up,
                is_shown: self.plan.nets[net].names.contains_key(&page),
                global: None,
                up: None,
            };
        }
        let is_unused = |name: &str| {
            let mut pages = strand.nets.iter();
            !labels.contains_key(name)
                && pages.all(|(page, _)| self.plan.named_on(*page, name).is_none())
        };
        let general = self.name_from_pin(first);
        let numbered = (2..).map(|number| format!("{general}_{number}"));
        let mut names = std::iter::once(general.clone()).chain(numbered);
        Title {
            name: names.find(|name| is_unused(name)).unwrap_or_default(),
            is_made_up: true,
            is_shown: false,
            global: None,
            up: None,
        }
    }

    /// Which pins are connected already.
    fn joined(&self, frames: &[Frame]) -> Joined {
        let mut found = Joined::default();
        // What was on the sheets is looked at as a whole.
        let there = || frames.iter().filter(|frame| frame.kind.is_there());
        let sheets = there().filter(|frame| frame.kind == Kind::Sheet);
        let mut sheets: Vec<Sheet> = sheets.map(|frame| frame.content.clone()).collect();
        // Only names lead from one group to another. A part in a group that is going
        // to grow can be where something of the next group still is.
        for (index, frame) in there().enumerate() {
            if frame.kind != Kind::Sheet {
                let apart = Spot::new(0, (index as i64 + 1) * FAR);
                let content = frame.content.clone().moved(apart);
                sheets[self.schematic.pages[frame.page].sheet].add(content);
            }
        }
        let drawn = Schematic {
            sheets,
            pages: self.schematic.pages.clone(),
            aliases: self.schematic.aliases.clone(),
            ..Schematic::default()
        };
        let net_of = found.add(0, &drawn);
        for frame in there() {
            let sheet = self.schematic.pages[frame.page].sheet;
            let pages: Vec<usize> = self.plan.pages_of(sheet).collect();
            for (end, _) in items_of(&frame.content, frame.page) {
                let nets = pages.iter().map(|page| {
                    let end = End {
                        page: *page,
                        ..end.clone()
                    };
                    net_of.get(&end).copied()
                });
                let nets = nets.collect();
                found.knots.insert(end, (0, nets));
            }
        }
        let others = frames.iter().enumerate();
        for (index, frame) in others.filter(|(_, frame)| !frame.kind.is_there()) {
            let own = self.schematic.pages[frame.page].clone();
            let alone = Schematic {
                sheets: vec![frame.content.clone()],
                pages: vec![super::super::Page {
                    sheet: 0,
                    parent: None,
                    ..own
                }],
                ..Schematic::default()
            };
            for (end, net) in found.add(index + 1, &alone) {
                let end = End {
                    page: frame.page,
                    ..end
                };
                found.knots.insert(end, (index + 1, vec![Some(net)]));
            }
        }
        found
    }

    /// What to draw for a strand in one frame. `up` is for the label that leads to
    /// the sheet above.
    fn wish(
        &self,
        title: &Title,
        up: Option<LabelShape>,
        is_spread: bool,
        ends: &[(End, Item)],
        joined: &Joined,
    ) -> Wish {
        let sign = match (title.global, up) {
            (Some(GlobalSign::Label(shape)), _) => Sign::Global(*shape),
            (Some(GlobalSign::Supply(symbol)), _) => {
                let mut symbol = symbol.clone();
                symbol.set("Value", &title.name);
                Sign::Supply(symbol)
            }
            (None, Some(shape)) => Sign::Sheet(shape),
            (None, None) => Sign::Local,
        };
        let mut parts: BTreeMap<Option<&Knot>, Vec<Item>> = BTreeMap::new();
        for (end, item) in ends {
            let own = parts.entry(joined.knots.get(end)).or_default();
            own.push(*item);
        }
        let parts = parts.into_iter().map(|(knot, ends)| Linked {
            ends,
            is_named: title.global.is_some()
                && knot.is_some_and(|knot| joined.is_called(knot, &shown(&title.name))),
        });
        let flag = self.plan.flag.as_ref();
        let sources = ends
            .iter()
            .filter(|(end, _)| self.plan.sources.contains(end))
            .filter_map(|(_, item)| Some((*item, flag?.clone())));
        let loose = ends.iter().filter(|(end, _)| self.plan.loose.contains(end));
        let styled = |style: LineStyle| {
            let own = ends.iter();
            let own = own.filter(|(end, _)| self.style_of(end) == Some(style));
            own.map(|(_, item)| *item).collect()
        };
        Wish {
            name: title.name.clone(),
            sign,
            is_shown: title.is_shown || is_spread,
            parts: parts.collect(),
            sources: sources.collect(),
            loose: loose.map(|(_, item)| *item).collect(),
            apart: styled(LineStyle::Label),
            lined: styled(LineStyle::Line),
        }
    }

    /// How somebody wants a pin to be connected.
    fn style_of(&self, end: &End) -> Option<LineStyle> {
        let own = self.plan.styles.get(end).copied();
        if own.is_some() || !end.is_port {
            return own;
        }
        let net = self.ports.get(end).or_else(|| self.plan.net_of.get(end))?;
        self.plan.style_across(*net)
    }

    /// Puts everything on the sheets.
    fn arrange(&mut self, frames: Vec<Frame>, mut settled: Settled) -> Vec<Option<DrawnGroup>> {
        let mut groups = vec![None; self.plan.groups.len()];
        let (there, others): (Vec<Frame>, Vec<Frame>) =
            frames.into_iter().partition(|frame| frame.kind.is_there());
        for frame in there {
            let sheet = self.schematic.pages[frame.page].sheet;
            let own = &mut self.schematic.sheets[sheet];
            match frame.kind {
                Kind::Old(index) => {
                    // One that is empty now goes.
                    if let Some((drawn, notes)) = settled.remove(&index) {
                        let mut content = frame.content;
                        content.notes.extend(notes);
                        own.add(content.moved(drawn.zero));
                        groups[index] = Some(drawn);
                    }
                }
                _ => {
                    let old = std::mem::replace(own, frame.content);
                    own.add(old);
                }
            }
        }
        let sheets = self.schematic.sheets.iter_mut();
        for (sheet, before) in sheets.zip(&self.plan.original.sheets) {
            sheet.sort_like(before);
        }
        for sheet in 0..self.schematic.sheets.len() {
            let mut blocks = Vec::new();
            let mut contents = Vec::new();
            for frame in others.iter() {
                if self.schematic.pages[frame.page].sheet != sheet {
                    continue;
                }
                let mut content = frame.content.clone();
                let things = drawn(&content, self.plan.path(frame.page));
                let areas = things.iter().filter_map(|thing| thing.area());
                let Some(mut area) = areas.reduce(Area::with) else {
                    continue;
                };
                let mut at = None;
                if let Kind::New(index) = frame.kind {
                    let group = &self.plan.groups[index];
                    let notes = frame_around(area, &group.title, index);
                    area = notes[0].area;
                    at = group.at;
                    content.notes.extend(notes);
                }
                blocks.push(Block { area, at });
                contents.push((frame.kind, content));
            }
            let page = self.plan.first_page(sheet);
            let moves = self.places(sheet, page, &blocks);
            let own = &mut self.schematic.sheets[sheet];
            let taken = drawn(own, self.plan.path(page)).into_iter();
            let mut below = Below::new(own, taken.filter_map(|thing| thing.area()));
            for ((block, by), (kind, content)) in blocks.iter().zip(moves).zip(contents) {
                let to = by.unwrap_or_else(|| below.next(block.area));
                if let Kind::New(index) = kind {
                    groups[index] = Some(DrawnGroup {
                        area: block.area.moved(to),
                        zero: to,
                        has_room: by.is_some(),
                    });
                }
                own.add(content.moved(to));
            }
        }
        groups
    }

    fn places(&mut self, sheet: usize, page: usize, blocks: &[Block]) -> Vec<Option<Spot>> {
        let path = self.plan.path(page);
        let before = self.plan.original.sheets.get(sheet);
        let was_empty = before.is_none_or(|own| drawn(own, path).is_empty());
        let own = &mut self.schematic.sheets[sheet];
        if self.plan.papers.contains(&sheet) {
            return own.pack(path, blocks);
        }
        if self.plan.boxes.contains_key(&page) {
            own.paper = USUAL_PAPER;
        }
        // Somebody chose the paper for what was there before, and nobody for a text
        // or a part that comes with the blocks.
        let is_free = was_empty || drawn(own, path).is_empty();
        if is_free && own.pack(path, blocks).contains(&None) {
            own.choose_paper(path, blocks);
        }
        own.pack(path, blocks)
    }

    /// Gives the symbols that were drawn their references, on every page of their
    /// sheet.
    fn number_symbols(&mut self) {
        let known: HashSet<&str> = self
            .plan
            .symbols()
            .map(|found| found.symbol.id.as_str())
            .collect();
        let mut last: HashMap<String, u32> = HashMap::new();
        for found in self.plan.symbols() {
            let reference = found.symbol.reference(self.plan.path(found.page));
            let (prefix, number) = split_reference(reference);
            let own = last.entry(prefix.to_string()).or_default();
            *own = number.unwrap_or(0).max(*own);
        }
        let pages = &self.schematic.pages;
        for (index, sheet) in self.schematic.sheets.iter_mut().enumerate() {
            let paths = pages.iter().filter(|page| page.sheet == index);
            let paths: Vec<&str> = paths.map(|page| page.path.as_str()).collect();
            let symbols = sheet.symbols.iter_mut();
            for symbol in symbols.filter(|symbol| !known.contains(symbol.id.as_str())) {
                let own = symbol.field("Reference").unwrap_or("#PWR");
                let prefix = split_reference(own).0.to_string();
                symbol.uses.clear();
                for path in &paths {
                    let number = last.entry(prefix.clone()).or_default();
                    *number += 1;
                    let own = format!("{prefix}{number:02}");
                    symbol.uses.push(Use::new(path, &own, symbol.unit));
                }
                if let Some(first) = symbol.uses.first().map(|used| used.reference.clone()) {
                    symbol.set("Reference", &first);
                }
            }
        }
    }
}

/// A4, for a new sheet that nobody gave a paper.
const USUAL_PAPER: Spot = Spot::new(2_970_000, 2_100_000);

/// The id of a pin that the drawing gives to a box.
fn new_pin_id(id: &str, net: usize) -> String {
    format!("{id}-pin-{net}")
}

/// The net of such a pin.
fn net_of_new_pin(own: &SheetBox, pin: &SheetPin) -> Option<usize> {
    let rest = pin.id.strip_prefix(own.id.as_str())?;
    rest.strip_prefix("-pin-")?.parse().ok()
}

/// Where the next thing without room stands: below the paper, and below all that
/// is there already.
struct Below(Spot);

impl Below {
    fn new(sheet: &Sheet, taken: impl Iterator<Item = Area>) -> Self {
        let lowest = taken.map(|area| area.max.y).fold(sheet.paper.y, i64::max);
        Self(Spot::new(2 * GRID, lowest + 8 * GRID))
    }

    /// How far an area has to move there.
    fn next(&mut self, area: Area) -> Spot {
        let by = (self.0 - area.min).on_grid();
        self.0.y += area.height() + 8 * GRID;
        by
    }
}

fn frame_around(area: Area, title: &str, index: usize) -> [Note; 2] {
    frame(area, title, &format!("group-{index}-"))
}

/// The pins on a sheet, and where they are in its lists.
fn items_of(sheet: &Sheet, page: usize) -> Ends {
    let symbols = sheet.symbols.iter().enumerate();
    let pins = symbols.flat_map(|(index, symbol)| {
        let pins = 0..symbol.lib.pins.len();
        pins.map(move |pin| (End::of(page, &symbol.id, pin), Item::Pin(index, pin)))
    });
    let boxes = sheet.boxes.iter().enumerate();
    let ports = boxes.flat_map(|(index, own)| {
        let pins = 0..own.pins.len();
        pins.map(move |pin| (End::port(page, &own.id, pin), Item::Port(index, pin)))
    });
    let mut found: Ends = pins.chain(ports).collect();
    found.sort_unstable();
    found
}

impl<'a> Title<'a> {
    fn global(name: &str, sign: &'a GlobalSign) -> Self {
        Self {
            name: name.to_string(),
            is_made_up: false,
            is_shown: true,
            global: Some(sign),
            up: None,
        }
    }
}

impl Joined {
    /// Reads a drawing. Returns the net of each pin on it.
    fn add(&mut self, drawing: usize, schematic: &Schematic) -> HashMap<End, usize> {
        let nets = Nets::of(schematic);
        for (index, net) in nets.nets.iter().enumerate() {
            self.names
                .insert((drawing, index), net.global_names.clone());
        }
        let mut found = HashMap::new();
        for cluster in &nets.clusters {
            let Some(net) = cluster.net else { continue };
            let sheet = &schematic.sheets[schematic.pages[cluster.page].sheet];
            let ends = ends_among(&cluster.items, sheet, cluster.page);
            found.extend(ends.map(|end| (end, net)));
        }
        found
    }

    /// Whether a name that holds in the whole project is one of theirs.
    fn is_called(&self, (drawing, nets): &Knot, name: &str) -> bool {
        let mut nets = nets.iter().flatten().peekable();
        nets.peek().is_some() && nets.all(|net| self.names[&(*drawing, *net)].contains(name))
    }

    /// The pins got a sign with a name, except for those that were missed.
    fn name(&mut self, name: &str, ends: &[(End, Item)], missed: &[Item]) {
        let is_missed = |knot: &Knot| {
            let mut own = ends.iter();
            own.any(|(end, item)| missed.contains(item) && self.knots.get(end) == Some(knot))
        };
        let knots = ends.iter().filter_map(|(end, _)| self.knots.get(end));
        let knots: BTreeSet<&Knot> = knots.filter(|knot| !is_missed(knot)).collect();
        for (drawing, nets) in knots {
            for net in nets.iter().flatten() {
                let names = self.names.entry((*drawing, *net)).or_default();
                names.insert(name.to_string());
            }
        }
    }
}

impl Frame {
    fn draw(
        &mut self,
        path: &str,
        fresh: Vec<usize>,
        index: usize,
        wishes: &[Wish],
        kept_free: Vec<Area>,
    ) -> Vec<Outcome> {
        let mut sheet = std::mem::take(&mut self.content);
        let notes = sheet.notes.len();
        sheet.notes.extend(kept_free.into_iter().map(|area| Note {
            id: String::new(),
            area,
            kind: NoteKind::Picture,
        }));
        let canvas = Canvas {
            limits: (self.kind == Kind::Sheet).then(|| sheet.room()),
            sheet,
            path: path.to_string(),
            fresh,
            prefix: format!("drawn-{index}-"),
        };
        let (mut sheet, outcomes) = draw(canvas, wishes);
        sheet.notes.truncate(notes);
        self.content = sheet;
        outcomes
    }
}
