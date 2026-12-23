//! Footprints as KiCad's messages, and how one moves.
//!
//! KiCad gives the place of every pad, text, and line as it is on the board,
//! not relative to its footprint, and takes a changed footprint the same way.
//! So a footprint moves only when everything in it is moved along.

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_application::ports::Part;
use protobuf::well_known_types::any::Any;
use protobuf::{MessageField, MessageFull};

use crate::copper::vector;
use crate::messages::base_types::graphic_shape::Geometry;
use crate::messages::base_types::poly_line_node::Geometry as Node;
use crate::messages::base_types::{
    Angle, ArcStartMidEnd, GraphicRectangleAttributes, GraphicShape, LockedState, PolyLine,
    PolyLineNode, PolySet, PolygonWithHoles, Text, TextAttributes, Vector2,
};
use crate::messages::board_types::{
    Barcode, BoardGraphicShape, BoardLayer, BoardText, BoardTextBox, Body3D, Field,
    Footprint3DModel, FootprintInstance, Pad, ReferenceImage, ReferencePoint, Zone,
};
use crate::messages::enums::{HorizontalAlignment, VerticalAlignment};

pub(crate) fn part_of(item: &Any) -> Option<Part> {
    let part = item.unpack::<FootprintInstance>().ok()??;
    Some(Part {
        id: part.id.value.clone(),
        reference: part.reference_field.text.text.text.clone(),
        locked: part.locked == LockedState::LS_LOCKED.into(),
        back: part.layer == BoardLayer::BL_B_Cu.into(),
    })
}

/// The footprint at another place and angle, on the same side of the board.
pub(crate) fn moved(item: &Any, at: [i64; 2], rotation: f64) -> Result<Any> {
    let mut part = item
        .unpack::<FootprintInstance>()?
        .context("the item is no footprint")?;
    let motion = Motion {
        from: [part.position.x_nm, part.position.y_nm],
        to: at,
        turn: rotation - part.orientation.value_degrees,
    };
    part.position = Some(vector(at)).into();
    part.orientation.mut_or_insert_default().value_degrees = rotation;
    for field in [
        &mut part.reference_field,
        &mut part.value_field,
        &mut part.datasheet_field,
        &mut part.description_field,
    ] {
        if let Some(field) = field.as_mut() {
            motion.field(field);
        }
    }
    for item in &mut part.definition.mut_or_insert_default().items {
        motion.item(item).with_context(|| {
            let reference = &part.reference_field.text.text.text;
            format!("{reference} cannot be moved through KiCad's API")
        })?;
    }
    Ok(Any::pack(&part)?)
}

struct Motion {
    from: [i64; 2],
    to: [i64; 2],
    turn: f64,
}

impl Motion {
    fn item(&self, item: &mut Any) -> Result<()> {
        let known = edited(item, |pad: &mut Pad| {
            self.point(&mut pad.position);
            // The shapes of a pad are relative to it.
            self.angle(&mut pad.pad_stack.mut_or_insert_default().angle);
            Ok(())
        })? || edited(item, |drawing: &mut BoardGraphicShape| {
            self.shape(drawing.shape.mut_or_insert_default())
        })? || edited(item, |text: &mut BoardText| {
            self.text(text.text.mut_or_insert_default());
            Ok(())
        })? || edited(item, |field: &mut Field| {
            self.field(field);
            Ok(())
        })? || edited(item, |text: &mut BoardTextBox| {
            ensure!(
                self.quarters().is_some(),
                "it has a text box, which pcbcraft turns only by 90 degrees"
            );
            let text = text.textbox.mut_or_insert_default();
            self.point(&mut text.top_left);
            self.point(&mut text.bottom_right);
            self.angle(&mut text.attributes.mut_or_insert_default().angle);
            Ok(())
        })? || edited(item, |zone: &mut Zone| {
            if let Some(outline) = zone.outline.as_mut() {
                self.polygons(outline);
            }
            for filled in &mut zone.filled_polygons {
                self.polygons(filled.shapes.mut_or_insert_default());
            }
            Ok(())
        })? || edited(item, |code: &mut Barcode| {
            self.point(&mut code.position);
            self.angle(&mut code.orientation);
            Ok(())
        })? || edited(item, |point: &mut ReferencePoint| {
            self.point(&mut point.position);
            Ok(())
        })? || edited(item, |image: &mut ReferenceImage| {
            ensure!(
                self.turn == 0.0,
                "it has a picture, which pcbcraft cannot turn"
            );
            self.point(&mut image.position);
            Ok(())
        })? || item.is::<Footprint3DModel>()
            || item.is::<Body3D>();
        ensure!(
            known,
            "it has an item that pcbcraft cannot move: {}",
            item.type_url.rsplit(['/', '.']).next().unwrap_or_default()
        );
        Ok(())
    }

    /// The number of quarter turns, when it is no other angle.
    fn quarters(&self) -> Option<i64> {
        let quarters = (self.turn / 90.0).round();
        ((self.turn - quarters * 90.0).abs() < 1e-7).then(|| (quarters as i64).rem_euclid(4))
    }

    fn place(&self, [x, y]: [i64; 2]) -> [i64; 2] {
        let (x, y) = (x - self.from[0], y - self.from[1]);
        // KiCad angles grow counterclockwise on a screen whose Y grows downward.
        let [x, y] = match self.quarters() {
            Some(0) => [x, y],
            Some(1) => [y, -x],
            Some(2) => [-x, -y],
            Some(_) => [-y, x],
            None => {
                let (sin, cos) = self.turn.to_radians().sin_cos();
                let (x, y) = (x as f64, y as f64);
                [x * cos + y * sin, y * cos - x * sin].map(|nm| nm.round() as i64)
            }
        };
        [x + self.to[0], y + self.to[1]]
    }

    fn point(&self, at: &mut MessageField<Vector2>) {
        if let Some(at) = at.as_mut() {
            self.vector(at);
        }
    }

    fn vector(&self, at: &mut Vector2) {
        [at.x_nm, at.y_nm] = self.place([at.x_nm, at.y_nm]);
    }

    fn angle(&self, angle: &mut MessageField<Angle>) {
        let angle = angle.mut_or_insert_default();
        angle.value_degrees = (angle.value_degrees + self.turn).rem_euclid(360.0);
    }

    fn field(&self, field: &mut Field) {
        let text = field.text.mut_or_insert_default();
        self.text(text.text.mut_or_insert_default());
    }

    fn text(&self, text: &mut Text) {
        self.point(&mut text.position);
        let attributes = text.attributes.mut_or_insert_default();
        self.angle(&mut attributes.angle);
        if self.turn != 0.0 && attributes.keep_upright {
            keep_upright(attributes);
        }
    }

    fn shape(&self, shape: &mut GraphicShape) -> Result<()> {
        let Some(geometry) = shape.geometry.as_mut() else {
            bail!("it has a kind of drawing that pcbcraft does not know");
        };
        match geometry {
            Geometry::Segment(line) => {
                self.point(&mut line.start);
                self.point(&mut line.end);
            }
            Geometry::Rectangle(rectangle) if self.quarters().is_some() => {
                self.point(&mut rectangle.top_left);
                self.point(&mut rectangle.bottom_right);
            }
            Geometry::Rectangle(rectangle) => {
                ensure!(
                    rectangle.corner_radius.value_nm == 0,
                    "it has a rectangle with round corners, which pcbcraft turns only by 90 degrees"
                );
                // KiCad has no slanted rectangle and does the same.
                let mut corners = corners(rectangle);
                self.polygons(&mut corners);
                *geometry = Geometry::Polygon(corners);
            }
            Geometry::Arc(arc) => {
                self.point(&mut arc.start);
                self.point(&mut arc.mid);
                self.point(&mut arc.end);
            }
            Geometry::Circle(circle) => {
                self.point(&mut circle.center);
                self.point(&mut circle.radius_point);
            }
            Geometry::Polygon(polygons) => self.polygons(polygons),
            Geometry::Bezier(curve) => {
                self.point(&mut curve.start);
                self.point(&mut curve.control1);
                self.point(&mut curve.control2);
                self.point(&mut curve.end);
            }
            Geometry::Ellipse(ellipse) => {
                self.point(&mut ellipse.center);
                self.angle(&mut ellipse.rotation);
            }
            Geometry::EllipseArc(arc) => {
                self.point(&mut arc.center);
                self.angle(&mut arc.rotation);
            }
        }
        Ok(())
    }

    fn polygons(&self, set: &mut PolySet) {
        for polygon in &mut set.polygons {
            let outline = polygon.outline.as_mut().into_iter();
            for node in outline
                .chain(&mut polygon.holes)
                .flat_map(|line| &mut line.nodes)
            {
                match node.geometry.as_mut() {
                    Some(Node::Point(point)) => self.vector(point),
                    Some(Node::Arc(ArcStartMidEnd {
                        start, mid, end, ..
                    })) => [start, mid, end].into_iter().for_each(|at| self.point(at)),
                    _ => {}
                }
            }
        }
    }
}

/// Change the item when it is an `M`, and say whether it was.
fn edited<M: MessageFull>(
    item: &mut Any,
    change: impl FnOnce(&mut M) -> Result<()>,
) -> Result<bool> {
    let Some(mut message) = item.unpack::<M>()? else {
        return Ok(false);
    };
    change(&mut message)?;
    *item = Any::pack(&message)?;
    Ok(true)
}

/// A text upside down is turned about its anchor and aligned to the other
/// side, so that it stays where it is. KiCad does this when a part is turned.
fn keep_upright(text: &mut TextAttributes) {
    let angle = text.angle.mut_or_insert_default();
    if angle.value_degrees < 180.0 {
        return;
    }
    angle.value_degrees -= 180.0;
    text.horizontal_alignment = match text.horizontal_alignment.enum_value_or_default() {
        HorizontalAlignment::HA_LEFT => HorizontalAlignment::HA_RIGHT,
        HorizontalAlignment::HA_RIGHT => HorizontalAlignment::HA_LEFT,
        other => other,
    }
    .into();
    text.vertical_alignment = match text.vertical_alignment.enum_value_or_default() {
        VerticalAlignment::VA_TOP => VerticalAlignment::VA_BOTTOM,
        VerticalAlignment::VA_BOTTOM => VerticalAlignment::VA_TOP,
        other => other,
    }
    .into();
}

fn corners(rectangle: &GraphicRectangleAttributes) -> PolySet {
    let [a, b] = [&rectangle.top_left, &rectangle.bottom_right].map(|at| [at.x_nm, at.y_nm]);
    let mut outline = PolyLine::new();
    outline.closed = true;
    outline.nodes = [a, [b[0], a[1]], b, [a[0], b[1]]]
        .map(|corner| {
            let mut node = PolyLineNode::new();
            node.geometry = Some(Node::Point(vector(corner)));
            node
        })
        .to_vec();
    let mut polygon = PolygonWithHoles::new();
    polygon.outline = Some(outline).into();
    let mut set = PolySet::new();
    set.polygons.push(polygon);
    set
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::copper::id_of;
    use crate::messages::board_types::Dimension;

    const MM: i64 = 1_000_000;

    fn at(x: i64, y: i64) -> MessageField<Vector2> {
        Some(vector([x, y])).into()
    }

    fn degrees(angle: f64) -> MessageField<Angle> {
        let mut message = Angle::new();
        message.value_degrees = angle;
        Some(message).into()
    }

    /// R1 at (10, 20) with its text above it, one pad to the right, a
    /// rectangle around both, and a 3D model.
    fn part() -> FootprintInstance {
        let mut part = FootprintInstance::new();
        part.id = Some(id_of("r")).into();
        part.position = at(10 * MM, 20 * MM);
        part.orientation = degrees(0.0);
        let text = part.reference_field.mut_or_insert_default();
        let text = text.text.mut_or_insert_default();
        let text = text.text.mut_or_insert_default();
        text.text = "R1".into();
        text.position = at(10 * MM, 19 * MM);
        let look = text.attributes.mut_or_insert_default();
        look.keep_upright = true;
        look.horizontal_alignment = HorizontalAlignment::HA_LEFT.into();
        look.vertical_alignment = VerticalAlignment::VA_CENTER.into();

        let mut pad = Pad::new();
        pad.position = at(11 * MM, 20 * MM);
        pad.pad_stack.mut_or_insert_default().angle = degrees(0.0);
        let mut around = BoardGraphicShape::new();
        let mut rectangle = GraphicRectangleAttributes::new();
        rectangle.top_left = at(8 * MM, 19 * MM);
        rectangle.bottom_right = at(12 * MM, 21 * MM);
        around.shape.mut_or_insert_default().geometry = Some(Geometry::Rectangle(rectangle));
        let mut model = Footprint3DModel::new();
        model.filename = "r.step".into();
        part.definition.mut_or_insert_default().items = vec![
            Any::pack(&pad).unwrap(),
            Any::pack(&around).unwrap(),
            Any::pack(&model).unwrap(),
        ];
        part
    }

    fn turned(part: &FootprintInstance, rotation: f64) -> Result<FootprintInstance> {
        let there = moved(&Any::pack(part).unwrap(), [30 * MM, 5 * MM], rotation)?;
        Ok(there.unpack().unwrap().unwrap())
    }

    fn inside<M: MessageFull>(part: &FootprintInstance) -> M {
        let mut items = part.definition.items.iter();
        items.find_map(|item| item.unpack().unwrap()).unwrap()
    }

    #[test]
    fn everything_in_a_footprint_goes_along() {
        let there = turned(&part(), 90.0).unwrap();
        assert_eq!(there.position, at(30 * MM, 5 * MM));
        assert_eq!(there.orientation.value_degrees, 90.0);
        // To the right becomes up, as KiCad turns it.
        let pad: Pad = inside(&there);
        assert_eq!(pad.position, at(30 * MM, 4 * MM));
        assert_eq!(pad.pad_stack.angle.value_degrees, 90.0);
        let Some(Geometry::Rectangle(around)) = &inside::<BoardGraphicShape>(&there).shape.geometry
        else {
            panic!("a quarter turn leaves a rectangle");
        };
        assert_eq!(around.top_left, at(29 * MM, 7 * MM));
        assert_eq!(around.bottom_right, at(31 * MM, 3 * MM));
        let model = part().definition.items[2].clone();
        assert_eq!(there.definition.items[2], model, "it is relative");
        // Turned as often as it takes to come home, it is the same again.
        let home = moved(&Any::pack(&there).unwrap(), [10 * MM, 20 * MM], 0.0).unwrap();
        let home: FootprintInstance = home.unpack().unwrap().unwrap();
        assert_eq!(inside::<Pad>(&home).position, at(11 * MM, 20 * MM));
    }

    #[test]
    fn a_text_is_never_left_upside_down() {
        let text = |rotation: f64| {
            let there = turned(&part(), rotation).unwrap();
            let text = &there.reference_field.text.text;
            let look = &text.attributes;
            let side = look.horizontal_alignment.enum_value_or_default();
            (
                [text.position.x_nm / MM, text.position.y_nm / MM],
                look.angle.value_degrees,
                side,
            )
        };
        let (left, right) = (HorizontalAlignment::HA_LEFT, HorizontalAlignment::HA_RIGHT);
        assert_eq!(text(0.0), ([30, 4], 0.0, left));
        assert_eq!(text(90.0), ([29, 5], 90.0, left));
        assert_eq!(text(180.0), ([30, 6], 0.0, right));
        assert_eq!(text(270.0), ([31, 5], 90.0, right));
        assert_eq!(text(-90.0), text(270.0));
    }

    #[test]
    fn a_slanted_rectangle_becomes_a_polygon() {
        let there = turned(&part(), 45.0).unwrap();
        let Some(Geometry::Polygon(around)) = &inside::<BoardGraphicShape>(&there).shape.geometry
        else {
            panic!("KiCad has no slanted rectangle");
        };
        let corners: Vec<[i64; 2]> = around.polygons[0]
            .outline
            .nodes
            .iter()
            .map(|node| [node.point().x_nm, node.point().y_nm])
            .collect();
        // Half the width is 2, half the height 1.
        let (near, far) = (707_107, 2_121_320);
        let from = |x: i64, y: i64| [30 * MM + x, 5 * MM + y];
        assert_eq!(
            corners,
            [
                from(-far, near),
                from(near, -far),
                from(far, -near),
                from(-near, far)
            ]
        );
        let mut round = part();
        let mut drawing: BoardGraphicShape = inside(&round);
        let Some(Geometry::Rectangle(around)) = &mut drawing.shape.mut_or_insert_default().geometry
        else {
            panic!("the part has a rectangle");
        };
        around.corner_radius.mut_or_insert_default().value_nm = MM;
        round.definition.mut_or_insert_default().items[1] = Any::pack(&drawing).unwrap();
        assert!(turned(&round, 90.0).is_ok());
        let err = turned(&round, 45.0).unwrap_err();
        assert!(format!("{err:#}").contains("round corners"), "{err:#}");
    }

    #[test]
    fn what_cannot_go_along_stops_the_move() {
        let with = |item: Any| {
            let mut part = part();
            part.definition.mut_or_insert_default().items.push(item);
            part
        };
        let refused = |part: &FootprintInstance, rotation| {
            let err = turned(part, rotation).unwrap_err();
            format!("{err:#}")
        };
        let measured = with(Any::pack(&Dimension::new()).unwrap());
        let told = refused(&measured, 0.0);
        assert!(told.starts_with("R1 cannot be moved"), "{told}");
        assert!(told.ends_with("cannot move: Dimension"), "{told}");
        let boxed = with(Any::pack(&BoardTextBox::new()).unwrap());
        assert!(turned(&boxed, 180.0).is_ok());
        assert!(refused(&boxed, 30.0).contains("only by 90 degrees"));
        let pictured = with(Any::pack(&ReferenceImage::new()).unwrap());
        assert!(turned(&pictured, 0.0).is_ok());
        assert!(refused(&pictured, 90.0).contains("picture"));
        let track = Any::pack(&crate::messages::board_types::Track::new()).unwrap();
        assert!(moved(&track, [0, 0], 0.0).is_err());
    }
}
