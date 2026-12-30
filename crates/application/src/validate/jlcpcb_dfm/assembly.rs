//! Whether the board is large enough for the assembly that its parts ask for.

use pcbcraft_domain::footprint::Footprint;
use pcbcraft_domain::geometry::BoardGeometry;

use super::{Band, Check};
use crate::validate::spatial::board_box;

/// From <https://jlcpcb.com/capabilities/pcb-assembly-capabilities>, read on
/// 2026-12-29: the shortest side of a board, or of a panel, in Standard assembly.
const STANDARD_SIDE_MM: f64 = 70.0;
/// The same page: Economic assembly, which takes smaller boards, places parts on
/// one side of boards with so many copper layers.
const ECONOMIC_LAYERS: [usize; 3] = [2, 4, 6];

pub(super) fn assembly_size_check(board: &BoardGeometry, parts: &[Footprint]) -> Check {
    let site = reason_for_standard(board, parts).and_then(|reason| {
        let outline = board_box(board)?;
        let (width, height) = (outline.width(), outline.height());
        let band = Band::warn("side of a board in Standard assembly", STANDARD_SIDE_MM);
        band.site(width.min(height), &[], || {
            format!(
                "{width:.2} x {height:.2} mm with {reason}: Economic assembly does not take that, \
                 and Standard assembly starts at {STANDARD_SIDE_MM:.0} x {STANDARD_SIDE_MM:.0} mm, \
                 so order it in a panel (`pcbcraft panel make`) or with rails"
            )
        })
    });
    Check::new("assembly-size", site.into_iter().collect())
}

/// What Economic assembly does not do. `None` also when no part is placed.
fn reason_for_standard(board: &BoardGeometry, parts: &[Footprint]) -> Option<String> {
    let placed = parts.iter().filter(|part| part.is_placed());
    let (back, front): (Vec<_>, Vec<_>) = placed.partition(|part| part.place.on_back);
    let layers = board.copper_layers.len();
    if !front.is_empty() && !back.is_empty() {
        let (front, back) = (front.len(), back.len());
        Some(format!("parts on both sides ({front} front, {back} back)"))
    } else if !(front.is_empty() && back.is_empty()) && !ECONOMIC_LAYERS.contains(&layers) {
        Some(format!("{layers} copper layers"))
    } else {
        None
    }
}
