use pcbcraft_domain::drawing::{BoardGeometry, Page};

/// Places a drawing page on PDF. Both methods return the PDF bytes.
pub trait DrawingRenderer {
    fn render_mechanical(&self, page: &Page, geometry: &BoardGeometry) -> anyhow::Result<Vec<u8>>;

    fn render_color(
        &self,
        page: &Page,
        svgs: &[(pcbcraft_domain::drawing::Side, String)],
    ) -> anyhow::Result<Vec<u8>>;
}
