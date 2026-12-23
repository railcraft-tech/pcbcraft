//! What makes a board picture readable without the board: part names, a
//! millimetre grid, and one net picked out of the rest. They are ordinary
//! marks, so every picture draws them the same way.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{
    outline_window, BoardGeometry, ClearanceClass, Face, GeometryError, PixelFrame, Point, Shape,
    Source, Window,
};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::overlay::{Length, Mark, MarkShape, Rgba, Style};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Guides {
    /// The reference of each part, on its courtyard.
    pub labels: bool,
    /// Distance between grid lines in millimetres.
    pub grid: Option<f64>,
    /// Nets drawn over a faded picture.
    pub highlight: Vec<String>,
}

/// More grid lines than this hide the board.
const GRID_LINES: f64 = 200.0;
const FRONT_TAG: Rgba = Rgba(20, 20, 20, 255);
const BACK_TAG: Rgba = Rgba(0, 95, 115, 255);
const NET_COLOR: Rgba = Rgba(10, 132, 255, 255);

impl Guides {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The marks for a picture with this `frame`. `layers` are the layers it
    /// shows; `None` means all of them.
    pub fn marks(
        &self,
        board: &BoardGeometry,
        frame: &PixelFrame,
        layers: Option<&[String]>,
    ) -> Result<Vec<Mark>, GeometryError> {
        let mut marks = self.net_marks(board, frame, layers)?;
        if let Some(step) = self.grid {
            marks.extend(grid(frame, step)?);
        }
        if self.labels {
            label_marks(board, frame, layers, &mut marks);
        }
        Ok(marks)
    }

    fn net_marks(
        &self,
        board: &BoardGeometry,
        frame: &PixelFrame,
        layers: Option<&[String]>,
    ) -> Result<Vec<Mark>, GeometryError> {
        if self.highlight.is_empty() {
            return Ok(Vec::new());
        }
        let nets: Vec<&str> = board
            .shapes
            .iter()
            .filter_map(|shape| shape.net.as_deref())
            .collect();
        for net in &self.highlight {
            if !nets.contains(&net.as_str()) {
                return Err(GeometryError::Unknown(unknown("net", net, &nets)));
            }
        }
        let window = frame.window();
        let mut marks = vec![Mark {
            shape: MarkShape::Rect {
                min: Point::new(window.x_min, window.y_min),
                max: Point::new(window.x_max, window.y_max),
            },
            style: filled(Rgba(255, 255, 255, 255), 0.65),
        }];
        let mut shapes: Vec<&Shape> = board
            .shapes
            .iter()
            .filter(|shape| {
                matches!(shape.clearance_class, ClearanceClass::Copper { .. })
                    && shape
                        .net
                        .as_ref()
                        .is_some_and(|net| self.highlight.contains(net))
                    && layers.is_none_or(|layers| layers.contains(&shape.layer))
            })
            .collect();
        // Pours first, so the tracks and pads inside them stay visible.
        shapes.sort_by_key(|shape| shape.source != Source::Zone);
        marks.extend(shapes.into_iter().map(|shape| {
            let opacity = if shape.source == Source::Zone {
                0.3
            } else {
                1.0
            };
            Mark {
                shape: MarkShape::Outline(shape.occupied.clone()),
                style: filled(NET_COLOR, opacity),
            }
        }));
        Ok(marks)
    }
}

fn filled(color: Rgba, opacity: f64) -> Style {
    Style {
        color,
        width: Length::Px(0.5),
        fill: Some(color),
        opacity,
        ..Style::default()
    }
}

/// Text height that stays readable when the picture is looked at whole.
fn text_px(frame: &PixelFrame) -> f64 {
    (f64::from(frame.width.max(frame.height)) / 75.0).max(11.0)
}

/// About how wide `text` is when it is one pixel tall, tag margins included.
fn text_width(text: &str) -> f64 {
    text.chars().count() as f64 * 0.62 + 0.6
}

/// A line every `step`, with its position where there is room for it.
pub fn grid(frame: &PixelFrame, step: f64) -> Result<Vec<Mark>, GeometryError> {
    let window = frame.window();
    if !step.is_finite() || step <= 0.0 {
        return Err(GeometryError::BadLength(format!("grid {step}")));
    }
    if window.width().max(window.height()) / step > GRID_LINES {
        return Err(GeometryError::BadLength(format!(
            "grid {step} (too fine for a picture {:.0} {} across)",
            window.width().max(window.height()),
            frame.unit.plural()
        )));
    }
    let text = text_px(frame) * 0.8;
    let lines = |from: f64, to: f64| {
        let first = (from / step).ceil() as i64;
        let last = (to / step).floor() as i64;
        (first..=last).map(move |index| (index, index as f64 * step))
    };
    let number = |value: f64| {
        let text = format!("{value:.3}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    // Numbers that would run into each other are left out; the lines stay.
    let widest = [window.x_min, window.x_max]
        .iter()
        .map(|value| text_width(&number((value / step).round() * step)))
        .fold(0.0, f64::max)
        * text;
    let every = |room: f64| (room / (step * frame.px_per_mm)).ceil().max(1.0) as i64;
    let (every_x, every_y) = (every(widest * 1.3), every(text * 2.2));
    let line = |from: Point, to: Point| Mark {
        shape: MarkShape::Line { from, to },
        style: Style {
            color: Rgba(60, 60, 60, 255),
            width: Length::Px(1.0),
            opacity: 0.35,
            ..Style::default()
        },
    };
    let tag = |x: f64, y: f64, value: f64| Mark {
        shape: MarkShape::Label {
            at: frame.to_mm(x, y),
            text: number(value),
        },
        style: Style {
            fill: Some(Rgba(255, 255, 255, 255)),
            opacity: 0.85,
            text_size: Length::Px(text),
            ..Style::default()
        },
    };
    let (mut marks, mut tags) = (Vec::new(), Vec::new());
    for (index, x) in lines(window.x_min, window.x_max) {
        marks.push(line(
            Point::new(x, window.y_min),
            Point::new(x, window.y_max),
        ));
        if index % every_x == 0 {
            let (px, _) = frame.to_px(Point::new(x, window.y_min));
            tags.push(tag(px - text_width(&number(x)) * text / 2.0, 0.0, x));
        }
    }
    for (index, y) in lines(window.y_min, window.y_max) {
        marks.push(line(
            Point::new(window.x_min, y),
            Point::new(window.x_max, y),
        ));
        let (_, py) = frame.to_px(Point::new(window.x_min, y));
        // The corner belongs to the numbers along the top.
        if index % every_y == 0 && py > text * 2.5 {
            tags.push(tag(0.0, py - text * 0.8, y));
        }
    }
    marks.extend(tags);
    Ok(marks)
}

fn label_marks(
    board: &BoardGeometry,
    frame: &PixelFrame,
    layers: Option<&[String]>,
    marks: &mut Vec<Mark>,
) {
    let shown = |face: Face| {
        let prefix = if face == Face::Back { "B." } else { "F." };
        layers.is_none_or(|layers| layers.iter().any(|layer| layer.starts_with(prefix)))
    };
    // The courtyard says where a part is; without one its pads do.
    let mut bodies: BTreeMap<&str, (bool, Window)> = BTreeMap::new();
    for shape in &board.shapes {
        let yard = shape.source == Source::Courtyard;
        let (Some(reference), true) = (
            shape.reference.as_deref(),
            yard || shape.source == Source::Pad,
        ) else {
            continue;
        };
        let bounds = outline_window(&shape.occupied);
        let body = bodies.entry(reference).or_insert((yard, bounds));
        if yard && !body.0 {
            *body = (yard, bounds);
        } else if yard == body.0 {
            body.1 = Window {
                x_min: body.1.x_min.min(bounds.x_min),
                x_max: body.1.x_max.max(bounds.x_max),
                y_min: body.1.y_min.min(bounds.y_min),
                y_max: body.1.y_max.max(bounds.y_max),
            };
        }
    }
    let window = frame.window();
    let largest = text_px(frame);
    for part in &board.footprints {
        let face = if part.back { Face::Back } else { Face::Front };
        let bounds = bodies.get(part.reference.as_str()).map_or(
            Window {
                x_min: part.at.x,
                x_max: part.at.x,
                y_min: part.at.y,
                y_max: part.at.y,
            },
            |(_, bounds)| *bounds,
        );
        let centre = bounds.center();
        let inside = window.contains_x(centre.x) && window.contains_y(centre.y);
        if part.reference.is_empty() || !shown(face) || !inside {
            continue;
        }
        let wide = text_width(&part.reference);
        // A name wider than its part covers the neighbours, but one too small
        // to read helps nobody.
        let size = (bounds.width() * frame.px_per_mm / wide).clamp(largest * 0.6, largest);
        let (x, y) = frame.to_px(centre);
        marks.push(Mark {
            shape: MarkShape::Label {
                at: frame.to_mm(x - wide * size / 2.0, y - size * 0.8),
                text: part.reference.clone(),
            },
            style: Style {
                fill: Some(if part.back { BACK_TAG } else { FRONT_TAG }),
                opacity: 0.85,
                text_size: Length::Px(size),
                ..Style::default()
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::check::tests::board;
    use super::*;
    use pcbcraft_domain::geometry::FootprintName;

    fn frame() -> PixelFrame {
        PixelFrame::centred(Point::new(0.0, 0.0), 50.0, 1000, 1000, false)
    }

    fn texts(marks: &[Mark]) -> Vec<&str> {
        marks
            .iter()
            .filter_map(|mark| match &mark.shape {
                MarkShape::Label { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_grid_has_a_line_per_step_and_numbers_that_do_not_collide() {
        let guides = Guides {
            grid: Some(1.0),
            ..Guides::default()
        };
        let marks = guides.marks(&board(), &frame(), None).unwrap();
        let lines = marks
            .iter()
            .filter(|mark| matches!(mark.shape, MarkShape::Line { .. }))
            .count();
        assert_eq!(lines, 42);
        assert!(texts(&marks).contains(&"-5"));
        for grid in [0.0, 0.01, f64::NAN] {
            let guides = Guides {
                grid: Some(grid),
                ..Guides::default()
            };
            assert!(guides.marks(&board(), &frame(), None).is_err(), "{grid}");
        }
    }

    #[test]
    fn labels_follow_the_faces_shown_and_the_picture() {
        let mut board = board();
        let mut back = FootprintName::named("C1", "C");
        back.back = true;
        let mut away = FootprintName::named("J9", "J");
        away.at = Point::new(500.0, 0.0);
        board
            .footprints
            .extend([FootprintName::named("R1", "R"), back, away]);
        let guides = Guides {
            labels: true,
            ..Guides::default()
        };
        let all = guides.marks(&board, &frame(), None).unwrap();
        assert_eq!(texts(&all), ["R1", "C1"]);
        let front = ["F.Cu".to_string()];
        let front = guides.marks(&board, &frame(), Some(&front)).unwrap();
        assert_eq!(texts(&front), ["R1"]);
        // The tag is centred on the part, also in a mirrored picture.
        let mirrored = PixelFrame {
            mirror_x: true,
            ..frame()
        };
        for frame in [frame(), mirrored] {
            let marks = guides.marks(&board, &frame, None).unwrap();
            let MarkShape::Label { at, .. } = &marks[0].shape else {
                panic!("a label");
            };
            let (x, y) = frame.to_px(*at);
            assert!(x < 500.0 && y < 500.0, "{x} {y}");
        }
    }

    #[test]
    fn a_highlight_fades_the_picture_and_draws_the_net_over_it() {
        let guides = Guides {
            highlight: vec!["VCC".into(), "GND".into()],
            ..Guides::default()
        };
        let marks = guides.marks(&board(), &frame(), None).unwrap();
        assert!(matches!(marks[0].shape, MarkShape::Rect { .. }));
        assert_eq!(marks.len(), 3);
        assert_eq!(marks[1].style.opacity, 0.3, "the pour comes first");
        let unknown = Guides {
            highlight: vec!["gnd".into()],
            ..Guides::default()
        };
        let err = unknown.marks(&board(), &frame(), None).unwrap_err();
        assert!(err.to_string().contains("did you mean 'GND'"), "{err}");
    }
}
