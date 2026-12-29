//! Picking single shapes and pads out of a board, for callers that keep the
//! board and ask it many small questions.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{outline_window, BoardGeometry, GeometryError, Shape, Window};
use pcbcraft_domain::geometry::{Outline, Source};
use pcbcraft_domain::names::{natural, unknown};
use serde_json::{json, Value};

use super::dump::{known_layers, known_nets, outline_json, round_mm, shape_json, DumpOptions};

/// Which shapes [`select_shapes`] returns. An empty filter matches every
/// shape. Unlike a dump, nothing is kept that does not match: a net filter
/// leaves out the board outline.
#[derive(Debug, Clone, Default)]
pub struct ShapeFilter {
    pub sources: Option<Vec<String>>,
    pub layers: Option<Vec<String>>,
    pub nets: Option<Vec<String>>,
    pub references: Option<Vec<String>>,
    /// Shapes whose occupied area or clearance reaches into it, by their boxes.
    pub window: Option<Window>,
    /// `Some(true)` leaves out silkscreen, fab, mask, and paste.
    pub blocks: Option<bool>,
}

/// Indexes into `board.shapes`, in board order. A name the board does not
/// have is an error, because an empty answer would read as "nothing there".
pub fn select_shapes(
    board: &BoardGeometry,
    filter: &ShapeFilter,
) -> Result<Vec<usize>, GeometryError> {
    let sources = filter
        .sources
        .as_ref()
        .map(|names| {
            names
                .iter()
                .map(|name| {
                    Source::parse(name).ok_or_else(|| {
                        let known = Source::ALL.map(Source::as_str);
                        GeometryError::Unknown(unknown("source", name, &known))
                    })
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    if let Some(layers) = &filter.layers {
        known_layers(board, layers)?;
    }
    if let Some(nets) = &filter.nets {
        known_nets(board, nets)?;
    }
    if let Some(references) = &filter.references {
        for reference in references {
            known_reference(board, reference)?;
        }
    }
    let among = |wanted: &Option<Vec<String>>, name: Option<&String>| {
        wanted
            .as_ref()
            .is_none_or(|wanted| name.is_some_and(|name| wanted.contains(name)))
    };
    Ok(board
        .shapes
        .iter()
        .enumerate()
        .filter(|(index, shape)| {
            sources
                .as_ref()
                .is_none_or(|sources| sources.contains(&shape.source))
                && filter.blocks.is_none_or(|blocks| shape.blocks == blocks)
                && among(&filter.layers, Some(&shape.layer))
                && among(&filter.nets, shape.net.as_ref())
                && among(&filter.references, shape.reference.as_ref())
                && filter
                    .window
                    .is_none_or(|window| board.shape_meets(*index, window))
        })
        .map(|(index, _)| index)
        .collect())
}

fn known_reference(board: &BoardGeometry, reference: &str) -> Result<(), GeometryError> {
    let known = board
        .footprints
        .iter()
        .any(|footprint| footprint.reference == reference)
        || board
            .shapes
            .iter()
            .any(|shape| shape.reference.as_deref() == Some(reference));
    if known {
        Ok(())
    } else {
        Err(board.no_symbol(reference))
    }
}

/// One shape as the dump prints it, with its `layer` beside the other keys.
pub fn shape_map(shape: &Shape) -> Result<Value, GeometryError> {
    let mut value = shape_json(shape, &DumpOptions::default())?;
    value["layer"] = json!(shape.layer);
    Ok(value)
}

/// One outline as the dump prints it.
pub fn outline_map(outline: &Outline) -> Result<Value, GeometryError> {
    outline_json(outline, &DumpOptions::default())
}

/// Every pad of `net`: its part, number, net, copper layers, centre, and size.
pub fn net_pads(board: &BoardGeometry, net: &str) -> Result<Vec<Value>, GeometryError> {
    known_nets(board, &[net.to_string()])?;
    Ok(pad_rows(
        board
            .shapes
            .iter()
            .filter(|shape| shape.net.as_deref() == Some(net)),
        true,
    ))
}

/// One pad of one part, as a row of [`net_pads`].
pub fn find_pad(
    board: &BoardGeometry,
    reference: &str,
    number: &str,
) -> Result<Value, GeometryError> {
    known_reference(board, reference)?;
    let of_part = || {
        board
            .shapes
            .iter()
            .filter(|shape| shape.reference.as_deref() == Some(reference))
    };
    pad_rows(
        of_part().filter(|shape| shape.pad.as_deref() == Some(number)),
        true,
    )
    .pop()
    .ok_or_else(|| {
        let numbers: Vec<&str> = of_part()
            .filter(|shape| shape.source == Source::Pad)
            .filter_map(|shape| shape.pad.as_deref())
            .collect();
        GeometryError::Unknown(unknown(&format!("pad on {reference}"), number, &numbers))
    })
}

/// One row per pad number of a part: its net, copper layers, centre, and size.
/// The centre and size are of the copper's bounding box. `named` adds `ref`.
pub(super) fn pad_rows<'a>(shapes: impl Iterator<Item = &'a Shape>, named: bool) -> Vec<Value> {
    /// Net, copper layers, and the copper's box of one pad number.
    type PadRow = (Option<String>, Vec<String>, Window);
    let mut pads: BTreeMap<_, PadRow> = BTreeMap::new();
    for shape in shapes.filter(|shape| shape.source == Source::Pad) {
        let number = shape.pad.clone().unwrap_or_default();
        let reference = shape.reference.clone().unwrap_or_default();
        let bounds = outline_window(&shape.occupied);
        // Names sort by their numbers: R2 before R10, and pad 2 before 10.
        let key = (
            natural(&reference),
            format!("{number:>8}"),
            reference,
            number,
        );
        let entry = pads
            .entry(key)
            .or_insert_with(|| (shape.net.clone(), Vec::new(), bounds));
        if !entry.1.contains(&shape.layer) {
            entry.1.push(shape.layer.clone());
        }
        entry.2 = Window {
            x_min: entry.2.x_min.min(bounds.x_min),
            x_max: entry.2.x_max.max(bounds.x_max),
            y_min: entry.2.y_min.min(bounds.y_min),
            y_max: entry.2.y_max.max(bounds.y_max),
        };
    }
    pads.into_iter()
        .map(|((_, _, reference, number), (net, layers, bounds))| {
            let mut row = json!({
                "pad": number,
                "net": net,
                "layers": layers,
                "at": centre_json(bounds),
                "size": [round_mm(bounds.x_max - bounds.x_min), round_mm(bounds.y_max - bounds.y_min)],
            });
            if named {
                row["ref"] = json!(reference);
            }
            row
        })
        .collect()
}

/// The middle of `window` as `[x, y]`.
pub fn centre_json(window: Window) -> Value {
    let centre = window.center();
    json!([round_mm(centre.x), round_mm(centre.y)])
}

/// `window` as every command prints one.
pub fn window_json(window: Window) -> Value {
    json!({
        "xMin": round_mm(window.x_min),
        "xMax": round_mm(window.x_max),
        "yMin": round_mm(window.y_min),
        "yMax": round_mm(window.y_max),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::geometry::{rectangle, ClearanceClass, FootprintName, Point};

    fn shape(source: Source, layer: &str, name: Option<(&str, &str)>, net: Option<&str>) -> Shape {
        let x = if net == Some("GND") { 5.0 } else { 15.0 };
        let outline = rectangle(Point::new(x, 5.0), 1.0, 2.0);
        Shape {
            source,
            layer: layer.into(),
            reference: name.map(|(reference, _)| reference.into()),
            pad: name
                .filter(|_| source == Source::Pad)
                .map(|(_, pad)| pad.into()),
            net: net.map(str::to_string),
            width: None,
            blocks: source != Source::Graphic,
            clearance_class: ClearanceClass::None,
            clearance_mm: 0.0,
            mask_expansion_mm: 0.0,
            drill_length_mm: None,
            pad_form: None,
            text_height_mm: None,
            relief: None,
            own_clearance_mm: None,
            pad_nth: 0,
            inset: false,
            inward: false,
            occupied: outline.clone(),
            clearance: outline,
        }
    }

    fn board() -> BoardGeometry {
        BoardGeometry {
            copper_layers: vec!["F.Cu".into(), "B.Cu".into()],
            shapes: vec![
                shape(Source::Edge, "Edge.Cuts", None, None),
                shape(Source::Pad, "F.Cu", Some(("R10", "1")), Some("GND")),
                shape(Source::Pad, "F.Cu", Some(("R2", "10")), Some("GND")),
                shape(Source::Pad, "F.Cu", Some(("R2", "2")), Some("GND")),
                shape(Source::Pad, "B.Cu", Some(("R2", "2")), Some("GND")),
                shape(Source::Pad, "F.Cu", Some(("R2", "1")), Some("SIG")),
                shape(Source::Track, "F.Cu", None, Some("SIG")),
                shape(Source::Graphic, "F.SilkS", Some(("R2", "")), None),
            ],
            outer_copper_mm: None,
            inner_copper_mm: None,
            footprints: vec![
                FootprintName::named("R2", "R"),
                FootprintName::named("R10", "R"),
                FootprintName::named("H1", "Hole"),
            ],
            copper: Vec::new(),
            pours: Vec::new(),
            areas: Vec::new(),
            prints: Vec::new(),
            windows: Default::default(),
        }
    }

    fn names(names: &[&str]) -> Option<Vec<String>> {
        Some(names.iter().map(|name| name.to_string()).collect())
    }

    #[test]
    fn a_filter_returns_only_what_matches_every_key() {
        let board = board();
        let pick = |filter: ShapeFilter| select_shapes(&board, &filter).unwrap();
        assert_eq!(pick(ShapeFilter::default()).len(), board.shapes.len());
        let gnd = ShapeFilter {
            nets: names(&["GND"]),
            layers: names(&["F.Cu"]),
            ..Default::default()
        };
        assert_eq!(pick(gnd), [1, 2, 3], "without the board outline");
        let blocking = ShapeFilter {
            references: names(&["R2"]),
            blocks: Some(true),
            ..Default::default()
        };
        assert_eq!(pick(blocking), [2, 3, 4, 5]);
        let near = ShapeFilter {
            sources: names(&["pad", "track"]),
            window: Some(Window::square(15.0, 5.0, 2.0)),
            ..Default::default()
        };
        assert_eq!(pick(near), [5, 6]);
        // On the board, but with nothing to show.
        let bare = ShapeFilter {
            references: names(&["H1"]),
            ..Default::default()
        };
        assert!(pick(bare).is_empty());
    }

    #[test]
    fn a_name_the_board_does_not_have_is_refused() {
        let board = board();
        let refused = |filter: ShapeFilter| select_shapes(&board, &filter).unwrap_err().to_string();
        assert_eq!(
            refused(ShapeFilter {
                sources: names(&["pads"]),
                ..Default::default()
            }),
            "no source 'pads'; did you mean 'pad'?"
        );
        assert_eq!(
            refused(ShapeFilter {
                nets: names(&["GND", "sig"]),
                ..Default::default()
            }),
            "no net with copper 'sig'; did you mean 'SIG'?"
        );
        assert_eq!(
            refused(ShapeFilter {
                layers: names(&["F.Cuu"]),
                ..Default::default()
            }),
            "no layer 'F.Cuu'; did you mean 'F.Cu'?"
        );
        assert!(refused(ShapeFilter {
            references: names(&["R3"]),
            ..Default::default()
        })
        .starts_with("no footprint 'R3'"));
    }

    #[test]
    fn pads_of_a_net_are_one_row_each_in_natural_order() {
        let rows = net_pads(&board(), "GND").unwrap();
        let order: Vec<String> = rows
            .iter()
            .map(|row| {
                format!(
                    "{}.{}",
                    row["ref"].as_str().unwrap(),
                    row["pad"].as_str().unwrap()
                )
            })
            .collect();
        assert_eq!(order, ["R2.2", "R2.10", "R10.1"]);
        assert_eq!(rows[0]["layers"], json!(["F.Cu", "B.Cu"]));
        assert_eq!(rows[0]["at"], json!([5.0, 5.0]));
        assert_eq!(rows[0]["size"], json!([1.0, 2.0]));
    }

    #[test]
    fn one_pad_is_found_by_part_and_number() {
        let board = board();
        let pad = find_pad(&board, "R2", "1").unwrap();
        assert_eq!(pad["net"], "SIG");
        assert_eq!(pad["ref"], "R2");
        assert_eq!(
            find_pad(&board, "R2", "3").unwrap_err().to_string(),
            "no pad on R2 '3'; known: '1', '10', '2'"
        );
        assert!(find_pad(&board, "R3", "1").is_err());
    }

    #[test]
    fn a_shape_map_is_the_dump_entry_with_its_layer() {
        let map = shape_map(&board().shapes[1]).unwrap();
        assert_eq!(map["layer"], "F.Cu");
        assert_eq!(map["ref"], "R10");
        assert_eq!(map["occupied"]["kind"], "filled");
        assert!(map["clearance"].is_object());
    }
}
