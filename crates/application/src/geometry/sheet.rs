//! Several pictures of a board on one sheet, beside and below each other.

use pcbcraft_domain::geometry::{FrameUnit, PixelFrame, Point};
use pcbcraft_domain::overlay::{Mark, Rgba};

use super::draft_marks::{tag, text_px, OLD_PLACE};

/// Between two pictures, in pixels.
const GAP: u32 = 8;
/// The height of a line of tags, in sizes of the text.
const LINE: f64 = 1.9;

/// Where everything goes, in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub width: u32,
    pub height: u32,
    /// The top left corner of each picture.
    pub places: Vec<(u32, u32)>,
    /// The titles and the legend, with positions in pixels.
    pub marks: Vec<Mark>,
}

impl Sheet {
    /// For pictures of one size, row by row, each with its title above it when
    /// they have any. The legend is below all of them.
    pub fn of(
        titles: &[String],
        columns: usize,
        (width, height): (u32, u32),
        legend: &[(String, Rgba)],
    ) -> Self {
        let columns = columns.max(1);
        let rows = titles.len().div_ceil(columns) as u32;
        let frame = PixelFrame {
            origin: Point::new(0.0, 0.0),
            px_per_mm: 1.0,
            width: columns as u32 * (width + GAP) - GAP,
            height: rows * (height + GAP),
            mirror_x: false,
            unit: FrameUnit::Millimetre,
        };
        let size = text_px(&frame);
        let line = (size * LINE).ceil() as u32;
        let above = match titles.iter().all(String::is_empty) {
            true => 0,
            false => line,
        };
        let place = |index: usize| {
            let (row, column) = ((index / columns) as u32, (index % columns) as u32);
            let y = row * (above + height + GAP) + above;
            (column * (width + GAP), y)
        };
        let places: Vec<(u32, u32)> = (0..titles.len()).map(place).collect();
        let titles = titles.iter().zip(&places).filter(|_| above > 0);
        let titles = titles.map(|(title, &(x, y))| {
            let y = f64::from(y - above);
            tag(&frame, x.into(), y, title, OLD_PLACE)
        });

        let below = rows * (above + height + GAP);
        let longest = legend.iter().map(|own| own.0.chars().count()).max();
        let wide = (longest.unwrap_or(0) as f64 * 0.65 + 1.5) * size;
        let beside = ((f64::from(frame.width) / wide) as usize).max(1);
        let nets = legend.iter().enumerate().map(|(index, (net, color))| {
            let y = below + (index / beside) as u32 * line;
            tag(
                &frame,
                (index % beside) as f64 * wide,
                y.into(),
                net,
                *color,
            )
        });
        Self {
            width: frame.width,
            height: below + legend.len().div_ceil(beside) as u32 * line,
            marks: titles.chain(nets).collect(),
            places,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_stand_in_rows_below_their_titles() {
        let titles = ["F.Cu", "B.Cu", "F.Cu", "B.Cu"].map(String::from);
        let legend = [("GND".to_string(), Rgba(0, 0, 0, 255))];
        let sheet = Sheet::of(&titles, 2, (400, 300), &legend);
        assert_eq!(sheet.width, 2 * 400 + GAP);
        let [first, beside, below] = [0, 1, 2].map(|index| sheet.places[index]);
        assert_eq!((first.0, beside.0), (0, 400 + GAP));
        assert_eq!((first.1, below.0), (beside.1, 0));
        assert_eq!(below.1 - first.1, 300 + first.1 + GAP);
        // All pictures, and the legend under them.
        assert!(sheet.height > below.1 + 300 + GAP);
        assert_eq!(sheet.marks.len(), 5);
        // One picture without a title stays where it is.
        let alone = Sheet::of(&[String::new()], 1, (400, 300), &legend);
        assert_eq!((alone.places[0], alone.marks.len()), ((0, 0), 1));
    }
}
