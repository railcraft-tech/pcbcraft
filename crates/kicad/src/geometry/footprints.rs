//! Footprints as they are drawn: those of a board, and one of a library.

use std::collections::HashMap;

use anyhow::Result;
use pcbcraft_domain::footprint::{Drawing, Footprint, Model, Pad, PadKind, Placed, METAL_FIELD};
use pcbcraft_domain::geometry::{opposite_layer, Point};

use super::graphics::font_size;
use super::{copper_layers, net_of, net_table};
use crate::board_text::board_sexp;
use crate::net::{atom_at, children, head, parse_sexp, SExpr};
use crate::sexp_util::{
    at_pair, child, child_atom, child_number, layer_tokens, number_at, property, size_of,
    stroke_width, xy_child,
};

/// Every footprint of a board, as if it lay on the front, not turned.
pub fn parse_footprints(text: &str) -> Result<Vec<Footprint>> {
    let expr = board_sexp(text)?;
    let reader = Reader {
        nets: net_table(&expr),
        copper: copper_layers(&expr),
        ..Reader::default()
    };
    let items = children(&expr).iter();
    let footprints = items.filter(|item| head(item) == Some("footprint"));
    let footprints = footprints.map(|item| {
        let (at, turn) = at_pair(child(item, "at")).unwrap_or((Point::new(0.0, 0.0), 0.0));
        let on_back = child_atom(item, "layer") == Some("B.Cu");
        let place = Placed { at, turn, on_back };
        let id = atom_at(item, 1).unwrap_or_default();
        Reader {
            place,
            ..reader.clone()
        }
        .footprint(item, id)
    });
    Ok(footprints.collect())
}

/// A `.kicad_mod` file.
pub(crate) fn library_footprint(text: &str, id: &str) -> Result<Footprint> {
    Ok(Reader::default().footprint(&parse_sexp(text)?, id))
}

/// `None` for a model without a file.
fn model(expr: &SExpr) -> Option<Model> {
    let three = |name: &str, usual: f64| {
        let numbers = child(expr, name).and_then(|own| child(own, "xyz"));
        [1, 2, 3].map(|index| {
            numbers
                .and_then(|own| number_at(own, index))
                .unwrap_or(usual)
        })
    };
    // Before KiCad 6 the place was called `at` and was in inches.
    let offset = match child(expr, "offset") {
        Some(_) => three("offset", 0.0),
        None => three("at", 0.0).map(|inches| inches * 25.4),
    };
    let words = children(expr).iter();
    let mut words = words.filter_map(|own| match own {
        SExpr::Atom(word) => Some(word.as_str()),
        SExpr::List(_) => None,
    });
    Some(Model {
        file: atom_at(expr, 1)
            .filter(|file| !file.is_empty())?
            .to_string(),
        offset,
        scale: three("scale", 1.0),
        turn: three("rotate", 0.0),
        is_hidden: child_atom(expr, "hide")
            .map_or_else(|| words.any(|word| word == "hide"), |hide| hide != "no"),
    })
}

#[derive(Clone, Default)]
struct Reader {
    nets: HashMap<String, String>,
    copper: Vec<String>,
    place: Placed,
}

impl Reader {
    fn footprint(&self, expr: &SExpr, id: &str) -> Footprint {
        let attributes: Vec<&str> = child(expr, "attr")
            .map(|attr| (1..children(attr).len()).filter_map(|index| atom_at(attr, index)))
            .into_iter()
            .flatten()
            .collect();
        let items = children(expr).iter().skip(1);
        let of = |kind: &'static str| items.clone().filter(move |item| head(item) == Some(kind));
        Footprint {
            reference: property(expr, "Reference").unwrap_or_default(),
            id: id.to_string(),
            place: self.place,
            is_in_bom: !attributes.contains(&"exclude_from_bom"),
            is_in_position_file: !attributes.contains(&"exclude_from_pos_files"),
            is_unfitted: attributes.contains(&"dnp"),
            metal: property(expr, METAL_FIELD).filter(|text| !text.trim().is_empty()),
            is_soldered: attributes
                .iter()
                .any(|own| ["smd", "through_hole"].contains(own)),
            ties_nets: child(expr, "net_tie_pad_groups").is_some(),
            pads: of("pad").map(|item| self.pad(item)).collect(),
            drawings: items
                .clone()
                .filter(|item| head(item).is_some_and(|kind| kind.starts_with("fp_")))
                .filter(|item| !is_field(item))
                .map(|item| self.drawing(item))
                .collect(),
            models: of("model").filter_map(model).collect(),
        }
    }

    fn pad(&self, expr: &SExpr) -> Pad {
        let (at, turn) = at_pair(child(expr, "at")).unwrap_or((Point::new(0.0, 0.0), 0.0));
        // The angle in the file is the one on the board.
        let turn = (turn - self.place.turn) * if self.place.on_back { -1.0 } else { 1.0 };
        let drill = child(expr, "drill");
        let hole = |drill: &SExpr| {
            if atom_at(drill, 1) == Some("oval") {
                let width = number_at(drill, 2)?;
                return Some((width, number_at(drill, 3).unwrap_or(width)));
            }
            number_at(drill, 1).map(|width| (width, width))
        };
        let offset = drill.and_then(|drill| xy_child(drill, "offset"));
        let layers = layer_tokens(expr).into_iter();
        let usages = children(expr).iter();
        let mut usages = usages.filter(|item| head(item) == Some("property"));
        let number = atom_at(expr, 1).unwrap_or_default();
        let pin_name = child_atom(expr, "pinfunction").map(|name| pin_name(name, number));
        Pad {
            number: number.to_string(),
            kind: match atom_at(expr, 2) {
                Some("thru_hole") => PadKind::Through,
                Some("np_thru_hole") => PadKind::Hole,
                Some("connect") => PadKind::Contact,
                _ => PadKind::Smd,
            },
            shape: atom_at(expr, 3).unwrap_or_default().to_string(),
            at: self.own(at),
            turn,
            size: size_of(expr).unwrap_or((0.0, 0.0)),
            offset: self.own(offset.unwrap_or(Point::new(0.0, 0.0))),
            drill: drill.and_then(hole),
            corner: child_number(expr, "roundrect_rratio").unwrap_or(0.0),
            layers: layers.map(|layer| self.own_layer(&layer)).collect(),
            parts: child(expr, "primitives")
                .map(|parts| children(parts).iter().skip(1))
                .into_iter()
                .flatten()
                .filter(|part| head(part).is_some_and(|kind| kind.starts_with("gr_")))
                .map(|part| self.drawing(part))
                .collect(),
            net: net_of(expr, &self.nets).filter(|net| !net.is_empty()),
            pin_name: pin_name.map(str::to_string),
            pin_type: child_atom(expr, "pintype").map(str::to_string),
            usage: usages
                .find_map(|item| atom_at(item, 1)?.strip_prefix("pad_prop_"))
                .map(str::to_string),
        }
    }

    fn drawing(&self, expr: &SExpr) -> Drawing {
        let kind = head(expr).unwrap_or_default();
        let kind = kind.split_once('_').map_or(kind, |(_, kind)| kind);
        let mut points = Vec::new();
        for item in children(expr) {
            match head(item) {
                Some("start" | "mid" | "end" | "center" | "at") => points.extend(point(item)),
                Some("pts") => points.extend(corners(item)),
                _ => {}
            }
        }
        let mut points: Vec<Point> = points.into_iter().map(|at| self.own(at)).collect();
        let mut sizes = Vec::new();
        let mut text = String::new();
        match (kind, &mut points[..]) {
            ("circle", [center, end]) => {
                sizes.push((center.x - end.x).hypot(center.y - end.y));
                points.pop();
            }
            // Any two corners across from each other say the same.
            ("rect", [a, b]) => {
                let (x, y) = ((a.x.min(b.x), a.x.max(b.x)), (a.y.min(b.y), a.y.max(b.y)));
                points = vec![Point::new(x.0, y.0), Point::new(x.1, y.1)];
            }
            ("text", _) => {
                text = atom_at(expr, 2).unwrap_or_default().to_string();
                let (height, width) = font_size(expr);
                sizes.extend([height, width]);
            }
            ("text_box", _) => text = atom_at(expr, 1).unwrap_or_default().to_string(),
            _ => {}
        }
        if kind != "text" {
            sizes.push(stroke_width(expr).unwrap_or(0.0));
        }
        let is_filled = match child_atom(expr, "fill") {
            Some(fill) => matches!(fill, "yes" | "solid"),
            // Before KiCad 6 nothing was said, and an area was full.
            None => kind == "poly",
        };
        Drawing {
            kind: kind.to_string(),
            layer: self.own_layer(child_atom(expr, "layer").unwrap_or_default()),
            points,
            sizes,
            is_filled,
            text,
        }
    }

    /// KiCad mirrors a part on the back from top to bottom.
    fn own(&self, at: Point) -> Point {
        if self.place.on_back {
            Point::new(at.x, -at.y)
        } else {
            at
        }
    }

    fn own_layer(&self, layer: &str) -> String {
        if self.place.on_back {
            opposite_layer(layer, &self.copper)
        } else {
            layer.to_string()
        }
    }
}

/// KiCad 10 writes the number of the pad behind the name of the pin: `PMID_23`.
fn pin_name<'a>(written: &'a str, number: &str) -> &'a str {
    let own = written.strip_suffix(number);
    let own = own.and_then(|own| own.strip_suffix('_'));
    own.filter(|own| !own.is_empty()).unwrap_or(written)
}

/// The texts for the reference and the value, which older files keep among the
/// drawings. Everybody moves them on the board.
fn is_field(item: &SExpr) -> bool {
    head(item) == Some("fp_text") && matches!(atom_at(item, 1), Some("reference" | "value"))
}

fn point(item: &SExpr) -> Option<Point> {
    Some(Point::new(number_at(item, 1)?, number_at(item, 2)?))
}

fn corners(pts: &SExpr) -> Vec<Point> {
    let of = |item: &SExpr| match head(item) {
        Some("xy") => point(item).into_iter().collect(),
        Some("arc") => ["start", "mid", "end"]
            .into_iter()
            .filter_map(|name| xy_child(item, name))
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    children(pts).iter().flat_map(of).collect()
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::footprint::differences;
    use pcbcraft_domain::geometry::outline_window;

    use super::*;

    /// With pads and drawings that show when a side or an angle is wrong.
    const LIBRARY: &str = r#"(footprint "Joystick" (version 20260206) (layer "F.Cu")
      (property "Reference" "REF**" (at 0 -6 0) (layer "F.SilkS"))
      (attr smd exclude_from_bom)
      (fp_text reference "REF**" (at 0 -3 0) (layer "F.SilkS"))
      (fp_text user "UP" (at 1 -4 0) (layer "F.Fab") (effects (font (size 0.8 0.7))))
      (fp_line (start -5 -5) (end 5 -5) (stroke (width 0.12) (type solid)) (layer "F.SilkS"))
      (fp_rect (start -6 -5) (end 6 4) (stroke (width 0.05) (type solid)) (fill no) (layer "F.CrtYd"))
      (fp_circle (center -7 3) (end -7.2 3) (stroke (width 0.1) (type solid)) (fill yes) (layer "F.SilkS"))
      (fp_arc (start -1 0) (mid 0 -1) (end 1 0) (stroke (width 0.1) (type solid)) (layer "F.Fab"))
      (fp_poly (pts (xy 0 0) (xy 1 0) (xy 1 2)) (stroke (width 0.1) (type solid)) (fill yes) (layer "F.Fab"))
      (pad "1" smd roundrect (at -5.9 3.25 30) (size 1.6 1.3) (layers "F.Cu" "F.Mask" "F.Paste") (roundrect_rratio 0.15))
      (pad "2" thru_hole oval (at 5.9 1) (size 1.6 2) (drill oval 0.8 1.2 (offset 0.1 0.2)) (layers "*.Cu" "*.Mask") (property pad_prop_heatsink))
      (pad "3" smd custom (at 0 2) (size 0.5 0.5) (layers "F.Cu" "F.Mask") (options (anchor rect))
        (primitives (gr_poly (pts (xy 0 0) (xy 1 0) (xy 1 2)) (width 0.1) (fill yes))))
      (pad "" np_thru_hole circle (at -2.2 -2.2) (size 0.75 0.75) (drill 0.75) (layers "*.Cu" "*.Mask")))"#;

    /// The same footprint, as KiCad writes it on the back of a board, at 90°.
    const BOARD: &str = r#"(kicad_pcb (version 20260206)
      (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
      (net 0 "") (net 1 "VBUS")
      (footprint "own:Joystick" (layer "B.Cu") (at 100 50 90)
      (property "Reference" "J6" (at 3 9 90) (layer "B.SilkS"))
      (property "Metal-Diameter" "front 8, back 6" (at 0 0 90) (layer "B.Fab") (hide yes))
      (attr smd exclude_from_bom)
      (fp_text user "UP" (at 1 4 90) (layer "B.Fab") (effects (font (size 0.8 0.7)) (justify mirror)))
      (fp_line (start -5 5) (end 5 5) (stroke (width 0.12) (type solid)) (layer "B.SilkS"))
      (fp_rect (start -6 5) (end 6 -4) (stroke (width 0.05) (type solid)) (fill no) (layer "B.CrtYd"))
      (fp_circle (center -7 -3) (end -7.2 -3) (stroke (width 0.1) (type solid)) (fill yes) (layer "B.SilkS"))
      (fp_arc (start 1 0) (mid 0 1) (end -1 0) (stroke (width 0.1) (type solid)) (layer "B.Fab"))
      (fp_poly (pts (xy 0 0) (xy 1 0) (xy 1 -2)) (stroke (width 0.1) (type solid)) (fill yes) (layer "B.Fab"))
      (pad "1" smd roundrect (at -5.9 -3.25 60) (size 1.6 1.3) (layers "B.Cu" "B.Mask" "B.Paste") (roundrect_rratio 0.15)
        (net 1 "VBUS") (pinfunction "VBUS_1") (pintype "input"))
      (pad "2" thru_hole oval (at 5.9 -1 90) (size 1.6 2) (drill oval 0.8 1.2 (offset 0.1 -0.2)) (layers "*.Cu" "*.Mask") (property pad_prop_heatsink))
      (pad "3" smd custom (at 0 -2 90) (size 0.5 0.5) (layers "B.Cu" "B.Mask") (options (anchor rect))
        (primitives (gr_poly (pts (xy 0 0) (xy 1 0) (xy 1 -2)) (width 0.1) (fill yes))))
      (pad "" np_thru_hole circle (at -2.2 2.2 90) (size 0.75 0.75) (drill 0.75) (layers "*.Cu" "*.Mask"))))"#;

    #[test]
    fn a_part_that_is_turned_over_is_still_the_one_of_the_library() {
        let library = library_footprint(LIBRARY, "own:Joystick").unwrap();
        let board = parse_footprints(BOARD).unwrap();
        let found = differences(&board[0], &library);
        assert!(found.is_empty(), "{found:?}");
        assert_eq!((library.pads.len(), library.drawings.len()), (4, 6));
        assert_eq!(board[0].metal.as_deref(), Some("front 8, back 6"));
        assert_eq!(library.metal, None);

        let older = BOARD.replace("(at -5.9 -3.25 60)", "(at -5.9 3.25 60)");
        let found = differences(&parse_footprints(&older).unwrap()[0], &library);
        assert_eq!(
            found.pads,
            ["pad 1 is at -5.90,-3.25 instead of -5.90,3.25"]
        );
    }

    #[test]
    fn a_pin_name_does_not_end_in_the_number_of_its_pad() {
        assert_eq!(pin_name("PMID_23", "23"), "PMID");
        assert_eq!(pin_name("D+_A6", "A6"), "D+");
        // As KiCad 9 writes them.
        assert_eq!(pin_name("PMID", "23"), "PMID");
        assert_eq!(pin_name("_1", "1"), "_1");
        assert_eq!(pin_name("", ""), "");
    }

    #[test]
    fn a_footprint_of_a_board_knows_its_place_and_its_pins() {
        let board = parse_footprints(BOARD).unwrap();
        let [part] = &board[..] else {
            panic!("{board:?}")
        };
        assert_eq!(
            (part.reference.as_str(), part.id.as_str()),
            ("J6", "own:Joystick")
        );
        assert!(!part.is_in_bom && part.is_in_position_file && part.place.on_back);
        let pad = &part.pads[0];
        assert_eq!(pad.net.as_deref(), Some("VBUS"));
        assert_eq!(pad.pin_type.as_deref(), Some("input"));
        assert_eq!(pad.pin_name.as_deref(), Some("VBUS"));
        assert!(pad.is_on("F.Mask") && !pad.is_on("B.Mask"));
        assert_eq!(part.place.layer("F.Mask"), "B.Mask");
        assert_eq!(part.pads[1].usage.as_deref(), Some("heatsink"));
        // The same place that the copper of the pad has.
        let shapes = super::super::parse_board(BOARD).unwrap().shapes;
        let copper = shapes
            .iter()
            .find(|shape| shape.pad.as_deref() == Some("1"));
        let window = outline_window(&copper.unwrap().occupied);
        let at = part.place.on_board(pad.at);
        let middle = Point::new(
            (window.x_min + window.x_max) / 2.0,
            (window.y_min + window.y_max) / 2.0,
        );
        assert!(
            (at.x - middle.x).hypot(at.y - middle.y) < 1e-3,
            "{at:?} {middle:?}"
        );
    }

    #[test]
    fn a_footprint_says_where_its_models_are() {
        let text = r#"(footprint "Two" (layer "F.Cu")
          (model "${KIPRJMOD}/a.step" (offset (xyz 1 2 -0.5)) (scale (xyz 1 1 2)) (rotate (xyz -90 0 45)))
          (model "b.wrl" hide (at (xyz 0 0.1 0)))
          (model "c.step" (hide yes))
          (model "" (offset (xyz 0 0 0))))"#;
        let own = library_footprint(text, "own:Two").unwrap();
        let [first, second, third] = &own.models[..] else {
            panic!("{:?}", own.models);
        };
        assert_eq!(first.file, "${KIPRJMOD}/a.step");
        assert_eq!(first.offset, [1.0, 2.0, -0.5]);
        assert_eq!(first.scale, [1.0, 1.0, 2.0]);
        assert_eq!(first.turn, [-90.0, 0.0, 45.0]);
        assert!(!first.is_hidden);
        // Old boards have the place in inches.
        assert!((second.offset[1] - 2.54).abs() < 1e-9 && second.is_hidden);
        assert_eq!(second.scale, [1.0; 3]);
        assert!(third.is_hidden);
    }
}
