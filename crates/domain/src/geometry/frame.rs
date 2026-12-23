//! How board millimetres map to the pixels of a picture of the board.

use super::{Point, Window, EPS};

/// Maps board millimetres to image pixels. Pixel (0, 0) is the top-left corner
/// of the image, and Y grows downward in both, as in pcbnew. `mirror_x` is a
/// view from the back of the board, where board X grows to the left. On a picture
/// of a schematic, steps take the place of the millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelFrame {
    /// The board point at the top-left corner, or at the top-right corner when mirrored.
    pub origin: Point,
    pub px_per_mm: f64,
    pub width: u32,
    pub height: u32,
    pub mirror_x: bool,
    pub unit: FrameUnit,
}

/// What the positions on a picture are measured in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameUnit {
    Millimetre,
    /// The grid of a schematic, 1.27 mm.
    Step,
}

impl FrameUnit {
    const STEP_MM: f64 = 1.27;

    /// `mm` or `step`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Millimetre => "mm",
            Self::Step => "step",
        }
    }

    /// The word after a number.
    pub fn plural(self) -> &'static str {
        match self {
            Self::Millimetre => "mm",
            Self::Step => "steps",
        }
    }
}

impl PixelFrame {
    /// `window` grown by `margin_mm` on every side, at the largest scale that
    /// keeps the longer side within `max_side` pixels, up to `max_px_per_mm`.
    pub fn fit(window: Window, margin_mm: f64, max_side: f64, max_px_per_mm: f64) -> Self {
        let span_x = (window.x_max - window.x_min).abs() + 2.0 * margin_mm;
        let span_y = (window.y_max - window.y_min).abs() + 2.0 * margin_mm;
        let span = span_x.max(span_y).max(0.1);
        let px_per_mm = (max_side / span).min(max_px_per_mm);
        let width = ((span_x * px_per_mm).ceil() as u32).clamp(1, max_side as u32);
        let height = ((span_y * px_per_mm).ceil() as u32).clamp(1, max_side as u32);
        Self {
            origin: Point::new(
                window.x_min.min(window.x_max) - margin_mm,
                window.y_min.min(window.y_max) - margin_mm,
            ),
            px_per_mm,
            width,
            height,
            mirror_x: false,
            unit: FrameUnit::Millimetre,
        }
    }

    /// The frame of the same picture with its positions in steps from `zero`, a
    /// point in millimetres.
    pub fn in_steps(self, zero: Point) -> Self {
        let step = FrameUnit::STEP_MM;
        Self {
            origin: Point::new(
                (self.origin.x - zero.x) / step,
                (self.origin.y - zero.y) / step,
            ),
            px_per_mm: self.px_per_mm * step,
            unit: FrameUnit::Step,
            ..self
        }
    }

    /// A `width` × `height` image whose centre shows `centre`.
    pub fn centred(centre: Point, px_per_mm: f64, width: u32, height: u32, mirror_x: bool) -> Self {
        Self {
            origin: Point::new(
                centre.x - f64::from(width) / 2.0 / px_per_mm,
                centre.y - f64::from(height) / 2.0 / px_per_mm,
            ),
            px_per_mm,
            width,
            height,
            mirror_x,
            unit: FrameUnit::Millimetre,
        }
    }

    /// The frame of the same picture resized to `width` × `height`.
    pub fn resized(&self, width: u32, height: u32) -> Self {
        Self {
            px_per_mm: self.px_per_mm * f64::from(width) / f64::from(self.width.max(1)),
            width,
            height,
            ..*self
        }
    }

    /// The board window the picture shows.
    pub fn window(&self) -> Window {
        Window {
            x_min: self.origin.x,
            x_max: self.origin.x + f64::from(self.width) / self.px_per_mm,
            y_min: self.origin.y,
            y_max: self.origin.y + f64::from(self.height) / self.px_per_mm,
        }
    }

    /// How to read positions off the picture, for someone who only sees it.
    pub fn describe(&self) -> String {
        let window = self.window();
        let (left, right, note) = if self.mirror_x {
            (window.x_max, window.x_min, ", seen from the back")
        } else {
            (window.x_min, window.x_max, "")
        };
        let (unit, units) = (self.unit.as_str(), self.unit.plural());
        format!(
            "{}×{} px, {:.2} px/{unit}; x {left:.2} to {right:.2} {units} from left to right{note}, y {:.2} to {:.2} {units} from top to bottom",
            self.width, self.height, self.px_per_mm, window.y_min, window.y_max
        )
    }

    /// The pixel position of a board point. Points off the image give positions outside it.
    pub fn to_px(&self, point: Point) -> (f64, f64) {
        let x = (point.x - self.origin.x) * self.px_per_mm;
        let y = (point.y - self.origin.y) * self.px_per_mm;
        if self.mirror_x {
            (f64::from(self.width) - x, y)
        } else {
            (x, y)
        }
    }

    /// The board point at a pixel position.
    pub fn to_mm(&self, x: f64, y: f64) -> Point {
        let x = if self.mirror_x {
            f64::from(self.width) - x
        } else {
            x
        };
        Point::new(
            self.origin.x + x / self.px_per_mm,
            self.origin.y + y / self.px_per_mm,
        )
    }
}

/// Square that contains `bounds` plus `margin_mm` on every side.
/// The centre stays the centre of `bounds`.
pub fn square_around(bounds: Window, margin_mm: f64) -> Window {
    let width = (bounds.x_max - bounds.x_min) + 2.0 * margin_mm;
    let height = (bounds.y_max - bounds.y_min) + 2.0 * margin_mm;
    let side = width.max(height);
    let center_x = (bounds.x_min + bounds.x_max) / 2.0;
    let center_y = (bounds.y_min + bounds.y_max) / 2.0;
    let half = side / 2.0;
    Window {
        x_min: center_x - half,
        x_max: center_x + half,
        y_min: center_y - half,
        y_max: center_y + half,
    }
}

/// Camera for an orthographic `kicad-cli pcb render` aimed at `square`.
///
/// Measured on KiCad 10. With the camera at zoom 1 and an image requested `h`
/// pixels high, the board's longer side spans [`KICAD_FIT`] × `h` pixels, and
/// the scale grows linearly with zoom from [`KICAD_MIN_ZOOM`] up. `--pivot`
/// moves the camera in centimetres from the board centre, with 3D axes: X as on
/// the board, Y up, so a point lower on the board is a negative pivot Y. That
/// holds for both sides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderFrame {
    pub pivot_x_cm: f64,
    pub pivot_y_cm: f64,
    pub zoom: f64,
}

/// Board span over image height at zoom 1, measured on KiCad 10.
pub const KICAD_FIT: f64 = 0.96;
/// Below this zoom the render is no longer a linear scale of the board.
pub const KICAD_MIN_ZOOM: f64 = 0.4;

/// The camera that centres `square` and makes it as tall as the requested image.
pub fn render_frame(board: Window, square: Window) -> RenderFrame {
    let board_x = (board.x_min + board.x_max) / 2.0;
    let board_y = (board.y_min + board.y_max) / 2.0;
    let square_x = (square.x_min + square.x_max) / 2.0;
    let square_y = (square.y_min + square.y_max) / 2.0;
    let board_span = board.longer_side();
    let side = square.longer_side();
    let zoom = if side.abs() < EPS || board_span.abs() < EPS {
        1.0
    } else {
        board_span / (KICAD_FIT * side)
    };
    RenderFrame {
        pivot_x_cm: (square_x - board_x) / 10.0,
        pivot_y_cm: -(square_y - board_y) / 10.0,
        zoom: zoom.max(KICAD_MIN_ZOOM),
    }
}

impl RenderFrame {
    /// How the board maps to the pixels of the image KiCad wrote. `requested`
    /// is the height asked for; `width` and `height` are what the PNG has,
    /// which KiCad 10 makes a little smaller than requested. The camera centre
    /// sits at the centre of the written image.
    pub fn pixels(
        &self,
        board: Window,
        requested: u32,
        width: u32,
        height: u32,
        mirror_x: bool,
    ) -> PixelFrame {
        let board_span = board.longer_side();
        let px_per_mm = if board_span > EPS {
            self.zoom * KICAD_FIT * f64::from(requested) / board_span
        } else {
            1.0
        };
        let centre = Point::new(
            (board.x_min + board.x_max) / 2.0 + self.pivot_x_cm * 10.0,
            (board.y_min + board.y_max) / 2.0 - self.pivot_y_cm * 10.0,
        );
        PixelFrame::centred(centre, px_per_mm, width, height, mirror_x)
    }
}

/// Margin around a whole-board render, as a fraction of the board's longer
/// side. KiCad writes an image a few percent smaller than requested, about
/// the centre, so a margin keeps the board edges in the picture.
pub const KICAD_WHOLE_BOARD_MARGIN: f64 = 0.04;

#[cfg(test)]
mod tests {
    use super::*;

    fn window(x_min: f64, x_max: f64, y_min: f64, y_max: f64) -> Window {
        Window {
            x_min,
            x_max,
            y_min,
            y_max,
        }
    }

    #[test]
    fn fit_adds_the_margin_and_keeps_the_longer_side_within_the_limit() {
        let frame = PixelFrame::fit(window(0.0, 98.0, 0.0, 48.0), 1.0, 4096.0, 200.0);
        assert_eq!(frame.origin, Point::new(-1.0, -1.0));
        assert!((frame.px_per_mm - 40.96).abs() < 1e-9);
        assert_eq!((frame.width, frame.height), (4096, 2048));

        let small = PixelFrame::fit(window(0.0, 1.0, 0.0, 1.0), 0.0, 4096.0, 200.0);
        assert_eq!(
            small.px_per_mm, 200.0,
            "a small window is enlarged only so far"
        );
    }

    #[test]
    fn a_point_goes_to_its_pixel_and_back() {
        for mirror_x in [false, true] {
            let frame = PixelFrame::centred(Point::new(20.0, 5.0), 10.0, 200, 200, mirror_x);
            assert_eq!(frame.to_px(Point::new(20.0, 5.0)), (100.0, 100.0));
            let point = Point::new(12.5, 3.25);
            let (x, y) = frame.to_px(point);
            let back = frame.to_mm(x, y);
            assert!((back.x - point.x).abs() < 1e-9 && (back.y - point.y).abs() < 1e-9);
        }
    }

    #[test]
    fn a_mirrored_frame_puts_the_left_board_edge_on_the_right() {
        let centre = Point::new(5.0, 5.0);
        let front = PixelFrame::centred(centre, 10.0, 100, 100, false);
        let back = PixelFrame::centred(centre, 10.0, 100, 100, true);
        assert_eq!(front.to_px(Point::new(0.0, 2.0)), (0.0, 20.0));
        assert_eq!(back.to_px(Point::new(0.0, 2.0)), (100.0, 20.0));
        assert_eq!(back.to_px(Point::new(10.0, 2.0)), (0.0, 20.0));
    }
}

#[cfg(test)]
mod description_tests {
    use super::*;

    #[test]
    fn a_picture_says_what_it_shows_also_after_a_resize_and_from_the_back() {
        let window = Window {
            x_min: 10.0,
            x_max: 28.0,
            y_min: 5.0,
            y_max: 13.0,
        };
        let frame = PixelFrame::fit(window, 1.0, 2000.0, 1000.0);
        assert_eq!(
            frame.describe(),
            "2000×1000 px, 100.00 px/mm; x 9.00 to 29.00 mm from left to right, y 4.00 to 14.00 mm from top to bottom"
        );
        let back = PixelFrame {
            mirror_x: true,
            ..frame.resized(1000, 500)
        };
        assert_eq!(
            back.describe(),
            "1000×500 px, 50.00 px/mm; x 29.00 to 9.00 mm from left to right, seen from the back, y 4.00 to 14.00 mm from top to bottom"
        );
        let sheet = Window {
            x_min: 12.7,
            x_max: 25.4,
            y_min: 0.0,
            y_max: 12.7,
        };
        let steps = PixelFrame::fit(sheet, 0.0, 1000.0, 1000.0).in_steps(Point::new(12.7, -2.54));
        assert_eq!(
            steps.describe(),
            "1000×1000 px, 100.00 px/step; x 0.00 to 10.00 steps from left to right, y 2.00 to 12.00 steps from top to bottom"
        );
    }
}
