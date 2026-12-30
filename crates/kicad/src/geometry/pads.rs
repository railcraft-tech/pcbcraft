//! Pad copper and drill holes.

use std::collections::HashMap;

use anyhow::{bail, Result};
use pcbcraft_domain::geometry::{
    offset_outline, polygon, rectangle, round_rect, stadium, ClearanceClass, Outline, PadAt,
    PadForm, PadLink, Point, Relief, Shape, Source,
};

use super::edges::{stroke, EdgeSeg};
use super::graphics::{bezier_lines, border, is_hollow};
use super::outline::{dist, rotate_outline, translate_outline, Place};
use super::zones::pad_link;
use super::{listed_copper, make_shape, net_of};
use crate::net::{atom_at, children, head, SExpr};
use crate::sexp_util::{
    at_pair, child, child_number, layer_tokens, number_at, property, pts_outline, size_of,
    stroke_width, xy_child,
};

/// A pad's hole, read once from `(drill [oval] w [h] [(offset x y)])`.
struct Drill {
    width: f64,
    height: f64,
}

impl Drill {
    fn read(expr: &SExpr) -> Option<Self> {
        let drill = child(expr, "drill")?;
        if atom_at(drill, 1) == Some("oval") {
            return Some(Self {
                width: number_at(drill, 2)?,
                height: number_at(drill, 3)?,
            });
        }
        let diameter = number_at(drill, 1)?;
        Some(Self {
            width: diameter,
            height: diameter,
        })
    }

    fn narrow(&self) -> f64 {
        self.width.min(self.height)
    }

    fn long(&self) -> f64 {
        self.width.max(self.height)
    }

    fn outline(&self) -> Outline {
        if self.width == self.height {
            Outline::Circle {
                center: Point::new(0.0, 0.0),
                radius: self.width / 2.0,
            }
        } else {
            oval(self.width, self.height)
        }
    }
}

/// `(drill … (offset x y))` moves the copper shape away from the hole, in pad axes.
/// The hole stays at the pad position, as pcbnew's `PAD::ShapePos` does.
fn shape_offset(expr: &SExpr) -> Point {
    child(expr, "drill")
        .and_then(|drill| xy_child(drill, "offset"))
        .unwrap_or(Point::new(0.0, 0.0))
}

/// A non-plated pad no larger than its hole is only a hole: KiCad writes a
/// size for it, but the drill leaves no copper.
fn drill_takes_the_pad(expr: &SExpr) -> bool {
    let (width, height) = size_of(expr).unwrap_or((0.0, 0.0));
    Drill::read(expr)
        .is_some_and(|drill| width <= drill.width + 1e-6 && height <= drill.height + 1e-6)
}

pub(super) fn pad_shapes(
    expr: &SExpr,
    place: &Place,
    copper: &[String],
    nets: &HashMap<String, String>,
    reference: &Option<String>,
    footprint_name: &str,
    (board_mask_expansion, footprint_link): (f64, Option<PadLink>),
) -> Result<Vec<Shape>> {
    let number = atom_at(expr, 1).unwrap_or("").to_string();
    let form = pad_form(atom_at(expr, 2).unwrap_or(""));
    let (pad_at, pad_turn) = at_pair(child(expr, "at")).unwrap_or((Point::new(0.0, 0.0), 0.0));
    let pad_rot = -(pad_turn - place.rot);
    let who = format!(
        "pad {number} of {} (footprint \"{footprint_name}\")",
        reference.as_deref().unwrap_or("an unnamed footprint")
    );
    let copper_outlines = placed_copper(expr, place, &who)?;
    let mut shapes = Vec::new();
    let net = net_of(expr, nets);
    let mut layers = listed_copper(&layer_tokens(expr), copper);
    if form == Some(PadForm::NonPlated) && drill_takes_the_pad(expr) {
        layers.clear();
    }
    let expansion = child_number(expr, "solder_mask_margin").unwrap_or(board_mask_expansion);
    let relief = Relief {
        turn: pad_turn,
        // KiCad writes the angle only when it is not the usual one.
        first: match atom_at(expr, 3) {
            Some("custom") => None,
            Some("circle") => Some(child_number(expr, "thermal_bridge_angle").unwrap_or(45.0)),
            _ => Some(child_number(expr, "thermal_bridge_angle").unwrap_or(90.0)),
        },
        link: pad_link(expr).or(footprint_link),
        gap_mm: child_number(expr, "thermal_gap"),
        bridge_mm: child_number(expr, "thermal_bridge_width"),
    };
    for placed in copper_outlines {
        for layer in &layers {
            let mut shape = make_shape(
                Source::Pad,
                layer.clone(),
                reference.clone(),
                Some(number.clone()),
                net.clone(),
                None,
                true,
                ClearanceClass::Copper { net: net.clone() },
                false,
                placed.clone(),
            );
            shape.pad_form = form;
            shape.mask_expansion_mm = expansion;
            shape.relief = Some(relief);
            shapes.push(shape);
        }
    }
    if let Some(drill) = Drill::read(expr) {
        let mut shape = make_shape(
            Source::Hole,
            "drill".to_string(),
            reference.clone(),
            Some(number),
            net,
            Some(drill.narrow()),
            true,
            ClearanceClass::Hole,
            false,
            place_pad(drill.outline(), pad_at, pad_rot, place),
        );
        shape.pad_form = form;
        shape.drill_length_mm = Some(drill.long());
        shapes.push(shape);
    }
    Ok(shapes)
}

fn pad_form(kind: &str) -> Option<PadForm> {
    Some(match kind {
        "smd" => PadForm::Smd,
        "connect" => PadForm::Contact,
        "thru_hole" => PadForm::Through,
        "np_thru_hole" => PadForm::NonPlated,
        _ => return None,
    })
}

fn pad_outlines(
    expr: &SExpr,
    kind: &str,
    width: f64,
    height: f64,
    who: &str,
) -> Result<Vec<Outline>> {
    match kind {
        "circle" => Ok(vec![Outline::Circle {
            center: Point::new(0.0, 0.0),
            radius: width / 2.0,
        }]),
        "rect" => Ok(vec![rectangle(Point::new(0.0, 0.0), width, height)]),
        "oval" => Ok(vec![oval(width, height)]),
        "roundrect" => {
            let ratio = child_number(expr, "roundrect_rratio").unwrap_or(0.0);
            let radius = ratio * width.min(height);
            Ok(vec![round_rect(
                Point::new(0.0, 0.0),
                width,
                height,
                radius,
                0.0,
            )])
        }
        "custom" => {
            let anchor = child(expr, "options")
                .and_then(|options| child(options, "anchor"))
                .and_then(|anchor| atom_at(anchor, 1))
                .unwrap_or("rect");
            let mut outlines = vec![match anchor {
                "circle" => Outline::Circle {
                    center: Point::new(0.0, 0.0),
                    radius: width.max(height) / 2.0,
                },
                _ => rectangle(Point::new(0.0, 0.0), width, height),
            }];
            outlines.extend(custom_primitives(expr)?);
            Ok(outlines)
        }
        "trapezoid" => Ok(vec![trapezoid(expr, width, height)]),
        other => bail!("unknown pad shape '{other}' on {who}"),
    }
}

/// `(rect_delta a b)`: the left side is longer than the right one by `2a`, and
/// the lower one longer than the upper one by `2b`, both around the usual size.
fn trapezoid(expr: &SExpr, width: f64, height: f64) -> Outline {
    let delta = child(expr, "rect_delta");
    let half = |index| delta.and_then(|own| number_at(own, index)).unwrap_or(0.0) / 2.0;
    let (taller, wider) = (half(1), half(2));
    let (x, y) = (width / 2.0, height / 2.0);
    polygon(&[
        Point::new(-x - wider, y + taller),
        Point::new(x + wider, y - taller),
        Point::new(x - wider, -y + taller),
        Point::new(-x + wider, -y - taller),
    ])
}

fn custom_primitives(expr: &SExpr) -> Result<Vec<Outline>> {
    let Some(primitives) = child(expr, "primitives") else {
        return Ok(Vec::new());
    };
    // The drill takes the middle of its own ring, so that is no opening.
    let is_around_the_drill = |center: Point| {
        Drill::read(expr)
            .is_some_and(|drill| dist(center, shape_offset(expr)) < drill.narrow() / 2.0)
    };
    let mut outlines = Vec::new();
    for item in children(primitives).iter().skip(1) {
        let width = stroke_width(item).unwrap_or(0.0);
        // The line around a shape is copper too.
        let rim = width / 2.0;
        let closed = |shape: Outline| match is_hollow(item) {
            true => border(&shape, width),
            false => vec![offset_outline(&shape, rim)],
        };
        let lines = |pieces: Vec<EdgeSeg>| {
            let pieces = pieces.into_iter().filter(|_| width > 0.0);
            pieces.map(|piece| stroke(piece, width)).collect::<Vec<_>>()
        };
        let ends = xy_child(item, "start").zip(xy_child(item, "end"));
        match head(item) {
            Some("gr_poly") => outlines.extend(pts_outline(item).into_iter().flat_map(closed)),
            Some("gr_rect") => {
                let shape = ends.map(|(start, end)| {
                    round_rect(
                        Point::new((start.x + end.x) / 2.0, (start.y + end.y) / 2.0),
                        (end.x - start.x).abs(),
                        (end.y - start.y).abs(),
                        child_number(item, "radius").unwrap_or(0.0),
                        0.0,
                    )
                });
                outlines.extend(shape.into_iter().flat_map(closed));
            }
            Some("gr_line") => outlines.extend(lines(
                ends.map(|(start, end)| (start, end, None))
                    .into_iter()
                    .collect(),
            )),
            Some("gr_arc") => {
                let arc = ends.zip(xy_child(item, "mid"));
                let arc = arc.map(|((start, end), mid)| (start, end, Some(mid)));
                outlines.extend(lines(arc.into_iter().collect()));
            }
            Some("gr_curve") => outlines.extend(lines(bezier_lines(item).unwrap_or_default())),
            // Where the number of the pad is written, and how it is bridged.
            Some("gr_bbox" | "gr_vector") => {}
            Some("gr_circle") => {
                if let (Some(center), Some(end)) = (xy_child(item, "center"), xy_child(item, "end"))
                {
                    let radius = dist(center, end);
                    match is_hollow(item) && !is_around_the_drill(center) {
                        true => {
                            outlines.extend(border(&Outline::Circle { center, radius }, 2.0 * rim))
                        }
                        false => outlines.push(Outline::Circle {
                            center,
                            radius: radius + rim,
                        }),
                    }
                }
            }
            Some(other) => bail!("unknown custom pad primitive '{other}'"),
            None => {}
        }
    }
    Ok(outlines)
}

fn oval(width: f64, height: f64) -> Outline {
    if width >= height {
        let radius = height / 2.0;
        let reach = (width / 2.0 - radius).max(0.0);
        stadium(Point::new(-reach, 0.0), Point::new(reach, 0.0), height)
    } else {
        let radius = width / 2.0;
        let reach = (height / 2.0 - radius).max(0.0);
        stadium(Point::new(0.0, -reach), Point::new(0.0, reach), width)
    }
}

fn place_pad(outline: Outline, at: Point, rot: f64, place: &Place) -> Outline {
    let rotated = rotate_outline(outline, rot);
    let translated = translate_outline(rotated, at);
    place.map_outline(translated)
}

/// The copper of one pad on the board, one outline per primitive.
fn placed_copper(expr: &SExpr, place: &Place, who: &str) -> Result<Vec<Outline>> {
    let kind = atom_at(expr, 3).unwrap_or("");
    let (pad_at, pad_rot) = at_pair(child(expr, "at")).unwrap_or((Point::new(0.0, 0.0), 0.0));
    let (width, height) = size_of(expr).unwrap_or((0.0, 0.0));
    let offset = shape_offset(expr);
    // The pad angle in the file is absolute and already includes the footprint
    // rotation, which `place` applies again, so only the difference goes here.
    let pad_rot = -(pad_rot - place.rot);
    Ok(pad_outlines(expr, kind, width, height, who)?
        .into_iter()
        .map(|local| place_pad(translate_outline(local, offset), pad_at, pad_rot, place))
        .collect())
}

/// Pad anchors for the track graph: where a track may end on a pad, and the
/// copper a track or via may land anywhere on.
pub(super) fn footprint_pads(
    expr: &SExpr,
    copper: &[String],
    nets: &HashMap<String, String>,
) -> Vec<PadAt> {
    let reference = property(expr, "Reference").unwrap_or_default();
    if reference.is_empty() {
        return Vec::new();
    }
    let (at, rot) = at_pair(child(expr, "at")).unwrap_or((Point::new(0.0, 0.0), 0.0));
    let place = Place { at, rot };
    let mut pads = Vec::new();
    for item in children(expr).iter().skip(1) {
        if head(item) != Some("pad") {
            continue;
        }
        let Some(local) =
            xy_child(item, "at").or_else(|| at_pair(child(item, "at")).map(|pair| pair.0))
        else {
            continue;
        };
        let layers = listed_copper(&layer_tokens(item), copper);
        if layers.is_empty() {
            continue;
        }
        let Some(net) = net_of(item, nets) else {
            continue;
        };
        let number = atom_at(item, 1).unwrap_or("").to_string();
        // A pad whose shape cannot be read still joins at its centre.
        let outlines = placed_copper(item, &place, &number).unwrap_or_default();
        pads.push(PadAt {
            net,
            reference: reference.clone(),
            number,
            at: place.map_point(local),
            layers,
            outlines,
        });
    }
    pads
}
