#![forbid(unsafe_code)]

mod chart;
mod geometry_png;
mod overlay;
mod pdf;
mod report;
mod svg_page;
mod svg_png;
mod text;

pub use chart::chart_png;
pub use geometry_png::{geometry_png, ShapeColor, MAX_SIDE, PICTURE_MARGIN_MM};
pub use overlay::{overlay_png, paint_marks, pixel_frame, sheet_png, shrink_png};
pub use pdf::PdfRenderer;
pub use report::{report_pdf, Part as ReportPart, ReportPdf, ReportPicture};
pub use svg_png::svg_png;

/// Width and height from a PNG header.
pub fn png_size(bytes: &[u8]) -> anyhow::Result<(u32, u32)> {
    let info = png::Decoder::new(bytes).read_info()?.info().clone();
    Ok((info.width, info.height))
}
