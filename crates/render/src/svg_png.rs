//! A part of an SVG page as a picture.

use anyhow::{anyhow, Context, Result};
use pcbcraft_domain::geometry::{PixelFrame, Window};
use resvg::tiny_skia::{Color, Pixmap, Transform};
use resvg::usvg::{self, TreeParsing};

/// SVG counts in pixels of this many to the inch.
const PX_PER_MM: f64 = 96.0 / 25.4;
/// Small windows are enlarged up to this density.
const MAX_PIXELS_PER_MM: f64 = 16.0;

/// Draws the part of an SVG page that a window shows, in millimetres from its
/// upper left corner. Returns the PNG with the frame that maps millimetres of the
/// page to its pixels.
pub fn svg_png(svg: &str, window: Window, max_side: u32) -> Result<(Vec<u8>, PixelFrame)> {
    let frame = PixelFrame::fit(window, 0.0, f64::from(max_side), MAX_PIXELS_PER_MM);
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default());
    let tree = resvg::Tree::from_usvg(&tree.context("cannot read the drawing")?);
    let pixmap = Pixmap::new(frame.width, frame.height);
    let mut pixmap = pixmap.context("the picture has no size")?;
    pixmap.fill(Color::WHITE);
    let scale = (frame.px_per_mm / PX_PER_MM) as f32;
    let to_px = |value: f64| (-value * frame.px_per_mm) as f32;
    let moved = Transform::from_translate(to_px(frame.origin.x), to_px(frame.origin.y));
    tree.render(moved.pre_scale(scale, scale), &mut pixmap.as_mut());
    let png = pixmap.encode_png();
    Ok((
        png.map_err(|err| anyhow!("cannot write the picture: {err}"))?,
        frame,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_of_a_page_becomes_a_picture() {
        // A black square from 10 to 20 mm on a page of 40 × 20 mm.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20">
            <rect x="10" y="10" width="10" height="10" style="fill:#000000"/></svg>"##;
        let window = Window {
            x_min: 5.0,
            x_max: 25.0,
            y_min: 0.0,
            y_max: 20.0,
        };
        let (png, frame) = svg_png(svg, window, 200).unwrap();
        assert_eq!(
            (frame.width, frame.height, frame.px_per_mm),
            (200, 200, 10.0)
        );
        let picture = Pixmap::decode_png(&png).unwrap();
        let is_black = |x: f64, y: f64| {
            let (x, y) = frame.to_px(pcbcraft_domain::geometry::Point::new(x, y));
            picture.pixel(x as u32, y as u32).unwrap().red() < 10
        };
        assert!(is_black(10.5, 10.5) && is_black(19.5, 19.5));
        assert!(!is_black(9.5, 10.5) && !is_black(20.5, 19.5) && !is_black(15.0, 9.5));
        assert!(svg_png("no drawing", window, 200).is_err());
    }
}
