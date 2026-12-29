//! Attempts on a picture: those that fit in colours of their own, those that
//! do not as thin dashed lines up to where they were blocked.

use pcbcraft_domain::geometry::{
    footprint_motion, map_outline, outline_window, Change, PixelFrame, Point, Source,
};
use pcbcraft_domain::overlay::{Length, Mark, MarkShape, Rgba, Style};

use super::attempt::Attempt;
use super::draft::Draft;
use super::draft_marks::{dashed, outline, stroke, tag, text_px, BROKEN, OLD_PLACE};

/// Attempts drawn, the best ones.
const DRAWN: usize = 24;
/// Of those, the ones that get their name written.
const NAMED: usize = 8;
/// Colours of the attempts that fit. None is a layer colour or the red of a
/// broken rule.
const FITTING: [Rgba; 6] = [
    Rgba(200, 0, 140, 255),
    Rgba(230, 120, 0, 255),
    Rgba(0, 160, 160, 255),
    Rgba(110, 60, 200, 255),
    Rgba(130, 130, 0, 255),
    Rgba(120, 70, 30, 255),
];

impl Draft {
    /// The attempts that are not on the draft.
    pub(super) fn attempt_marks(&self, frame: &PixelFrame, layers: Option<&[String]>) -> Vec<Mark> {
        let shown = |change: &Change| match (change, layers) {
            (Change::Track { layer, .. }, Some(layers)) => layers.contains(layer),
            _ => true,
        };
        let (mut marks, mut names) = (Vec::new(), Vec::new());
        let mut fitting = 0;
        for attempt in self.absent().into_iter().take(DRAWN) {
            let blocked = attempt.blocked();
            let color = if blocked.is_none() && attempt.fits() {
                fitting += 1;
                FITTING[(fitting - 1) % FITTING.len()]
            } else {
                OLD_PLACE
            };
            let mut style = stroke(color, if attempt.fits() { 4.0 } else { 2.0 });
            if !attempt.fits() {
                style.dash = Some((Length::Px(9.0), Length::Px(6.0)));
            }
            for change in attempt.changes().iter().filter(|change| shown(change)) {
                marks.extend(self.sketch(change, &style));
            }
            let mut name_at = attempt.changes().iter().find_map(middle);
            if let Some((change, at)) = blocked.filter(|(change, _)| shown(change)) {
                style.color = BROKEN;
                marks.extend(self.sketch(change, &style));
                name_at = at.or(name_at).or_else(|| middle(change));
                if let Some(at) = at {
                    marks.push(Mark {
                        shape: MarkShape::Circle {
                            centre: at,
                            radius: Length::Px(text_px(frame) * 0.4),
                        },
                        style: stroke(BROKEN, 3.0),
                    });
                }
            }
            if let Some(at) = name_at.filter(|_| names.len() < NAMED) {
                let (x, y) = frame.to_px(at);
                let size = text_px(frame);
                names.push((
                    x + size * 0.6,
                    y + size * 0.6,
                    attempt.name().to_string(),
                    color,
                ));
            }
        }
        marks.extend(spread(names, frame));
        marks
    }

    /// The attempts not on the draft, the best first.
    pub(super) fn absent(&self) -> Vec<&Attempt> {
        let order = self.ranked().into_iter();
        order
            .map(|at| &self.attempts()[at])
            .filter(|attempt| !self.kept(attempt))
            .collect()
    }

    fn sketch(&self, change: &Change, style: &Style) -> Vec<Mark> {
        match change {
            Change::Track { points, .. } => vec![Mark {
                shape: MarkShape::Polyline {
                    points: points.clone(),
                },
                style: style.clone(),
            }],
            Change::Via { at, diameter, .. } => vec![Mark {
                shape: MarkShape::Circle {
                    centre: *at,
                    radius: Length::Mm(diameter / 2.0),
                },
                style: style.clone(),
            }],
            Change::Keepout { .. } | Change::Zone(_) => {
                let areas = change.shapes(&[], self.rules()).into_iter();
                let areas = areas.chain(change.zone_outlines()).take(1);
                areas
                    .map(|area| outline(&area.occupied, style.clone()))
                    .collect()
            }
            Change::Unroute { .. } => {
                let removed = self.removed_outlines(change, &|_| true).into_iter();
                removed.map(|own| outline(own, dashed(OLD_PLACE))).collect()
            }
            Change::Print(_) => {
                let printed = change.shapes(&[], self.rules()).into_iter();
                printed
                    .map(|own| outline(&own.occupied, style.clone()))
                    .collect()
            }
            Change::Move { reference, to } => {
                let base = self.base();
                let Some(home) = base
                    .footprints
                    .iter()
                    .find(|part| part.reference == *reference)
                else {
                    return Vec::new();
                };
                let motion = footprint_motion(home.placement(), *to);
                base.shapes
                    .iter()
                    .filter(|shape| {
                        shape.source == Source::Courtyard
                            && shape.reference.as_deref() == Some(reference)
                    })
                    .map(|shape| outline(&map_outline(&shape.occupied, motion), style.clone()))
                    .collect()
            }
        }
    }
}

fn middle(change: &Change) -> Option<Point> {
    match change {
        Change::Track { points, .. } => {
            let at = points.len() / 2;
            let (a, b) = (points.get(at.checked_sub(1)?)?, points.get(at)?);
            Some(Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0))
        }
        Change::Via { at, .. } => Some(*at),
        Change::Move { to, .. } => Some(to.at),
        Change::Keepout { points, .. } => points.first().copied(),
        Change::Zone(pour) => Some(outline_window(&pour.outline).center()),
        Change::Unroute { .. } | Change::Print(_) => None,
    }
}

/// Names as tags, each moved down until it covers none before it.
fn spread(names: Vec<(f64, f64, String, Rgba)>, frame: &PixelFrame) -> Vec<Mark> {
    let size = text_px(frame);
    let (row, letter) = (size * 1.9, size * 0.75);
    let mut taken: Vec<(f64, f64, f64)> = Vec::new();
    names
        .into_iter()
        .map(|(x, mut y, text, color)| {
            let end = x + text.chars().count() as f64 * letter + size;
            while let Some(other) = taken
                .iter()
                .find(|(from, to, top)| x < *to && end > *from && (y - top).abs() < row)
            {
                // A little more than a row, or rounding could keep them touching.
                y = other.2 + row * 1.05;
            }
            taken.push((x, end, y));
            tag(frame, x, y, &text, color)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_never_cover_each_other() {
        for width in [300_u32, 777, 1000, 2048] {
            let frame = PixelFrame::centred(Point::new(0.0, 0.0), 13.7, width, width, false);
            let names = (0..8).map(|at| (100.3, 50.1, format!("try {at}"), BROKEN));
            let mut tops: Vec<f64> = spread(names.collect(), &frame)
                .iter()
                .map(|mark| match &mark.shape {
                    MarkShape::Label { at, .. } => frame.to_px(*at).1,
                    other => panic!("{other:?}"),
                })
                .collect();
            tops.sort_by(f64::total_cmp);
            let row = text_px(&frame) * 1.9;
            assert!(
                tops.windows(2).all(|two| two[1] - two[0] >= row),
                "{tops:?}"
            );
        }
    }
}
