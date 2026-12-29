//! How a draft looks on a picture: the board faded, the proposal in a colour
//! per layer, and what it breaks in red.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{
    distance, occupied_window, outline_window, Change, Outline, PixelFrame, Point, PrintChange,
    Shape, Source,
};
use pcbcraft_domain::overlay::{Length, Mark, MarkShape, Rgba, Style};

use super::draft::Draft;
use super::dump::round_mm;
use super::via_places::ViaPlaces;

const FADE: f64 = 0.6;
pub(super) const BROKEN: Rgba = Rgba(255, 45, 32, 255);
const WHITE: Rgba = Rgba(255, 255, 255, 255);
pub(super) const OLD_PLACE: Rgba = Rgba(110, 110, 110, 255);
/// Colours of the copper layers from front to back. None is close to the red
/// of a broken rule.
const FRONT: Rgba = Rgba(0, 102, 255, 255);
const BACK: Rgba = Rgba(0, 150, 60, 255);
const INNER: [Rgba; 4] = [
    Rgba(150, 40, 200, 255),
    Rgba(214, 130, 0, 255),
    Rgba(0, 150, 170, 255),
    Rgba(120, 85, 50, 255),
];
const KEEPOUT: Rgba = Rgba(90, 60, 60, 255);
/// Broken rules that get their numbers written beside them.
const NOTED: usize = 8;

/// A draft as a picture shows it.
#[derive(Debug, Clone, Copy)]
pub struct DraftPicture<'a> {
    pub draft: &'a Draft,
    /// Show the attempts that are not on the draft too.
    pub attempts: bool,
    /// Colour the pads by how many places for a via they have.
    pub via_places: Option<&'a ViaPlaces>,
    /// The picture has a colour for each net. Then only what is broken is
    /// marked, and the board is not faded.
    pub by_net: bool,
}

impl DraftPicture<'_> {
    pub fn marks(&self, frame: &PixelFrame, layers: Option<&[String]>) -> Vec<Mark> {
        let mut marks = Vec::new();
        if self.attempts {
            marks = self.draft.attempt_marks(frame, layers);
            if self.draft.is_empty() && !marks.is_empty() {
                marks.insert(0, fade(frame));
            }
        }
        let mut own = match self.by_net {
            true => self.draft.marks_of_broken(frame, layers),
            false => self.draft.marks(frame, layers),
        };
        // The board is faded first, and the proposal lies over the attempts.
        let rest = own.split_off(own.len().min(1));
        own.append(&mut marks);
        own.extend(rest);
        if let Some(places) = self.via_places {
            if own.is_empty() {
                own.push(fade(frame));
            }
            own.extend(places.marks(frame, layers));
        }
        own
    }
}

impl Draft {
    /// The marks of the proposal for a picture with this `frame`. `layers` are
    /// the layers it shows; `None` means all of them.
    pub fn marks(&self, frame: &PixelFrame, layers: Option<&[String]>) -> Vec<Mark> {
        if self.is_empty() {
            return Vec::new();
        }
        let copper = &self.board().copper_layers;
        let shown = |layer: &str| layers.is_none_or(|layers| layers.iter().any(|own| own == layer));
        let mut marks = vec![fade(frame)];
        let mut lengths: BTreeMap<usize, f64> = BTreeMap::new();
        let mut tracks: Vec<(usize, Mark)> = Vec::new();
        let mut vias = Vec::new();
        for item in self.items() {
            match &item.change {
                Change::Track { layer, points, .. } if shown(layer) => {
                    let depth = copper.iter().position(|own| own == layer).unwrap_or(0);
                    *lengths.entry(depth).or_default() += points
                        .windows(2)
                        .map(|pair| distance(pair[0], pair[1]))
                        .sum::<f64>();
                    for shape in item.change.shapes(copper, self.rules()) {
                        let color = layer_color(depth, copper.len());
                        tracks.push((depth, outline(&shape.occupied, solid(color, 0.9))));
                    }
                }
                Change::Via {
                    at,
                    diameter,
                    drill,
                    ..
                } => {
                    let circle = |size: f64, color: Rgba| Mark {
                        shape: MarkShape::Circle {
                            centre: *at,
                            radius: Length::Mm(size / 2.0),
                        },
                        style: solid(color, 1.0),
                    };
                    vias.push(circle(*diameter, Rgba(45, 45, 45, 255)));
                    vias.push(circle(*drill, WHITE));
                }
                Change::Move { reference, .. } => {
                    self.moved_marks(reference, frame, &shown, &mut marks);
                }
                // The picture below still shows what is removed.
                Change::Unroute { .. } => {
                    for copper in self.removed_outlines(&item.change, &shown) {
                        marks.push(outline(copper, solid(WHITE, 0.85)));
                        marks.push(outline(copper, dashed(OLD_PLACE)));
                    }
                }
                Change::Zone(_) | Change::Keepout { .. } => {
                    let shapes = item.change.shapes(copper, self.rules()).into_iter();
                    let areas = shapes.chain(item.change.zone_outlines());
                    let mut areas = areas.filter(|area| shown(&area.layer));
                    // The same on every layer.
                    if let Some(area) = areas.next() {
                        areas_marks(&area, copper, frame, &mut marks);
                    }
                }
                Change::Print(change) => {
                    self.print_marks(item.id, change, (frame, &shown), &mut marks);
                }
                Change::Track { .. } => {}
            }
        }
        // The front layer comes last, as it lies on top.
        tracks.sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
        marks.extend(tracks.into_iter().map(|(_, mark)| mark));
        let drilled = vias.len() / 2;
        marks.extend(vias);
        self.broken_marks(frame, &shown, &mut marks);
        let removed = self.removed_words();
        legend(frame, copper, &lengths, drilled, removed, &mut marks);
        marks
    }

    /// Where a text or a line was, dashed, and where it is, with its words on a
    /// tag, because the picture below has it as it was.
    fn print_marks(
        &self,
        id: u32,
        change: &PrintChange,
        (frame, shown): (&PixelFrame, &dyn Fn(&str) -> bool),
        marks: &mut Vec<Mark>,
    ) {
        let (old, new) = self.print_shapes(id, change);
        for old in old.iter().filter(|shape| shown(&shape.layer)) {
            marks.push(outline(&old.occupied, solid(WHITE, 0.85)));
            marks.push(outline(&old.occupied, dashed(OLD_PLACE)));
        }
        for (new, words) in new.iter().filter(|(shape, _)| shown(&shape.layer)) {
            marks.push(outline(&new.occupied, stroke(FRONT, 2.0)));
            if let Some(words) = words {
                let window = outline_window(&new.occupied);
                let (x, y) = frame.to_px(Point::new(window.x_min, window.y_min));
                marks.push(tag(frame, x, y - text_px(frame) * 1.9, words, FRONT));
            }
        }
    }

    fn marks_of_broken(&self, frame: &PixelFrame, layers: Option<&[String]>) -> Vec<Mark> {
        let shown = |layer: &str| layers.is_none_or(|layers| layers.iter().any(|own| own == layer));
        let mut marks = Vec::new();
        self.broken_marks(frame, &shown, &mut marks);
        marks
    }

    /// The old courtyard dashed, the new one with its pads, and an arrow.
    fn moved_marks(
        &self,
        reference: &str,
        frame: &PixelFrame,
        shown: &dyn Fn(&str) -> bool,
        marks: &mut Vec<Mark>,
    ) {
        let of_part = |shapes: &[Shape]| -> Vec<Shape> {
            shapes
                .iter()
                .filter(|shape| shape.reference.as_deref() == Some(reference))
                .filter(|shape| match shape.source {
                    Source::Courtyard => true,
                    Source::Pad => shown(&shape.layer),
                    _ => false,
                })
                .cloned()
                .collect()
        };
        let (old, new) = (of_part(&self.base().shapes), of_part(&self.board().shapes));
        // A part without a courtyard shows its pads instead.
        let body = |shapes: &[Shape]| -> Vec<Outline> {
            let yards = shapes
                .iter()
                .filter(|shape| shape.source == Source::Courtyard);
            let yards: Vec<Outline> = yards.map(|shape| shape.occupied.clone()).collect();
            if yards.is_empty() {
                shapes.iter().map(|shape| shape.occupied.clone()).collect()
            } else {
                yards
            }
        };
        for shape in body(&old) {
            marks.push(outline(&shape, dashed(OLD_PLACE)));
        }
        let copper = &self.board().copper_layers;
        for shape in new.iter().filter(|shape| shape.source == Source::Pad) {
            let depth = copper.iter().position(|own| *own == shape.layer);
            let color = layer_color(depth.unwrap_or(0), copper.len());
            marks.push(outline(&shape.occupied, solid(color, 0.55)));
        }
        for shape in body(&new) {
            marks.push(outline(&shape, stroke(FRONT, 3.0)));
        }
        let window = |shapes: &[Shape]| {
            let shapes: Vec<&Shape> = shapes.iter().collect();
            occupied_window(&shapes)
        };
        if let (Some(old), Some(new)) = (window(&old), window(&new)) {
            let (x, y) = frame.to_px(Point::new(new.x_min, new.y_min));
            marks.push(tag(frame, x, y - text_px(frame) * 1.9, reference, FRONT));
            let (from, to) = (old.center(), new.center());
            if distance(from, to) > 0.2 {
                marks.push(Mark {
                    shape: MarkShape::Arrow { from, to },
                    style: stroke(OLD_PLACE, 3.0),
                });
            }
        }
    }

    /// `12.34 mm and 2 vias removed`.
    fn removed_words(&self) -> Option<String> {
        let gone = self.gone();
        let length: f64 = gone
            .iter()
            .map(|&item| self.base().copper[item].length_mm)
            .sum();
        let vias = gone.iter().filter(|&&item| self.base().is_via(item));
        let vias = match vias.count() {
            0 => String::new(),
            1 => " and 1 via".into(),
            many => format!(" and {many} vias"),
        };
        (!gone.is_empty()).then(|| format!("{length:.2} mm{vias} removed"))
    }

    fn broken_marks(
        &self,
        frame: &PixelFrame,
        shown: &dyn Fn(&str) -> bool,
        marks: &mut Vec<Mark>,
    ) {
        let mut notes = Vec::new();
        let mut seen: Vec<(Point, &str)> = Vec::new();
        for (item, measures) in self.broken() {
            if let Change::Track { layer, .. } = &item.change {
                if !shown(layer) {
                    continue;
                }
            }
            if !matches!(item.change, Change::Move { .. }) {
                for shape in item
                    .change
                    .shapes(&self.board().copper_layers, self.rules())
                {
                    marks.push(outline(&shape.occupied, stroke(BROKEN, 2.0)));
                }
            }
            for measure in measures {
                let Some(at) = measure.at else { continue };
                // A via breaks a rule at the same place on every layer.
                if seen
                    .iter()
                    .any(|(have, rule)| *rule == measure.rule && distance(*have, at) < 0.05)
                {
                    continue;
                }
                seen.push((at, measure.rule));
                marks.push(Mark {
                    shape: MarkShape::Circle {
                        centre: at,
                        radius: Length::Px(text_px(frame) * 0.7),
                    },
                    style: stroke(BROKEN, text_px(frame) * 0.15),
                });
                if notes.len() < NOTED {
                    let (x, y) = frame.to_px(at);
                    let text = if measure.required > 0.0 {
                        format!(
                            "{} {:.3} < {:.3} mm",
                            measure.rule, measure.gap, measure.required
                        )
                    } else {
                        measure.rule.to_string()
                    };
                    let size = text_px(frame);
                    notes.push(tag(frame, x + size, y - size * 0.8, &text, BROKEN));
                }
            }
        }
        marks.extend(notes);
    }
}

/// A new zone in the colour of its first layer, or a keepout of the draft with
/// a dashed line, each with its name in the corner.
fn areas_marks(area: &Shape, copper: &[String], frame: &PixelFrame, marks: &mut Vec<Mark>) {
    let (name, color, mut line) = match &area.net {
        Some(net) => {
            let depth = copper.iter().position(|own| *own == area.layer);
            let color = layer_color(depth.unwrap_or(0), copper.len());
            (format!("zone {net}"), color, stroke(color, 3.0))
        }
        None => ("keepout".into(), KEEPOUT, dashed(KEEPOUT)),
    };
    line.fill = Some(Rgba(color.0, color.1, color.2, 45));
    marks.push(outline(&area.occupied, line));
    let window = outline_window(&area.occupied);
    let (x, y) = frame.to_px(Point::new(window.x_min, window.y_min));
    let size = text_px(frame);
    marks.push(tag(frame, x + size * 0.3, y + size * 0.3, &name, color));
}

fn fade(frame: &PixelFrame) -> Mark {
    let window = frame.window();
    Mark {
        shape: MarkShape::Rect {
            min: Point::new(window.x_min, window.y_min),
            max: Point::new(window.x_max, window.y_max),
        },
        style: solid(WHITE, FADE),
    }
}

/// The colours in use, with what lies on each layer.
fn legend(
    frame: &PixelFrame,
    copper: &[String],
    lengths: &BTreeMap<usize, f64>,
    vias: usize,
    removed: Option<String>,
    marks: &mut Vec<Mark>,
) {
    let mut lines: Vec<(String, Rgba)> = lengths
        .iter()
        .map(|(depth, length)| {
            let color = layer_color(*depth, copper.len());
            (
                format!("{} {:.2} mm", copper[*depth], round_mm(*length)),
                color,
            )
        })
        .collect();
    if vias > 0 {
        let name = if vias == 1 { "via" } else { "vias" };
        lines.push((format!("{vias} {name}"), Rgba(45, 45, 45, 255)));
    }
    lines.extend(removed.map(|text| (text, OLD_PLACE)));
    let size = text_px(frame);
    for (row, (text, color)) in lines.into_iter().enumerate() {
        let y = f64::from(frame.height) - (row as f64 + 1.0) * size * 1.9;
        // Beside the numbers of a grid, which are at the very edge.
        marks.push(tag(frame, size * 2.5, y, &text, color));
    }
}

pub(super) fn text_px(frame: &PixelFrame) -> f64 {
    (f64::from(frame.width.max(frame.height)) / 75.0).max(11.0)
}

pub(super) fn tag(frame: &PixelFrame, x: f64, y: f64, text: &str, color: Rgba) -> Mark {
    Mark {
        shape: MarkShape::Label {
            at: frame.to_mm(x, y),
            text: text.into(),
        },
        style: Style {
            color: WHITE,
            fill: Some(color),
            text_size: Length::Px(text_px(frame)),
            ..Style::default()
        },
    }
}

fn layer_color(depth: usize, layers: usize) -> Rgba {
    match depth {
        0 => FRONT,
        _ if depth + 1 == layers => BACK,
        _ => INNER[(depth - 1) % INNER.len()],
    }
}

pub(super) fn outline(outline: &Outline, style: Style) -> Mark {
    Mark {
        shape: MarkShape::Outline(outline.clone()),
        style,
    }
}

pub(super) fn solid(color: Rgba, opacity: f64) -> Style {
    Style {
        color,
        width: Length::Px(0.5),
        fill: Some(color),
        opacity,
        ..Style::default()
    }
}

/// What was there before.
pub(super) fn dashed(color: Rgba) -> Style {
    let mut style = stroke(color, 2.0);
    style.dash = Some((Length::Px(8.0), Length::Px(6.0)));
    style
}

pub(super) fn stroke(color: Rgba, px: f64) -> Style {
    Style {
        color,
        width: Length::Px(px),
        ..Style::default()
    }
}

#[cfg(test)]
mod tests {
    use super::super::draft::tests::{at, draft, track};
    use super::super::MoveTo;
    use super::*;
    use pcbcraft_domain::geometry::{Locks, Pick};

    fn frame() -> PixelFrame {
        PixelFrame::centred(at(0.0, 0.0), 50.0, 1000, 1000, false)
    }

    fn texts(marks: &[Mark]) -> Vec<String> {
        marks
            .iter()
            .filter_map(|mark| match &mark.shape {
                MarkShape::Label { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_picture_names_the_layers_and_the_broken_rules() {
        let mut draft = draft();
        assert!(draft.marks(&frame(), None).is_empty());
        draft
            .add("GND", &track("B.Cu", &[(0.0, -4.0), (3.0, -4.0)]), false)
            .unwrap();
        draft
            .add("GND", &track("F.Cu", &[(2.0, -2.0), (2.0, 2.0)]), true)
            .unwrap();
        let all = draft.marks(&frame(), None);
        let names = texts(&all);
        assert!(names.contains(&"F.Cu 4.00 mm".into()), "{names:?}");
        assert!(names.contains(&"B.Cu 3.00 mm".into()), "{names:?}");
        assert!(
            names.contains(&"clearance 0.000 < 0.200 mm".into()),
            "{names:?}"
        );
        let back = draft.marks(&frame(), Some(&["B.Cu".to_string()]));
        assert_eq!(texts(&back), ["B.Cu 3.00 mm"], "only the layer shown");
    }

    #[test]
    fn what_is_removed_is_covered_and_outlined() {
        let mut draft = draft();
        draft.unroute(Pick::Net("SDA"), Locks::Keep).unwrap();
        let marks = draft.marks(&frame(), None);
        let covers = |mark: &&Mark| mark.style.fill == Some(WHITE) && mark.style.opacity > 0.8;
        assert_eq!(marks.iter().filter(covers).count(), 2);
        let dashes = marks.iter().filter(|mark| mark.style.dash.is_some());
        assert_eq!(dashes.count(), 2);
        assert_eq!(texts(&marks), ["12.00 mm removed"]);
        let back = draft.marks(&frame(), Some(&["B.Cu".to_string()]));
        assert_eq!(back.iter().filter(covers).count(), 0, "not on this layer");
    }

    #[test]
    fn a_moved_part_shows_where_it_was_and_where_it_goes() {
        let mut draft = draft();
        draft
            .move_part("R1", MoveTo::at(at(-5.0, -5.0)), false)
            .unwrap();
        let marks = draft.marks(&frame(), None);
        assert!(marks.iter().any(|mark| mark.style.dash.is_some()));
        assert!(marks
            .iter()
            .any(|mark| matches!(mark.shape, MarkShape::Arrow { to, .. } if to.y < -4.0)));
    }
}
