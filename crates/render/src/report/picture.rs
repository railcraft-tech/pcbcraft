//! Pictures of a report.

use anyhow::Result;

use crate::overlay::decode;

/// A PNG in the form in which a PDF has it: the rows as a PNG packs them, in RGB.
#[derive(Debug, Clone)]
pub struct ReportPicture {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) packed: Vec<u8>,
}

impl ReportPicture {
    pub fn from_png(png: &[u8]) -> Result<Self> {
        let picture = decode(png)?;
        // The page is white where the picture is transparent.
        let on_white = |pixel: &tiny_skia::PremultipliedColorU8| {
            let rest = 255 - pixel.alpha();
            [
                pixel.red() + rest,
                pixel.green() + rest,
                pixel.blue() + rest,
            ]
        };
        let pixels: Vec<Pixel> = picture.pixels().iter().map(on_white).collect();
        let (width, height, colors) = without_margins(&pixels, picture.width() as usize);
        Ok(Self {
            width,
            height,
            packed: packed(width, height, &colors)?,
        })
    }
}

type Pixel = [u8; 3];

/// A long board in a square picture has more white around it than board. On a white
/// page that is a hole in the text, and the board is small.
fn without_margins(pixels: &[Pixel], width: usize) -> (u32, u32, Vec<u8>) {
    let is_drawn = |pixel: &Pixel| *pixel != [255; 3];
    let rows: Vec<&[Pixel]> = pixels.chunks(width).collect();
    let has_ink = |row: &&[Pixel]| row.iter().any(is_drawn);
    let left = rows.iter().filter_map(|row| row.iter().position(is_drawn));
    let right = rows.iter().filter_map(|row| row.iter().rposition(is_drawn));
    let (Some(left), Some(right)) = (left.min(), right.max()) else {
        return (width as u32, rows.len() as u32, pixels.concat());
    };
    let top = rows.iter().position(has_ink).unwrap_or(0);
    let bottom = rows.iter().rposition(has_ink).unwrap_or(0);
    let kept = rows[top..=bottom]
        .iter()
        .map(|row| row[left..=right].concat());
    let size = [right - left + 1, bottom - top + 1].map(|side| side as u32);
    (size[0], size[1], kept.collect::<Vec<_>>().concat())
}

/// Unpacked rows, or rows without the filters of PNG, make a file several times
/// as large.
fn packed(width: u32, height: u32, colors: &[u8]) -> Result<Vec<u8>> {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_adaptive_filter(png::AdaptiveFilterType::Adaptive);
    encoder.write_header()?.write_image_data(colors)?;
    Ok(data_of(&png))
}

/// What is in the `IDAT` chunks. A chunk is its length, its name, its data, and a
/// sum of four bytes.
fn data_of(png: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    let mut rest = &png[8..];
    while let Some((length, own)) = rest.split_first_chunk::<4>() {
        let length = u32::from_be_bytes(*length) as usize;
        if own.starts_with(b"IDAT") {
            data.extend_from_slice(&own[4..4 + length]);
        }
        rest = &own[4 + length + 4..];
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PNG with colour and transparency, `width` pixels in a row.
    fn png(width: u32, pixels: &[[u8; 4]]) -> Vec<u8> {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, width, pixels.len() as u32 / width);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&pixels.concat()).unwrap();
        writer.finish().unwrap();
        png
    }

    #[test]
    fn the_empty_margins_of_a_picture_go() {
        let (none, white, red) = ([9, 9, 9, 0], [255; 4], [200, 0, 0, 255]);
        let pixels = [none, white, none, red, white, red, none, none, none];
        let picture = ReportPicture::from_png(&png(3, &pixels)).unwrap();
        assert_eq!((picture.width, picture.height), (3, 1));
        let empty = ReportPicture::from_png(&png(3, &[none; 9])).unwrap();
        assert_eq!((empty.width, empty.height), (3, 3));
    }

    #[test]
    fn a_file_that_is_no_png_is_refused() {
        let refused = ReportPicture::from_png(b"JFIF").unwrap_err();
        assert!(refused.to_string().starts_with("not a PNG"), "{refused}");
    }
}
