//! How findings name the copper that they are about.

use std::collections::BTreeSet;

use pcbcraft_domain::geometry::{PadForm, Shape, Source};

use super::validator::some;

/// Pads named in one finding.
const NAMED: usize = 4;

/// Whether a shape is copper: a track, a via, a pad, a pour, or a drawing on a
/// copper layer. KiCad draws a hole without copper as a pad too.
pub(super) fn is_copper(shape: &Shape) -> bool {
    let is_kind = matches!(
        shape.source,
        Source::Track | Source::Pad | Source::Via | Source::Zone | Source::Graphic
    );
    is_kind && shape.layer.ends_with(".Cu") && shape.pad_form != Some(PadForm::NonPlated)
}

/// `2 tracks, 1 via, pad R3.1`.
pub(super) fn things(group: &[&Shape]) -> String {
    let of = |source: Source| group.iter().filter(move |shape| shape.source == source);
    let mut found = Vec::new();
    for (source, one) in [
        (Source::Track, "track"),
        (Source::Via, "via"),
        (Source::Zone, "pour"),
        (Source::Graphic, "drawing"),
    ] {
        match of(source).count() {
            0 => {}
            1 => found.push(format!("1 {one}")),
            count => found.push(format!("{count} {one}s")),
        }
    }
    let pads: BTreeSet<String> = of(Source::Pad)
        .map(|pad| {
            let name = |text: &Option<String>| text.clone().unwrap_or_default();
            format!("{}.{}", name(&pad.reference), name(&pad.pad))
        })
        .collect();
    let pads: Vec<String> = pads.into_iter().collect();
    if !pads.is_empty() {
        let word = if pads.len() == 1 { "pad" } else { "pads" };
        found.push(format!("{word} {}", some(&pads, NAMED)));
    }
    found.join(", ")
}
