//! Marks painted over a PNG of the board, and resizing for MCP.

use anyhow::{anyhow, Result};
use pcbcraft_domain::geometry::{FrameUnit, PixelFrame, Point};
use pcbcraft_domain::overlay::{Length, Mark, MarkShape, Rgba, Style};
use tiny_skia::{
    FillRule, FilterQuality, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint, Rect,
    Stroke, StrokeDash, Transform,
};

use crate::geometry_png::{encode, outline_path};
use crate::text::{measure, text_path};

/// `marks` painted over `png`. Without a frame, positions are pixels.
pub fn paint_marks(png: &[u8], frame: Option<&PixelFrame>, marks: &[Mark]) -> Result<Vec<u8>> {
    let mut pixmap = decode(png)?;
    let frame = frame
        .copied()
        .unwrap_or_else(|| pixel_frame(pixmap.width(), pixmap.height()));
    for mark in marks {
        draw(&mut pixmap, &frame, mark);
    }
    encode(&pixmap)
}

/// `png` shrunk so its longer side is at most `max_side`, with the factor
/// applied. A picture that already fits is returned unchanged with factor 1.
pub fn shrink_png(png: &[u8], max_side: u32) -> Result<(Vec<u8>, f64)> {
    let source = decode(png)?;
    let longer = source.width().max(source.height());
    if longer <= max_side {
        return Ok((png.to_vec(), 1.0));
    }
    let factor = f64::from(max_side) / f64::from(longer);
    let width = ((f64::from(source.width()) * factor).round() as u32).max(1);
    let height = ((f64::from(source.height()) * factor).round() as u32).max(1);
    let mut target =
        Pixmap::new(width, height).ok_or_else(|| anyhow!("cannot allocate {width}x{height}"))?;
    let paint = PixmapPaint {
        quality: FilterQuality::Bicubic,
        ..PixmapPaint::default()
    };
    let scale = factor as f32;
    target.draw_pixmap(
        0,
        0,
        source.as_ref(),
        &paint,
        Transform::from_scale(scale, scale),
        None,
    );
    Ok((encode(&target)?, factor))
}

/// `top` laid over `base` at `opacity`, aligned so the same board point lands
/// on the same pixel. The frames may differ in scale, origin, and mirroring.
pub fn overlay_png(
    base: &[u8],
    base_frame: &PixelFrame,
    top: &[u8],
    top_frame: &PixelFrame,
    opacity: f32,
) -> Result<Vec<u8>> {
    let mut pixmap = decode(base)?;
    let top = decode(top)?;
    // The map from top pixels to base pixels is affine: read it off three points.
    let at = |x: f64, y: f64| base_frame.to_px(top_frame.to_mm(x, y));
    let (x0, y0) = at(0.0, 0.0);
    let (x1, y1) = at(1.0, 0.0);
    let (x2, y2) = at(0.0, 1.0);
    let transform = Transform::from_row(
        (x1 - x0) as f32,
        (y1 - y0) as f32,
        (x2 - x0) as f32,
        (y2 - y0) as f32,
        x0 as f32,
        y0 as f32,
    );
    let paint = PixmapPaint {
        opacity: opacity.clamp(0.0, 1.0),
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    };
    pixmap.draw_pixmap(0, 0, top.as_ref(), &paint, transform, None);
    encode(&pixmap)
}

/// A frame where one "millimetre" is one pixel, for pictures without a board frame.
pub fn pixel_frame(width: u32, height: u32) -> PixelFrame {
    PixelFrame {
        origin: Point::new(0.0, 0.0),
        px_per_mm: 1.0,
        width,
        height,
        mirror_x: false,
        unit: FrameUnit::Millimetre,
    }
}

/// Pictures at their `places` on a white sheet, in pixels.
pub fn sheet_png(
    pictures: &[Vec<u8>],
    places: &[(u32, u32)],
    (width, height): (u32, u32),
) -> Result<Vec<u8>> {
    let mut sheet =
        Pixmap::new(width, height).ok_or_else(|| anyhow!("cannot allocate {width}x{height}"))?;
    sheet.fill(tiny_skia::Color::WHITE);
    for (picture, &(x, y)) in pictures.iter().zip(places) {
        let picture = decode(picture)?;
        sheet.draw_pixmap(
            x as i32,
            y as i32,
            picture.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    encode(&sheet)
}

pub(crate) fn decode(png: &[u8]) -> Result<Pixmap> {
    Pixmap::decode_png(png).map_err(|err| anyhow!("not a PNG: {err}"))
}

fn draw(pixmap: &mut Pixmap, frame: &PixelFrame, mark: &Mark) {
    let style = &mark.style;
    let px = |point: Point| {
        let (x, y) = frame.to_px(point);
        (x as f32, y as f32)
    };
    let length = |length: Length| length.pixels(frame.px_per_mm) as f32;
    let width = length(style.width).max(0.5);
    match &mark.shape {
        MarkShape::Line { from, to } => {
            stroke(pixmap, line(&[px(*from), px(*to)], false), style, frame)
        }
        MarkShape::Polyline { points } => {
            let points: Vec<_> = points.iter().map(|point| px(*point)).collect();
            stroke(pixmap, line(&points, false), style, frame);
        }
        MarkShape::Polygon { points } => {
            let points: Vec<_> = points.iter().map(|point| px(*point)).collect();
            shape(pixmap, line(&points, true), style, frame);
        }
        MarkShape::Arrow { from, to } => arrow(pixmap, px(*from), px(*to), width, style, frame),
        MarkShape::Circle { centre, radius } => {
            let (x, y) = px(*centre);
            shape(
                pixmap,
                PathBuilder::from_circle(x, y, length(*radius).max(0.5)),
                style,
                frame,
            );
        }
        MarkShape::Rect { min, max } => {
            let (ax, ay) = px(*min);
            let (bx, by) = px(*max);
            let rect = Rect::from_ltrb(ax.min(bx), ay.min(by), ax.max(bx), ay.max(by));
            shape(pixmap, rect.map(PathBuilder::from_rect), style, frame);
        }
        MarkShape::Outline(outline) => shape(pixmap, outline_path(frame, outline), style, frame),
        MarkShape::Label { at, text } => label(pixmap, px(*at), text, style, frame),
        MarkShape::Marker { at, text } => marker(pixmap, px(*at), text, style, frame),
    }
}

fn line(points: &[(f32, f32)], close: bool) -> Option<tiny_skia::Path> {
    let (first, rest) = points.split_first()?;
    let mut path = PathBuilder::new();
    path.move_to(first.0, first.1);
    for (x, y) in rest {
        path.line_to(*x, *y);
    }
    if close {
        path.close();
    }
    path.finish()
}

fn paint_of(color: Rgba, opacity: f64) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(
        color.0,
        color.1,
        color.2,
        (f64::from(color.3) * opacity).round() as u8,
    );
    paint.anti_alias = true;
    paint
}

fn stroke(pixmap: &mut Pixmap, path: Option<tiny_skia::Path>, style: &Style, frame: &PixelFrame) {
    let Some(path) = path else {
        return;
    };
    let dash = style.dash.and_then(|(on, off)| {
        StrokeDash::new(
            vec![
                (on.pixels(frame.px_per_mm) as f32).max(0.5),
                (off.pixels(frame.px_per_mm) as f32).max(0.5),
            ],
            0.0,
        )
    });
    let stroke = Stroke {
        width: (style.width.pixels(frame.px_per_mm) as f32).max(0.5),
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        dash,
        ..Stroke::default()
    };
    pixmap.stroke_path(
        &path,
        &paint_of(style.color, style.opacity),
        &stroke,
        Transform::identity(),
        None,
    );
}

/// A closed shape: filled when the style has a fill, then stroked.
fn shape(pixmap: &mut Pixmap, path: Option<tiny_skia::Path>, style: &Style, frame: &PixelFrame) {
    let Some(path) = path else {
        return;
    };
    if let Some(fill) = style.fill {
        pixmap.fill_path(
            &path,
            &paint_of(fill, style.opacity),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    stroke(pixmap, Some(path), style, frame);
}

fn arrow(
    pixmap: &mut Pixmap,
    from: (f32, f32),
    to: (f32, f32),
    width: f32,
    style: &Style,
    frame: &PixelFrame,
) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = (dx * dx + dy * dy).sqrt();
    if length < 0.5 {
        return;
    }
    let (ux, uy) = (dx / length, dy / length);
    let head = (width * 4.0).max(12.0).min(length);
    let base = (to.0 - ux * head, to.1 - uy * head);
    stroke(pixmap, line(&[from, base], false), style, frame);
    let half = head * 0.5;
    let tip = line(
        &[
            to,
            (base.0 - uy * half, base.1 + ux * half),
            (base.0 + uy * half, base.1 - ux * half),
        ],
        true,
    );
    if let Some(tip) = tip {
        pixmap.fill_path(
            &tip,
            &paint_of(style.color, style.opacity),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

/// Text on a filled tag. The tag moves inside the picture when it would cross an edge.
fn label(pixmap: &mut Pixmap, at: (f32, f32), text: &str, style: &Style, frame: &PixelFrame) {
    let size = (style.text_size.pixels(frame.px_per_mm) as f32).max(4.0);
    let metrics = measure(text, size);
    let pad = size * 0.3;
    let width = metrics.width + 2.0 * pad;
    let height = metrics.ascent + metrics.descent + 2.0 * pad;
    let left = at.0.min(pixmap.width() as f32 - width).max(0.0);
    let top = at.1.min(pixmap.height() as f32 - height).max(0.0);
    let fill = style.fill.unwrap_or(style.color);
    if let Some(rect) = Rect::from_xywh(left, top, width, height) {
        pixmap.fill_rect(
            rect,
            &paint_of(fill, style.opacity),
            Transform::identity(),
            None,
        );
    }
    write(
        pixmap,
        text,
        size,
        left + pad,
        top + pad + metrics.ascent,
        fill.contrast(),
        style.opacity,
    );
}

/// A filled circle around short text, such as a step number.
fn marker(pixmap: &mut Pixmap, at: (f32, f32), text: &str, style: &Style, frame: &PixelFrame) {
    let size = (style.text_size.pixels(frame.px_per_mm) as f32).max(4.0);
    let metrics = measure(text, size);
    let radius = (metrics.width / 2.0 + size * 0.35).max(size * 0.75);
    let fill = style.fill.unwrap_or(style.color);
    if let Some(circle) = PathBuilder::from_circle(at.0, at.1, radius) {
        pixmap.fill_path(
            &circle,
            &paint_of(fill, style.opacity),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        let ring = Stroke {
            width: (size / 10.0).max(1.0),
            ..Stroke::default()
        };
        pixmap.stroke_path(
            &circle,
            &paint_of(fill.contrast(), style.opacity),
            &ring,
            Transform::identity(),
            None,
        );
    }
    let baseline = at.1 + (metrics.ascent - metrics.descent) / 2.0;
    write(
        pixmap,
        text,
        size,
        at.0 - metrics.width / 2.0,
        baseline,
        fill.contrast(),
        style.opacity,
    );
}

fn write(
    pixmap: &mut Pixmap,
    text: &str,
    size: f32,
    x: f32,
    baseline: f32,
    color: Rgba,
    opacity: f64,
) {
    if let Some(path) = text_path(text, size, x, baseline) {
        pixmap.fill_path(
            &path,
            &paint_of(color, opacity),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::geometry::Outline;

    fn blank(width: u32, height: u32) -> Vec<u8> {
        let mut pixmap = Pixmap::new(width, height).unwrap();
        pixmap.fill(tiny_skia::Color::WHITE);
        encode(&pixmap).unwrap()
    }

    fn pixel(png: &[u8], x: u32, y: u32) -> [u8; 4] {
        let pixmap = decode(png).unwrap();
        let color = pixmap.pixel(x, y).unwrap().demultiply();
        [color.red(), color.green(), color.blue(), color.alpha()]
    }

    fn mark(shape: MarkShape, color: &str) -> Mark {
        Mark {
            shape,
            style: Style {
                color: Rgba::parse(color).unwrap(),
                ..Style::default()
            },
        }
    }

    #[test]
    fn a_line_in_millimetres_lands_on_its_pixels() {
        // 10 px/mm, board origin at (5, 5) mm.
        let frame = PixelFrame::centred(Point::new(10.0, 10.0), 10.0, 100, 100, false);
        let line = mark(
            MarkShape::Line {
                from: Point::new(6.0, 10.0),
                to: Point::new(14.0, 10.0),
            },
            "blue",
        );
        let png = paint_marks(&blank(100, 100), Some(&frame), &[line]).unwrap();
        assert_eq!(pixel(&png, 50, 50)[..3], [10, 132, 255]);
        assert_eq!(pixel(&png, 50, 40)[..3], [255, 255, 255]);
        assert_eq!(
            pixel(&png, 5, 50)[..3],
            [255, 255, 255],
            "the line starts at 6 mm"
        );
    }

    #[test]
    fn a_mirrored_frame_puts_a_mark_on_the_other_side() {
        let frame = PixelFrame::centred(Point::new(10.0, 10.0), 10.0, 100, 100, true);
        let dot = Mark {
            shape: MarkShape::Circle {
                centre: Point::new(7.0, 10.0),
                radius: Length::Mm(0.5),
            },
            style: Style {
                fill: Some(Rgba(255, 0, 0, 255)),
                ..Style::default()
            },
        };
        let png = paint_marks(&blank(100, 100), Some(&frame), &[dot]).unwrap();
        assert_eq!(pixel(&png, 80, 50)[..3], [255, 0, 0]);
        assert_eq!(pixel(&png, 20, 50)[..3], [255, 255, 255]);
    }

    #[test]
    fn outlines_markers_labels_and_arrows_paint_where_they_are_placed() {
        let frame = pixel_frame(200, 100);
        let marks = [
            Mark {
                shape: MarkShape::Outline(Outline::Circle {
                    center: Point::new(30.0, 30.0),
                    radius: 10.0,
                }),
                style: Style {
                    fill: Some(Rgba(0, 160, 60, 255)),
                    ..Style::default()
                },
            },
            mark(
                MarkShape::Marker {
                    at: Point::new(100.0, 50.0),
                    text: "1".into(),
                },
                "black",
            ),
            mark(
                MarkShape::Label {
                    at: Point::new(190.0, 90.0),
                    text: "VBUS".into(),
                },
                "yellow",
            ),
            mark(
                MarkShape::Arrow {
                    from: Point::new(10.0, 90.0),
                    to: Point::new(80.0, 90.0),
                },
                "red",
            ),
        ];
        let png = paint_marks(&blank(200, 100), Some(&frame), &marks).unwrap();
        assert_eq!(pixel(&png, 30, 30)[..3], [0, 160, 60]);
        assert_eq!(pixel(&png, 100 - 10, 50)[..3], [0, 0, 0], "the marker disc");
        // The label would cross the right and bottom edges, so it moves inside.
        assert_eq!(pixel(&png, 199, 99)[..3], [255, 214, 10]);
        assert_eq!(pixel(&png, 72, 90)[..3], [255, 59, 48], "the arrow head");
        assert_eq!(pixel(&png, 30, 90)[..3], [255, 59, 48], "the shaft");
    }

    #[test]
    fn an_overlay_lands_on_the_same_board_point_across_scale_and_mirror() {
        // The base shows 0..10 mm at 10 px/mm; the top shows 4..6 mm at 50 px/mm, mirrored.
        let base_frame = PixelFrame::centred(Point::new(5.0, 5.0), 10.0, 100, 100, false);
        let top_frame = PixelFrame::centred(Point::new(5.0, 5.0), 50.0, 100, 100, true);
        let mut top = Pixmap::new(100, 100).unwrap();
        // A red block over board x 4.0..4.5 mm, which the mirrored top draws on its right.
        let (left, _) = top_frame.to_px(Point::new(4.5, 0.0));
        top.fill_rect(
            Rect::from_xywh(left as f32, 0.0, 25.0, 100.0).unwrap(),
            &paint_of(Rgba(255, 0, 0, 255), 1.0),
            Transform::identity(),
            None,
        );
        let top = encode(&top).unwrap();
        let png = overlay_png(&blank(100, 100), &base_frame, &top, &top_frame, 1.0).unwrap();
        assert_eq!(pixel(&png, 42, 50)[..3], [255, 0, 0], "board x 4.2 mm");
        assert_eq!(pixel(&png, 48, 50)[..3], [255, 255, 255], "board x 4.8 mm");
        assert_eq!(pixel(&png, 30, 50)[..3], [255, 255, 255], "outside the top");
    }

    #[test]
    fn a_large_picture_shrinks_and_a_small_one_stays() {
        let (same, factor) = shrink_png(&blank(100, 50), 2048).unwrap();
        assert_eq!(factor, 1.0);
        assert_eq!(same, blank(100, 50));
        let (smaller, factor) = shrink_png(&blank(400, 200), 100).unwrap();
        assert_eq!(factor, 0.25);
        assert_eq!(crate::png_size(&smaller).unwrap(), (100, 50));
    }
}
