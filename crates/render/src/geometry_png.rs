//! Raster picture of the same shapes `geometry dump` prints as JSON.
//!
//! Each layer is painted opaque into its own buffer, so overlapping shapes of
//! one layer merge into a single area, and the merged area gets a thin dark
//! outline. The layers are then laid over each other with a fixed opacity, from
//! the back of the board to the front.

use std::collections::BTreeMap;

use anyhow::{bail, Result};
use pcbcraft_domain::geometry::{
    sample_outline, Outline, PixelFrame, Point, Shape, Source, Window,
};
use pcbcraft_domain::overlay::Rgba;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform};

/// Longest side of a saved picture in pixels.
pub const MAX_SIDE: u32 = 4096;
/// Small windows are enlarged up to this density.
const MAX_PIXELS_PER_MM: f64 = 200.0;
/// The picture shows this much of the board around the window on each side.
pub const PICTURE_MARGIN_MM: f64 = 1.0;
/// Arcs are flattened to within this many pixels of the true curve.
const CURVE_TOLERANCE_PX: f64 = 0.1;
/// Clearance halos are laid over the picture at this opacity.
const HALO_OPACITY: f32 = 0.27;
/// Zones are painted at this fraction of their layer's opacity.
const ZONE_OPACITY: f32 = 0.6;
/// `--detailed` samples closer than this to the previous dot are skipped.
const DOT_SPACING_PX: f32 = 4.0;
const DOT_RADIUS_PX: f32 = 1.2;
/// Around the copper of a layer whose shapes have colours of their own.
const MANY_COLORS_RIM: (u8, u8, u8) = (60, 60, 60);

/// The colour of a shape instead of that of its layer.
pub type ShapeColor<'a> = &'a dyn Fn(&Shape) -> Option<Rgba>;

/// Draws `shapes` over `window` plus [`PICTURE_MARGIN_MM`] on each side, and
/// returns the PNG with the frame that maps board millimetres to its pixels.
/// Callers should select shapes against `window.grown(PICTURE_MARGIN_MM)`, or
/// a large zone shows its cut-outs for items that were left out. With `colors`
/// clearances are left out, because nothing would say whose they are.
pub fn geometry_png(
    shapes: &[&Shape],
    window: Window,
    detailed: bool,
    precision: f64,
    max_side: u32,
    colors: Option<ShapeColor>,
) -> Result<(Vec<u8>, PixelFrame)> {
    if detailed && !(precision > 0.0 && precision.is_finite()) {
        bail!("detailed precision must be a positive number of millimetres");
    }
    let frame = frame(window, max_side);
    let dots = detailed.then_some(precision);
    Ok((draw(shapes, &frame, dots, colors)?, frame))
}

/// `dots` is how far samples of the outlines are from each other.
fn draw(
    shapes: &[&Shape],
    frame: &PixelFrame,
    dots: Option<f64>,
    colors: Option<ShapeColor>,
) -> Result<Vec<u8>> {
    let mut pixmap = new_pixmap(frame)?;
    pixmap.fill(Color::WHITE);
    let mut scratch = new_pixmap(frame)?;

    let mut layers: BTreeMap<(LayerOrder, &str), Vec<&Shape>> = BTreeMap::new();
    for shape in shapes.iter().filter(|shape| !stroke_only(shape.source)) {
        layers
            .entry((layer_order(&shape.layer), shape.layer.as_str()))
            .or_default()
            .push(shape);
    }
    for ((_, layer), members) in &layers {
        let rgb = layer_color(layer);
        let halos: Vec<&Outline> = members
            .iter()
            .filter(|shape| shape.blocks && colors.is_none())
            .map(|shape| &shape.clearance)
            .collect();
        if !halos.is_empty() {
            scratch.fill(Color::TRANSPARENT);
            for outline in halos {
                fill_outline(&mut scratch, frame, outline, rgb);
            }
            composite(&mut pixmap, &scratch, HALO_OPACITY);
        }
        // Zones go under the rest of the layer at a lower opacity, as in pcbnew,
        // so tracks and pads inside a pour of their own layer stay visible.
        let (zones, rest): (Vec<&Shape>, Vec<&Shape>) = members
            .iter()
            .copied()
            .partition(|shape| shape.is_area_of_net());
        for (part, opacity) in [
            (zones, layer_opacity(layer) * ZONE_OPACITY),
            (rest, layer_opacity(layer)),
        ] {
            if part.is_empty() {
                continue;
            }
            scratch.fill(Color::TRANSPARENT);
            let color = |shape| colors.and_then(|own| own(shape));
            let color = |shape| color(shape).map_or(rgb, |own| (own.0, own.1, own.2));
            for shape in part {
                fill_outline(&mut scratch, frame, &shape.occupied, color(shape));
            }
            let rim = colors.map_or(darker(rgb), |_| MANY_COLORS_RIM);
            outline_edges(&mut scratch, rim);
            composite(&mut pixmap, &scratch, opacity);
        }
    }

    let mut strokes: Vec<&Shape> = shapes
        .iter()
        .copied()
        .filter(|shape| stroke_only(shape.source))
        .collect();
    strokes.sort_by_key(|shape| stroke_rank(shape.source));
    for shape in strokes {
        stroke_outline(&mut pixmap, frame, shape);
    }

    if let Some(precision) = dots {
        let mut dots = PathBuilder::new();
        for shape in shapes {
            push_samples(
                &mut dots,
                frame,
                &sample_outline(&shape.occupied, precision),
            );
        }
        paint_dots(&mut pixmap, dots);
    }
    encode(&pixmap)
}

fn new_pixmap(frame: &PixelFrame) -> Result<Pixmap> {
    Pixmap::new(frame.width, frame.height)
        .ok_or_else(|| anyhow::anyhow!("cannot allocate a {}x{} image", frame.width, frame.height))
}

fn frame(window: Window, max_side: u32) -> PixelFrame {
    PixelFrame::fit(
        window,
        PICTURE_MARGIN_MM,
        f64::from(max_side),
        MAX_PIXELS_PER_MM,
    )
}

/// Paint order of filled layers, back of the board first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum LayerOrder {
    BackGraphics,
    BackCopper,
    /// Deeper layers have larger numbers and are painted first.
    Inner(std::cmp::Reverse<u32>),
    FrontCopper,
    FrontGraphics,
    Other,
    Drill,
}

fn layer_order(layer: &str) -> LayerOrder {
    match layer {
        "B.Cu" => LayerOrder::BackCopper,
        "F.Cu" => LayerOrder::FrontCopper,
        "drill" => LayerOrder::Drill,
        _ => {
            if let Some(index) = inner_index(layer) {
                LayerOrder::Inner(std::cmp::Reverse(index))
            } else if layer.starts_with("B.") {
                LayerOrder::BackGraphics
            } else if layer.starts_with("F.") {
                LayerOrder::FrontGraphics
            } else {
                LayerOrder::Other
            }
        }
    }
}

fn inner_index(layer: &str) -> Option<u32> {
    layer.strip_prefix("In")?.strip_suffix(".Cu")?.parse().ok()
}

fn layer_opacity(layer: &str) -> f32 {
    match layer_order(layer) {
        LayerOrder::FrontCopper | LayerOrder::BackCopper => 0.85,
        LayerOrder::Inner(_) => 0.5,
        LayerOrder::Drill => 1.0,
        _ => 0.7,
    }
}

fn stroke_rank(source: Source) -> u8 {
    match source {
        Source::Keepout => 0,
        Source::Courtyard => 1,
        _ => 2,
    }
}

fn stroke_only(source: Source) -> bool {
    matches!(source, Source::Edge | Source::Courtyard | Source::Keepout)
}

/// Stroke width in millimetres, never thinner than one pixel.
fn stroke_width_px(source: Source, scale: f64) -> f32 {
    let (mm, min_px) = match source {
        Source::Edge => (0.1, 1.5),
        Source::Keepout => (0.1, 1.0),
        _ => (0.05, 1.0),
    };
    (mm * scale).max(min_px) as f32
}

const INNER_COLORS: [(u8, u8, u8); 4] = [
    (210, 130, 40),
    (130, 70, 170),
    (40, 140, 170),
    (150, 110, 60),
];

fn layer_color(layer: &str) -> (u8, u8, u8) {
    match layer {
        "F.Cu" => (180, 40, 40),
        "B.Cu" => (40, 140, 60),
        "drill" => (0, 0, 0),
        "Edge.Cuts" => (220, 180, 0),
        "F.SilkS" => (180, 150, 30),
        "B.SilkS" => (70, 70, 120),
        "F.Mask" => (0, 110, 70),
        "B.Mask" => (0, 80, 90),
        "F.Paste" | "B.Paste" => (150, 150, 150),
        "F.Fab" | "B.Fab" => (110, 110, 130),
        "F.CrtYd" => (200, 0, 200),
        "B.CrtYd" => (0, 150, 190),
        other => match inner_index(other) {
            Some(index) => INNER_COLORS[(index.max(1) as usize - 1) % INNER_COLORS.len()],
            None => (100, 100, 100),
        },
    }
}

fn darker(rgb: (u8, u8, u8)) -> (u8, u8, u8) {
    (rgb.0 / 2, rgb.1 / 2, rgb.2 / 2)
}

pub(crate) fn outline_path(frame: &PixelFrame, outline: &Outline) -> Option<tiny_skia::Path> {
    let mut path = PathBuilder::new();
    match outline {
        Outline::Circle { center, radius } => {
            let (x, y) = to_px(frame, *center);
            path.push_circle(x, y, (*radius * frame.px_per_mm) as f32);
        }
        Outline::Path(_) => {
            let tolerance = CURVE_TOLERANCE_PX / frame.px_per_mm;
            let points = sample_outline(outline, tolerance);
            if points.len() < 2 {
                return None;
            }
            let (x, y) = to_px(frame, points[0]);
            path.move_to(x, y);
            for point in points.iter().skip(1) {
                let (x, y) = to_px(frame, *point);
                path.line_to(x, y);
            }
            // Every outline is a closed area, stroked or filled.
            path.close();
        }
    }
    path.finish()
}

fn fill_outline(pixmap: &mut Pixmap, frame: &PixelFrame, outline: &Outline, rgb: (u8, u8, u8)) {
    let Some(path) = outline_path(frame, outline) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(rgb.0, rgb.1, rgb.2, 255));
    paint.anti_alias = true;
    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

fn stroke_outline(pixmap: &mut Pixmap, frame: &PixelFrame, shape: &Shape) {
    let Some(path) = outline_path(frame, &shape.occupied) else {
        return;
    };
    let rgb = layer_color(&shape.layer);
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(rgb.0, rgb.1, rgb.2, 255));
    paint.anti_alias = true;
    let stroke = Stroke {
        width: stroke_width_px(shape.source, frame.px_per_mm),
        ..Stroke::default()
    };
    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

fn composite(target: &mut Pixmap, layer: &Pixmap, opacity: f32) {
    let paint = PixmapPaint {
        opacity,
        ..PixmapPaint::default()
    };
    target.draw_pixmap(0, 0, layer.as_ref(), &paint, Transform::identity(), None);
}

/// Darkens the rim of the painted area of a layer.
///
/// A pixel is on the rim as far as it is more covered than its least covered
/// neighbour, so the line follows anti-aliased curves and straight edges alike,
/// and the seams between overlapping shapes of one layer stay invisible.
fn outline_edges(layer: &mut Pixmap, dark: (u8, u8, u8)) {
    let width = layer.width() as usize;
    let height = layer.height() as usize;
    let data = layer.data_mut();
    let alpha: Vec<u8> = data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[3])
        .collect();
    for y in 0..height {
        for x in 0..width {
            let index = y * width + x;
            let own = alpha[index];
            if own == 0 {
                continue;
            }
            let mut least = own;
            if x > 0 {
                least = least.min(alpha[index - 1]);
            }
            if x + 1 < width {
                least = least.min(alpha[index + 1]);
            }
            if y > 0 {
                least = least.min(alpha[index - width]);
            }
            if y + 1 < height {
                least = least.min(alpha[index + width]);
            }
            if least == own {
                continue;
            }
            let weight = f32::from(own - least) / 255.0;
            let coverage = f32::from(own) / 255.0;
            let pixel = &mut data[index * 4..index * 4 + 4];
            for (channel, target) in pixel.iter_mut().take(3).zip([dark.0, dark.1, dark.2]) {
                let straight = f32::from(*channel) / coverage;
                let mixed = straight + (f32::from(target) - straight) * weight;
                *channel = (mixed * coverage).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Adds `--detailed` sample dots, skipping those that would crowd the previous
/// one, and returns how many were added.
fn push_samples(dots: &mut PathBuilder, frame: &PixelFrame, samples: &[Point]) -> usize {
    let mut added = 0;
    let mut last: Option<(f32, f32)> = None;
    for point in samples {
        let (x, y) = to_px(frame, *point);
        if let Some((lx, ly)) = last {
            if (x - lx).hypot(y - ly) < DOT_SPACING_PX {
                continue;
            }
        }
        last = Some((x, y));
        let reach = DOT_RADIUS_PX;
        if x < -reach
            || y < -reach
            || x > frame.width as f32 + reach
            || y > frame.height as f32 + reach
        {
            continue;
        }
        dots.push_circle(x, y, DOT_RADIUS_PX);
        added += 1;
    }
    added
}

/// Fills every sample dot in one pass instead of one fill per dot.
fn paint_dots(pixmap: &mut Pixmap, dots: PathBuilder) {
    let Some(path) = dots.finish() else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(20, 20, 20, 255));
    paint.anti_alias = true;
    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

fn to_px(frame: &PixelFrame, point: Point) -> (f32, f32) {
    let (x, y) = frame.to_px(point);
    (x as f32, y as f32)
}

pub(crate) fn encode(pixmap: &Pixmap) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, pixmap.width(), pixmap.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&straight_alpha(pixmap.data()))?;
    drop(writer);
    Ok(bytes)
}

fn straight_alpha(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for pixel in data.as_chunks::<4>().0 {
        let alpha = pixel[3];
        if alpha == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let scale = 255.0 / f32::from(alpha);
        out.push(((f32::from(pixel[0]) * scale).round() as u16).min(255) as u8);
        out.push(((f32::from(pixel[1]) * scale).round() as u16).min(255) as u8);
        out.push(((f32::from(pixel[2]) * scale).round() as u16).min(255) as u8);
        out.push(alpha);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::geometry::{ClearanceClass, Curve, PathOutline, Point, Shape, Source};

    fn rect(layer: &str, source: Source) -> Shape {
        Shape {
            source,
            layer: layer.into(),
            reference: None,
            pad: None,
            net: None,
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
            occupied: Outline::Path(PathOutline {
                start: Point::new(0.0, 0.0),
                segments: vec![
                    Curve::Line {
                        to: Point::new(10.0, 0.0),
                    },
                    Curve::Line {
                        to: Point::new(10.0, 10.0),
                    },
                    Curve::Line {
                        to: Point::new(0.0, 10.0),
                    },
                    Curve::Line {
                        to: Point::new(0.0, 0.0),
                    },
                ],
            }),
            clearance: Outline::Path(PathOutline {
                start: Point::new(0.0, 0.0),
                segments: vec![
                    Curve::Line {
                        to: Point::new(10.0, 0.0),
                    },
                    Curve::Line {
                        to: Point::new(10.0, 10.0),
                    },
                    Curve::Line {
                        to: Point::new(0.0, 10.0),
                    },
                    Curve::Line {
                        to: Point::new(0.0, 0.0),
                    },
                ],
            }),
        }
    }

    fn circle() -> Shape {
        Shape {
            source: Source::Pad,
            layer: "F.Cu".into(),
            reference: None,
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
            relief: None,
            own_clearance_mm: None,
            pad_nth: 0,
            inset: false,
            inward: false,
            occupied: Outline::Circle {
                center: Point::new(20.0, 5.0),
                radius: 2.0,
            },
            clearance: Outline::Circle {
                center: Point::new(20.0, 5.0),
                radius: 2.0,
            },
        }
    }

    fn decode(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut buffer = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buffer).unwrap();
        buffer.truncate(info.buffer_size());
        (info.width, info.height, buffer)
    }

    fn square(layer: &str, source: Source, from: f64, to: f64) -> Shape {
        let outline = Outline::Path(PathOutline {
            start: Point::new(from, from),
            segments: vec![
                Curve::Line {
                    to: Point::new(to, from),
                },
                Curve::Line {
                    to: Point::new(to, to),
                },
                Curve::Line {
                    to: Point::new(from, to),
                },
                Curve::Line {
                    to: Point::new(from, from),
                },
            ],
        });
        Shape {
            occupied: outline.clone(),
            clearance: outline,
            ..rect(layer, source)
        }
    }

    /// The real frame enlarges small windows to 200 px/mm, which is slow to
    /// test in a debug build; 20 px/mm shows the same things.
    fn test_frame(window: Window) -> PixelFrame {
        let real = frame(window, MAX_SIDE);
        let scale = 20.0;
        PixelFrame {
            px_per_mm: scale,
            width: ((real.width as f64) * scale / real.px_per_mm).ceil() as u32,
            height: ((real.height as f64) * scale / real.px_per_mm).ceil() as u32,
            ..real
        }
    }

    fn window(min: f64, max: f64) -> Window {
        Window {
            x_min: min,
            x_max: max,
            y_min: min,
            y_max: max,
        }
    }

    fn pixel_at(pixels: &[u8], width: u32, frame: &PixelFrame, point: Point) -> [u8; 4] {
        let (x, y) = to_px(frame, point);
        let index = ((y as u32 * width + x as u32) * 4) as usize;
        [
            pixels[index],
            pixels[index + 1],
            pixels[index + 2],
            pixels[index + 3],
        ]
    }

    #[test]
    fn a_rectangle_and_a_circle_land_on_the_picture() {
        let rectangle = rect("F.Cu", Source::Pad);
        let round = circle();
        let shapes = [&rectangle, &round];
        let window = Window {
            x_min: 0.0,
            x_max: 22.0,
            y_min: 0.0,
            y_max: 10.0,
        };
        let bytes = draw(&shapes, &test_frame(window), None, None).unwrap();
        let (width, height, pixels) = decode(&bytes);
        assert!(width > 10 && height > 10);
        let real = frame(window, MAX_SIDE);
        assert!(real.width <= 4096 && real.height <= 4096);
        assert_eq!(real.width.max(real.height), 4096);
        let frame = test_frame(window);
        let (cx, cy) = to_px(&frame, Point::new(5.0, 5.0));
        assert!(!is_white(&pixels, width, cx as u32, cy as u32));
        let (kx, ky) = to_px(&frame, Point::new(20.0, 5.0));
        assert!(!is_white(&pixels, width, kx as u32, ky as u32));
        assert!(is_white(&pixels, width, 0, 0));
    }

    #[test]
    fn corners_get_no_dots_and_the_rim_is_a_darker_line() {
        let pad = rect("F.Cu", Source::Pad);
        let window = window(-1.0, 11.0);
        let bytes = draw(&[&pad], &test_frame(window), None, None).unwrap();
        let (width, _, pixels) = decode(&bytes);
        let frame = test_frame(window);
        let middle = pixel_at(&pixels, width, &frame, Point::new(5.0, 5.0));
        let near_corner = pixel_at(&pixels, width, &frame, Point::new(9.9, 9.9));
        assert_eq!(middle, near_corner, "a vertex is not marked");
        let rim = pixel_at(
            &pixels,
            width,
            &frame,
            Point::new(10.0 - 0.5 / frame.px_per_mm, 5.0),
        );
        assert!(rim[0] < middle[0], "rim {rim:?} middle {middle:?}");
    }

    #[test]
    fn overlapping_shapes_of_one_layer_merge_without_a_seam() {
        let first = square("F.Cu", Source::Track, 0.0, 6.0);
        let second = square("F.Cu", Source::Track, 4.0, 10.0);
        let window = window(-1.0, 11.0);
        let bytes = draw(&[&first, &second], &test_frame(window), None, None).unwrap();
        let (width, _, pixels) = decode(&bytes);
        let frame = test_frame(window);
        let single = pixel_at(&pixels, width, &frame, Point::new(2.0, 2.0));
        let both = pixel_at(&pixels, width, &frame, Point::new(5.0, 5.0));
        assert_eq!(single, both);
        // The edge of the first square runs through the second one, unmarked.
        let inner_edge = pixel_at(
            &pixels,
            width,
            &frame,
            Point::new(6.0 - 0.5 / frame.px_per_mm, 5.0),
        );
        assert_eq!(inner_edge, both);
    }

    #[test]
    fn an_inner_plane_stays_under_the_front_copper() {
        // Input order puts the plane last; the picture must not.
        let front = rect("F.Cu", Source::Track);
        let plane = rect("In2.Cu", Source::Zone);
        let window = window(-1.0, 11.0);
        let bytes = draw(&[&front, &plane], &test_frame(window), None, None).unwrap();
        let (width, _, pixels) = decode(&bytes);
        let frame = test_frame(window);
        let [red, green, blue, _] = pixel_at(&pixels, width, &frame, Point::new(5.0, 5.0));
        assert!(red > 150 && green < 90 && blue < 90, "{red} {green} {blue}");
        assert_ne!(layer_color("In1.Cu"), layer_color("In2.Cu"));
    }

    #[test]
    fn circles_are_round_not_polygons() {
        let mut drill = circle();
        drill.layer = "drill".into();
        drill.source = Source::Hole;
        drill.occupied = Outline::Circle {
            center: Point::new(0.0, 0.0),
            radius: 0.15,
        };
        drill.clearance = drill.occupied.clone();
        let window = window(-0.5, 0.5);
        let (bytes, frame) = geometry_png(&[&drill], window, false, 0.01, MAX_SIDE, None).unwrap();
        let (width, _, pixels) = decode(&bytes);
        assert_eq!(frame, super::frame(window, MAX_SIDE));
        assert_eq!(
            frame.px_per_mm, MAX_PIXELS_PER_MM,
            "a small window is enlarged"
        );
        // A square through four points of the circle would leave this point out.
        let between = 0.14 * std::f64::consts::FRAC_1_SQRT_2;
        let [red, ..] = pixel_at(&pixels, width, &frame, Point::new(between, between));
        assert!(red < 40, "{red}");
    }

    #[test]
    fn detailed_samples_are_dots_spaced_apart() {
        let graphic = rect("F.SilkS", Source::Graphic);
        let window = window(5.0, 15.0);
        let picture = test_frame(window);
        let corner = Point::new(10.0, 10.0);
        let plain = draw(&[&graphic], &test_frame(window), None, None).unwrap();
        let (width, _, pixels) = decode(&plain);
        assert!(pixel_at(&pixels, width, &picture, corner)[0] > 60);
        let detailed = draw(&[&graphic], &test_frame(window), Some(0.01), None).unwrap();
        let (width, _, pixels) = decode(&detailed);
        assert!(pixel_at(&pixels, width, &picture, corner)[0] < 60);
        // A fine step on a 2 mm circle would otherwise be a solid band of dots.
        let around = frame(
            Window {
                x_min: 0.0,
                x_max: 100.0,
                y_min: 0.0,
                y_max: 10.0,
            },
            MAX_SIDE,
        );
        let samples = sample_outline(&circle().occupied, 0.0001);
        let drawn = push_samples(&mut PathBuilder::new(), &around, &samples);
        let circumference_px = std::f64::consts::TAU * 2.0 * around.px_per_mm;
        let most = (circumference_px / f64::from(DOT_SPACING_PX)).ceil() as usize + 1;
        assert!(samples.len() > most, "{} samples", samples.len());
        assert!(drawn > 10 && drawn <= most, "{drawn} of {}", samples.len());
    }

    fn is_white(pixels: &[u8], width: u32, x: u32, y: u32) -> bool {
        let index = ((y * width + x) * 4) as usize;
        pixels[index] > 250 && pixels[index + 1] > 250 && pixels[index + 2] > 250
    }
}
