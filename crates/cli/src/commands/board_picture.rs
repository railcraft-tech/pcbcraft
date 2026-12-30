//! A picture of a board, or several on one sheet: layer by layer, before and
//! after a draft.

use anyhow::Result;
use pcbcraft_application::geometry::{
    dump_view, Draft, DraftPicture, DumpOptions, Guides, NetColors, Sheet,
};
use pcbcraft_domain::geometry::{BoardGeometry, PixelFrame, Shape, Window};
use pcbcraft_domain::overlay::Mark;
use pcbcraft_render::{geometry_png, paint_marks, sheet_png, ShapeColor, PICTURE_MARGIN_MM};

use super::geometry::PNG_NAME;
use super::marks;
use super::output::{MediaType, Outcome, Target};

/// What a picture shows besides the board as it is.
#[derive(Default)]
pub(crate) struct Shown<'a> {
    pub draft: Option<DraftPicture<'a>>,
    /// With a picture for each of these layers, side by side.
    pub layers: Vec<String>,
    /// And the same without the draft.
    pub before: bool,
}

/// How a board is drawn.
pub(super) struct Picture {
    pub window: Option<Window>,
    pub options: DumpOptions,
    pub highlight: Guides,
    pub guides: Guides,
    pub marks: Vec<Mark>,
    pub by_net: bool,
    pub max_side: u32,
    /// Of everything, when it is asked for.
    pub width: Option<u32>,
}

/// One picture of a sheet.
struct Panel<'a> {
    title: String,
    board: &'a BoardGeometry,
    draft: Option<DraftPicture<'a>>,
    options: DumpOptions,
}

impl Picture {
    pub fn draw(self, board: &BoardGeometry, shown: Shown, target: Target) -> Result<Outcome> {
        let draft = shown.draft.map(|draft| DraftPicture {
            by_net: self.by_net,
            ..draft
        });
        let changed = draft.filter(|draft| !draft.draft.is_empty());
        // Which net has the copper is only right with the pours filled again.
        let poured = changed.filter(|_| self.by_net).map(|own| own.draft);
        let filled = poured.map(Draft::poured);
        let old = poured.filter(|_| shown.before).map(Draft::poured_base);
        let old = old.as_ref().or(draft.map(|own| own.draft.base()));
        let mut states = vec![(filled.as_ref().unwrap_or(board), draft, "")];
        if let Some(old) = old.filter(|_| shown.before) {
            states[0].2 = "after";
            states.insert(0, (old, None, "before"));
        }
        let layers: Vec<Option<&String>> = match shown.layers.is_empty() {
            true => vec![None],
            false => shown.layers.iter().map(Some).collect(),
        };
        let panel = |&(board, draft, state): &(_, _, &str), layer: Option<&String>| Panel {
            title: format!("{} {state}", layer.map_or("", String::as_str))
                .trim()
                .into(),
            board,
            draft,
            options: DumpOptions {
                layers: layer.map_or_else(
                    || self.options.layers.clone(),
                    |layer| Some(vec![layer.clone()]),
                ),
                ..self.options.clone()
            },
        };
        let panels: Vec<Panel> = states
            .iter()
            .flat_map(|state| layers.iter().map(|layer| panel(state, *layer)))
            .collect();
        self.sheet(panels, layers.len(), target)
    }

    /// `panels` are the `layers` of one state after those of the other.
    fn sheet(self, panels: Vec<Panel>, layers: usize, target: Target) -> Result<Outcome> {
        // The picture shows a margin around the window, so shapes that reach
        // only the margin are drawn too. Otherwise a zone shows the cut-out
        // of a via that was left out as an empty hole.
        let margin = self.window.map(|window| window.grown(PICTURE_MARGIN_MM));
        let views = panels.iter().map(|panel| {
            let view = dump_view(panel.board, margin, &panel.options)?;
            Ok((panel, view))
        });
        let mut views: Vec<_> = views.collect::<Result<_>>()?;
        let window = self.window.unwrap_or(views[views.len() - 1].1.window);
        let (columns, max_side) = self.columns(window, layers, views.len() / layers);
        if columns != layers {
            let mut places: Vec<_> = views.into_iter().enumerate().collect();
            places.sort_by_key(|(index, _)| index % layers);
            views = places.into_iter().map(|own| own.1).collect();
        }
        let shapes = || views.iter().flat_map(|own| own.1.shapes.iter().copied());
        let colors = self.by_net.then(|| NetColors::of(shapes()));
        let color = colors
            .as_ref()
            .map(|colors| |shape: &Shape| colors.color(shape));
        let mut drawn = Vec::new();
        for (panel, view) in &views {
            let (bytes, frame) = geometry_png(
                &view.shapes,
                window,
                self.options.detailed,
                self.options.precision,
                max_side,
                color.as_ref().map(|color| color as ShapeColor),
            )?;
            let layers = panel.options.layers.as_deref();
            let mut all = self.highlight.marks(panel.board, &frame, layers)?;
            all.extend(panel.draft.iter().flat_map(|own| own.marks(&frame, layers)));
            all.extend(self.guides.marks(panel.board, &frame, layers)?);
            all.extend(self.marks.iter().cloned());
            drawn.push((marks::paint(bytes, &frame, &all)?, frame));
        }
        let frame = drawn[0].1;
        if views.len() == 1 && colors.is_none() {
            let (bytes, _) = drawn.remove(0);
            return Ok(Outcome::image(PNG_NAME, bytes, frame, target));
        }
        let titles: Vec<String> = views.iter().map(|own| own.0.title.clone()).collect();
        let legend = colors.map_or_else(Vec::new, |colors| colors.legend());
        let sheet = Sheet::of(&titles, columns, (frame.width, frame.height), &legend);
        let pictures: Vec<Vec<u8>> = drawn.into_iter().map(|own| own.0).collect();
        let bytes = sheet_png(&pictures, &sheet.places, (sheet.width, sheet.height))?;
        let bytes = paint_marks(&bytes, None, &sheet.marks)?;
        if views.len() > 1 {
            return Ok(Outcome::file(PNG_NAME, MediaType::Png, bytes, target));
        }
        // One picture is at the top of its sheet, so its positions are right.
        let frame = PixelFrame {
            width: sheet.width,
            height: sheet.height,
            ..frame
        };
        Ok(Outcome::image(PNG_NAME, bytes, frame, target))
    }

    /// How many pictures are in a row, and the longer side of one: a row for
    /// each state, or a column when the pictures can be larger then.
    fn columns(&self, window: Window, layers: usize, states: usize) -> (usize, u32) {
        let shown = window.grown(PICTURE_MARGIN_MM);
        let limit = match layers * states {
            1 if !self.by_net => f64::from(self.max_side),
            // Titles and a legend need some room.
            _ => 0.9 * f64::from(self.max_side),
        };
        let side = |width: f64, (columns, rows): (usize, usize)| {
            let fits = |own: f64, room: f64| room * shown.longer_side() / own;
            let wide = fits(shown.width(), width / columns as f64);
            wide.min(fits(shown.height(), limit / rows as f64))
        };
        let (across, upright) = ((layers, states), (states, layers));
        let grid = match side(limit, upright) > side(limit, across) {
            true => upright,
            false => across,
        };
        let side = side(self.width.map_or(limit, f64::from), grid);
        // Rounded down, or the shorter side could be one more than was asked for.
        let side = (side + 1e-6).floor() as u32;
        (grid.0, side.clamp(1, self.max_side))
    }
}
