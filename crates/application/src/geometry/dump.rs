use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{
    clip_outline, format_points, outline_window, sample_outline, union_window, BoardGeometry,
    Curve, GeometryError, Outline, PathOutline, Point, Shape, Source, Window,
};
use pcbcraft_domain::names::unknown;
use serde_json::{json, Map, Value};

#[derive(Debug, Clone)]
pub struct DumpOptions {
    pub all: bool,
    pub detailed: bool,
    pub precision: f64,
    /// Only shapes on these layers. Board outline and drills are always kept.
    pub layers: Option<Vec<String>>,
    /// Only shapes on these nets. The board outline is always kept.
    pub nets: Option<Vec<String>>,
}

impl Default for DumpOptions {
    fn default() -> Self {
        Self {
            all: false,
            detailed: false,
            precision: 0.01,
            layers: None,
            nets: None,
        }
    }
}

/// Output is rounded to a nanometre, which hides float noise like 59.70000000022958.
pub(crate) fn round_mm(value: f64) -> f64 {
    let rounded = (value * 1e6).round() / 1e6;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

pub struct DumpView<'a> {
    pub window: Window,
    pub shapes: Vec<&'a Shape>,
}

/// Shapes and frame that `dump` would emit for these options.
pub fn dump_view<'a>(
    board: &'a BoardGeometry,
    window: Option<Window>,
    options: &DumpOptions,
) -> Result<DumpView<'a>, GeometryError> {
    if options.detailed && !(options.precision > 0.0 && options.precision.is_finite()) {
        return Err(GeometryError::BadPrecision);
    }
    check_filters(board, options)?;
    let mut shapes = selected(board, window, options.all);
    if let Some(layers) = &options.layers {
        shapes.retain(|shape| {
            matches!(shape.source, Source::Edge | Source::Hole) || layers.contains(&shape.layer)
        });
    }
    if let Some(nets) = &options.nets {
        shapes.retain(|shape| {
            shape.source == Source::Edge || shape.net.as_ref().is_some_and(|net| nets.contains(net))
        });
    }
    let window = window.unwrap_or_else(|| union_window(&shapes));
    Ok(DumpView { window, shapes })
}

/// A `layer` or `net` filter naming something the board does not have would
/// leave only the outline, which reads as "nothing there". Refuse it instead.
fn check_filters(board: &BoardGeometry, options: &DumpOptions) -> Result<(), GeometryError> {
    let unmatched = |kind: &str, wanted: &[String], have: Vec<&str>| {
        wanted
            .iter()
            .find(|name| !have.contains(&name.as_str()))
            .map(|name| GeometryError::Unknown(unknown(kind, name, &have)))
    };
    if let Some(layers) = &options.layers {
        let mut have: Vec<&str> = board
            .shapes
            .iter()
            .map(|shape| shape.layer.as_str())
            .collect();
        have.extend(board.copper_layers.iter().map(String::as_str));
        if let Some(err) = unmatched("layer", layers, have) {
            return Err(err);
        }
    }
    if let Some(nets) = &options.nets {
        let have: Vec<&str> = board
            .shapes
            .iter()
            .filter_map(|shape| shape.net.as_deref())
            .collect();
        if let Some(err) = unmatched("net with copper", nets, have) {
            return Err(err);
        }
    }
    Ok(())
}

pub fn dump_json(
    board: &BoardGeometry,
    window: Option<Window>,
    options: &DumpOptions,
) -> Result<Value, GeometryError> {
    let view = dump_view(board, window, options)?;
    match window {
        // A zone fill can have tens of thousands of edges, so a window gets only its part.
        Some(window) => {
            let owned = clipped(&view.shapes, window);
            let shapes: Vec<&Shape> = owned.iter().collect();
            view_json(
                &DumpView {
                    window: view.window,
                    shapes,
                },
                options,
            )
        }
        None => view_json(&view, options),
    }
}

/// Margin around a window kept when clipping, so tests just past its edge stay exact.
const CLIP_MARGIN_MM: f64 = 1e-3;

/// Copies of `shapes` cut down to `window`. The area inside the window is unchanged.
pub(crate) fn clipped(shapes: &[&Shape], window: Window) -> Vec<Shape> {
    shapes
        .iter()
        .filter_map(|shape| {
            // Both outlines are cut to one window, grown by this shape's own
            // clearance, so copper whose halo reaches into the window is kept
            // with it. Cutting them to different windows would leave the two
            // outlines of one shape describing different objects.
            let grown = window.grown(CLIP_MARGIN_MM + shape.clearance_mm.max(0.0));
            let occupied = clip_outline(&shape.occupied, grown);
            if shape.inward {
                // Everything outside the outline blocks, so the halo is never cut;
                // `point_blocked` reads `clearance`, which stays whole.
                return Some(shape.with_outlines(
                    occupied.unwrap_or_else(|| shape.occupied.clone()),
                    shape.clearance.clone(),
                ));
            }
            let clearance = clip_outline(&shape.clearance, grown);
            if occupied.is_none() && clearance.is_none() {
                return None;
            }
            // A cut that keeps nothing means the outline lies outside the grown
            // window entirely. The uncut one is then the only truthful answer.
            Some(shape.with_outlines(
                occupied.unwrap_or_else(|| shape.occupied.clone()),
                clearance.unwrap_or_else(|| shape.clearance.clone()),
            ))
        })
        .collect()
}

/// JSON for a view that was already selected.
pub fn view_json(view: &DumpView<'_>, options: &DumpOptions) -> Result<Value, GeometryError> {
    let mut layers: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for shape in &view.shapes {
        layers
            .entry(shape.layer.clone())
            .or_default()
            .push(shape_json(shape, options)?);
    }
    Ok(json!({
        "unit": "mm",
        "window": {
            "xMin": round_mm(view.window.x_min),
            "xMax": round_mm(view.window.x_max),
            "yMin": round_mm(view.window.y_min),
            "yMax": round_mm(view.window.y_max),
        },
        "layers": layers,
    }))
}

/// Shapes that show in `window`. The board outline is always kept: it blocks
/// everything outside it, so a window wholly off the board still meets it.
pub(crate) fn selected(board: &BoardGeometry, window: Option<Window>, all: bool) -> Vec<&Shape> {
    board
        .shapes
        .iter()
        .enumerate()
        .filter(|(index, shape)| {
            (all || shape.blocks)
                && window.is_none_or(|window| shape.inward || board.shape_meets(*index, window))
        })
        .map(|(_, shape)| shape)
        .collect()
}

fn shape_json(shape: &Shape, options: &DumpOptions) -> Result<Value, GeometryError> {
    let mut object = Map::new();
    object.insert("source".into(), json!(shape.source.as_str()));
    if let Some(reference) = &shape.reference {
        object.insert("ref".into(), json!(reference));
    }
    if let Some(pad) = &shape.pad {
        object.insert("pad".into(), json!(pad));
    }
    if let Some(net) = &shape.net {
        object.insert("net".into(), json!(net));
    }
    if let Some(width) = shape.width {
        object.insert("width".into(), json!(round_mm(width)));
    }
    object.insert("occupied".into(), outline_json(&shape.occupied, options)?);
    if shape.blocks {
        object.insert("clearanceMm".into(), json!(round_mm(shape.clearance_mm)));
        object.insert("clearance".into(), outline_json(&shape.clearance, options)?);
        if shape.inward {
            object.insert("clearanceSide".into(), json!("inward"));
        }
    }
    Ok(Value::Object(object))
}

fn outline_json(outline: &Outline, options: &DumpOptions) -> Result<Value, GeometryError> {
    let mut value = match outline {
        Outline::Circle { center, radius } => json!({
            "kind": "circle",
            "center": [round_mm(center.x), round_mm(center.y)],
            "radius": round_mm(*radius),
        }),
        Outline::Path(path) => {
            let segments: Vec<Value> = path
                .segments
                .iter()
                .map(|curve| match curve {
                    Curve::Line { to } => {
                        json!({"kind": "line", "to": [round_mm(to.x), round_mm(to.y)]})
                    }
                    Curve::Arc { to, mid } => {
                        json!({
                            "kind": "arc",
                            "to": [round_mm(to.x), round_mm(to.y)],
                            "mid": [round_mm(mid.x), round_mm(mid.y)],
                        })
                    }
                })
                .collect();
            json!({
                "kind": "filled",
                "start": [round_mm(path.start.x), round_mm(path.start.y)],
                "segments": segments,
            })
        }
    };
    if options.detailed {
        let points = format_points(
            &sample_outline(outline, options.precision),
            options.precision,
        );
        value
            .as_object_mut()
            .expect("outline object")
            .insert("points".into(), json!(points));
    }
    Ok(value)
}

/// The outline that [`outline_json`] printed: `circle` or `filled`. `points`
/// is ignored, because the segments are exact.
pub fn outline_from_json(value: &Value) -> Result<Outline, GeometryError> {
    let bad = |text: &str| GeometryError::BadOutline(text.to_string());
    match value["kind"].as_str() {
        Some("circle") => Ok(Outline::Circle {
            // `centre` is how marks spell it; both are read.
            center: point_from_json(if value.get("center").is_some() {
                &value["center"]
            } else {
                &value["centre"]
            })?,
            radius: value["radius"]
                .as_f64()
                .ok_or_else(|| bad("a circle needs a radius"))?,
        }),
        Some("filled") => {
            let segments = value["segments"]
                .as_array()
                .ok_or_else(|| bad("a filled outline needs segments"))?
                .iter()
                .map(|segment| {
                    let to = point_from_json(&segment["to"])?;
                    match segment["kind"].as_str() {
                        Some("line") => Ok(Curve::Line { to }),
                        Some("arc") => Ok(Curve::Arc {
                            to,
                            mid: point_from_json(&segment["mid"])?,
                        }),
                        _ => Err(bad("a segment is a line or an arc")),
                    }
                })
                .collect::<Result<_, _>>()?;
            Ok(Outline::Path(PathOutline {
                start: point_from_json(&value["start"])?,
                segments,
            }))
        }
        _ => Err(bad("kind must be circle or filled")),
    }
}

/// `[x, y]` in millimetres, as the dump prints points.
/// A point as the dump prints it, `[x, y]`, or as `is-occupied` and
/// `get-distance-between` print it, `{"x": …, "y": …}`.
pub fn point_from_json(value: &Value) -> Result<Point, GeometryError> {
    let (x, y) = match value {
        Value::Array(pair) if pair.len() == 2 => (&pair[0], &pair[1]),
        Value::Object(map) if map.contains_key("x") && map.contains_key("y") => {
            (&map["x"], &map["y"])
        }
        _ => {
            return Err(GeometryError::BadOutline(
                "a point is [x, y] or {x, y}".into(),
            ))
        }
    };
    match (x.as_f64(), y.as_f64()) {
        (Some(x), Some(y)) => Ok(Point::new(x, y)),
        _ => Err(GeometryError::BadOutline(
            "a point is [x, y] numbers".into(),
        )),
    }
}

/// Shapes that belong to one footprint, with a window around their occupied outlines.
pub fn symbol_view<'a>(
    board: &'a BoardGeometry,
    reference: &str,
) -> Result<(Window, Vec<&'a Shape>), GeometryError> {
    let shapes: Vec<&Shape> = board
        .shapes
        .iter()
        .filter(|shape| shape.reference.as_deref() == Some(reference))
        .collect();
    let window = pcbcraft_domain::geometry::occupied_window(&shapes)
        .ok_or_else(|| board.no_symbol(reference))?;
    Ok((window, shapes))
}

/// One footprint: where it is, how it is turned, which face, its courtyard
/// box, and a table of its pads. `outlines` adds every shape, as the dump
/// prints them, under `layers`.
pub fn find_symbol(
    board: &BoardGeometry,
    reference: &str,
    outlines: bool,
) -> Result<Value, GeometryError> {
    let (window, shapes) = symbol_view(board, reference)?;
    let mut value = json!({
        "unit": "mm",
        "reference": reference,
        "window": window_json(window),
    });
    let object = value.as_object_mut().expect("object");
    if let Some(footprint) = board
        .footprints
        .iter()
        .find(|footprint| footprint.reference == reference)
    {
        object.insert("footprint".into(), json!(footprint.name));
        object.insert("value".into(), json!(footprint.value));
        object.insert(
            "at".into(),
            json!([round_mm(footprint.at.x), round_mm(footprint.at.y)]),
        );
        object.insert("rotation".into(), json!(round_mm(footprint.rotation)));
        object.insert(
            "side".into(),
            json!(if footprint.back { "back" } else { "front" }),
        );
    }
    let yard: Vec<&Shape> = shapes
        .iter()
        .copied()
        .filter(|shape| shape.source == Source::Courtyard)
        .collect();
    if let Some(courtyard) = pcbcraft_domain::geometry::occupied_window(&yard) {
        object.insert("courtyard".into(), window_json(courtyard));
    }
    object.insert("pads".into(), Value::Array(pad_table(&shapes)));
    if outlines {
        let mut layers: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for shape in shapes {
            layers
                .entry(shape.layer.clone())
                .or_default()
                .push(shape_json(shape, &DumpOptions::default())?);
        }
        object.insert("layers".into(), json!(layers));
    }
    Ok(value)
}

fn window_json(window: Window) -> Value {
    json!({
        "xMin": round_mm(window.x_min),
        "xMax": round_mm(window.x_max),
        "yMin": round_mm(window.y_min),
        "yMax": round_mm(window.y_max),
    })
}

/// One row per pad number: its net, copper layers, centre, and size. The
/// centre and size are of the copper's bounding box.
fn pad_table(shapes: &[&Shape]) -> Vec<Value> {
    /// Net, copper layers, and the copper's box of one pad number.
    type PadRow = (Option<String>, Vec<String>, Window);
    let mut pads: BTreeMap<(String, String), PadRow> = BTreeMap::new();
    for shape in shapes.iter().filter(|shape| shape.source == Source::Pad) {
        let number = shape.pad.clone().unwrap_or_default();
        let bounds = outline_window(&shape.occupied);
        // Numbers sort as numbers: 2 before 10.
        let key = (format!("{:>8}", number), number);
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
        .map(|((_, number), (net, layers, bounds))| {
            json!({
                "pad": number,
                "net": net,
                "layers": layers,
                "at": [
                    round_mm((bounds.x_min + bounds.x_max) / 2.0),
                    round_mm((bounds.y_min + bounds.y_max) / 2.0)
                ],
                "size": [round_mm(bounds.x_max - bounds.x_min), round_mm(bounds.y_max - bounds.y_min)],
            })
        })
        .collect()
}

/// `value` with the layer, kind, part, pad and net of `shape`.
pub(crate) fn described(mut value: Value, shape: &Shape) -> Value {
    let object = value.as_object_mut().expect("object");
    object.insert("layer".into(), json!(shape.layer));
    object.insert("source".into(), json!(shape.source.as_str()));
    if let Some(reference) = &shape.reference {
        object.insert("ref".into(), json!(reference));
    }
    if let Some(pad) = &shape.pad {
        object.insert("pad".into(), json!(pad));
    }
    if let Some(net) = &shape.net {
        object.insert("net".into(), json!(net));
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::geometry::{
        apply_clearance, contains, stadium, BoardGeometry, ClearanceClass, ClearanceRules,
        NetClass, Point, Shape, Source,
    };

    use crate::geometry::occupied_json;
    use crate::geometry::OccupiedOptions;

    #[test]
    fn a_net_filter_keeps_that_net_and_the_board_outline() {
        let board = track_board();
        let options = DumpOptions {
            nets: Some(vec!["GND".into()]),
            ..DumpOptions::default()
        };
        let view = dump_view(&board, None, &options).unwrap();
        assert!(!view.shapes.is_empty());
        assert!(view
            .shapes
            .iter()
            .all(|shape| shape.source == Source::Edge || shape.net.as_deref() == Some("GND")));
        let none = DumpOptions {
            nets: Some(vec!["VBUS".into()]),
            ..DumpOptions::default()
        };
        let err = dump_view(&board, None, &none)
            .err()
            .expect("VBUS has no copper");
        assert!(
            err.to_string().starts_with("no net with copper 'VBUS'"),
            "{err}"
        );
        let typo = DumpOptions {
            layers: Some(vec!["F.Cuu".into()]),
            ..DumpOptions::default()
        };
        let err = dump_view(&board, None, &typo).err().expect("no such layer");
        assert_eq!(err.to_string(), "no layer 'F.Cuu'; did you mean 'F.Cu'?");
    }

    #[test]
    fn an_outline_reads_back_from_its_json() {
        let options = DumpOptions {
            all: false,
            detailed: true,
            precision: 0.01,
            layers: None,
            nets: None,
        };
        let arc = Outline::Path(PathOutline {
            start: Point::new(0.0, 0.0),
            segments: vec![
                Curve::Line {
                    to: Point::new(2.0, 0.0),
                },
                Curve::Arc {
                    to: Point::new(2.0, 2.0),
                    mid: Point::new(3.0, 1.0),
                },
                Curve::Line {
                    to: Point::new(0.0, 0.0),
                },
            ],
        });
        let circle = Outline::Circle {
            center: Point::new(1.5, -2.0),
            radius: 0.25,
        };
        for outline in [arc, circle] {
            let value = outline_json(&outline, &options).unwrap();
            assert_eq!(outline_from_json(&value).unwrap(), outline);
        }
        assert!(outline_from_json(&json!({"kind": "square"})).is_err());
        assert!(outline_from_json(&json!({"kind": "circle", "center": [1], "radius": 1})).is_err());
    }

    fn track_board() -> BoardGeometry {
        let mut board = BoardGeometry {
            windows: Default::default(),
            copper_layers: vec!["F.Cu".into(), "B.Cu".into()],
            outer_copper_mm: None,
            inner_copper_mm: None,
            footprints: Vec::new(),
            shapes: vec![
                Shape {
                    source: Source::Track,
                    layer: "F.Cu".into(),
                    reference: None,
                    pad: None,
                    net: Some("GND".into()),
                    width: Some(0.25),
                    blocks: true,
                    clearance_class: ClearanceClass::Copper {
                        net: Some("GND".into()),
                    },
                    clearance_mm: 0.0,
                    mask_expansion_mm: 0.0,
                    drill_length_mm: None,
                    pad_form: None,
                    text_height_mm: None,
                    inset: false,
                    inward: false,
                    occupied: stadium(Point::new(0.0, 0.0), Point::new(10.0, 0.0), 0.25),
                    clearance: stadium(Point::new(0.0, 0.0), Point::new(10.0, 0.0), 0.25),
                },
                Shape {
                    source: Source::Graphic,
                    layer: "F.SilkS".into(),
                    reference: Some("R1".into()),
                    pad: None,
                    net: None,
                    width: Some(0.1),
                    blocks: false,
                    clearance_class: ClearanceClass::None,
                    clearance_mm: 0.0,
                    mask_expansion_mm: 0.0,
                    drill_length_mm: None,
                    pad_form: None,
                    text_height_mm: None,
                    inset: false,
                    inward: false,
                    occupied: stadium(Point::new(0.0, 2.0), Point::new(1.0, 2.0), 0.1),
                    clearance: stadium(Point::new(0.0, 2.0), Point::new(1.0, 2.0), 0.1),
                },
            ],
        };
        apply_clearance(
            &mut board,
            &ClearanceRules {
                min_clearance: 0.15,
                min_hole_clearance: 0.25,
                min_copper_edge_clearance: 0.5,
                classes: vec![NetClass {
                    name: "Default".into(),
                    clearance: Some(0.15),
                    priority: 1,
                    ..Default::default()
                }],
                patterns: Vec::new(),
                ..Default::default()
            },
        );
        board
    }

    #[test]
    fn an_allowed_only_keepout_shows_up_only_with_all() {
        let mut board = track_board();
        let mut keepout = board.shapes[0].clone();
        keepout.source = Source::Keepout;
        keepout.blocks = false;
        keepout.net = None;
        keepout.clearance_class = ClearanceClass::None;
        board.shapes.push(keepout);
        board.windows = Default::default();
        let keepouts = |all: bool| {
            super::selected(&board, None, all)
                .iter()
                .filter(|shape| shape.source == Source::Keepout)
                .count()
        };
        assert_eq!(keepouts(false), 0);
        assert_eq!(keepouts(true), 1);
    }

    #[test]
    fn silk_is_hidden_until_all_and_points_need_detailed() {
        let board = track_board();
        let window = Window {
            x_min: 0.0,
            x_max: 10.0,
            y_min: -1.0,
            y_max: 3.0,
        };
        let plain = dump_json(&board, Some(window), &DumpOptions::default()).unwrap();
        let text = plain.to_string();
        assert!(!text.contains("F.SilkS"));
        assert!(!text.contains("points"));
        let detailed = dump_json(
            &board,
            Some(window),
            &DumpOptions {
                all: true,
                detailed: true,
                precision: 0.01,
                layers: None,
                nets: None,
            },
        )
        .unwrap();
        let text = detailed.to_string();
        assert!(text.contains("F.SilkS"));
        assert!(text.contains("points"));
        assert!(text.contains('x'));
    }

    #[test]
    fn a_point_in_the_clearance_is_occupied_toward_the_copper() {
        let board = track_board();
        let report = occupied_json(
            &board,
            Point::new(5.0, 0.2),
            OccupiedOptions {
                size: 10.0,
                ..OccupiedOptions::default()
            },
        )
        .unwrap();
        assert_eq!(report["occupied"], json!(true));
        assert_eq!(report["free"]["up"]["mm"], json!(0.0));
        let clear =
            occupied_json(&board, Point::new(5.0, 1.0), OccupiedOptions::default()).unwrap();
        assert_eq!(clear["occupied"], json!(false));
        let down = clear["free"]["up"]["mm"].as_f64().unwrap();
        assert!((down - 0.725).abs() < 1e-3, "{down}");
        assert_eq!(clear["free"]["up"]["source"], json!("track"));
        assert_eq!(clear["free"]["down"]["limitedByWindow"], json!(true));
        assert_eq!(clear["free"]["down"]["mm"], json!(5.0));
    }

    /// A shape can reach a window with its halo while its copper stays outside.
    /// Both outlines must still describe that one object, or the caller reads a
    /// zero-area `occupied` parked at the corner of the window.
    #[test]
    fn a_shape_seen_only_through_its_halo_keeps_its_real_copper() {
        let board = track_board();
        // The band above the copper: the track occupies y -0.125..0.125, so only
        // its 0.15 mm halo crosses into this window.
        let window = Window {
            x_min: 2.0,
            x_max: 4.0,
            y_min: 0.15,
            y_max: 0.26,
        };
        let view = dump_view(&board, Some(window), &DumpOptions::default()).unwrap();
        let cut = clipped(&view.shapes, window);
        let track = cut
            .iter()
            .find(|shape| shape.source == Source::Track)
            .expect("the halo reaches into the window");
        assert!(
            contains(&track.occupied, Point::new(3.0, 0.0)),
            "the copper under the window is gone: {:?}",
            track.occupied
        );
        assert!(contains(&track.clearance, Point::new(3.0, 0.2)));
    }

    #[test]
    fn a_step_that_is_not_a_positive_number_is_rejected() {
        let board = track_board();
        for precision in [0.0, -0.01, f64::NAN, f64::INFINITY] {
            let options = DumpOptions {
                all: false,
                detailed: true,
                precision,
                layers: None,
                nets: None,
            };
            assert!(
                matches!(
                    dump_json(&board, None, &options),
                    Err(GeometryError::BadPrecision)
                ),
                "{precision} must not reach the formatter"
            );
        }
        // Without --detailed the step is never used, so it is not checked.
        assert!(dump_json(
            &board,
            None,
            &DumpOptions {
                all: false,
                detailed: false,
                precision: f64::NAN,
                layers: None,
                nets: None,
            }
        )
        .is_ok());
    }

    #[test]
    fn omitting_the_window_keeps_shapes_outside_a_small_span() {
        let board = track_board();
        let whole = dump_json(&board, None, &DumpOptions::default()).unwrap();
        assert!(!whole["layers"]["F.Cu"].as_array().unwrap().is_empty());
        let cropped = dump_json(
            &board,
            Some(Window {
                x_min: 100.0,
                x_max: 110.0,
                y_min: 100.0,
                y_max: 110.0,
            }),
            &DumpOptions::default(),
        )
        .unwrap();
        assert!(cropped["layers"].as_object().unwrap().is_empty());
    }

    #[test]
    fn find_symbol_keeps_one_footprint_and_ignores_its_clearance_halo() {
        let board = BoardGeometry {
            copper_layers: vec!["F.Cu".into()],
            outer_copper_mm: None,
            inner_copper_mm: None,
            footprints: Vec::new(),
            shapes: vec![
                Shape {
                    source: Source::Pad,
                    layer: "F.Cu".into(),
                    reference: Some("J1".into()),
                    pad: Some("1".into()),
                    net: None,
                    width: None,
                    blocks: true,
                    clearance_class: ClearanceClass::None,
                    clearance_mm: 1.0,
                    mask_expansion_mm: 0.0,
                    drill_length_mm: None,
                    pad_form: None,
                    text_height_mm: None,
                    inset: false,
                    inward: false,
                    occupied: Outline::Circle {
                        center: Point::new(5.0, 2.0),
                        radius: 1.0,
                    },
                    clearance: Outline::Circle {
                        center: Point::new(5.0, 2.0),
                        radius: 4.0,
                    },
                },
                Shape {
                    source: Source::Pad,
                    layer: "F.Cu".into(),
                    reference: Some("R1".into()),
                    pad: Some("1".into()),
                    net: None,
                    width: None,
                    blocks: true,
                    clearance_class: ClearanceClass::None,
                    clearance_mm: 0.0,
                    mask_expansion_mm: 0.0,
                    drill_length_mm: None,
                    pad_form: None,
                    text_height_mm: None,
                    inset: false,
                    inward: false,
                    occupied: Outline::Circle {
                        center: Point::new(0.0, 0.0),
                        radius: 1.0,
                    },
                    clearance: Outline::Circle {
                        center: Point::new(0.0, 0.0),
                        radius: 1.0,
                    },
                },
            ],
            windows: Default::default(),
        };
        let value = find_symbol(&board, "J1", false).unwrap();
        assert_eq!(value["reference"], "J1");
        assert!((value["window"]["xMin"].as_f64().unwrap() - 4.0).abs() < 1e-9);
        assert!((value["window"]["xMax"].as_f64().unwrap() - 6.0).abs() < 1e-9);
        assert!(value.get("layers").is_none());
        let full = find_symbol(&board, "J1", true).unwrap();
        let pads = full["layers"]["F.Cu"].as_array().unwrap();
        assert_eq!(pads.len(), 1);
        assert_eq!(pads[0]["ref"], "J1");
        let err = find_symbol(&board, "j1", false).unwrap_err();
        assert_eq!(err.to_string(), "no footprint 'j1'; did you mean 'J1'?");
    }

    #[test]
    fn output_is_rounded_to_a_nanometre_and_layers_filter_occupancy() {
        assert_eq!(round_mm(59.70000000022958), 59.7);
        assert_eq!(round_mm(-1e-9), 0.0);
        let board = track_board();
        let at = Point::new(5.0, 0.2);
        let all = occupied_json(&board, at, OccupiedOptions::default()).unwrap();
        assert_eq!(all["occupied"], json!(true));
        let other = occupied_json(
            &board,
            at,
            OccupiedOptions {
                layers: Some(vec!["B.Cu".into()]),
                ..OccupiedOptions::default()
            },
        )
        .unwrap();
        assert_eq!(other["occupied"], json!(false));
        let same = occupied_json(
            &board,
            at,
            OccupiedOptions {
                layers: Some(vec!["F.Cu".into()]),
                ..OccupiedOptions::default()
            },
        )
        .unwrap();
        assert_eq!(same["occupied"], json!(true));
    }

    #[test]
    fn a_windowed_dump_keeps_only_the_window_part_of_a_big_zone() {
        let mut board = track_board();
        let ring: Vec<Point> = (0..400)
            .map(|index| {
                let angle = std::f64::consts::TAU * index as f64 / 400.0;
                Point::new(100.0 * angle.cos(), 100.0 * angle.sin())
            })
            .collect();
        let mut zone = board.shapes[0].clone();
        zone.source = Source::Zone;
        zone.width = None;
        zone.occupied = pcbcraft_domain::geometry::polygon(&ring);
        zone.clearance = zone.occupied.clone();
        board.shapes.push(zone);
        let window = Window {
            x_min: -5.0,
            x_max: 5.0,
            y_min: -5.0,
            y_max: 5.0,
        };
        let text = dump_json(&board, Some(window), &DumpOptions::default())
            .unwrap()
            .to_string();
        assert!(text.len() < 5_000, "{}", text.len());
        let whole = dump_json(&board, None, &DumpOptions::default())
            .unwrap()
            .to_string();
        assert!(whole.len() > 20_000);
        let report =
            occupied_json(&board, Point::new(0.0, 3.0), OccupiedOptions::default()).unwrap();
        assert_eq!(report["occupied"], json!(true));
        assert!(report.get("nearby").is_none());
        assert_eq!(report["blockedBy"][0]["source"], json!("zone"));
        let with_nearby = occupied_json(
            &board,
            Point::new(0.0, 3.0),
            OccupiedOptions {
                nearby: true,
                ..OccupiedOptions::default()
            },
        )
        .unwrap();
        assert!(with_nearby["nearby"]["layers"].is_object());
    }
}
