//! Which part of which sheet a picture shows.

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::geometry::{Point, Window};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::overlay::{Length, Mark, MarkShape, Style};
use pcbcraft_domain::schematic::{drawn, mm, Area, Page, Plan, Schematic, Sheet, Spot, GRID};
use serde::Deserialize;

use super::take::file_name;
use super::{Basis, Draft};

/// What to show. Everything on the sheet when nothing says more.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Show {
    pub sheet: Option<String>,
    /// A group by its name, or a frame by its title.
    pub group: Option<String>,
    /// A part, and what is near to it.
    pub around: Option<String>,
    pub window: Option<Edges>,
    /// A line every so many steps.
    pub grid: Option<f64>,
}

/// An area in steps, as answers have it.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Edges {
    x_min: f64,
    y_min: f64,
    x_max: f64,
    y_max: f64,
}

/// The part of a page that a picture shows.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    /// `schematic-power-supply`, for a file.
    pub name: String,
    /// The name of the page, `/Power supply/`.
    pub page: String,
    /// On the paper, in millimetres.
    pub window: Window,
    /// Where positions are counted from, in millimetres on the paper.
    pub zero: Point,
    /// A circle around everything that the draft made hard to read, in steps
    /// from zero.
    pub marks: Vec<Mark>,
}

/// The frame around some parts on a page.
struct Framed<'a> {
    /// Its name, or its title.
    names: [&'a str; 2],
    page: usize,
    area: Area,
    /// Where the places in it are counted from.
    zero: Spot,
}

struct Scene<'a> {
    schematic: &'a Schematic,
    plan: &'a Plan,
    frames: Vec<Framed<'a>>,
    /// The page to show when nothing says which.
    usual: usize,
}

/// Around what a picture shows, and around a single part.
const MARGIN: i64 = 3 * GRID;
const NEARBY: i64 = 14 * GRID;

impl Basis {
    pub fn view(&self, show: &Show) -> Result<View> {
        let groups = self.plan.groups().iter();
        let places = groups.map(|group| Some((group.frame()?, Spot::default())));
        let scene = Scene {
            schematic: &self.schematic,
            plan: &self.plan,
            frames: frames(&self.schematic, &self.plan, places),
            usual: 0,
        };
        Ok(scene.view(show)?.1)
    }
}

impl Draft {
    pub fn view(&self, show: &Show) -> Result<View> {
        let drawing = &self.drawn().drawing;
        let plan = &self.state.plan;
        let places = drawing.groups.iter();
        let places = places.map(|drawn| drawn.map(|drawn| (drawn.area, drawn.zero)));
        let last = self.state.page;
        let last = last.or_else(|| self.changed().next().map(|own| own.page));
        let scene = Scene {
            schematic: &drawing.schematic,
            plan,
            frames: frames(&drawing.schematic, plan, places),
            usual: last.unwrap_or(0),
        };
        let (page, mut view) = scene.view(show)?;
        let mut changed = self.changed();
        let sheet_of = |page: usize| drawing.schematic.pages[page].sheet;
        if let Some(own) = changed.find(|own| sheet_of(own.page) == sheet_of(page)) {
            let zero = Spot::from_mm(view.zero.x, view.zero.y);
            let (flaws, _) = own.flaws();
            view.marks = flaws.iter().map(|flaw| ring(flaw.at - zero)).collect();
        }
        Ok(view)
    }
}

fn ring(at: Spot) -> Mark {
    let steps = |value: i64| value as f64 / GRID as f64;
    Mark {
        shape: MarkShape::Circle {
            centre: Point::new(steps(at.x), steps(at.y)),
            // On this picture a step takes the place of a millimetre.
            radius: Length::Mm(2.0),
        },
        style: Style::default(),
    }
}

/// The groups on all pages, and the other frames that have a title. `places` has the
/// frame of each group and its zero, None for one that is not there.
fn frames<'a>(
    schematic: &'a Schematic,
    plan: &'a Plan,
    places: impl Iterator<Item = Option<(Area, Spot)>>,
) -> Vec<Framed<'a>> {
    let mut found = Vec::new();
    for (group, place) in plan.groups().iter().zip(places) {
        let Some((area, zero)) = place else { continue };
        let sheet = schematic.pages[group.page].sheet;
        found.extend(plan.pages_of(sheet).map(|page| Framed {
            names: [&group.name, &group.title],
            page,
            area,
            zero,
        }));
    }
    let groups = found.len();
    for (page, own) in schematic.pages.iter().enumerate() {
        for (area, title) in schematic.sheets[own.sheet].titled_frames() {
            let mut groups = found[..groups].iter();
            if !groups.any(|group| (group.page, group.area) == (page, area)) {
                found.push(Framed {
                    names: [title, title],
                    page,
                    area,
                    zero: Spot::default(),
                });
            }
        }
    }
    found
}

impl Scene<'_> {
    fn view(&self, show: &Show) -> Result<(usize, View)> {
        let page = show.sheet.as_deref();
        let page = page.map(|name| self.plan.page(name)).transpose()?;
        let one = |what: &str, found: Vec<(usize, Area, Spot)>| match found[..] {
            [one] => Ok(one),
            _ => {
                let pages = found
                    .iter()
                    .map(|(page, ..)| self.page(*page).name.as_str());
                let pages: Vec<&str> = pages.collect();
                bail!(
                    "{what} is in several places: {}. Say which with sheet",
                    pages.join(", ")
                )
            }
        };
        ensure!(
            show.group.is_none() || show.around.is_none(),
            "a picture shows a group, or what is around a part, not both"
        );
        let (page, area, zero) = if let Some(name) = &show.group {
            let (page, area, zero) = one(name, self.group(name, page)?)?;
            (page, area.grown(MARGIN), zero)
        } else if let Some(part) = &show.around {
            let (page, area, zero) = one(part, self.part(part, page)?)?;
            (page, area.grown(NEARBY), zero)
        } else {
            let page = page.unwrap_or(self.usual);
            (page, self.content(page).grown(MARGIN), Spot::default())
        };
        let corner = |spot: Spot| Point::new(mm(spot.x), mm(spot.y));
        let (min, max, zero) = (corner(area.min), corner(area.max), corner(zero));
        let window = match show.window {
            Some(edges) => edges.on_paper(zero)?,
            None => Window {
                x_min: min.x,
                x_max: max.x,
                y_min: min.y,
                y_max: max.y,
            },
        };
        let own = self.page(page);
        let view = View {
            name: file_name(&format!("schematic {}", own.name)),
            page: own.name.clone(),
            window,
            zero,
            marks: Vec::new(),
        };
        Ok((page, view))
    }

    fn page(&self, page: usize) -> &Page {
        &self.schematic.pages[page]
    }

    fn sheet(&self, page: usize) -> &Sheet {
        &self.schematic.sheets[self.page(page).sheet]
    }

    fn group(&self, name: &str, page: Option<usize>) -> Result<Vec<(usize, Area, Spot)>> {
        // A sheet that several pages show looks the same on all of them.
        let there = |frame: &&Framed| {
            let mut pages = self.plan.pages_of(self.page(frame.page).sheet);
            page.or_else(|| pages.next()) == Some(frame.page)
        };
        let frames = || self.frames.iter().filter(there);
        // A name is the only one of its kind, and a title may not be.
        let called = |index: usize| -> Vec<(usize, Area, Spot)> {
            let found = frames().filter(|frame| frame.names[index] == name);
            found
                .map(|frame| (frame.page, frame.area, frame.zero))
                .collect()
        };
        let mut found = called(0);
        if found.is_empty() {
            found = called(1);
        }
        let names: Vec<&str> = frames().map(|frame| frame.names[0]).collect();
        ensure!(!found.is_empty(), unknown("group", name, &names));
        Ok(found)
    }

    /// The drawings of a part with its texts.
    fn part(&self, name: &str, page: Option<usize>) -> Result<Vec<(usize, Area, Spot)>> {
        let mut found: Vec<(usize, Area, Spot)> = Vec::new();
        let mut names = Vec::new();
        for (index, own) in self.schematic.pages.iter().enumerate() {
            if page.is_some_and(|page| page != index) {
                continue;
            }
            let sheet = self.sheet(index);
            for symbol in sheet.symbols.iter().filter(|symbol| symbol.is_part()) {
                let reference = symbol.reference(&own.path);
                names.push(reference);
                if reference != name {
                    continue;
                }
                let areas = symbol.drawn(0, &own.path).into_iter();
                let areas = areas.filter_map(|thing| thing.area());
                let area = areas.fold(Area::between(symbol.at, symbol.at), Area::with);
                let mut frames = self.frames.iter();
                let frame = frames.find(|frame| frame.page == index && frame.area.holds(symbol.at));
                let zero = frame.map_or(Spot::default(), |frame| frame.zero);
                match found.last_mut() {
                    // Another unit of it.
                    Some(last) if last.0 == index => {
                        last.1 = last.1.with(area);
                        if last.2 != zero {
                            last.2 = Spot::default();
                        }
                    }
                    _ => found.push((index, area, zero)),
                }
            }
        }
        ensure!(!found.is_empty(), unknown("part", name, &names));
        Ok(found)
    }

    /// Everything that is on a page, or the paper when nothing is.
    fn content(&self, page: usize) -> Area {
        let sheet = self.sheet(page);
        let things = drawn(sheet, &self.page(page).path);
        let areas = things.iter().filter_map(|thing| thing.area());
        let paper = Area::between(Spot::default(), sheet.paper);
        areas.reduce(Area::with).unwrap_or(paper)
    }
}

impl Edges {
    /// The window in millimetres on the paper.
    fn on_paper(self, zero: Point) -> Result<Window> {
        let step = mm(GRID);
        ensure!(
            self.x_min < self.x_max && self.y_min < self.y_max,
            "the window has no size: xMin and yMin have to be less than xMax and yMax"
        );
        Ok(Window {
            x_min: self.x_min * step + zero.x,
            x_max: self.x_max * step + zero.x,
            y_min: self.y_min * step + zero.y,
            y_max: self.y_max * step + zero.y,
        })
    }
}
