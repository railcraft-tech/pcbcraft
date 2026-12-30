//! Sizes and colours of a report. Lengths are PDF points, 72 to the inch.

pub type Color = [u8; 3];

pub const INK: Color = [0x1f, 0x24, 0x2b];
pub const QUIET: Color = [0x66, 0x6e, 0x78];
/// The one colour beside black and grey.
pub const ACCENT: Color = [0x1c, 0x5d, 0x99];
/// Behind the head of a table.
pub const SHADE: Color = [0xe3, 0xec, 0xf5];
/// Behind quotes and blocks of code.
pub const WASH: Color = [0xf4, 0xf7, 0xfa];
/// Behind code in a sentence.
pub const CODE_WASH: Color = [0xed, 0xf0, 0xf3];
pub const LINE: Color = [0xd5, 0xda, 0xe0];

/// A4.
pub const PAGE_WIDTH: f32 = 595.28;
pub const PAGE_HEIGHT: f32 = 841.89;
pub const SIDE_MARGIN: f32 = 56.0;
/// From the top of the page to the text, with room for the header.
pub const TOP_MARGIN: f32 = 68.0;
pub const BOTTOM_MARGIN: f32 = 62.0;
pub const WIDTH: f32 = PAGE_WIDTH - 2.0 * SIDE_MARGIN;
pub const HEIGHT: f32 = PAGE_HEIGHT - TOP_MARGIN - BOTTOM_MARGIN;

/// How a line of text is set.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub size: f32,
    pub color: Color,
    pub bold: bool,
    /// Code has a grey ground. In a table full of names that is too much.
    pub has_washes: bool,
}

impl Look {
    const fn new(size: f32, color: Color, bold: bool) -> Self {
        Self {
            size,
            color,
            bold,
            has_washes: false,
        }
    }

    pub fn scaled(self, factor: f32) -> Self {
        let size = self.size * factor;
        Self { size, ..self }
    }

    /// From one line to the next.
    pub fn line_height(self) -> f32 {
        self.size * if self.bold { 1.3 } else { 1.45 }
    }
}

pub const BODY: Look = Look {
    has_washes: true,
    ..Look::new(9.4, INK, false)
};
pub const CELL: Look = Look::new(8.2, INK, false);
pub const HEAD_CELL: Look = Look::new(8.2, INK, true);
pub const CAPTION: Look = Look::new(8.2, QUIET, false);
pub const MARGIN_TEXT: Look = Look::new(7.6, QUIET, false);
pub const TITLE: Look = Look::new(21.0, INK, true);

pub const fn heading(level: u8) -> Look {
    match level {
        1 => Look::new(17.0, ACCENT, true),
        2 => Look::new(13.5, ACCENT, true),
        3 => Look::new(11.0, INK, true),
        _ => Look::new(9.4, INK, true),
    }
}

/// Above the first block of a file, where something stands before it on the page.
pub const ABOVE_TEXT: f32 = 24.0;

/// The room above a heading.
pub const fn above_heading(level: u8) -> f32 {
    match level {
        1 => 26.0,
        2 => 21.0,
        3 => 15.0,
        _ => 11.0,
    }
}
